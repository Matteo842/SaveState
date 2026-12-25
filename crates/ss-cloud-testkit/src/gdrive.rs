//! A fake Google: the OAuth token endpoint and the part of the Drive API v3
//! SaveState uses, in memory, on `127.0.0.1` with a random port.
//!
//! It follows Google's documented behaviour closely enough for the 4.0
//! provider and for the 3.x `googleapiclient` code (`cargo xtask
//! cloud-parity`): `files.list` with a `q` query and pages, folder
//! creation, resumable uploads (`308 Resume Incomplete` with `Range`),
//! `alt=media` downloads with `Range`, delete, `about`, the
//! authorization-code exchange with PKCE and the refresh grant.
//!
//! Tests inject failures with [`FakeDrive::fail_next`]: an HTTP status
//! (429, 5xx, 401, a rate-limit 403), an upload or download cut in the
//! middle, a damaged download.
//!
//! The server is plain blocking `std::net` with one thread per connection
//! and `Connection: close` on every answer: small, and in full control of
//! when a connection breaks.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use base64::Engine;
use md5::{Digest as _, Md5};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use sha2::Sha256;

/// The OAuth client the fake accepts.
pub const CLIENT_ID: &str = "fake-client.apps.googleusercontent.com";
pub const CLIENT_SECRET: &str = "fake-client-secret";
pub const DRIVE_FILE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const CHUNK_UNIT: usize = 256 * 1024;

/// A failure the server plays once, on the next request that matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Answer with this status and a Google error body.
    Status {
        status: u16,
        /// `errors[0].reason`, e.g. `userRateLimitExceeded`.
        reason: &'static str,
        /// `Retry-After` in seconds.
        retry_after: Option<u64>,
    },
    /// Read only this many bytes of an upload piece, keep them (rounded
    /// down to 256 KiB, as Google may), then close the connection without
    /// an answer.
    CutUpload { keep: usize },
    /// Send the headers and this many bytes of a download, then close.
    CutDownload { after: usize },
    /// Send a download with its first byte changed.
    DamagedDownload,
}

impl Fault {
    pub fn status(status: u16) -> Self {
        Self::Status {
            status,
            reason: "backendError",
            retry_after: None,
        }
    }
}

#[derive(Debug, Clone)]
struct Node {
    name: String,
    parents: Vec<String>,
    folder: bool,
    content: Vec<u8>,
    created: u64,
    modified: u64,
}

#[derive(Debug)]
struct Session {
    /// `Some`: replaces this file's content (`files.update`).
    target: Option<String>,
    name: String,
    parents: Vec<String>,
    total: Option<u64>,
    received: Vec<u8>,
}

#[derive(Debug, Default)]
struct State {
    next_id: u64,
    clock: u64,
    nodes: BTreeMap<String, Node>,
    refresh_tokens: HashSet<String>,
    access_tokens: HashSet<String>,
    /// code -> (PKCE challenge, redirect URI).
    codes: HashMap<String, (String, String)>,
    sessions: HashMap<String, Session>,
    faults: VecDeque<(String, Fault)>,
    log: Vec<String>,
    quota_limit: Option<u64>,
    quota_usage: u64,
    granted_scope: String,
    /// Largest page `files.list` gives (Google: 1000; less to test pages).
    page_limit: usize,
}

impl State {
    fn id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}{:04}", self.next_id)
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn take_fault(&mut self, line: &str) -> Option<Fault> {
        let at = self
            .faults
            .iter()
            .position(|(pattern, _)| line.contains(pattern.as_str()))?;
        self.faults.remove(at).map(|(_, fault)| fault)
    }

    fn file_json(&self, id: &str) -> Value {
        let node = &self.nodes[id];
        let mut out = json!({
            "kind": "drive#file",
            "id": id,
            "name": node.name,
            "mimeType": if node.folder { FOLDER_MIME } else { "application/zip" },
            "parents": node.parents,
            "createdTime": stamp(node.created),
            "modifiedTime": stamp(node.modified),
        });
        if !node.folder {
            out["size"] = json!(node.content.len().to_string());
            out["md5Checksum"] = json!(md5_hex(&node.content));
        }
        out
    }

    fn remove_tree(&mut self, id: &str) {
        let children: Vec<String> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.parents.iter().any(|p| p == id))
            .map(|(k, _)| k.clone())
            .collect();
        for child in children {
            self.remove_tree(&child);
        }
        self.nodes.remove(id);
    }
}

