//! The browser sign-in: OAuth 2.0 authorization code with PKCE and a
//! loopback redirect (Google's flow for desktop apps).
//!
//! 1. [`GoogleLogin::start`] listens on `127.0.0.1` on a free port and
//!    builds the consent address ([`GoogleLogin::auth_url`]). The caller
//!    opens it in the system browser (and shows it, for when no browser
//!    opens: 3.x did the same).
//! 2. [`GoogleLogin::wait`] waits for the browser to come back to
//!    `http://127.0.0.1:<port>/?code=...&state=...`, or for an address the
//!    user pasted through a [`PasteHandle`] (when the browser cannot reach
//!    the loopback address, as on some Linux setups; 3.x
//!    `submit_auth_callback_url`).
//! 3. The code is exchanged for tokens, with the PKCE verifier. The result
//!    holds the refresh token, for the keychain.
//!
//! Differences from 3.x: PKCE (`S256`), and the granted scope is checked:
//! with Google's per-permission consent the user can untick Drive access,
//! and 3.x only found out later, when creating the folder failed.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use percent_encoding::percent_decode_str;
use sha2::{Digest, Sha256};

use super::{DRIVE_SCOPE, GoogleSetup, agent, form, random_token, token_request};
use crate::error::CloudError;
use crate::secrets::Secret;
use crate::transfer::CancelToken;

/// How often the wait looks at the loopback port, the pasted address and
/// the cancel flag.
const POLL: Duration = Duration::from_millis(50);

/// What a finished sign-in gives.
#[derive(Debug)]
pub struct LoginTokens {
    /// For the keychain ([`crate::SecretKey::google_drive`]).
    pub refresh_token: Secret,
}

/// One page the browser shows when it comes back from Google.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct PageText {
    pub title: String,
    pub text: String,
}

impl PageText {
    fn new(title: &str, text: &str) -> Self {
        Self {
            title: title.to_owned(),
            text: text.to_owned(),
        }
    }
}

/// The words of those pages, in the language of the user (3.x translated
/// them too). The default is English.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct LoginPages {
    /// The address opened without an answer of Google.
    pub pending: PageText,
    /// The answer of another sign-in attempt.
    pub rejected: PageText,
    /// The user said no.
    pub cancelled: PageText,
    pub successful: PageText,
}

impl Default for LoginPages {
    fn default() -> Self {
        Self {
            pending: PageText::new(
                "Authorization pending",
                "This is the SaveState sign-in address. Go back to the Google sign-in page.",
            ),
            rejected: PageText::new(
                "Authorization rejected",
                "This answer belongs to another sign-in attempt. Go back to SaveState and try again.",
            ),
            cancelled: PageText::new(
                "Authorization cancelled",
                "Google did not authorize SaveState. You can close this window.",
            ),
            successful: PageText::new(
                "Authorization successful",
                "You can close this window and go back to SaveState.",
            ),
        }
    }
}

/// Why a pasted address was refused (3.x showed the same messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    #[error("paste the complete 127.0.0.1 address shown in the browser's address bar")]
    NotLoopback,
    #[error("the address does not contain a Google answer")]
    NoAnswer,
    #[error("the address belongs to another sign-in attempt")]
    OtherAttempt,
    #[error("no sign-in is waiting")]
    NotWaiting,
}

impl PasteError {
    /// A stable code for the GUI.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotLoopback => "pasteNotLoopback",
            Self::NoAnswer => "pasteNoAnswer",
            Self::OtherAttempt => "pasteOtherAttempt",
            Self::NotWaiting => "pasteNotWaiting",
        }
    }
}

#[derive(Debug, Default)]
struct PasteSlot {
    /// The query of an accepted address.
    query: Option<String>,
    closed: bool,
}

/// Lets another thread (the GUI, the CLI reading stdin) hand over the
/// address the browser ended on.
#[derive(Debug, Clone)]
pub struct PasteHandle {
    port: u16,
    state: String,
    slot: Arc<Mutex<PasteSlot>>,
}

