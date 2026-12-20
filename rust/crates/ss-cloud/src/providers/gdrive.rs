//! Google Drive: backups are files in `SaveState Backups/<folder>/` of the
//! user's Drive (3.x `google_drive_manager.py`), talked to with the Drive
//! API v3 as Google documents it: paged `files.list`, resumable uploads,
//! `alt=media` downloads, `about` for the quota.
//!
//! Same as 3.x, on purpose: the `drive.file` scope and the same OAuth
//! client (4.0 sees exactly the files 3.x and the Android app created), the
//! root folder `SaveState Backups` found by name anywhere in the Drive (not
//! only at the top), one folder per profile, the same file names, an
//! existing file replaced in place (`files.update`, same file ID).
//!
//! Differences from 3.x, each with a `differs_from_3x_*` test:
//! - every listing follows `nextPageToken` (3.x read only the first page:
//!   past 100 backups in a folder, or 100 profiles, the rest was invisible);
//! - folders with the same name (two devices created one at the same time)
//!   are read as one, also when the root folder itself is doubled; a file
//!   name present twice counts once (the newest); deleting removes every
//!   copy;
//! - an upload is checked when it ends (size and MD5 from Drive against the
//!   bytes sent); a broken connection resumes from the last byte Google
//!   confirmed instead of failing the file;
//! - a download resumes with a `Range` request after a broken connection,
//!   and is checked against Drive's MD5 before it may replace anything;
//! - a rate-limit `403` and `Retry-After` are honoured; a `401` gets a new
//!   access token once; a revoked sign-in reports "sign in again" instead
//!   of a generic failure;
//! - quota of an account without limit has no total (3.x reported 0 free).
//!
//! An upload needs no `<file>.tmp`: with a resumable upload Drive creates
//! the file (or the new content of an existing one) only when the last byte
//! has arrived, so an interrupted upload never looks like a backup.

use std::collections::BTreeMap;
use std::io::{self, Cursor, Read, Write};
use std::time::Duration;

use jiff::Timestamp;
use md5::{Digest, Md5};
use serde_json::{Value, json};
use ss_model::FolderName;
use ureq::http::{self, Method};
use ureq::{Agent, SendBody};

use crate::error::CloudError;
use crate::google::{self, AccessToken, GoogleSetup};
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
use crate::secrets::Secret;

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
/// What a listing asks for, per file.
const FILE_FIELDS: &str = "id,name,mimeType,size,md5Checksum,modifiedTime";
/// The largest page `files.list` gives.
const PAGE_SIZE: &str = "1000";
/// Drive wants upload pieces in multiples of 256 KiB (except the last).
const CHUNK_UNIT: u64 = 256 * 1024;

#[derive(Debug, Clone)]
pub struct GoogleDriveOptions {
    pub setup: GoogleSetup,
    /// From the keychain ([`crate::SecretKey::google_drive`]).
    pub refresh_token: Secret,
    /// Size of each upload request; `None` picks one from the file size.
    /// Rounded up to a multiple of 256 KiB.
    pub chunk_size: Option<u64>,
}

pub struct GoogleDriveProvider {
    setup: GoogleSetup,
    refresh: Secret,
    chunk_size: Option<u64>,
    agent: Option<Agent>,
    access: Option<AccessToken>,
    /// IDs of the `SaveState Backups` folders, oldest first: new profile
    /// folders go into the first.
    roots: Vec<String>,
}

/// A file or folder as Drive lists it.
#[derive(Debug, Clone)]
struct DriveFile {
    id: String,
    name: String,
    folder: bool,
    size: u64,
    md5: Option<String>,
    modified: Option<Timestamp>,
}

impl DriveFile {
    fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        Some(Self {
            id: text("id")?.to_owned(),
            name: text("name")?.to_owned(),
            folder: text("mimeType") == Some(FOLDER_MIME),
            size: text("size").and_then(|s| s.parse().ok()).unwrap_or(0),
            md5: text("md5Checksum").map(str::to_ascii_lowercase),
            modified: text("modifiedTime").and_then(|t| t.parse().ok()),
        })
    }

    fn remote(&self) -> RemoteFile {
        RemoteFile {
            name: self.name.clone(),
            size: self.size,
            modified: self.modified,
        }
    }
}