/// `2026-12-01T00:00:00.000Z` plus `seconds` (enough for a test run).
fn stamp(seconds: u64) -> String {
    let day = 1 + seconds / 86_400;
    let rest = seconds % 86_400;
    format!(
        "2026-12-{day:02}T{:02}:{:02}:{:02}.000Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

pub fn md5_hex(bytes: &[u8]) -> String {
    Md5::digest(bytes).iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// The fake Google. Stops when dropped.
pub struct FakeDrive {
    url: String,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

impl FakeDrive {
    /// Starts an empty Drive.
    ///
    /// # Panics
    /// No local port: the test cannot run.
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let port = listener.local_addr().expect("address").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let url = format!("http://127.0.0.1:{port}");
        let state = Arc::new(Mutex::new(State {
            granted_scope: DRIVE_FILE_SCOPE.to_owned(),
            page_limit: 1000,
            ..State::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let state = Arc::clone(&state);
            let stop = Arc::clone(&stop);
            let base = url.clone();
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let state = Arc::clone(&state);
                            let base = base.clone();
                            thread::spawn(move || serve(stream, &state, &base));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            });
        }
        Self { url, state, stop }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `http://127.0.0.1:<port>`: the API origin.
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn authorize_url(&self) -> String {
        format!("{}/o/oauth2/v2/auth", self.url)
    }

    pub fn token_url(&self) -> String {
        format!("{}/token", self.url)
    }

    /// A refresh token as if the user had signed in before.
    pub fn issue_refresh_token(&self) -> String {
        let mut state = self.lock();
        let token = state.id("refresh-");
        state.refresh_tokens.insert(token.clone());
        token
    }

    /// An access token as if a sign-in had just happened (for the 3.x
    /// client in `cloud-parity`, which gets its credentials ready-made).
    pub fn issue_access_token(&self) -> String {
        let mut state = self.lock();
        let token = state.id("access-");
        state.access_tokens.insert(token.clone());
        token
    }

    /// The user removed SaveState's access: refresh tokens stop working.
    pub fn revoke_refresh_tokens(&self) {
        self.lock().refresh_tokens.clear();
    }

    /// Every access token expires now (the next API call gets a 401).
    pub fn expire_access_tokens(&self) {
        self.lock().access_tokens.clear();
    }

    /// The scopes a sign-in grants (the user may untick Drive access).
    pub fn set_granted_scope(&self, scope: &str) {
        scope.clone_into(&mut self.lock().granted_scope);
    }

    /// Smaller pages for `files.list`, to test paging.
    pub fn set_page_limit(&self, limit: usize) {
        self.lock().page_limit = limit.max(1);
    }

    /// The account's storage: `limit` `None` = unlimited.
    pub fn set_quota(&self, limit: Option<u64>, usage: u64) {
        let mut state = self.lock();
        state.quota_limit = limit;
        state.quota_usage = usage;
    }

    /// Plays `fault` on the next request whose `"<METHOD> <path?query>"`
    /// contains `pattern`.
    pub fn fail_next(&self, pattern: &str, fault: Fault) {
        self.lock().faults.push_back((pattern.to_owned(), fault));
    }

    /// Faults not played yet.
    pub fn pending_faults(&self) -> usize {
        self.lock().faults.len()
    }

    /// Every request so far, as `"<METHOD> <path?query>"`.
    pub fn log(&self) -> Vec<String> {
        self.lock().log.clone()
    }

    /// How many requests contained `pattern`.
    pub fn count(&self, pattern: &str) -> usize {
        self.lock()
            .log
            .iter()
            .filter(|l| l.contains(pattern))
            .count()
    }

    /// The browser part of a sign-in: checks the consent address like
    /// Google and returns the address Google sends the browser back to.
    ///
    /// # Errors
    /// The address is not a valid request for this client.
    pub fn authorize(&self, auth_url: &str) -> Result<String, String> {
        grant(&mut self.lock(), auth_url)
    }

    /// The address Google sends the browser to when the user says no.
    pub fn deny(auth_url: &str) -> String {
        let query = auth_url.split_once('?').map_or("", |(_, q)| q);
        let params = parse_query(query);
        format!(
            "{}?error=access_denied&state={}",
            params.get("redirect_uri").cloned().unwrap_or_default(),
            encode(params.get("state").map_or("", String::as_str))
        )
    }

    /// A folder made by someone else (3.x, Android). `parent` `None` = top.
    pub fn add_folder(&self, name: &str, parent: Option<&str>) -> String {
        let mut state = self.lock();
        let id = state.id("folder-");
        let now = state.tick();
        state.nodes.insert(
            id.clone(),
            Node {
                name: name.to_owned(),
                parents: parent.map_or_else(Vec::new, |p| vec![p.to_owned()]),
                folder: true,
                content: Vec::new(),
                created: now,
                modified: now,
            },
        );
        id
    }

    /// A file made by someone else.
    pub fn add_file(&self, name: &str, parent: &str, content: &[u8]) -> String {
        let mut state = self.lock();
        let id = state.id("file-");
        let now = state.tick();
        state.nodes.insert(
            id.clone(),
            Node {
                name: name.to_owned(),
                parents: vec![parent.to_owned()],
                folder: false,
                content: content.to_vec(),
                created: now,
                modified: now,
            },
        );
        id
    }

    /// Every file as `path -> (size, md5)`, the path made of names from
    /// the top (`SaveState Backups/<folder>/<file>`). Folders end with `/`.
    pub fn tree(&self) -> BTreeMap<String, (u64, String)> {
        let state = self.lock();
        let path = |id: &str| -> String {
            let mut parts = Vec::new();
            let mut at = Some(id.to_owned());
            while let Some(current) = at {
                let Some(node) = state.nodes.get(&current) else {
                    break;
                };
                parts.push(node.name.clone());
                at = node.parents.first().cloned();
            }
            parts.reverse();
            parts.join("/")
        };
        state
            .nodes
            .iter()
            .map(|(id, node)| {
                if node.folder {
                    (format!("{}/", path(id)), (0, String::new()))
                } else {
                    (
                        path(id),
                        (node.content.len() as u64, md5_hex(&node.content)),
                    )
                }
            })
            .collect()
    }

    /// The content of the file at `path` (as in [`FakeDrive::tree`]).
    pub fn content(&self, path: &str) -> Option<Vec<u8>> {
        let state = self.lock();
        let ids: Vec<String> = state.nodes.keys().cloned().collect();
        ids.into_iter().find_map(|id| {
            let mut parts = Vec::new();
            let mut at = Some(id.clone());
            while let Some(current) = at {
                let node = state.nodes.get(&current)?;
                parts.push(node.name.clone());
                at = node.parents.first().cloned();
            }
            parts.reverse();
            (parts.join("/") == path).then(|| state.nodes[&id].content.clone())
        })
    }
}

impl Drop for FakeDrive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn encode(text: &str) -> String {
    percent_encoding::utf8_percent_encode(text, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let decode = |t: &str| {
                percent_decode_str(&t.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned()
            };
            (decode(k), decode(v))
        })
        .collect()
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    line: String,
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: value.to_string().into_bytes(),
        }
    }

    fn error(status: u16, reason: &str, message: &str) -> Self {
        Self::json(
            status,
            &json!({"error": {"code": status, "message": message,
                "errors": [{"domain": "global", "reason": reason, "message": message}]}}),
        )
    }

    fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        308 => "Resume Incomplete",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn write_answer(stream: &mut TcpStream, answer: &Answer) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        answer.status,
        reason_phrase(answer.status),
        answer.body.len()
    );
    for (name, value) in &answer.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&answer.body);
    let _ = stream.flush();
}

