//! HTTP for the updater: the GitHub API and the release files.
//!
//! - TLS by rustls (ring), certificates checked by the system, as in
//!   ss-cloud.
//! - Release builds: https only, also after a redirect (GitHub sends the
//!   downloads on to its file servers).
//! - Test builds (feature `local-test-server`): connections are refused
//!   unless the address is on this computer, whatever the URL says and
//!   wherever a redirect points. The fake GitHub of the tests is plain
//!   http on 127.0.0.1.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ureq::Agent;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::error::UpdateError;

/// The largest API answer read (a release with long notes is ~50 KB).
const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;
/// The largest file downloaded (the 4.0 zip is ~3 MB, an `AppImage` less than 100 MB).
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// Stops a download from another thread (the Cancel button, Ctrl+C).
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Bytes received so far and the expected total (0 = unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// The HTTP client.
#[derive(Debug, Clone)]
pub struct Http {
    agent: Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(crypto())
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .https_only(!cfg!(feature = "local-test-server"))
            .max_redirects(5)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .user_agent(concat!("SaveState-Updater/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build();
        Self {
            agent: Agent::with_parts(config, DefaultConnector::default(), Guarded::default()),
        }
    }

    /// `GET url` as JSON (GitHub API headers).
    ///
    /// # Errors
    /// Network failure, an HTTP error (404 = [`UpdateError::NoRelease`],
    /// 403/429 = [`UpdateError::RateLimited`]) or an answer that is not JSON.
    pub fn get_json(&self, url: &str) -> Result<serde_json::Value, UpdateError> {
        let response = self
            .agent
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(|e| transport(url, &e))?;
        match response.status().as_u16() {
            200 => {}
            404 => return Err(UpdateError::NoRelease),
            403 | 429 => return Err(UpdateError::RateLimited),
            status => {
                return Err(UpdateError::Status {
                    url: url.to_owned(),
                    status,
                });
            }
        }
        let text = response
            .into_body()
            .into_with_config()
            .limit(MAX_JSON_BYTES)
            .read_to_string()
            .map_err(|e| transport(url, &e))?;
        serde_json::from_str(&text).map_err(|e| UpdateError::BadAnswer(e.to_string()))
    }

    /// Downloads `url` into `dest` (created or emptied). `expected` is the
    /// size GitHub reported: the file must have exactly that size.
    ///
    /// # Errors
    /// Network failure, HTTP error, cancelled, too big, or not the
    /// expected size (a cut connection).
    pub fn download(
        &self,
        url: &str,
        dest: &Path,
        expected: u64,
        progress: &mut dyn FnMut(Progress),
        cancel: &CancelToken,
    ) -> Result<(), UpdateError> {
        if expected > MAX_DOWNLOAD_BYTES {
            return Err(UpdateError::TooBig { size: expected });
        }
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let response = self
            .agent
            .get(url)
            .header("Accept", "application/octet-stream")
            .call()
            .map_err(|e| transport(url, &e))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(UpdateError::Status {
                url: url.to_owned(),
                status,
            });
        }
        let io_error = |source| UpdateError::Io {
            path: dest.to_path_buf(),
            source,
        };
        let mut file = File::create(dest).map_err(io_error)?;
        let mut reader = response.into_body().into_reader();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        progress(Progress {
            done,
            total: expected,
        });
        loop {
            if cancel.is_cancelled() {
                return Err(UpdateError::Cancelled);
            }
            let read = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(UpdateError::Network {
                        url: url.to_owned(),
                        message: e.to_string(),
                    });
                }
            };
            done += read as u64;
            // More than GitHub announced: not the release file.
            if done > expected {
                return Err(UpdateError::SizeMismatch {
                    expected,
                    received: done,
                });
            }
            file.write_all(&buffer[..read]).map_err(io_error)?;
            progress(Progress {
                done,
                total: expected,
            });
        }
        if done != expected {
            return Err(UpdateError::SizeMismatch {
                expected,
                received: done,
            });
        }
        file.sync_all().map_err(io_error)?;
        Ok(())
    }
}

/// The *ring* crypto, as ss-cloud (no C toolchain needed; see its README).
#[allow(deprecated)]
fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn transport(url: &str, error: &ureq::Error) -> UpdateError {
    match error {
        ureq::Error::Timeout(_) => UpdateError::Timeout,
        ureq::Error::RequireHttpsOnly(_) => UpdateError::RefusedAddress(url.to_owned()),
        other if other.to_string().contains(REFUSED_IN_TESTS) => {
            UpdateError::RefusedAddress(url.to_owned())
        }
        other => UpdateError::Network {
            url: url.to_owned(),
            message: other.to_string(),
        },
    }
}

/// The system resolver; in test builds only addresses of this computer
/// come out of it, so nothing can reach the real GitHub.
#[derive(Debug, Default)]
struct Guarded(DefaultResolver);

impl Resolver for Guarded {
    fn resolve(
        &self,
        uri: &Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        if !cfg!(feature = "local-test-server") {
            return self.0.resolve(uri, config, timeout);
        }
        // Test build: not even a name lookup for another host.
        let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
        let local_name = host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if !local_name {
            return Err(refused(uri));
        }
        let found = self.0.resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for addr in found.iter().filter(|addr| addr.ip().is_loopback()) {
            out.push(*addr);
        }
        if out.is_empty() {
            return Err(refused(uri));
        }
        Ok(out)
    }
}

fn refused(uri: &Uri) -> ureq::Error {
    ureq::Error::Io(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("{REFUSED_IN_TESTS}: {uri}"),
    ))
}

/// The start of the error text when a test build refuses an address.
const REFUSED_IN_TESTS: &str = "test build: only addresses on this computer";
