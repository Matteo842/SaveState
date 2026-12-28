//! One running SaveState per user and configuration, with a message
//! channel to it (`01-analisi-codice-attuale.md`, Struttura 25).
//!
//! 3.x used three mechanisms at once (Qt shared memory, a Qt local socket
//! and a lock file on Linux) plus a clean-up of the files Qt leaves in
//! `/tmp` after a crash (issue #21: a stale one stopped SaveState from
//! starting). 4.0 has one: a local socket that is the lock and the channel
//! at the same time, with nothing on disk.
//!
//! - Windows: a named pipe `\\.\pipe\SaveState-<id>`, created with
//!   `FILE_FLAG_FIRST_PIPE_INSTANCE` (a second creation fails) and
//!   `PIPE_REJECT_REMOTE_CLIENTS`. Other users can open it only for
//!   reading (default pipe security), so they cannot send messages.
//! - Linux: a socket in the abstract namespace `@SaveState-<id>`: the
//!   kernel removes it when the process ends, also after a crash, so there
//!   is no stale file to clean. Connections from another user id are
//!   dropped.
//!
//! `<id>` comes from the user and the configuration folder, so a sandbox
//! copy, a portable copy and the installed SaveState do not block each
//! other, and the `--backup` process finds the window that uses the same
//! configuration.
//!
//! Messages are single lines of text (the caller sends JSON); the
//! receiver answers `ok`. Why not `tauri-plugin-single-instance`: it only
//! forwards the command line of a second *window* start; the `--backup`
//! process runs no window and must send its result, and the plugin needs
//! D-Bus on Linux.

use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Name};
use sha2::{Digest, Sha256};

/// Longest message accepted (a backup report of a big group fits easily).
pub const MAX_MESSAGE_BYTES: u64 = 1024 * 1024;
/// How long one side waits for the other.
const TIMEOUT: Duration = Duration::from_secs(3);
/// The answer to every message.
const ACK: &str = "ok";

/// The name of the instance channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceName(String);

impl InstanceName {
    /// The instance of this user for this configuration folder.
    pub fn for_config(config_dir: &Path) -> Self {
        let dir = std::fs::canonicalize(config_dir).unwrap_or_else(|_| config_dir.to_path_buf());
        let mut dir = dir.to_string_lossy().into_owned();
        if cfg!(windows) {
            // Windows paths ignore case.
            dir = dir.to_lowercase();
        }
        Self::from_parts(&user_id(), &dir)
    }

    /// The instance for a user id and a folder text (tests, and
    /// [`InstanceName::for_config`]).
    pub fn from_parts(user: &str, config_dir: &str) -> Self {
        let mut hash = Sha256::new();
        hash.update(user.as_bytes());
        hash.update([0]);
        hash.update(config_dir.as_bytes());
        let digest = hash.finalize();
        let id: String = digest[..8].iter().fold(String::new(), |mut id, byte| {
            let _ = write!(id, "{byte:02x}");
            id
        });
        Self(format!("SaveState-{id}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn socket_name(&self) -> io::Result<Name<'_>> {
        self.0.as_str().to_ns_name::<GenericNamespaced>()
    }
}

/// Who runs this process: the user id on Unix, the domain and user name
/// on Windows (the pipe name only has to differ between users; the pipe's
/// security decides who may write).
fn user_id() -> String {
    #[cfg(unix)]
    {
        rustix::process::geteuid().as_raw().to_string()
    }
    #[cfg(not(unix))]
    {
        format!(
            "{}\\{}",
            std::env::var("USERDOMAIN").unwrap_or_default(),
            std::env::var("USERNAME").unwrap_or_default()
        )
    }
}

/// What [`acquire`] found.
pub enum Acquired {
    /// This process is the first: keep the listener for the whole run.
    Primary(InstanceListener),
    /// Another process has the channel: send to it with [`send`].
    Running,
}

/// Becomes the instance, or finds the one running.
///
/// # Errors
/// The channel can be neither created nor reached (after a few tries:
/// an instance that is just starting or ending is waited for).
pub fn acquire(name: &InstanceName) -> io::Result<Acquired> {
    let mut last = io::Error::other("no attempt");
    for attempt in 0..10u64 {
        match ListenerOptions::new()
            .name(name.socket_name()?)
            .create_sync()
        {
            Ok(listener) => {
                return Ok(Acquired::Primary(InstanceListener {
                    listener,
                    name: name.clone(),
                }));
            }
            Err(error) => last = error,
        }
        // Taken: is somebody answering?
        if LocalSocketStream::connect(name.socket_name()?).is_ok() {
            return Ok(Acquired::Running);
        }
        // Between "taken" and "nobody answers": the other one is starting
        // or ending. Try again shortly.
        std::thread::sleep(Duration::from_millis(30 + 20 * attempt));
    }
    Err(last)
}

/// Sends one message to the running instance. `Ok(false)`: none runs.
///
/// # Errors
/// The message has a line break or is too long, or the instance did not
/// answer in time.
pub fn send(name: &InstanceName, message: &str) -> io::Result<bool> {
    if message.contains(['\n', '\r']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "an instance message is one line",
        ));
    }
    if message.len() as u64 > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the instance message is too long",
        ));
    }
    let stream = match LocalSocketStream::connect(name.socket_name()?) {
        Ok(stream) => stream,
        Err(error) if no_instance(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    // Named pipes have no I/O timeouts: the exchange runs on a helper
    // thread and is given up after TIMEOUT (the thread ends with the
    // process at the latest).
    let line = format!("{message}\n");
    let (done, result) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("savestate-instance-send".into())
        .spawn(move || {
            let _ = done.send(exchange(stream, &line));
        })?;
    match result.recv_timeout(TIMEOUT) {
        Ok(Ok(())) => Ok(true),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the running SaveState did not answer",
        )),
    }
}