/// One connection, one request.
#[allow(clippy::too_many_lines)]
fn serve(stream: TcpStream, state: &Mutex<State>, base: &str) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut writer = stream;
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            return;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let request = Request {
        method: method.clone(),
        path: path.to_owned(),
        query: parse_query(query),
        line: format!("{method} {target}"),
        headers,
    };
    let fault = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.log.push(request.line.clone());
        state.take_fault(&request.line)
    };
    // An upload cut in the middle: keep part, close without an answer.
    if let Some(Fault::CutUpload { keep }) = fault {
        let mut part = vec![0u8; keep];
        let got = read_up_to(&mut reader, &mut part);
        part.truncate(got / CHUNK_UNIT * CHUNK_UNIT);
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(session) = request
            .query
            .get("upload_id")
            .and_then(|id| state.sessions.get_mut(id))
            && let Some(start) = content_range_start(&request)
        {
            session.received.truncate(start);
            session.received.extend_from_slice(&part);
        }
        drop(state);
        let _ = writer.shutdown(std::net::Shutdown::Both);
        return;
    }
    let Some(body) = read_body(&mut reader, &request.headers) else {
        return;
    };
    if let Some(Fault::Status {
        status,
        reason,
        retry_after,
    }) = &fault
    {
        let mut answer = Answer::error(*status, reason, "injected failure");
        if let Some(seconds) = retry_after {
            answer
                .headers
                .push(("Retry-After".into(), seconds.to_string()));
        }
        write_answer(&mut writer, &answer);
        return;
    }
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    let answer = handle(&mut state, &request, &body, base);
    drop(state);
    match (fault, answer) {
        (Some(Fault::CutDownload { after }), answer) if answer.status / 100 == 2 => {
            // Announce the whole body, send part of it, hang up.
            let mut head = format!(
                "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                answer.status,
                reason_phrase(answer.status),
                answer.body.len()
            );
            for (name, value) in &answer.headers {
                let _ = write!(head, "{name}: {value}\r\n");
            }
            head.push_str("\r\n");
            let _ = writer.write_all(head.as_bytes());
            let _ = writer.write_all(&answer.body[..after.min(answer.body.len())]);
            let _ = writer.flush();
            let _ = writer.shutdown(std::net::Shutdown::Both);
        }
        (Some(Fault::DamagedDownload), mut answer) if answer.status / 100 == 2 => {
            if let Some(first) = answer.body.first_mut() {
                *first ^= 0xff;
            }
            write_answer(&mut writer, &answer);
        }
        (_, answer) => write_answer(&mut writer, &answer),
    }
}

fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    got
}

fn read_body(
    reader: &mut BufReader<TcpStream>,
    headers: &HashMap<String, String>,
) -> Option<Vec<u8>> {
    if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.eq_ignore_ascii_case("chunked"))
    {
        let mut body = Vec::new();
        loop {
            let mut size_line = String::new();
            reader.read_line(&mut size_line).ok()?;
            let size = usize::from_str_radix(size_line.trim().split(';').next()?, 16).ok()?;
            if size == 0 {
                let mut end = String::new();
                let _ = reader.read_line(&mut end);
                return Some(body);
            }
            let mut piece = vec![0u8; size];
            reader.read_exact(&mut piece).ok()?;
            body.extend_from_slice(&piece);
            let mut crlf = String::new();
            reader.read_line(&mut crlf).ok()?;
        }
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).ok()?;
    Some(body)
}

fn content_range_start(request: &Request) -> Option<usize> {
    let range = request.headers.get("content-range")?;
    let spec = range.strip_prefix("bytes ")?;
    let (span, _) = spec.split_once('/')?;
    if span == "*" {
        return None;
    }
    span.split_once('-')?.0.parse().ok()
}

/// The answer of Google for a user who says yes.
fn grant(state: &mut State, auth_url: &str) -> Result<String, String> {
    let query = auth_url.split_once('?').map_or("", |(_, q)| q);
    let params = parse_query(query);
    let get = |k: &str| params.get(k).cloned().unwrap_or_default();
    if get("client_id") != CLIENT_ID {
        return Err("unknown client".to_owned());
    }
    if get("response_type") != "code" || get("code_challenge_method") != "S256" {
        return Err("not a PKCE code request".to_owned());
    }
    let redirect = get("redirect_uri");
    if !redirect.starts_with("http://127.0.0.1:") {
        return Err("redirect is not a loopback address".to_owned());
    }
    let code = state.id("code-");
    state
        .codes
        .insert(code.clone(), (get("code_challenge"), redirect.clone()));
    let scope = state.granted_scope.clone();
    Ok(format!(
        "{redirect}?state={}&code={}&scope={}",
        encode(&get("state")),
        encode(&code),
        encode(&scope)
    ))
}