impl PasteHandle {
    /// Checks the address and passes it to the waiting sign-in.
    ///
    /// # Errors
    /// Not a loopback address of this attempt, or no Google answer in it.
    pub fn submit(&self, address: &str) -> Result<(), PasteError> {
        let address = address.trim();
        let rest = address
            .strip_prefix("http://")
            .ok_or(PasteError::NotLoopback)?;
        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (host, port) = authority.rsplit_once(':').ok_or(PasteError::NotLoopback)?;
        if !matches!(host, "127.0.0.1" | "localhost") {
            return Err(PasteError::NotLoopback);
        }
        let query = path.split_once('?').map_or("", |(_, q)| q);
        let query = query.split('#').next().unwrap_or_default();
        let params = parse_query(query);
        if !params.iter().any(|(k, _)| k == "code" || k == "error") {
            return Err(PasteError::NoAnswer);
        }
        if port.parse::<u16>().ok() != Some(self.port)
            || param(&params, "state") != Some(&self.state)
        {
            return Err(PasteError::OtherAttempt);
        }
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.closed {
            return Err(PasteError::NotWaiting);
        }
        slot.query = Some(query.to_owned());
        Ok(())
    }
}

/// A sign-in in progress.
pub struct GoogleLogin {
    setup: GoogleSetup,
    listener: TcpListener,
    redirect_uri: String,
    state: String,
    verifier: Secret,
    auth_url: String,
    paste: PasteHandle,
    pages: LoginPages,
}

impl GoogleLogin {
    /// Opens the loopback port and prepares the consent address.
    ///
    /// # Errors
    /// No client in this build, or no free local port.
    pub fn start(setup: &GoogleSetup) -> Result<Self, CloudError> {
        let client = setup.client()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| CloudError::LoginFailed(format!("cannot open a local port: {e}")))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| CloudError::LoginFailed(e.to_string()))?;
        let port = listener
            .local_addr()
            .map_err(|e| CloudError::LoginFailed(e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/");
        let state = random_token();
        let verifier = random_token();
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(Sha256::digest(verifier.as_bytes()));
        let auth_url = format!(
            "{}?{}",
            setup.endpoints.authorize,
            form(&[
                ("client_id", &client.client_id),
                ("redirect_uri", &redirect_uri),
                ("response_type", "code"),
                ("scope", DRIVE_SCOPE),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                // A refresh token, every time (as 3.x).
                ("access_type", "offline"),
                ("prompt", "consent"),
            ])
        );
        Ok(Self {
            setup: setup.clone(),
            listener,
            paste: PasteHandle {
                port,
                state: state.clone(),
                slot: Arc::default(),
            },
            redirect_uri,
            state,
            verifier: Secret::new(verifier),
            auth_url,
            pages: LoginPages::default(),
        })
    }

    /// The pages of the browser with these words.
    #[must_use]
    pub fn with_pages(mut self, pages: LoginPages) -> Self {
        self.pages = pages;
        self
    }

    /// The address to open in the browser. It holds no secret.
    pub fn auth_url(&self) -> &str {
        &self.auth_url
    }

    /// `http://127.0.0.1:<port>/`.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn paste_handle(&self) -> PasteHandle {
        self.paste.clone()
    }

    /// Waits for Google's answer (browser or pasted address), at most
    /// `timeout`, then exchanges the code for tokens.
    ///
    /// # Errors
    /// [`CloudError::Cancelled`], time-out, the user said no, the scope was
    /// not granted, the exchange failed.
    pub fn wait(self, cancel: &CancelToken, timeout: Duration) -> Result<LoginTokens, CloudError> {
        let query = self.wait_for_answer(cancel, timeout);
        self.paste
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        let query = query?;
        let params = parse_query(&query);
        if let Some(error) = param(&params, "error") {
            return Err(CloudError::LoginDenied(error.to_owned()));
        }
        let code = param(&params, "code")
            .ok_or_else(|| CloudError::LoginFailed("no code in Google's answer".to_owned()))?;
        self.exchange(code)
    }

    fn wait_for_answer(
        &self,
        cancel: &CancelToken,
        timeout: Duration,
    ) -> Result<String, CloudError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.is_cancelled() {
                return Err(CloudError::Cancelled);
            }
            if let Some(query) = self
                .paste
                .slot
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .query
                .take()
            {
                return Ok(query);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(query) = self.answer_browser(&stream) {
                        return Ok(query);
                    }
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(CloudError::LoginTimedOut);
                    }
                    thread::sleep(POLL);
                }
                Err(error) => return Err(CloudError::LoginFailed(error.to_string())),
            }
        }
    }

    /// Reads one browser request. Returns the query when it is Google's
    /// answer for this attempt; anything else (favicon, a stray request, a
    /// wrong state) gets a page and is otherwise ignored, as in 3.x.
    fn answer_browser(&self, stream: &TcpStream) -> Option<String> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        // Skip the headers; the request has no body.
        let mut header = String::new();
        while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
            header.clear();
        }
        let target = line.split_whitespace().nth(1).unwrap_or("/");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let params = parse_query(query);
        let mut out = stream;
        if path == "/favicon.ico" {
            let _ = out.write_all(
                b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return None;
        }
        let answered = params.iter().any(|(k, _)| k == "code" || k == "error");
        if !answered {
            respond(out, "400 Bad Request", &self.pages.pending);
            return None;
        }
        if param(&params, "state") != Some(&self.state) {
            respond(out, "400 Bad Request", &self.pages.rejected);
            return None;
        }
        if param(&params, "error").is_some() {
            respond(out, "200 OK", &self.pages.cancelled);
        } else {
            respond(out, "200 OK", &self.pages.successful);
        }
        let _ = out.flush();
        Some(query.to_owned())
    }

    fn exchange(&self, code: &str) -> Result<LoginTokens, CloudError> {
        ss_log::redact::remember(code);
        let client = self.setup.client()?;
        let body = form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri),
            ("client_id", &client.client_id),
            ("client_secret", client.client_secret.expose()),
            ("code_verifier", self.verifier.expose()),
        ]);
        let answer = token_request(&agent(), &self.setup, &body).map_err(|error| match error {
            // A code that does not work is a failed sign-in, not a
            // revoked token.
            CloudError::LoginNeeded(_) => {
                CloudError::LoginFailed("Google refused the sign-in code".to_owned())
            }
            other => other,
        })?;
        if let Some(scope) = &answer.scope
            && !scope.split_whitespace().any(|s| s == DRIVE_SCOPE)
        {
            return Err(CloudError::LoginWithoutDrive);
        }
        let refresh_token = answer.refresh.ok_or_else(|| {
            CloudError::LoginFailed("Google did not give a refresh token".to_owned())
        })?;
        Ok(LoginTokens { refresh_token })
    }
}