/// A finished HTTP exchange with its whole body.
struct Reply {
    status: u16,
    headers: http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// `reason` of the first error, or the `status` text.
    fn reason(&self) -> String {
        let json = self.json();
        let error = json.get("error");
        error
            .and_then(|e| e.get("errors"))
            .and_then(|e| e.get(0))
            .and_then(|e| e.get("reason"))
            .or_else(|| error.and_then(|e| e.get("status")))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    fn message(&self) -> String {
        self.json()
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }
}

enum Payload<'a> {
    Empty,
    Json(&'a str),
}

/// Statuses worth another try (Google's list), plus the 403 rate limits.
fn is_transient(status: u16, reason: &str) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
        || (status == 403 && matches!(reason, "rateLimitExceeded" | "userRateLimitExceeded"))
}

/// A literal inside a Drive query: `\` and `'` escaped (Drive's rule;
/// 3.x `_escape_query_string` does the same).
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// About 20 requests per file, between 1 and 8 MiB (3.x
/// `_transfer_chunk_size`), in multiples of 256 KiB.
fn chunk_for(size: u64, wanted: Option<u64>) -> u64 {
    let round = |n: u64| n.div_ceil(CHUNK_UNIT).max(1) * CHUNK_UNIT;
    match wanted {
        Some(wanted) => round(wanted),
        None => round(size / 20).clamp(4 * CHUNK_UNIT, 32 * CHUNK_UNIT),
    }
}

/// Reads the next `left` bytes of the upload, keeping a copy (for a resend)
/// and the MD5. A failure of the source (cancel, disk) is kept apart from
/// the network's, so it is never retried.
struct Tee<'a> {
    body: &'a mut dyn Read,
    copy: &'a mut Vec<u8>,
    md5: &'a mut Md5,
    left: u64,
    failure: &'a mut Option<io::Error>,
}

impl Read for Tee<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let limit = usize::try_from(self.left)
            .unwrap_or(usize::MAX)
            .min(buf.len());
        match self.body.read(&mut buf[..limit]) {
            Ok(0) => {
                *self.failure = Some(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the file got shorter while it was uploaded",
                ));
                Err(io::Error::other("source ended"))
            }
            Ok(n) => {
                self.copy.extend_from_slice(&buf[..n]);
                self.md5.update(&buf[..n]);
                self.left -= n as u64;
                Ok(n)
            }
            Err(error) => {
                *self.failure = Some(error);
                Err(io::Error::other("source failed"))
            }
        }
    }
}

impl GoogleDriveProvider {
    pub fn new(options: GoogleDriveOptions) -> Self {
        Self {
            setup: options.setup,
            refresh: options.refresh_token,
            chunk_size: options.chunk_size,
            agent: None,
            access: None,
            roots: Vec::new(),
        }
    }

    fn api(&self) -> &str {
        self.setup.endpoints.api.trim_end_matches('/')
    }

    fn agent(&self) -> Result<Agent, CloudError> {
        self.agent.clone().ok_or_else(|| CloudError::Connect {
            target: self.target(),
            detail: "not connected".to_owned(),
        })
    }

    fn root(&self) -> Result<&str, CloudError> {
        self.roots
            .first()
            .map(String::as_str)
            .ok_or_else(|| CloudError::Connect {
                target: self.target(),
                detail: "not connected".to_owned(),
            })
    }

    /// A valid access token, refreshed when it is about to expire.
    fn access_token(&mut self) -> Result<String, CloudError> {
        if let Some(token) = self.access.as_ref().filter(|t| t.is_fresh()) {
            return Ok(token.value.expose().to_owned());
        }
        let agent = self.agent()?;
        let token = google::refresh_access(&agent, &self.setup, &self.refresh)?;
        let value = token.value.expose().to_owned();
        self.access = Some(token);
        Ok(value)
    }