/// The consent page for a real browser (the `cloud-servers` program): the
/// two answers of the user are two links.
fn consent_page(state: &mut State, request: &Request) -> Answer {
    let auth_url = request.line.trim_start_matches("GET ");
    let html = match grant(state, auth_url) {
        Ok(yes) => {
            let link = |url: &str, text: &str| {
                format!(
                    "<p><a href=\"{}\">{text}</a></p>",
                    url.replace('&', "&amp;")
                )
            };
            format!(
                "<!doctype html><meta charset=\"utf-8\"><title>Fake Google</title>\
                 <h1>Fake Google (test)</h1><p>SaveState asks for access to Google Drive.</p>{}{}",
                link(&yes, "Allow"),
                link(&FakeDrive::deny(auth_url), "Deny")
            )
        }
        Err(problem) => format!("<!doctype html><h1>Fake Google: {problem}</h1>"),
    };
    Answer {
        status: 200,
        headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
        body: html.into_bytes(),
    }
}

fn handle(state: &mut State, request: &Request, body: &[u8], base: &str) -> Answer {
    if request.method == "POST" && request.path == "/token" {
        return token(state, body);
    }
    if request.method == "GET" && request.path == "/o/oauth2/v2/auth" {
        return consent_page(state, request);
    }
    let authorized = request
        .headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| state.access_tokens.contains(t));
    if !authorized {
        return Answer::error(401, "authError", "Invalid Credentials");
    }
    let method = request.method.as_str();
    let path = request.path.as_str();
    match (method, path) {
        ("GET", "/drive/v3/files") => list(state, request),
        ("POST", "/drive/v3/files") => create(state, body),
        ("GET", "/drive/v3/about") => {
            let mut quota = json!({"usage": state.quota_usage.to_string(),
                "usageInDrive": state.quota_usage.to_string()});
            if let Some(limit) = state.quota_limit {
                quota["limit"] = json!(limit.to_string());
            }
            Answer::json(200, &json!({"storageQuota": quota}))
        }
        ("POST" | "PUT", "/upload/drive/v3/files") if request.query.contains_key("upload_id") => {
            upload_piece(state, request, body)
        }
        ("POST", "/upload/drive/v3/files") => start_upload(state, request, body, None, base),
        _ => {
            if let Some(id) = path.strip_prefix("/upload/drive/v3/files/") {
                if method == "PATCH" || method == "PUT" {
                    if !state.nodes.contains_key(id) {
                        return Answer::error(404, "notFound", "File not found");
                    }
                    return start_upload(state, request, body, Some(id.to_owned()), base);
                }
            } else if let Some(id) = path.strip_prefix("/drive/v3/files/") {
                let id = percent_decode_str(id).decode_utf8_lossy().into_owned();
                if !state.nodes.contains_key(&id) {
                    return Answer::error(404, "notFound", "File not found");
                }
                return match method {
                    "DELETE" => {
                        state.remove_tree(&id);
                        Answer::empty(204)
                    }
                    "GET" if request.query.get("alt").map(String::as_str) == Some("media") => {
                        media(state, request, &id)
                    }
                    "GET" => Answer::json(200, &state.file_json(&id)),
                    _ => Answer::error(405, "badMethod", "method"),
                };
            }
            Answer::error(404, "notFound", "no such endpoint")
        }
    }
}

