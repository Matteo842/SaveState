//! Google sign-in for Google Drive (OAuth 2.0 for desktop apps).
//!
//! - [`GoogleClient`]: the OAuth client of the SaveState Google project, the
//!   same one 3.x uses (same client ID), so 4.0 sees the files 3.x created
//!   with the `drive.file` scope. It is compiled in from the
//!   `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON` environment variable (the
//!   `client_secret.json` the CI writes from its `CLIENT_SECRET_JSON`
//!   secret); it is never in the repository.
//! - [`login::GoogleLogin`]: the browser sign-in with a loopback redirect on
//!   `127.0.0.1`, PKCE and a state check, plus the "paste the address"
//!   fallback of 3.x. It returns a refresh token, which the caller stores in
//!   the keychain ([`crate::SecretKey::google_drive`]).
//! - The access token is short-lived and only kept in memory.
//!
//! 3.x saved the whole credentials object with `pickle`
//! (`google_drive_token.pickle`); 4.0 never reads that file, so the first
//! 4.0 start with Google Drive asks for a new sign-in, once
//! (`03-piano-migrazione.md` §5).

pub mod login;

use std::net::SocketAddr;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use ureq::Agent;
use ureq::http::{self, Method};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::error::CloudError;
use crate::kind::ProviderKind;
use crate::providers::tls;
use crate::secrets::Secret;

/// The only scope asked for, as in 3.x: SaveState sees the files it
/// created and nothing else of the user's Drive. Changing it would also
/// change which files 4.0 can see.
pub const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";

/// The `client_secret.json` compiled into this build, if any.
const EMBEDDED_CLIENT_JSON: Option<&str> = option_env!("SAVESTATE_GOOGLE_CLIENT_SECRET_JSON");

/// The OAuth client ("Desktop app" in the Google Cloud console). For an
/// installed app Google does not treat the secret as confidential, but it
/// still asks for it; PKCE is what protects the sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: Secret,
}

impl GoogleClient {
    /// The client compiled into this build.
    ///
    /// # Errors
    /// [`CloudError::NoGoogleClient`]: a build without
    /// `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON`, or with an unusable one.
    pub fn embedded() -> Result<Self, CloudError> {
        EMBEDDED_CLIENT_JSON
            .and_then(|text| Self::from_json(text).ok())
            .ok_or(CloudError::NoGoogleClient)
    }

    /// Reads a `client_secret.json` as the Google console downloads it
    /// (`{"installed": {"client_id": ..., "client_secret": ...}}`).
    ///
    /// # Errors
    /// Not JSON, or no client ID / secret in it.
    pub fn from_json(text: &str) -> Result<Self, CloudError> {
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| CloudError::NoGoogleClient)?;
        let section = value
            .get("installed")
            .or_else(|| value.get("web"))
            .unwrap_or(&value);
        let field = |name: &str| {
            section
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        match (field("client_id"), field("client_secret")) {
            (Some(client_id), Some(secret)) => Ok(Self {
                client_id,
                client_secret: Secret::new(secret),
            }),
            _ => Err(CloudError::NoGoogleClient),
        }
    }
}

/// Where the requests go. Tests point these at a local fake server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleEndpoints {
    /// The consent page the browser opens.
    pub authorize: String,
    /// Code and refresh-token exchange.
    pub token: String,
    /// Origin of the Drive API, without a final `/`
    /// (`<api>/drive/v3/...`, `<api>/upload/drive/v3/...`).
    pub api: String,
}

impl Default for GoogleEndpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
            token: "https://oauth2.googleapis.com/token".to_owned(),
            api: "https://www.googleapis.com".to_owned(),
        }
    }
}

/// How often and how long a failed request is tried again (HTTP 408, 429,
/// 5xx, a rate-limit 403, or a broken connection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Tries in total, the first included.
    pub attempts: u32,
    /// Wait before the second try; it doubles each time, plus up to one
    /// second of random jitter.
    pub first_wait: Duration,
    /// No wait is longer, `Retry-After` included.
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    /// Google's advice: exponential backoff with jitter, up to about 32 s.
    fn default() -> Self {
        Self {
            attempts: 6,
            first_wait: Duration::from_secs(1),
            max_wait: Duration::from_secs(32),
        }
    }
}

impl RetryPolicy {
    /// The wait after failed try number `attempt` (from 0).
    pub(crate) fn wait(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        if let Some(asked) = retry_after {
            return asked.min(self.max_wait);
        }
        let doubled = self
            .first_wait
            .saturating_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX));
        let jitter_cap = self.first_wait.min(Duration::from_secs(1));
        let jitter = jitter_cap.mul_f64(f64::from(random_u32()) / f64::from(u32::MAX));
        (doubled + jitter).min(self.max_wait)
    }

    pub(crate) fn sleep(&self, attempt: u32, retry_after: Option<Duration>) {
        thread::sleep(self.wait(attempt, retry_after));
    }
}