    /// One API request with retries: transient statuses and broken
    /// connections are tried again with backoff, a `401` once with a new
    /// access token. Other statuses are returned for the caller to judge.
    fn call(
        &mut self,
        method: &Method,
        url: &str,
        payload: &Payload<'_>,
        headers: &[(&str, String)],
    ) -> Result<Reply, CloudError> {
        let agent = self.agent()?;
        let mut attempt = 0;
        let mut refreshed = false;
        loop {
            let token = self.access_token()?;
            let mut request = http::Request::builder()
                .method(method.clone())
                .uri(url)
                .header("Authorization", format!("Bearer {token}"));
            for (name, value) in headers {
                request = request.header(*name, value);
            }
            let result = match payload {
                Payload::Empty => agent.run(
                    request
                        .header("Content-Length", "0")
                        .body(SendBody::none())
                        .map_err(|e| CloudError::server(method.as_str(), e))?,
                ),
                Payload::Json(text) => agent.run(
                    request
                        .header("Content-Type", "application/json; charset=UTF-8")
                        .body(text.as_bytes())
                        .map_err(|e| CloudError::server(method.as_str(), e))?,
                ),
            };
            let last = attempt + 1 >= self.setup.retry.attempts;
            let mut response = match result {
                Ok(response) => response,
                Err(error) if !last => {
                    drop(error);
                    self.setup.retry.sleep(attempt, None);
                    attempt += 1;
                    continue;
                }
                Err(error) => return Err(google::transport_error(&self.target(), &error)),
            };
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            let body = match response
                .body_mut()
                .with_config()
                .limit(64 << 20)
                .read_to_vec()
            {
                Ok(body) => body,
                Err(error) if !last => {
                    drop(error);
                    self.setup.retry.sleep(attempt, None);
                    attempt += 1;
                    continue;
                }
                Err(error) => return Err(google::transport_error(&self.target(), &error)),
            };
            let reply = Reply {
                status,
                headers,
                body,
            };
            if status == 401 {
                if refreshed {
                    return Err(CloudError::LoginNeeded(ProviderKind::GoogleDrive));
                }
                refreshed = true;
                self.access = None;
                continue;
            }
            if is_transient(status, &reply.reason()) && !last {
                self.setup
                    .retry
                    .sleep(attempt, google::retry_after(&reply.headers));
                attempt += 1;
                continue;
            }
            return Ok(reply);
        }
    }

    /// The error for an unexpected answer.
    fn failure(operation: &str, what: &str, reply: &Reply) -> CloudError {
        let reason = reply.reason();
        match (reply.status, reason.as_str()) {
            (404, _) => CloudError::NotFound(what.to_owned()),
            // The user removed SaveState's access to Drive.
            (403, "insufficientPermissions" | "insufficientScopes" | "PERMISSION_DENIED")
                if reply.message().to_lowercase().contains("scope") =>
            {
                CloudError::LoginNeeded(ProviderKind::GoogleDrive)
            }
            (status, _) => {
                let message = reply.message();
                let mut answer = status.to_string();
                if !reason.is_empty() {
                    answer.push(' ');
                    answer.push_str(&reason);
                }
                if !message.is_empty() {
                    answer.push_str(": ");
                    answer.push_str(&message);
                }
                CloudError::server(operation, answer)
            }
        }
    }