fn token(state: &mut State, body: &[u8]) -> Answer {
    let form = parse_query(&String::from_utf8_lossy(body));
    let get = |k: &str| form.get(k).cloned().unwrap_or_default();
    if get("client_id") != CLIENT_ID || get("client_secret") != CLIENT_SECRET {
        return Answer::json(401, &json!({"error": "invalid_client"}));
    }
    let mut answer = json!({"token_type": "Bearer", "expires_in": 3599,
        "scope": state.granted_scope});
    match get("grant_type").as_str() {
        "authorization_code" => {
            let Some((challenge, redirect)) = state.codes.remove(&get("code")) else {
                return Answer::json(400, &json!({"error": "invalid_grant"}));
            };
            let verifier = get("code_verifier");
            let computed = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(Sha256::digest(verifier.as_bytes()));
            if computed != challenge || redirect != get("redirect_uri") {
                return Answer::json(400, &json!({"error": "invalid_grant"}));
            }
            let refresh = state.id("refresh-");
            state.refresh_tokens.insert(refresh.clone());
            answer["refresh_token"] = json!(refresh);
        }
        "refresh_token" => {
            if !state.refresh_tokens.contains(&get("refresh_token")) {
                return Answer::json(
                    400,
                    &json!({"error": "invalid_grant", "error_description": "Token has been expired or revoked."}),
                );
            }
        }
        _ => return Answer::json(400, &json!({"error": "unsupported_grant_type"})),
    }
    let access = state.id("access-");
    state.access_tokens.insert(access.clone());
    answer["access_token"] = json!(access);
    Answer::json(200, &answer)
}

/// One condition of a `q` query.
#[derive(Debug)]
enum Condition {
    InParents(String),
    Field {
        field: String,
        equal: bool,
        value: String,
    },
}

/// Parses the subset of the Drive query language SaveState (3.x and 4.0)
/// sends: conditions joined by `and`; `'<id>' in parents`, `name`,
/// `mimeType` and `trashed` with `=` or `!=`.
fn parse_q(q: &str) -> Result<Vec<Condition>, String> {
    let chars: Vec<char> = q.chars().collect();
    let mut at = 0;
    let mut out = Vec::new();
    let skip = |at: &mut usize| {
        while *at < chars.len() && chars[*at].is_whitespace() {
            *at += 1;
        }
    };
    let literal = |at: &mut usize| -> Result<String, String> {
        if chars.get(*at) != Some(&'\'') {
            return Err(format!("literal expected at {at}"));
        }
        *at += 1;
        let mut text = String::new();
        loop {
            match chars.get(*at) {
                None => return Err("open literal".to_owned()),
                Some('\\') => {
                    text.push(*chars.get(*at + 1).ok_or("bad escape")?);
                    *at += 2;
                }
                Some('\'') => {
                    *at += 1;
                    return Ok(text);
                }
                Some(c) => {
                    text.push(*c);
                    *at += 1;
                }
            }
        }
    };
    let word = |at: &mut usize| -> String {
        let start = *at;
        while *at < chars.len() && (chars[*at].is_alphanumeric() || chars[*at] == '_') {
            *at += 1;
        }
        chars[start..*at].iter().collect()
    };
    loop {
        skip(&mut at);
        if chars.get(at) == Some(&'\'') {
            let value = literal(&mut at)?;
            skip(&mut at);
            if word(&mut at) != "in" {
                return Err("'in' expected".to_owned());
            }
            skip(&mut at);
            if word(&mut at) != "parents" {
                return Err("'parents' expected".to_owned());
            }
            out.push(Condition::InParents(value));
        } else {
            let field = word(&mut at);
            skip(&mut at);
            let equal = if chars.get(at) == Some(&'=') {
                at += 1;
                true
            } else if chars.get(at) == Some(&'!') && chars.get(at + 1) == Some(&'=') {
                at += 2;
                false
            } else {
                return Err(format!("operator expected after {field}"));
            };
            skip(&mut at);
            let value = if chars.get(at) == Some(&'\'') {
                literal(&mut at)?
            } else {
                word(&mut at)
            };
            if !matches!(field.as_str(), "name" | "mimeType" | "trashed") {
                return Err(format!("unsupported field {field}"));
            }
            out.push(Condition::Field {
                field,
                equal,
                value,
            });
        }
        skip(&mut at);
        if at >= chars.len() {
            return Ok(out);
        }
        if !word(&mut at).eq_ignore_ascii_case("and") {
            return Err("'and' expected".to_owned());
        }
    }
}