/// Everything Google Drive needs besides the user's token. `Default` is the
/// real Google with the client compiled into this build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleSetup {
    /// `None`: this build has no client ([`CloudError::NoGoogleClient`]).
    pub client: Option<GoogleClient>,
    pub endpoints: GoogleEndpoints,
    pub retry: RetryPolicy,
}

impl Default for GoogleSetup {
    fn default() -> Self {
        Self {
            client: GoogleClient::embedded().ok(),
            endpoints: GoogleEndpoints::default(),
            retry: RetryPolicy::default(),
        }
    }
}

impl GoogleSetup {
    /// The client, or the "no client in this build" error.
    ///
    /// # Errors
    /// [`CloudError::NoGoogleClient`].
    pub fn client(&self) -> Result<&GoogleClient, CloudError> {
        self.client.as_ref().ok_or(CloudError::NoGoogleClient)
    }
}

/// Letters, digits and `-._~` stay; everything else is percent-encoded
/// (RFC 3986 unreserved), for query values and form bodies.
const QUERY_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn encode(value: &str) -> String {
    utf8_percent_encode(value, QUERY_VALUE).to_string()
}

/// `a=1&b=2` with every value encoded.
pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Random bytes from the operating system.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    // The OS generator does not fail on supported systems; if it ever
    // did, a sign-in with predictable values must not start.
    assert!(
        getrandom::fill(&mut bytes).is_ok(),
        "the system random generator is not available"
    );
    bytes
}

fn random_u32() -> u32 {
    u32::from_le_bytes(random_bytes::<4>())
}

/// 32 random bytes as base64url: a PKCE verifier or a `state`.
pub(crate) fn random_token() -> String {
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>());
    ss_log::redact::remember(&token);
    token
}

/// Tries IPv4 addresses before IPv6 ones. 3.x does the same
/// (`_prefer_ipv4_addresses`): on networks with a broken IPv6 route every
/// IPv6 address of Google waited for its own time-out first, and the
/// connection looked frozen for minutes. IPv6 addresses are still tried
/// after the IPv4 ones.
#[derive(Debug, Default)]
struct Ipv4First(DefaultResolver);

impl Resolver for Ipv4First {
    fn resolve(
        &self,
        uri: &http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        let mut sorted: Vec<SocketAddr> = found.iter().copied().collect();
        // A stable sort keeps the system's order inside each family.
        sorted.sort_by_key(|addr| !addr.is_ipv4());
        let mut out = self.empty();
        for addr in sorted {
            out.push(addr);
        }
        Ok(out)
    }
}

/// The HTTP client for Google: TLS checked by the system, HTTP errors
/// returned as answers (the caller decides), no automatic redirect for the
/// API (a redirect would drop the `Authorization` header anyway).
pub(crate) fn agent() -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(tls::crypto())
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_per_read(Some(Duration::from_secs(120)))
        .user_agent("SaveState")
        .tls_config(tls)
        .build();
    Agent::with_parts(config, DefaultConnector::default(), Ipv4First::default())
}

/// A short-lived access token, kept in memory only.
#[derive(Debug, Clone)]
pub(crate) struct AccessToken {
    pub(crate) value: Secret,
    expires: Instant,
}

impl AccessToken {
    /// Still usable for at least one more minute.
    pub(crate) fn is_fresh(&self) -> bool {
        self.expires
            .checked_duration_since(Instant::now())
            .is_some_and(|left| left > Duration::from_secs(60))
    }
}

/// What the token endpoint gave back.
#[derive(Debug)]
pub(crate) struct TokenAnswer {
    pub(crate) access: AccessToken,
    pub(crate) refresh: Option<Secret>,
    /// The scopes the user granted (space separated).
    pub(crate) scope: Option<String>,
}

/// POSTs `body` to the token endpoint, retrying transient failures.
pub(crate) fn token_request(
    agent: &Agent,
    setup: &GoogleSetup,
    body: &str,
) -> Result<TokenAnswer, CloudError> {
    let target = "Google sign-in".to_owned();
    let mut attempt = 0;
    loop {
        let request = http::Request::builder()
            .method(Method::POST)
            .uri(&setup.endpoints.token)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body.as_bytes())
            .map_err(|e| CloudError::server("token", e))?;
        let last = attempt + 1 >= setup.retry.attempts;
        let mut response = match agent.run(request) {
            Ok(response) => response,
            Err(error) if !last => {
                drop(error);
                setup.retry.sleep(attempt, None);
                attempt += 1;
                continue;
            }
            Err(error) => {
                return Err(transport_error(&target, &error));
            }
        };
        let status = response.status().as_u16();
        let retry_after = retry_after(response.headers());
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status == 200 {
            return parse_token_answer(&json);
        }
        if matches!(status, 408 | 429 | 500..=599) && !last {
            setup.retry.sleep(attempt, retry_after);
            attempt += 1;
            continue;
        }
        let code = json.get("error").and_then(Value::as_str).unwrap_or("");
        return Err(match code {
            // Revoked, expired (7 days for a project in "testing"), or the
            // user changed the password: a new sign-in is needed.
            "invalid_grant" => CloudError::LoginNeeded(ProviderKind::GoogleDrive),
            "invalid_client" | "unauthorized_client" => {
                CloudError::LoginFailed(format!("Google refused this build's client ID ({code})"))
            }
            _ => CloudError::server(
                "Google sign-in",
                format!("{status} {}", if code.is_empty() { "" } else { code }).trim(),
            ),
        });
    }
}