    /// Every file matching `q`, page after page.
    fn query(&mut self, q: &str, order: &str) -> Result<Vec<DriveFile>, CloudError> {
        let mut found = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = format!(
                "{}/drive/v3/files?{}",
                self.api(),
                google::form(&[
                    ("q", q),
                    ("spaces", "drive"),
                    ("pageSize", PAGE_SIZE),
                    ("orderBy", order),
                    ("fields", &format!("nextPageToken,files({FILE_FIELDS})")),
                ])
            );
            if let Some(token) = &page {
                url.push_str("&pageToken=");
                url.push_str(&google::encode(token));
            }
            let reply = self.call(&Method::GET, &url, &Payload::Empty, &[])?;
            if reply.status != 200 {
                return Err(Self::failure("files.list", "listing", &reply));
            }
            let json = reply.json();
            if let Some(files) = json.get("files").and_then(Value::as_array) {
                found.extend(files.iter().filter_map(DriveFile::from_json));
            }
            page = json
                .get("nextPageToken")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
            if page.is_none() {
                return Ok(found);
            }
        }
    }

    fn create_folder(&mut self, name: &str, parent: Option<&str>) -> Result<String, CloudError> {
        let mut meta = json!({ "name": name, "mimeType": FOLDER_MIME });
        if let Some(parent) = parent {
            meta["parents"] = json!([parent]);
        }
        let url = format!("{}/drive/v3/files?fields=id", self.api());
        let reply = self.call(&Method::POST, &url, &Payload::Json(&meta.to_string()), &[])?;
        if reply.status != 200 {
            return Err(Self::failure("create folder", name, &reply));
        }
        reply
            .json()
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| CloudError::server("create folder", "no ID in the answer"))
    }

    /// The IDs of the profile folder `name` in every root, oldest first.
    fn find_folders(&mut self, name: &str) -> Result<Vec<String>, CloudError> {
        let mut ids = Vec::new();
        for root in self.roots.clone() {
            let q = format!(
                "name = {} and {} in parents and mimeType = '{FOLDER_MIME}' and trashed = false",
                quoted(name),
                quoted(&root)
            );
            ids.extend(self.query(&q, "createdTime")?.into_iter().map(|f| f.id));
        }
        Ok(ids)
    }

    /// The plain files of `folders`, newest first (also when the same name
    /// is in several of them). `name` narrows to one file name.
    fn files_in(
        &mut self,
        folders: &[String],
        name: Option<&str>,
    ) -> Result<Vec<DriveFile>, CloudError> {
        let mut files = Vec::new();
        for folder in folders {
            let mut q = format!(
                "{} in parents and mimeType != '{FOLDER_MIME}' and trashed = false",
                quoted(folder)
            );
            if let Some(name) = name {
                q = format!("name = {} and {q}", quoted(name));
            }
            files.extend(
                self.query(&q, "modifiedTime desc")?
                    .into_iter()
                    .filter(|f| !f.folder),
            );
        }
        // Stable: the server's order breaks ties.
        files.sort_by_key(|f| std::cmp::Reverse(f.modified));
        Ok(files)
    }

    /// One entry per file name (the newest), sorted by name.
    fn merged(files: &[DriveFile]) -> Vec<RemoteFile> {
        let mut by_name: BTreeMap<&str, &DriveFile> = BTreeMap::new();
        for file in files {
            by_name.entry(file.name.as_str()).or_insert(file);
        }
        by_name.values().map(|f| f.remote()).collect()
    }

    /// Opens a resumable upload; returns the session address.
    fn start_session(
        &mut self,
        existing: Option<&str>,
        meta: &Value,
        size: u64,
    ) -> Result<String, CloudError> {
        let fields = google::encode(FILE_FIELDS);
        let (method, url) = match existing {
            Some(id) => (
                Method::PATCH,
                format!(
                    "{}/upload/drive/v3/files/{}?uploadType=resumable&fields={fields}",
                    self.api(),
                    google::encode(id)
                ),
            ),
            None => (
                Method::POST,
                format!(
                    "{}/upload/drive/v3/files?uploadType=resumable&fields={fields}",
                    self.api()
                ),
            ),
        };
        let reply = self.call(
            &method,
            &url,
            &Payload::Json(&meta.to_string()),
            &[
                ("X-Upload-Content-Type", "application/zip".to_owned()),
                ("X-Upload-Content-Length", size.to_string()),
            ],
        )?;
        if reply.status != 200 {
            return Err(Self::failure("start upload", "upload", &reply));
        }
        let session = reply
            .headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| CloudError::server("start upload", "no session address"))?;
        // The access token goes only to Google's own address.
        let origin = |url: &str| -> Option<String> {
            let uri: http::Uri = url.parse().ok()?;
            Some(format!("{}://{}", uri.scheme_str()?, uri.authority()?))
        };
        if origin(session).is_none() || origin(session) != origin(self.api()) {
            return Err(CloudError::server(
                "start upload",
                "session address on another server",
            ));
        }
        Ok(session.to_owned())
    }

    /// Asks how many bytes the session has. `Ok(Err(file))` when the upload
    /// is already complete.
    fn session_status(
        &mut self,
        session: &str,
        size: u64,
    ) -> Result<Result<u64, DriveFile>, CloudError> {
        let reply = self.call(
            &Method::PUT,
            session,
            &Payload::Empty,
            &[("Content-Range", format!("bytes */{size}"))],
        )?;
        Self::progress_of(&reply)
    }

    /// `308` with `Range: bytes=0-N`: N+1 bytes are stored. `200`/`201`:
    /// done, with the file.
    fn progress_of(reply: &Reply) -> Result<Result<u64, DriveFile>, CloudError> {
        match reply.status {
            200 | 201 => DriveFile::from_json(&reply.json())
                .map(Err)
                .ok_or_else(|| CloudError::server("upload", "no file in the answer")),
            308 => Ok(Ok(reply
                .headers
                .get("range")
                .and_then(|v| v.to_str().ok())
                .and_then(|r| r.rsplit('-').next())
                .and_then(|n| n.trim().parse::<u64>().ok())
                .map_or(0, |last| last + 1))),
            404 | 410 => Err(CloudError::server(
                "upload",
                "the upload session expired; the next sync sends the file again",
            )),
            _ => Err(Self::failure("upload", "upload", reply)),
        }
    }

    /// Sends the content to `session`, piece by piece, resuming after a
    /// failure from what Google confirmed. Returns the file and the MD5 of
    /// what was sent.
    #[allow(clippy::too_many_lines)]
    fn send_content(
        &mut self,
        session: &str,
        name: &str,
        body: &mut dyn Read,
        size: u64,
    ) -> Result<(DriveFile, String), CloudError> {
        let chunk = chunk_for(size, self.chunk_size);
        let mut md5 = Md5::new();
        // Bytes read but not confirmed: [held_start, held_start + held.len()).
        let mut held: Vec<u8> = Vec::new();
        let mut held_start = 0u64;
        let mut committed = 0u64;
        let mut failures = 0u32;
        let mut refreshed = false;
        loop {
            let progress = if size == 0 {
                self.session_status(session, 0)?
            } else {
                if committed < held_start {
                    return Err(CloudError::server(
                        "upload",
                        "Google lost part of the upload; the next sync sends the file again",
                    ));
                }
                let drop_count = usize::try_from(committed - held_start).unwrap_or(usize::MAX);
                held.drain(..drop_count.min(held.len()));
                held_start = committed;
                let end = (committed + chunk).min(size);
                let consumed = held_start + held.len() as u64;
                let to_read = end.saturating_sub(consumed);
                let old = std::mem::take(&mut held);
                let mut fresh = Vec::new();
                let mut source_failure = None;
                let token = self.access_token()?;
                let result = {
                    let tee = Tee {
                        body: &mut *body,
                        copy: &mut fresh,
                        md5: &mut md5,
                        left: to_read,
                        failure: &mut source_failure,
                    };
                    let mut reader = Cursor::new(&old[..]).chain(tee);
                    let request = http::Request::builder()
                        .method(Method::PUT)
                        .uri(session)
                        .header("Authorization", format!("Bearer {token}"))
                        .header("Content-Length", (end - committed).to_string())
                        .header(
                            "Content-Range",
                            format!("bytes {committed}-{}/{size}", end - 1),
                        )
                        .body(SendBody::from_reader(&mut reader))
                        .map_err(|e| CloudError::server("upload", e))?;
                    self.agent()?.run(request)
                };
                held = old;
                held.extend_from_slice(&fresh);
                if let Some(error) = source_failure {
                    return Err(CloudError::io(name, error));
                }
                match result {
                    Ok(mut response) => {
                        let status = response.status().as_u16();
                        let headers = response.headers().clone();
                        let body = response.body_mut().read_to_vec().unwrap_or_default();
                        let reply = Reply {
                            status,
                            headers,
                            body,
                        };
                        if status == 401 && !refreshed {
                            refreshed = true;
                            self.access = None;
                            self.session_status(session, size)?
                        } else if is_transient(status, &reply.reason()) {
                            failures += 1;
                            if failures >= self.setup.retry.attempts {
                                return Err(Self::failure("upload", name, &reply));
                            }
                            self.setup
                                .retry
                                .sleep(failures - 1, google::retry_after(&reply.headers));
                            self.session_status(session, size)?
                        } else {
                            Self::progress_of(&reply)?
                        }
                    }
                    Err(error) => {
                        failures += 1;
                        if failures >= self.setup.retry.attempts {
                            return Err(google::transport_error(&self.target(), &error));
                        }
                        self.setup.retry.sleep(failures - 1, None);
                        self.session_status(session, size)?
                    }
                }
            };
            match progress {
                Err(file) => return Ok((file, hex(&md5.finalize()))),
                Ok(stored) => {
                    if stored > committed {
                        failures = 0;
                    }
                    committed = stored;
                    if size == 0 {
                        return Err(CloudError::server("upload", "empty file not accepted"));
                    }
                }
            }
        }
    }

    fn delete_id(&mut self, id: &str, what: &str) -> Result<bool, CloudError> {
        let url = format!("{}/drive/v3/files/{}", self.api(), google::encode(id));
        let reply = self.call(&Method::DELETE, &url, &Payload::Empty, &[])?;
        match reply.status {
            200 | 204 => Ok(true),
            404 => Ok(false),
            _ => Err(Self::failure("delete", what, &reply)),
        }
    }
}