fn matches(node: &Node, conditions: &[Condition]) -> bool {
    conditions.iter().all(|c| match c {
        Condition::InParents(id) => node.parents.iter().any(|p| p == id),
        Condition::Field {
            field,
            equal,
            value,
        } => {
            let actual = match field.as_str() {
                "name" => node.name.clone(),
                "mimeType" => if node.folder {
                    FOLDER_MIME
                } else {
                    "application/zip"
                }
                .to_owned(),
                _ => "false".to_owned(),
            };
            (actual == *value) == *equal
        }
    })
}

fn list(state: &State, request: &Request) -> Answer {
    let q = request.query.get("q").cloned().unwrap_or_default();
    let conditions = match parse_q(&q) {
        Ok(c) => c,
        Err(e) => return Answer::error(400, "invalid", &format!("Invalid Value: {e}")),
    };
    let mut found: Vec<(&String, &Node)> = state
        .nodes
        .iter()
        .filter(|(_, n)| matches(n, &conditions))
        .collect();
    match request.query.get("orderBy").map(String::as_str) {
        Some("createdTime") => found.sort_by_key(|(_, n)| n.created),
        Some("modifiedTime desc") => found.sort_by_key(|(_, n)| std::cmp::Reverse(n.modified)),
        Some("name") => found.sort_by(|a, b| a.1.name.cmp(&b.1.name)),
        _ => {}
    }
    let size = request
        .query
        .get("pageSize")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100)
        .min(state.page_limit);
    let start: usize = request
        .query
        .get("pageToken")
        .and_then(|t| t.strip_prefix("page-"))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let page: Vec<Value> = found
        .iter()
        .skip(start)
        .take(size)
        .map(|(id, _)| state.file_json(id))
        .collect();
    let mut answer = json!({"kind": "drive#fileList", "files": page});
    if start + size < found.len() {
        answer["nextPageToken"] = json!(format!("page-{}", start + size));
    }
    Answer::json(200, &answer)
}

fn create(state: &mut State, body: &[u8]) -> Answer {
    let meta: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let Some(name) = meta.get("name").and_then(Value::as_str) else {
        return Answer::error(400, "required", "name");
    };
    let folder = meta.get("mimeType").and_then(Value::as_str) == Some(FOLDER_MIME);
    let parents: Vec<String> =
        meta.get("parents")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            });
    let id = state.id(if folder { "folder-" } else { "file-" });
    let now = state.tick();
    state.nodes.insert(
        id.clone(),
        Node {
            name: name.to_owned(),
            parents,
            folder,
            content: Vec::new(),
            created: now,
            modified: now,
        },
    );
    Answer::json(200, &state.file_json(&id))
}

fn start_upload(
    state: &mut State,
    request: &Request,
    body: &[u8],
    target: Option<String>,
    base: &str,
) -> Answer {
    if request.query.get("uploadType").map(String::as_str) != Some("resumable") {
        return Answer::error(400, "badRequest", "only resumable uploads");
    }
    let meta: Value = serde_json::from_slice(body).unwrap_or(json!({}));
    let name = meta
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| target.as_ref().map(|t| state.nodes[t].name.clone()))
        .unwrap_or_default();
    let parents = meta
        .get("parents")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        });
    let total = request
        .headers
        .get("x-upload-content-length")
        .and_then(|v| v.parse().ok());
    let upload_id = state.id("upload-");
    state.sessions.insert(
        upload_id.clone(),
        Session {
            target,
            name,
            parents,
            total,
            received: Vec::new(),
        },
    );
    let mut answer = Answer::empty(200);
    answer.headers.push((
        "Location".into(),
        format!("{base}/upload/drive/v3/files?uploadType=resumable&upload_id={upload_id}"),
    ));
    answer
}

fn upload_piece(state: &mut State, request: &Request, body: &[u8]) -> Answer {
    let upload_id = request.query.get("upload_id").cloned().unwrap_or_default();
    let Some(range) = request.headers.get("content-range").cloned() else {
        // A whole upload in one request without Content-Range.
        return finish_piece(state, &upload_id, 0, body, Some(body.len() as u64));
    };
    let Some(spec) = range.strip_prefix("bytes ") else {
        return Answer::error(400, "badContentRange", "Content-Range");
    };
    let Some((span, total)) = spec.split_once('/') else {
        return Answer::error(400, "badContentRange", "Content-Range");
    };
    let total: Option<u64> = total.parse().ok();
    if span == "*" {
        return finish_piece(state, &upload_id, usize::MAX, &[], total);
    }
    let Some(start) = span
        .split_once('-')
        .and_then(|(a, _)| a.parse::<usize>().ok())
    else {
        return Answer::error(400, "badContentRange", "Content-Range");
    };
    finish_piece(state, &upload_id, start, body, total)
}

