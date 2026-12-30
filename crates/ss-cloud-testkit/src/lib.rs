//! Real servers for the cloud tests, on `127.0.0.1` with a random port,
//! serving a temporary folder. Each server stops when dropped.
//!
//! - [`WebDavServer`]: `dav-server` (RFC 4918) behind hyper, optionally
//!   asking for a Basic login.
//! - [`FtpServer`]: `libunftp`, optionally with a login and with explicit
//!   TLS (`AUTH TLS`) using a fresh self-signed certificate.
//! - [`gdrive::FakeDrive`]: a fake Google (OAuth token endpoint and the
//!   Drive API v3 calls SaveState makes), in memory, with failures to
//!   order.
//! - [`romm::FakeRomm`]: a fake `RomM` with the calls SaveState makes, in
//!   memory.

pub mod gdrive;
pub mod romm;

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use dav_server::DavHandler;
use dav_server::fakels::FakeLs;
use dav_server::localfs::LocalFs;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use unftp_core::auth::{AuthenticationError, Authenticator, Credentials, Principal};

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime")
}

/// A `WebDAV` server. `url()` is its root collection.
pub struct WebDavServer {
    url: String,
    runtime: Option<Runtime>,
}

impl WebDavServer {
    /// Serves `root` without a login.
    ///
    /// # Panics
    /// The server cannot start (no local port): the test cannot run.
    pub fn start(root: &Path) -> Self {
        Self::serve(root, None)
    }

    /// Serves `root` to `user`/`password` only (Basic).
    ///
    /// # Panics
    /// The server cannot start (no local port): the test cannot run.
    pub fn with_login(root: &Path, user: &str, password: &str) -> Self {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
        Self::serve(root, Some(format!("Basic {token}")))
    }

    fn serve(root: &Path, expected: Option<String>) -> Self {
        let runtime = runtime();
        let dav = DavHandler::builder()
            .filesystem(LocalFs::new(root, false, false, false))
            .locksystem(FakeLs::new())
            .build_handler();
        let listener = runtime
            .block_on(TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))))
            .expect("bind");
        let port = listener.local_addr().expect("address").port();
        let expected = expected.map(Arc::new);
        runtime.spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let dav = dav.clone();
                let expected = expected.clone();
                tokio::spawn(async move {
                    let service =
                        service_fn(move |request: hyper::Request<hyper::body::Incoming>| {
                            let dav = dav.clone();
                            let expected = expected.clone();
                            async move {
                                let allowed = expected.as_deref().is_none_or(|wanted| {
                                    request
                                        .headers()
                                        .get("authorization")
                                        .and_then(|v| v.to_str().ok())
                                        == Some(wanted.as_str())
                                });
                                if !allowed {
                                    // Read the request body before refusing,
                                    // as real servers do. Otherwise the
                                    // connection may be closed with the
                                    // body still unread, the system answers
                                    // with a reset, and on Windows the reset
                                    // can reach the client before the 401
                                    // (a connect error instead of an auth
                                    // error, seen once in CI).
                                    drain(request.into_body()).await;
                                    let mut refused =
                                        hyper::Response::new(dav_server::body::Body::empty());
                                    *refused.status_mut() = hyper::StatusCode::UNAUTHORIZED;
                                    refused.headers_mut().insert(
                                        "www-authenticate",
                                        hyper::header::HeaderValue::from_static(
                                            "Basic realm=\"test\"",
                                        ),
                                    );
                                    return Ok::<_, Infallible>(refused);
                                }
                                Ok(dav.handle(request).await)
                            }
                        });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            runtime: Some(runtime),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Reads `body` to its end, dropping the data.
async fn drain(mut body: hyper::body::Incoming) {
    use hyper::body::Body as _;
    while let Some(Ok(_)) =
        std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx)).await
    {}
}

impl Drop for WebDavServer {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Accepts one user name and password.
#[derive(Debug)]
struct OneLogin {
    user: String,
    password: String,
}

#[async_trait]
impl Authenticator for OneLogin {
    async fn authenticate(
        &self,
        username: &str,
        creds: &Credentials,
    ) -> Result<Principal, AuthenticationError> {
        if username != self.user {
            return Err(AuthenticationError::BadUser);
        }
        if creds.password.as_deref() != Some(self.password.as_str()) {
            return Err(AuthenticationError::BadPassword);
        }
        Ok(Principal {
            username: username.to_owned(),
        })
    }
}

/// An FTP server.
pub struct FtpServer {
    port: u16,
    certificate: Option<Vec<u8>>,
    runtime: Option<Runtime>,
    _tls_files: Option<tempfile::TempDir>,
}

/// How an [`FtpServer`] is started.
#[derive(Debug, Default, Clone)]
pub struct FtpSetup {
    /// `None` accepts every user name and password.
    pub login: Option<(String, String)>,
    /// Offer `AUTH TLS` with a self-signed certificate for `localhost` and
    /// `127.0.0.1`.
    pub tls: bool,
}

impl FtpServer {
    /// Serves `root` as `setup` says.
    ///
    /// # Panics
    /// The server cannot start (no local port, no certificate): the test
    /// cannot run.
    pub fn start(root: &Path, setup: &FtpSetup) -> Self {
        let runtime = runtime();
        let root: PathBuf = root.to_path_buf();
        let storage =
            Box::new(move || unftp_sbe_fs::Filesystem::new(root.clone()).expect("ftp root folder"));
        let mut builder = match &setup.login {
            Some((user, password)) => libunftp::ServerBuilder::with_authenticator(
                storage,
                Arc::new(OneLogin {
                    user: user.clone(),
                    password: password.clone(),
                }),
            ),
            None => libunftp::ServerBuilder::new(storage),
        }
        .greeting("SaveState test server")
        .passive_ports(40_000..=60_000);
        let mut certificate = None;
        let mut tls_files = None;
        if setup.tls {
            let generated = rcgen::generate_simple_self_signed(vec![
                "localhost".to_owned(),
                "127.0.0.1".to_owned(),
            ])
            .expect("certificate");
            let dir = tempfile::tempdir().expect("temp dir");
            let cert_file = dir.path().join("cert.pem");
            let key_file = dir.path().join("key.pem");
            std::fs::write(&cert_file, generated.cert.pem()).expect("cert file");
            std::fs::write(&key_file, generated.signing_key.serialize_pem()).expect("key file");
            builder = builder.ftps(cert_file, key_file);
            certificate = Some(generated.cert.der().to_vec());
            tls_files = Some(dir);
        }
        let server = builder.build().expect("ftp server");
        let listener = runtime
            .block_on(TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))))
            .expect("bind");
        let port = listener.local_addr().expect("address").port();
        runtime.spawn(async move {
            let _ = server.listen_with_listener(listener).await;
        });
        Self {
            port,
            certificate,
            runtime: Some(runtime),
            _tls_files: tls_files,
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The server's certificate (DER), when TLS is on.
    pub fn certificate_der(&self) -> Option<&[u8]> {
        self.certificate.as_deref()
    }
}

impl Drop for FtpServer {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