impl StorageProvider for GoogleDriveProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::GoogleDrive
    }

    fn target(&self) -> String {
        "Google Drive".to_owned()
    }

    /// Gets an access token and finds (or creates) `SaveState Backups`.
    fn connect(&mut self) -> Result<(), CloudError> {
        self.setup.client()?;
        self.agent = Some(google::agent());
        self.access = None;
        self.roots.clear();
        let name = ProviderKind::GoogleDrive.root_folder_name();
        let q = format!(
            "name = {} and mimeType = '{FOLDER_MIME}' and trashed = false",
            quoted(name)
        );
        let mut roots: Vec<String> = self
            .query(&q, "createdTime")?
            .into_iter()
            .map(|f| f.id)
            .collect();
        if roots.is_empty() {
            roots.push(self.create_folder(name, None)?);
        }
        self.roots = roots;
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        self.root()?;
        let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for root in self.roots.clone() {
            let q = format!(
                "{} in parents and mimeType = '{FOLDER_MIME}' and trashed = false",
                quoted(&root)
            );
            for folder in self.query(&q, "createdTime")? {
                folders.entry(folder.name).or_default().push(folder.id);
            }
        }
        let mut out = Vec::new();
        for (name, ids) in folders {
            let files = self.files_in(&ids, None)?;
            out.push(RemoteFolder {
                name,
                files: Self::merged(&files),
            });
        }
        Ok(out)
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        self.root()?;
        let ids = self.find_folders(folder.as_str())?;
        if ids.is_empty() {
            return Ok(None);
        }
        let files = self.files_in(&ids, None)?;
        Ok(Some(RemoteFolder {
            name: folder.as_str().to_owned(),
            files: Self::merged(&files),
        }))
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        size: u64,
    ) -> Result<(), CloudError> {
        let root = self.root()?.to_owned();
        let folder_id = match self.find_folders(folder.as_str())?.first() {
            Some(id) => id.clone(),
            None => self.create_folder(folder.as_str(), Some(&root))?,
        };
        let existing = self
            .files_in(std::slice::from_ref(&folder_id), Some(name))?
            .first()
            .map(|f| f.id.clone());
        let meta = match &existing {
            Some(_) => json!({}),
            None => json!({ "name": name, "parents": [folder_id] }),
        };
        let session = self.start_session(existing.as_deref(), &meta, size)?;
        let (file, sent_md5) = self.send_content(&session, name, body, size)?;
        let md5_differs = file.md5.as_ref().is_some_and(|md5| *md5 != sent_md5);
        if file.size != size || md5_differs {
            if existing.is_none() {
                let _ = self.delete_id(&file.id, name);
            }
            return Err(CloudError::server(
                format!("upload {name}"),
                "the file on Google Drive is not the one sent",
            ));
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        self.root()?;
        let ids = self.find_folders(folder.as_str())?;
        let found = self
            .files_in(&ids, Some(&file.name))?
            .into_iter()
            .next()
            .ok_or_else(|| CloudError::NotFound(file.name.clone()))?;
        let url = format!(
            "{}/drive/v3/files/{}?alt=media",
            self.api(),
            google::encode(&found.id)
        );
        let agent = self.agent()?;
        let mut md5 = Md5::new();
        let mut written = 0u64;
        let mut failures = 0u32;
        let mut refreshed = false;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let token = self.access_token()?;
            let mut request = http::Request::builder()
                .method(Method::GET)
                .uri(&url)
                .header("Authorization", format!("Bearer {token}"));
            if written > 0 {
                request = request.header("Range", format!("bytes={written}-"));
            }
            let request = request
                .body(SendBody::none())
                .map_err(|e| CloudError::server("download", e))?;
            let mut response = match agent.run(request) {
                Ok(response) => response,
                Err(error) => {
                    failures += 1;
                    if failures >= self.setup.retry.attempts {
                        return Err(google::transport_error(&self.target(), &error));
                    }
                    self.setup.retry.sleep(failures - 1, None);
                    continue;
                }
            };
            let status = response.status().as_u16();
            // A server that ignores `Range` sends everything again.
            let mut skip = match status {
                206 => 0,
                200 => written,
                416 if written == found.size => break,
                _ => {
                    let headers = response.headers().clone();
                    let body = response.body_mut().read_to_vec().unwrap_or_default();
                    let reply = Reply {
                        status,
                        headers,
                        body,
                    };
                    if status == 401 && !refreshed {
                        refreshed = true;
                        self.access = None;
                        continue;
                    }
                    if status == 401 {
                        return Err(CloudError::LoginNeeded(ProviderKind::GoogleDrive));
                    }
                    failures += 1;
                    if is_transient(status, &reply.reason()) && failures < self.setup.retry.attempts
                    {
                        self.setup
                            .retry
                            .sleep(failures - 1, google::retry_after(&reply.headers));
                        continue;
                    }
                    return Err(Self::failure("download", &file.name, &reply));
                }
            };
            let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
            let broke = loop {
                match reader.read(&mut buf) {
                    Ok(0) => break false,
                    Ok(n) => {
                        let mut piece = &buf[..n];
                        if skip > 0 {
                            let skipped = usize::try_from(skip).unwrap_or(usize::MAX).min(n);
                            piece = &piece[skipped..];
                            skip -= skipped as u64;
                        }
                        out.write_all(piece)
                            .map_err(|e| CloudError::io(file.name.as_str(), e))?;
                        md5.update(piece);
                        if !piece.is_empty() {
                            failures = 0;
                        }
                        written += piece.len() as u64;
                    }
                    Err(_) => break true,
                }
            };
            if !broke && written >= found.size {
                break;
            }
            failures += 1;
            if failures >= self.setup.retry.attempts {
                return Err(CloudError::Connect {
                    target: self.target(),
                    detail: format!("download of {} broke off", file.name),
                });
            }
            self.setup.retry.sleep(failures - 1, None);
        }
        let got = hex(&md5.finalize());
        if let Some(expected) = &found.md5
            && *expected != got
        {
            return Err(CloudError::DamagedDownload {
                name: file.name.clone(),
                detail: "MD5 differs from Google Drive's".to_owned(),
            });
        }
        Ok(())
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        self.root()?;
        let ids = self.find_folders(folder.as_str())?;
        let files = self.files_in(&ids, Some(name))?;
        let mut deleted = false;
        for file in files {
            deleted |= self.delete_id(&file.id, name)?;
        }
        if deleted {
            Ok(())
        } else {
            Err(CloudError::NotFound(name.to_owned()))
        }
    }

    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        self.root()?;
        let mut deleted = false;
        for id in self.find_folders(folder.as_str())? {
            deleted |= self.delete_id(&id, folder.as_str())?;
        }
        if deleted {
            Ok(())
        } else {
            Err(CloudError::NotFound(folder.as_str().to_owned()))
        }
    }

    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        let url = format!(
            "{}/drive/v3/about?fields={}",
            self.api(),
            google::encode("storageQuota(limit,usage)")
        );
        let reply = self.call(&Method::GET, &url, &Payload::Empty, &[])?;
        if reply.status != 200 {
            return Err(Self::failure("about", "quota", &reply));
        }
        let json = reply.json();
        let number = |key: &str| {
            json.get("storageQuota")
                .and_then(|q| q.get(key))
                .and_then(Value::as_str)
                .and_then(|n| n.parse::<u64>().ok())
        };
        let total = number("limit");
        let used = number("usage");
        Ok(Some(Quota {
            total,
            used,
            free: total.zip(used).map(|(t, u)| t.saturating_sub(u)),
            app_usage: None,
        }))
    }
}

/// Waits used by the tests: no real backoff.
#[doc(hidden)]
pub const TEST_RETRY: google::RetryPolicy = google::RetryPolicy {
    attempts: 4,
    first_wait: Duration::from_millis(1),
    max_wait: Duration::from_millis(5),
};

#[cfg(test)]
mod tests;