fn parse_token_answer(json: &Value) -> Result<TokenAnswer, CloudError> {
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned);
    let access = text("access_token")
        .filter(|t| !t.is_empty())
        .ok_or_else(|| CloudError::server("Google sign-in", "no access token in the answer"))?;
    let lifetime = json
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600);
    Ok(TokenAnswer {
        access: AccessToken {
            value: Secret::new(access),
            expires: Instant::now() + Duration::from_secs(lifetime),
        },
        refresh: text("refresh_token")
            .filter(|t| !t.is_empty())
            .map(Secret::new),
        scope: text("scope"),
    })
}

/// A new access token from the stored refresh token.
pub(crate) fn refresh_access(
    agent: &Agent,
    setup: &GoogleSetup,
    refresh: &Secret,
) -> Result<AccessToken, CloudError> {
    let client = setup.client()?;
    let body = form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh.expose()),
        ("client_id", &client.client_id),
        ("client_secret", client.client_secret.expose()),
    ]);
    Ok(token_request(agent, setup, &body)?.access)
}

/// `Retry-After` in seconds (the HTTP-date form is not used by Google).
pub(crate) fn retry_after(headers: &http::HeaderMap) -> Option<Duration> {
    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

pub(crate) fn transport_error(target: &str, error: &ureq::Error) -> CloudError {
    let detail = error.to_string();
    if matches!(error, ureq::Error::Tls(_) | ureq::Error::Rustls(_))
        || tls::is_certificate_error(&detail)
    {
        CloudError::Certificate {
            target: target.to_owned(),
            detail,
        }
    } else {
        CloudError::Connect {
            target: target.to_owned(),
            detail,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_secret_json_is_read() {
        let client = GoogleClient::from_json(
            r#"{"installed": {"client_id": "abc.apps.googleusercontent.com",
                "client_secret": "s3cret", "redirect_uris": ["http://localhost"]}}"#,
        )
        .unwrap();
        assert_eq!(client.client_id, "abc.apps.googleusercontent.com");
        assert_eq!(client.client_secret.expose(), "s3cret");
        assert!(!format!("{client:?}").contains("s3cret"));
        for bad in ["", "{}", r#"{"installed": {"client_id": "x"}}"#, "nope"] {
            assert!(matches!(
                GoogleClient::from_json(bad),
                Err(CloudError::NoGoogleClient)
            ));
        }
    }

    #[test]
    fn a_build_without_client_says_so() {
        let setup = GoogleSetup {
            client: None,
            ..GoogleSetup::default()
        };
        let error = setup.client().unwrap_err();
        assert_eq!(error.code(), "cloudNoGoogleClient");
        assert!(
            error
                .to_string()
                .contains("SAVESTATE_GOOGLE_CLIENT_SECRET_JSON")
        );
    }

    #[test]
    fn backoff_doubles_and_respects_the_cap() {
        let policy = RetryPolicy {
            attempts: 6,
            first_wait: Duration::from_secs(1),
            max_wait: Duration::from_secs(32),
        };
        let first = policy.wait(0, None);
        assert!(first >= Duration::from_secs(1) && first <= Duration::from_secs(2));
        let fourth = policy.wait(3, None);
        assert!(fourth >= Duration::from_secs(8) && fourth <= Duration::from_secs(9));
        assert_eq!(policy.wait(10, None), Duration::from_secs(32));
        assert_eq!(
            policy.wait(0, Some(Duration::from_secs(5))),
            Duration::from_secs(5)
        );
        assert_eq!(
            policy.wait(0, Some(Duration::from_secs(600))),
            Duration::from_secs(32)
        );
    }

    #[test]
    fn values_are_encoded() {
        assert_eq!(
            form(&[("q", "name='a b' & x"), ("k", "-._~")]),
            "q=name%3D%27a%20b%27%20%26%20x&k=-._~"
        );
    }

    #[test]
    fn random_tokens_differ() {
        let a = random_token();
        assert_eq!(a.len(), 43);
        assert_ne!(a, random_token());
    }
}