fn exchange(stream: LocalSocketStream, line: &str) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    stream.get_mut().write_all(line.as_bytes())?;
    stream.get_mut().flush()?;
    let mut answer = String::new();
    stream.read_line(&mut answer)?;
    if answer.trim_end() == ACK {
        Ok(())
    } else {
        Err(io::Error::other(
            "the running SaveState did not confirm the message",
        ))
    }
}

/// The errors that mean "nobody listens on this name".
fn no_instance(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

/// The channel of the running instance.
pub struct InstanceListener {
    listener: LocalSocketListener,
    name: InstanceName,
}

/// The channel while messages are received (see [`InstanceListener::serve`]).
pub struct InstanceServer {
    name: InstanceName,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl InstanceListener {
    /// Receives messages on a thread of its own, until the process ends or
    /// [`InstanceServer::release`]; `handler` is called once per message,
    /// from short-lived threads (one per connection, so a client that never
    /// writes blocks nobody).
    pub fn serve(self, handler: impl Fn(String) + Send + Sync + 'static) -> InstanceServer {
        let handler: Arc<dyn Fn(String) + Send + Sync> = Arc::new(handler);
        let stop = Arc::new(AtomicBool::new(false));
        let (name, stopped) = (self.name.clone(), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("savestate-instance".into())
            .spawn(move || {
                for connection in self.listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    match connection {
                        Ok(stream) => {
                            let handler = Arc::clone(&handler);
                            let _ = std::thread::Builder::new()
                                .name("savestate-instance-message".into())
                                .spawn(move || serve_one(&stream, &*handler));
                        }
                        // A failed accept (the other side gave up): go on,
                        // without spinning.
                        Err(_) => std::thread::sleep(Duration::from_millis(100)),
                    }
                }
            })
            .ok();
        InstanceServer { name, stop, thread }
    }
}

impl InstanceServer {
    /// Gives the name up, so that a program about to be started becomes the
    /// instance (an update, a restart). Returns when the channel is closed.
    pub fn release(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else {
            return;
        };
        // The thread waits for a connection: this one wakes it up.
        let since = std::time::Instant::now();
        while !thread.is_finished() && since.elapsed() < TIMEOUT {
            if let Ok(name) = self.name.socket_name() {
                let _ = LocalSocketStream::connect(name);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

fn serve_one(stream: &LocalSocketStream, handler: &(dyn Fn(String) + Send + Sync)) {
    if !same_user(stream) {
        return;
    }
    // Unix sockets: a silent client is dropped after TIMEOUT. Named pipes
    // have no timeouts; such a client keeps only its own thread waiting.
    let _ = stream.set_recv_timeout(Some(TIMEOUT));
    let _ = stream.set_send_timeout(Some(TIMEOUT));
    let mut reader = BufReader::new(stream.take(MAX_MESSAGE_BYTES + 1));
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 && line.ends_with('\n') => {}
        // Nothing, cut off, too long or not UTF-8: dropped.
        _ => return,
    }
    let mut writer = stream;
    let _ = writer.write_all(format!("{ACK}\n").as_bytes());
    let _ = writer.flush();
    line.pop();
    if line.ends_with('\r') {
        line.pop();
    }
    handler(line);
}

/// Linux: only connections from the same user id (the abstract namespace
/// has no file permissions). Windows: the pipe's security already allows
/// writing only to the owner.
fn same_user(stream: &LocalSocketStream) -> bool {
    #[cfg(unix)]
    {
        let own = rustix::process::geteuid().as_raw();
        peer_uid(stream).is_some_and(|peer| peer == own)
    }
    #[cfg(not(unix))]
    {
        let _ = stream;
        true
    }
}

/// Asked to the system and not to `interprocess`: that one refuses a client
/// without a process id, which is what Linux says of a program in another
/// Flatpak sandbox (each `--backup` of a shortcut, each second start).
#[cfg(target_os = "linux")]
fn peer_uid(stream: &LocalSocketStream) -> Option<u32> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
    let LocalSocketStream::UdSocket(socket) = stream;
    getsockopt(socket, PeerCredentials)
        .ok()
        .map(|creds| creds.uid())
}

#[cfg(all(unix, not(target_os = "linux")))]
fn peer_uid(stream: &LocalSocketStream) -> Option<u32> {
    stream.peer_creds().ok()?.euid()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// A name no other test (or a real SaveState) uses.
    fn test_name(test: &str) -> InstanceName {
        InstanceName::from_parts(
            &format!("test-{}", std::process::id()),
            &format!("{test}-{:?}", std::time::SystemTime::now()),
        )
    }

    #[test]
    fn names_depend_on_user_and_folder() {
        let a = InstanceName::from_parts("1000", "/home/a/.config/SaveState");
        assert_eq!(
            a,
            InstanceName::from_parts("1000", "/home/a/.config/SaveState")
        );
        assert_ne!(
            a,
            InstanceName::from_parts("1001", "/home/a/.config/SaveState")
        );
        assert_ne!(a, InstanceName::from_parts("1000", "/sandbox/config"));
        assert!(a.as_str().starts_with("SaveState-"));
        assert_eq!(a.as_str().len(), "SaveState-".len() + 16);
    }

    #[test]
    fn first_is_primary_second_sends() {
        let name = test_name("primary");
        let Acquired::Primary(listener) = acquire(&name).expect("first") else {
            panic!("the first start must be the instance");
        };
        let (tx, rx) = mpsc::channel();
        let _thread = listener.serve(move |message| {
            let _ = tx.send(message);
        });
        assert!(matches!(acquire(&name).expect("second"), Acquired::Running));
        assert!(send(&name, r#"{"kind":"show"}"#).expect("sent"));
        assert_eq!(
            rx.recv_timeout(TIMEOUT).expect("received"),
            r#"{"kind":"show"}"#
        );
        // Several in a row, from several threads.
        let senders: Vec<_> = (0..4)
            .map(|i| {
                let name = name.clone();
                std::thread::spawn(move || send(&name, &format!("m{i}")).expect("sent"))
            })
            .collect();
        for sender in senders {
            assert!(sender.join().expect("thread"));
        }
        let mut got: Vec<String> = (0..4)
            .map(|_| rx.recv_timeout(TIMEOUT).expect("received"))
            .collect();
        got.sort();
        assert_eq!(got, ["m0", "m1", "m2", "m3"]);
    }

    #[test]
    fn nobody_running_is_false() {
        let name = test_name("nobody");
        assert!(!send(&name, "hello").expect("no instance"));
    }

    #[test]
    fn line_breaks_are_refused() {
        let name = test_name("lines");
        assert!(send(&name, "a\nb").is_err());
    }

    #[test]
    fn name_is_free_again_after_the_instance_ends() {
        let name = test_name("free");
        let first = acquire(&name).expect("first");
        assert!(matches!(first, Acquired::Primary(_)));
        drop(first);
        assert!(matches!(
            acquire(&name).expect("again"),
            Acquired::Primary(_)
        ));
    }

    #[test]
    fn a_released_name_can_be_taken_and_taken_back() {
        let name = test_name("release");
        let mut servers = Vec::new();
        for round in 0..3 {
            let Acquired::Primary(listener) = acquire(&name).expect("acquire") else {
                panic!("round {round}: the name must be free");
            };
            let server = listener.serve(|_| {});
            assert!(send(&name, "hello").expect("sent"));
            server.release();
            assert!(!send(&name, "hello").expect("nobody"), "round {round}");
            servers.push(round);
        }
        assert_eq!(servers, [0, 1, 2]);
    }

    #[test]
    fn a_silent_client_does_not_block_others() {
        let name = test_name("silent");
        let Acquired::Primary(listener) = acquire(&name).expect("first") else {
            panic!("primary");
        };
        let (tx, rx) = mpsc::channel();
        let _thread = listener.serve(move |message| {
            let _ = tx.send(message);
        });
        let _silent =
            LocalSocketStream::connect(name.socket_name().expect("name")).expect("connect");
        assert!(send(&name, "after").expect("sent"));
        assert_eq!(rx.recv_timeout(TIMEOUT).expect("received"), "after");
    }
}
