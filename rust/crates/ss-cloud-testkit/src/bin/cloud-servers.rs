//! Cloud servers on this computer to try the Cloud panel by hand, without
//! any real account:
//!
//! ```text
//! cargo run -p ss-cloud-testkit --bin cloud-servers -- <sandbox folder>
//! ```
//!
//! It serves folders inside `<sandbox folder>/cloud-servers` and writes
//! `google-test.json` in the sandbox, where the window finds the fake
//! Google. It prints the addresses and runs until Enter (or the end of its
//! input); then the file is removed. The sandbox marker is required, so it
//! never writes next to real data.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::json;
use ss_cloud_testkit::gdrive::{CLIENT_ID, CLIENT_SECRET, FakeDrive};
use ss_cloud_testkit::{FtpServer, FtpSetup, WebDavServer};

const MARKER: &str = "SAVESTATE-SANDBOX.txt";
const USER: &str = "test";
const PASSWORD: &str = "test";
/// About 300 KB/s: a 3 MB backup takes ten seconds, enough to cancel it.
const SLOW_CHUNK: u32 = 16 * 1024;
const SLOW_WAIT: Duration = Duration::from_millis(50);

/// Accepts connections and never answers.
fn silent_server() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            open.push(stream);
        }
    });
    Ok(port)
}

fn copy_slowly(mut from: TcpStream, mut to: TcpStream) {
    let mut chunk = [0u8; SLOW_CHUNK as usize];
    while let Ok(read) = from.read(&mut chunk) {
        if read == 0 || to.write_all(&chunk[..read]).is_err() {
            break;
        }
        thread::sleep(SLOW_WAIT * u32::try_from(read).unwrap_or(0) / SLOW_CHUNK);
    }
    let _ = to.shutdown(std::net::Shutdown::Write);
}

/// The server at `port`, through a slow line.
fn slow_line(port: u16) -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    // Without this the system itself accepts megabytes at once, and an
    // upload looks finished while it is still on its way.
    socket2::SockRef::from(&listener).set_recv_buffer_size(4 * SLOW_CHUNK as usize)?;
    let slow = listener.local_addr()?.port();
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let Ok(server) = TcpStream::connect(("127.0.0.1", port)) else {
                continue;
            };
            let (Ok(client2), Ok(server2)) = (client.try_clone(), server.try_clone()) else {
                continue;
            };
            thread::spawn(move || copy_slowly(client, server));
            thread::spawn(move || copy_slowly(server2, client2));
        }
    });
    Ok(slow)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(sandbox) = std::env::args_os().nth(1) else {
        return Err("usage: cloud-servers <sandbox folder>".into());
    };
    // Whole, so the network folder can be pasted in the window.
    let sandbox = &std::path::absolute(Path::new(&sandbox))?;
    if !sandbox.join(MARKER).is_file() {
        return Err(format!("{} is not a sandbox (no {MARKER})", sandbox.display()).into());
    }
    let folder = |name: &str| -> std::io::Result<_> {
        let folder = sandbox.join("cloud-servers").join(name);
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    };
    let webdav = WebDavServer::with_login(&folder("webdav")?, USER, PASSWORD);
    let login = Some((USER.to_owned(), PASSWORD.to_owned()));
    let ftp = FtpServer::start(
        &folder("ftp")?,
        &FtpSetup {
            login: login.clone(),
            tls: false,
        },
    );
    let ftps = FtpServer::start(&folder("ftps")?, &FtpSetup { login, tls: true });
    let google = FakeDrive::start();
    google.set_quota(Some(15 * 1024 * 1024 * 1024), 4 * 1024 * 1024 * 1024);
    let network = folder("network-folder")?;
    let port = webdav.url().rsplit(':').next().unwrap_or("0").parse()?;
    let slow = slow_line(port)?;
    let silent = silent_server()?;

    let google_file = sandbox.join("google-test.json");
    std::fs::write(
        &google_file,
        json!({
            "client_id": CLIENT_ID, "client_secret": CLIENT_SECRET,
            "authorize": google.authorize_url(), "token": google.token_url(), "api": google.url()
        })
        .to_string(),
    )?;
    println!("User name and password everywhere: {USER} / {PASSWORD}");
    println!("WebDAV:             {}", webdav.url());
    println!("WebDAV, slow line:  http://127.0.0.1:{slow}");
    println!("WebDAV, no answer:  http://127.0.0.1:{silent}");
    println!("FTP:                127.0.0.1, port {}", ftp.port());
    println!(
        "FTPS:               127.0.0.1, port {} (its certificate is not trusted)",
        ftps.port()
    );
    println!("Network folder:     {}", network.display());
    println!("Google Drive:       \"Connect\" in the window opens the fake Google");
    println!("Press Enter to stop.");
    let _ = std::io::stdin().read_line(&mut String::new());
    std::fs::remove_file(&google_file)?;
    Ok(())
}
