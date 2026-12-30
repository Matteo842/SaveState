//! A fake `RomM`: the part of its API SaveState uses, in memory, on
//! `127.0.0.1` with a random port.
//!
//! It follows the sources of `RomM` 5.5.2 (`backend/endpoints/saves.py`,
//! `heartbeat.py`, `decorators/auth.py`): one form for each upload, the
//! saves of a user listed by game, a `401` for a wrong token and a `403`
//! for a missing permission. [`FakeRomm::act_like_4_8`] answers like the
//! first version with client tokens.
//!
//! Plain blocking `std::net`, one thread for each connection, like
//! [`crate::gdrive`].

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

/// The client API token the fake accepts.
pub const TOKEN: &str = "rmm_fake-token-for-tests";

/// A save stored in the fake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeSave {
    pub id: u64,
    pub game: u64,
    pub emulator: Option<String>,
    pub name: String,
    pub content: Vec<u8>,
}

/// A game of the library.
#[derive(Debug, Clone)]
struct FakeGame {
    name: Option<String>,
    platform: String,
    file: String,
}

#[derive(Debug, Default)]
struct State {
    next_id: u64,
    games: BTreeMap<u64, FakeGame>,
    saves: Vec<FakeSave>,
    upload_limit: Option<usize>,
    read_only: bool,
    no_library: bool,
    old: bool,
    log: Vec<String>,
    /// Bytes of the uploads that were read.
    received: usize,
}

