//! Test helpers (feature `local-test-server` only, never in a release):
//! a fake GitHub (API answer and release files) on 127.0.0.1, the test
//! signing keys and the release files signed with them.
//!
//! The test keys in `tests/fixtures/` sign nothing real: their secret
//! halves are public in the repository.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Cursor, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

use crate::updater::GITHUB_REPO;

/// The test public key (whole `minisign.pub` text).
pub const TEST_PUBLIC_KEY: &str = include_str!("../tests/fixtures/test-key.pub");
const TEST_SECRET_KEY: &str = include_str!("../tests/fixtures/test-key.sec");
/// A second key pair: "signed by someone else".
pub const OTHER_PUBLIC_KEY: &str = include_str!("../tests/fixtures/other-key.pub");
const OTHER_SECRET_KEY: &str = include_str!("../tests/fixtures/other-key.sec");

/// Which test key signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestKey {
    Test,
    Other,
}

/// A `.minisig` for `data`, made for `file_name` (trusted comment
/// `timestamp:0<TAB>file:<name>`, like the minisign command line).
///
/// # Panics
/// The fixture keys do not load (a broken checkout).
pub fn sign(data: &[u8], file_name: &str) -> String {
    sign_with(
        TestKey::Test,
        data,
        &format!("timestamp:0\tfile:{file_name}"),
    )
}

/// A `.minisig` by `key` with this trusted comment.
///
/// # Panics
/// The fixture keys do not load (a broken checkout).
pub fn sign_with(key: TestKey, data: &[u8], trusted_comment: &str) -> String {
    let (public, secret) = match key {
        TestKey::Test => (TEST_PUBLIC_KEY, TEST_SECRET_KEY),
        TestKey::Other => (OTHER_PUBLIC_KEY, OTHER_SECRET_KEY),
    };
    let pk = minisign::PublicKeyBox::from_string(public)
        .and_then(minisign::PublicKeyBox::into_public_key)
        .expect("test public key");
    let sk = minisign::SecretKeyBox::from_string(secret)
        .and_then(minisign::SecretKeyBox::into_unencrypted_secret_key)
        .expect("test secret key");
    minisign::sign(
        Some(&pk),
        &sk,
        Cursor::new(data),
        Some(trusted_comment),
        Some("signature from the SaveState TEST key"),
    )
    .expect("sign")
    .into_string()
}

/// A release zip as the workflow makes it, with `program` as `SaveState.exe`.
///
/// # Panics
/// Writing to memory failed.
pub fn windows_zip(program: &[u8]) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buffer);
    for (name, data) in [
        ("SaveState.exe", program),
        ("LICENSE", b"GPL-3.0".as_slice()),
        ("README.md", b"# SaveState".as_slice()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("zip entry");
        zip.write_all(data).expect("zip data");
    }
    zip.finish().expect("zip");
    buffer.into_inner()
}

/// What the fake server sends for one path.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    /// Close the connection after this many body bytes (a cut download);
    /// the `Content-Length` still announces the whole body.
    pub cut_after: Option<usize>,
    /// Wait between 4 KB pieces (time to cancel).
    pub slow: bool,
}

impl Reply {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            cut_after: None,
            slow: false,
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: b"{\"message\":\"error\"}".to_vec(),
            cut_after: None,
            slow: false,
        }
    }

    pub fn json(value: &Value) -> Self {
        Self::ok(value.to_string())
    }
}

#[derive(Debug, Default)]
struct State {
    routes: HashMap<String, Reply>,
    requests: Vec<String>,
}

/// A fake GitHub on `127.0.0.1` with a random port. Stops when dropped.
pub struct FakeGitHub {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeGitHub {
    /// # Panics
    /// No local port: the test cannot run.
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("local port");
        let addr = listener.local_addr().expect("address");
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let state = Arc::clone(&state);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let state = Arc::clone(&state);
                    thread::spawn(move || {
                        let _ = answer(stream, &state);
                    });
                }
            })
        };
        Self {
            addr,
            state,
            stop,
            thread: Some(thread),
        }
    }

    /// The API address to put in [`crate::UpdaterConfig::api_base`].
    pub fn api_base(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// The path of `releases/latest` for SaveState's repository.
    pub fn latest_path() -> String {
        format!("/repos/{GITHUB_REPO}/releases/latest")
    }

    pub fn serve(&self, path: &str, reply: Reply) {
        self.lock().routes.insert(path.to_owned(), reply);
    }

    /// The paths asked for, in order.
    pub fn requests(&self) -> Vec<String> {
        self.lock().requests.clone()
    }

    /// Publishes a release: `files` are served under `/download/<tag>/`,
    /// the API answer lists them with their real sizes.
    pub fn publish(&self, tag: &str, prerelease: bool, files: &[(&str, Vec<u8>)]) -> Value {
        let assets: Vec<Value> = files
            .iter()
            .map(|(name, data)| {
                let path = format!("/download/{tag}/{name}");
                self.serve(&path, Reply::ok(data.clone()));
                json!({
                    "name": name,
                    "size": data.len(),
                    "browser_download_url": self.url(&path),
                })
            })
            .collect();
        let release = json!({
            "tag_name": tag,
            "name": format!("SaveState {tag}"),
            "draft": false,
            "prerelease": prerelease,
            "html_url": format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag}"),
            "body": "Release notes",
            "published_at": "2026-12-01T10:00:00Z",
            "assets": assets,
        });
        self.serve(&Self::latest_path(), Reply::json(&release));
        release
    }

    /// [`Self::publish`] of a correctly signed Windows release whose
    /// `SaveState.exe` is `program`.
    pub fn publish_windows(&self, tag: &str, program: &[u8]) -> Value {
        let name = format!("SaveState_{}_Win.zip", v_tag(tag));
        let zip = windows_zip(program);
        let signature = sign(&zip, &name);
        self.publish(
            tag,
            false,
            &[
                (&name, zip),
                (&format!("{name}.minisig"), signature.into_bytes()),
            ],
        )
    }

    /// [`Self::publish`] of a correctly signed `AppImage` release.
    pub fn publish_appimage(&self, tag: &str, image: &[u8]) -> Value {
        let name = format!("SaveState_{}.AppImage", v_tag(tag));
        let signature = sign(image, &name);
        self.publish(
            tag,
            false,
            &[
                (&name, image.to_vec()),
                (&format!("{name}.minisig"), signature.into_bytes()),
            ],
        )
    }

    /// Every file published until now is sent slowly.
    pub fn slow_down(&self) {
        for (path, reply) in &mut self.lock().routes {
            reply.slow = path.starts_with("/download/");
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `v<version>` whatever the tag looks like.
fn v_tag(tag: &str) -> String {
    format!("v{}", tag.trim_start_matches(['v', 'V']))
}

impl Drop for FakeGitHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop.
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn answer(stream: TcpStream, state: &Mutex<State>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header == "\r\n" || header == "\n" {
            break;
        }
    }
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_owned();
    let reply = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.requests.push(path.clone());
        state
            .routes
            .get(&path)
            .cloned()
            .unwrap_or_else(|| Reply::status(404))
    };
    let mut out = stream;
    write!(
        out,
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.body.len()
    )?;
    let body = match reply.cut_after {
        Some(cut) => &reply.body[..cut.min(reply.body.len())],
        None => &reply.body[..],
    };
    for piece in body.chunks((body.len() / 400).max(4096)) {
        out.write_all(piece)?;
        out.flush()?;
        if reply.slow {
            thread::sleep(Duration::from_millis(30));
        }
    }
    out.flush()?;
    // A cut download: close without the rest.
    out.shutdown(std::net::Shutdown::Both)
}