fn respond(mut out: &TcpStream, status: &str, page: &PageText) {
    let (title, message) = (escape_html(&page.title), escape_html(&page.text));
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
         <body style=\"font-family:sans-serif;text-align:center;padding:50px\">\
         <h1>{title}</h1><p>{message}</p></body></html>"
    );
    let _ = write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `a=1&b=x%20y` into decoded pairs (`+` is a space, as in forms).
fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let decode = |text: &str| {
                percent_decode_str(&text.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned()
            };
            (decode(key), decode(value))
        })
        .collect()
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_decoded() {
        let params = parse_query("code=4%2F0Ab&state=x+y&scope=a%20b&flag");
        assert_eq!(param(&params, "code"), Some("4/0Ab"));
        assert_eq!(param(&params, "state"), Some("x y"));
        assert_eq!(param(&params, "flag"), Some(""));
        assert_eq!(param(&params, "none"), None);
    }

    #[test]
    fn pasted_addresses_are_checked() {
        let handle = PasteHandle {
            port: 5000,
            state: "abc".to_owned(),
            slot: Arc::default(),
        };
        assert_eq!(
            handle.submit("https://evil.example/?code=1&state=abc"),
            Err(PasteError::NotLoopback)
        );
        assert_eq!(
            handle.submit("http://127.0.0.1:5000/?state=abc"),
            Err(PasteError::NoAnswer)
        );
        assert_eq!(
            handle.submit("http://127.0.0.1:5001/?code=1&state=abc"),
            Err(PasteError::OtherAttempt)
        );
        assert_eq!(
            handle.submit("http://127.0.0.1:5000/?code=1&state=other"),
            Err(PasteError::OtherAttempt)
        );
        assert_eq!(
            handle.submit(" http://localhost:5000/?code=1&state=abc "),
            Ok(())
        );
        handle.slot.lock().unwrap().closed = true;
        assert_eq!(
            handle.submit("http://127.0.0.1:5000/?code=1&state=abc"),
            Err(PasteError::NotWaiting)
        );
    }
}