/// The server. It stops when dropped.
pub struct FakeRomm {
    url: String,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

impl FakeRomm {
    /// A library with the games `games` (their IDs), called "Game <ID>".
    ///
    /// # Panics
    /// The server cannot start (no local port): the test cannot run.
    pub fn start(games: &[u64]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("address").port();
        let state = Arc::new(Mutex::new(State {
            games: games
                .iter()
                .map(|id| {
                    let game = FakeGame {
                        name: Some(format!("Game {id}")),
                        platform: "Test Console".to_owned(),
                        file: format!("Game {id} (World).bin"),
                    };
                    (*id, game)
                })
                .collect(),
            ..State::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let state = Arc::clone(&state);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let state = Arc::clone(&state);
                            thread::spawn(move || serve(stream, &state));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            });
        }
        Self {
            url: format!("http://127.0.0.1:{port}"),
            state,
            stop,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// `name` `None`: a file `RomM` did not recognize.
    pub fn add_game(&self, id: u64, name: Option<&str>, platform: &str, file: &str) {
        let game = FakeGame {
            name: name.map(str::to_owned),
            platform: platform.to_owned(),
            file: file.to_owned(),
        };
        self.lock().games.insert(id, game);
    }

    /// A save put there by another app.
    pub fn add_save(&self, game: u64, emulator: Option<&str>, name: &str, content: &[u8]) {
        let mut state = self.lock();
        store(&mut state, game, emulator, name, content.to_vec());
    }

    pub fn saves(&self) -> Vec<FakeSave> {
        self.lock().saves.clone()
    }

    /// The user deletes a game, with its saves.
    pub fn remove_game(&self, game: u64) {
        let mut state = self.lock();
        state.games.remove(&game);
        state.saves.retain(|save| save.game != game);
    }

    /// Uploads above `bytes` are refused (`MAX_ASSET_UPLOAD_SIZE_BYTES`).
    pub fn set_upload_limit(&self, bytes: usize) {
        self.lock().upload_limit = Some(bytes);
    }

    /// The token has `assets.read` but not `assets.write`.
    pub fn make_token_read_only(&self) {
        self.lock().read_only = true;
    }

    /// The token has not `roms.read`.
    pub fn hide_library_from_token(&self) {
        self.lock().no_library = true;
    }

    /// `RomM` 4.8: a wrong token is a `403`, and `rom_ids` is not known
    /// (the answer has the saves of every game). A search finds the text as
    /// it is written, not its words.
    pub fn act_like_4_8(&self) {
        self.lock().old = true;
    }

    /// Every request so far, as `"<METHOD> <path?query>"`.
    pub fn log(&self) -> Vec<String> {
        self.lock().log.clone()
    }

    /// Bytes of upload bodies the server has read.
    pub fn received(&self) -> usize {
        self.lock().received
    }
}

impl Drop for FakeRomm {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Adds the save, or replaces the one with the same game, emulator and name.
fn store(
    state: &mut State,
    game: u64,
    emulator: Option<&str>,
    name: &str,
    content: Vec<u8>,
) -> FakeSave {
    let is_it = |save: &FakeSave| {
        save.game == game && save.emulator.as_deref() == emulator && save.name == name
    };
    if let Some(save) = state.saves.iter_mut().find(|save| is_it(save)) {
        save.content = content;
        return save.clone();
    }
    state.next_id += 1;
    let save = FakeSave {
        id: state.next_id,
        game,
        emulator: emulator.map(str::to_owned),
        name: name.to_owned(),
        content,
    };
    state.saves.push(save.clone());
    save
}

fn save_json(save: &FakeSave) -> Value {
    json!({
        "id": save.id, "rom_id": save.game, "user_id": 1, "file_name": save.name,
        "file_size_bytes": save.content.len(), "emulator": save.emulator, "slot": null,
        "created_at": "2026-12-01T10:00:00Z", "updated_at": "2026-12-01T10:00:00.250000Z"
    })
}

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: HashMap<String, String>,
}

impl Request {
    fn all(&self, name: &str) -> Vec<&str> {
        self.query
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(value: &Value) -> Self {
        Self {
            status: 200,
            body: value.to_string().into_bytes(),
        }
    }

    fn error(status: u16, detail: &str) -> Self {
        Self {
            status,
            body: json!({ "detail": detail }).to_string().into_bytes(),
        }
    }
}

fn write_answer(stream: &mut TcpStream, answer: &Answer) {
    let head = format!(
        "HTTP/1.1 {} Answer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        answer.status,
        answer.body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&answer.body);
    let _ = stream.flush();
}

fn read_request(reader: &mut impl BufRead) -> Option<(String, Request)> {
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let decode = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
    let request = Request {
        method: method.clone(),
        path: decode(path),
        query: query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (decode(key), decode(value)))
            .collect(),
        headers,
    };
    Some((format!("{method} {target}"), request))
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(copy) = stream.try_clone() else { return };
    let mut reader = BufReader::new(copy);
    let mut writer = stream;
    let Some((line, request)) = read_request(&mut reader) else {
        return;
    };
    let length: usize = request
        .headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let lock = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let refused = {
        let mut state = lock();
        state.log.push(line);
        refusal(&state, &request, length)
    };
    let waits = request.headers.contains_key("expect");
    if let (Some(answer), true) = (&refused, waits) {
        // The client has not sent the body yet, and now it will not.
        write_answer(&mut writer, answer);
        return;
    }
    if waits {
        let _ = writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    let mut body = vec![0u8; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let mut state = lock();
    state.received += length;
    let answer = refused.unwrap_or_else(|| handle(&mut state, &request, &body));
    drop(state);
    write_answer(&mut writer, &answer);
}

/// What is refused from the headers alone.
fn refusal(state: &State, request: &Request, length: usize) -> Option<Answer> {
    if request.path == "/api/heartbeat" {
        return None;
    }
    let token = request.headers.get("authorization");
    if token.map(String::as_str) != Some(format!("Bearer {TOKEN}").as_str()) {
        return Some(if state.old {
            Answer::error(403, "Forbidden")
        } else {
            Answer::error(401, "Not authenticated")
        });
    }
    if request.method != "GET" && state.read_only {
        return Some(Answer::error(403, "Forbidden"));
    }
    if state.no_library && request.path.starts_with("/api/roms") {
        return Some(Answer::error(403, "Forbidden"));
    }
    if state.upload_limit.is_some_and(|limit| length > limit) {
        return Some(Answer::error(
            413,
            "Save file exceeds the maximum allowed size",
        ));
    }
    None
}

fn handle(state: &mut State, request: &Request, body: &[u8]) -> Answer {
    let route = (request.method.as_str(), request.path.as_str());
    match route {
        ("GET", "/api/heartbeat") => {
            let version = if state.old { "4.8.0" } else { "5.5.2" };
            Answer::json(&json!({ "SYSTEM": { "VERSION": version } }))
        }
        ("GET", "/api/saves/identifiers") => {
            let ids: Vec<u64> = state.saves.iter().map(|save| save.id).collect();
            Answer::json(&json!(ids))
        }
        ("GET", "/api/saves") => {
            let mut wanted = request.all("rom_id");
            if !state.old {
                wanted.extend(request.all("rom_ids"));
            }
            let found: Vec<Value> = state
                .saves
                .iter()
                .filter(|save| {
                    wanted.is_empty() || wanted.contains(&save.game.to_string().as_str())
                })
                .map(save_json)
                .collect();
            Answer::json(&json!(found))
        }
        ("GET", "/api/roms") => games(state, request),
        ("GET", path) if path.starts_with("/api/roms/") => {
            let id = path["/api/roms/".len()..].parse().unwrap_or(0);
            match state.games.get(&id) {
                Some(game) => Answer::json(&game_json(id, game)),
                None => Answer::error(404, "ROM not found"),
            }
        }
        ("POST", "/api/saves") => upload(state, request, body),
        ("POST", "/api/saves/delete") => delete(state, body),
        ("GET", path) => {
            let save = path
                .strip_prefix("/api/saves/")
                .and_then(|rest| rest.strip_suffix("/content"))
                .and_then(|id| id.parse::<u64>().ok())
                .and_then(|id| state.saves.iter().find(|save| save.id == id));
            match save {
                Some(save) => Answer {
                    status: 200,
                    body: save.content.clone(),
                },
                None => Answer::error(404, "Save not found"),
            }
        }
        _ => Answer::error(404, "Not Found"),
    }
}

fn game_json(id: u64, game: &FakeGame) -> Value {
    json!({
        "id": id, "name": game.name, "fs_name": game.file,
        "platform_id": 1, "platform_display_name": game.platform
    })
}

/// A page of the library (`roms_handler.py`, `_filter_by_search_term`).
fn games(state: &State, request: &Request) -> Answer {
    let search = request.all("search_term").concat().to_lowercase();
    let terms: Vec<&str> = search
        .split('|')
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .collect();
    let holds = |game: &FakeGame, term: &str| {
        let texts = [game.name.as_deref().unwrap_or_default(), &game.file];
        let has = |word: &str| texts.iter().any(|text| text.to_lowercase().contains(word));
        if state.old {
            has(term)
        } else {
            term.split_whitespace().all(has)
        }
    };
    let found: Vec<Value> = state
        .games
        .iter()
        .filter(|(_, game)| terms.is_empty() || terms.iter().any(|term| holds(game, term)))
        .map(|(id, game)| game_json(*id, game))
        .collect();
    let limit = request
        .all("limit")
        .first()
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(50);
    let total = found.len();
    let items: Vec<Value> = found.into_iter().take(limit).collect();
    Answer::json(&json!({ "items": items, "total": total, "limit": limit, "offset": 0 }))
}

fn delete(state: &mut State, body: &[u8]) -> Answer {
    let ids: Vec<u64> = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|json| serde_json::from_value(json["saves"].clone()).ok())
        .unwrap_or_default();
    if ids.is_empty() {
        return Answer::error(400, "No saves were provided");
    }
    // A wrong ID fails the whole request before anything is removed.
    if !ids.iter().all(|id| state.saves.iter().any(|s| s.id == *id)) {
        return Answer::error(404, "Save not found");
    }
    state.saves.retain(|save| !ids.contains(&save.id));
    Answer::json(&json!(ids))
}

fn upload(state: &mut State, request: &Request, body: &[u8]) -> Answer {
    let game = request.all("rom_id").first().and_then(|id| id.parse().ok());
    let Some(game) = game.filter(|id| state.games.contains_key(id)) else {
        return Answer::error(404, "ROM not found");
    };
    let boundary = request
        .headers
        .get("content-type")
        .and_then(|kind| kind.strip_prefix("multipart/form-data; boundary="));
    let Some((name, content)) = boundary.and_then(|b| form_file(body, b)) else {
        return Answer::error(422, "Field required: saveFile");
    };
    let emulator = request.all("emulator").first().map(|e| (*e).to_owned());
    let save = store(state, game, emulator.as_deref(), &name, content);
    Answer::json(&save_json(&save))
}

/// The name and the bytes of the `saveFile` field, when the form is whole.
fn form_file(body: &[u8], boundary: &str) -> Option<(String, Vec<u8>)> {
    let rest = body.strip_prefix(format!("--{boundary}\r\n").as_bytes())?;
    let end = rest.windows(4).position(|bytes| bytes == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&rest[..end]).ok()?;
    let content = rest[end + 4..].strip_suffix(format!("\r\n--{boundary}--\r\n").as_bytes())?;
    if !head.contains("form-data; name=\"saveFile\"") {
        return None;
    }
    let (_, name) = head.split_once("filename=\"")?;
    let (name, _) = name.split_once('"')?;
    Some((name.to_owned(), content.to_vec()))
}