/// Stores a piece at `start` (`usize::MAX`: status question only) and
/// answers `308` or the finished file.
fn finish_piece(
    state: &mut State,
    upload_id: &str,
    start: usize,
    body: &[u8],
    total: Option<u64>,
) -> Answer {
    let Some(session) = state.sessions.get_mut(upload_id) else {
        return Answer::error(404, "notFound", "upload session");
    };
    if total.is_some() {
        session.total = total;
    }
    if start != usize::MAX {
        if start > session.received.len() {
            return Answer::error(400, "badContentRange", "gap in the upload");
        }
        let complete = session
            .total
            .is_some_and(|t| (start + body.len()) as u64 == t);
        if !complete && !body.len().is_multiple_of(CHUNK_UNIT) {
            return Answer::error(400, "badContentRange", "piece not a multiple of 256 KiB");
        }
        session.received.truncate(start);
        session.received.extend_from_slice(body);
    }
    let done = session
        .total
        .is_some_and(|t| session.received.len() as u64 == t);
    if !done {
        let mut answer = Answer::empty(308);
        if !session.received.is_empty() {
            answer.headers.push((
                "Range".into(),
                format!("bytes=0-{}", session.received.len() - 1),
            ));
        }
        return answer;
    }
    let Some(session) = state.sessions.remove(upload_id) else {
        return Answer::error(404, "notFound", "upload session");
    };
    let now = state.tick();
    let id = if let Some(id) = session.target {
        if let Some(node) = state.nodes.get_mut(&id) {
            node.content = session.received;
            node.modified = now;
        }
        id
    } else {
        let id = state.id("file-");
        state.nodes.insert(
            id.clone(),
            Node {
                name: session.name,
                parents: session.parents,
                folder: false,
                content: session.received,
                created: now,
                modified: now,
            },
        );
        id
    };
    Answer::json(200, &state.file_json(&id))
}

fn media(state: &State, request: &Request, id: &str) -> Answer {
    let node = &state.nodes[id];
    if node.folder {
        return Answer::error(403, "fileNotDownloadable", "folder");
    }
    let content = &node.content;
    let start = request
        .headers
        .get("range")
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.split_once('-'))
        .and_then(|(a, _)| a.parse::<usize>().ok());
    match start {
        Some(start) if start >= content.len() && !content.is_empty() => {
            Answer::error(416, "requestedRangeNotSatisfiable", "range")
        }
        Some(start) => Answer {
            status: 206,
            headers: vec![(
                "Content-Range".into(),
                format!(
                    "bytes {start}-{}/{}",
                    content.len().saturating_sub(1),
                    content.len()
                ),
            )],
            body: content[start.min(content.len())..].to_vec(),
        },
        None => Answer {
            status: 200,
            headers: vec![("Content-Type".into(), "application/zip".into())],
            body: content.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_of_3x_and_40_parse() {
        let q = parse_q(
            "name='SaveState Backups' and mimeType='application/vnd.google-apps.folder' and trashed=false",
        )
        .unwrap();
        assert_eq!(q.len(), 3);
        let q =
            parse_q("name = 'Link\\'s \\\\ x' and 'abc' in parents and mimeType != 'x'").unwrap();
        assert!(matches!(&q[0], Condition::Field { value, .. } if value == "Link's \\ x"));
        assert!(matches!(&q[1], Condition::InParents(id) if id == "abc"));
        assert!(parse_q("fullText contains 'x'").is_err());
    }

    #[test]
    fn stamps_are_rfc3339() {
        assert_eq!(stamp(0), "2026-12-01T00:00:00.000Z");
        assert_eq!(stamp(90_061), "2026-12-02T01:01:01.000Z");
    }
}
