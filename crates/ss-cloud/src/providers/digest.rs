//! HTTP authentication for `WebDAV`: Basic (RFC 7617) and Digest (RFC 7616,
//! MD5, MD5-sess, SHA-256, SHA-256-sess, `qop=auth`).

use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::BuildHasher;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use md5::Md5;
use sha2::{Digest, Sha256};

/// `Basic base64(user:password)`.
pub(crate) fn basic_header(user: &str, password: &str) -> String {
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    format!("Basic {token}")
}

/// One challenge of a `WWW-Authenticate` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Challenge {
    pub scheme: String,
    /// Names in lower case.
    pub params: Vec<(String, String)>,
}

impl Challenge {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Every challenge of every `WWW-Authenticate` value. A value may hold
    /// several challenges separated by commas (RFC 9110 §11.6.1).
    pub fn parse_all(values: &[&str]) -> Vec<Challenge> {
        let mut out: Vec<Challenge> = Vec::new();
        for value in values {
            let mut rest = value.trim();
            while !rest.is_empty() {
                rest = rest.trim_start_matches([',', ' ', '\t']);
                if rest.is_empty() {
                    break;
                }
                let token_end = rest
                    .find(|c: char| c == '=' || c == ',' || c.is_whitespace())
                    .unwrap_or(rest.len());
                let token = &rest[..token_end];
                let after = rest[token_end..].trim_start_matches([' ', '\t']);
                if let Some(value_part) = after.strip_prefix('=')
                    && !value_part.starts_with('=')
                    && let Some(current) = out.last_mut()
                {
                    // An auth-param of the current challenge.
                    let (param, remaining) = read_value(value_part.trim_start());
                    current.params.push((token.to_lowercase(), param));
                    rest = remaining;
                } else if after.starts_with('=') {
                    // token68 (`Negotiate abc==`): keep the scheme only.
                    rest = after.trim_start_matches('=');
                    rest = rest.find(',').map_or("", |at| &rest[at..]);
                } else {
                    out.push(Challenge {
                        scheme: token.to_owned(),
                        params: Vec::new(),
                    });
                    rest = after;
                }
            }
        }
        out
    }
}

/// A quoted string or a token, and what follows it.
fn read_value(text: &str) -> (String, &str) {
    if let Some(quoted) = text.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = quoted.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, escaped)) = chars.next() {
                        value.push(escaped);
                    }
                }
                '"' => return (value, &quoted[at + 1..]),
                _ => value.push(c),
            }
        }
        return (value, "");
    }
    let end = text.find(',').unwrap_or(text.len());
    (text[..end].trim().to_owned(), &text[end..])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Algorithm {
    Md5,
    Sha256,
}

/// What a Digest answer needs from the server's challenge.
#[derive(Debug, Clone)]
pub(crate) struct DigestState {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    algorithm: Algorithm,
    session: bool,
    /// The name as the server wrote it, repeated in the answer.
    algorithm_name: Option<String>,
    qop_auth: bool,
    stale: bool,
    count: u32,
}

impl DigestState {
    /// `None` for another scheme, an unknown algorithm or a `qop` without
    /// `auth` (only `auth-int` is not supported).
    pub fn from_challenge(challenge: &Challenge) -> Option<Self> {
        if !challenge.scheme.eq_ignore_ascii_case("digest") {
            return None;
        }
        let algorithm_name = challenge.param("algorithm").map(str::to_owned);
        let (algorithm, session) = match algorithm_name
            .as_deref()
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            None | Some("MD5") => (Algorithm::Md5, false),
            Some("MD5-SESS") => (Algorithm::Md5, true),
            Some("SHA-256") => (Algorithm::Sha256, false),
            Some("SHA-256-SESS") => (Algorithm::Sha256, true),
            Some(_) => return None,
        };
        let qop_auth = match challenge.param("qop") {
            None => false,
            Some(list) => {
                if !list
                    .split(',')
                    .any(|q| q.trim().eq_ignore_ascii_case("auth"))
                {
                    return None;
                }
                true
            }
        };
        Some(Self {
            realm: challenge.param("realm").unwrap_or_default().to_owned(),
            nonce: challenge.param("nonce")?.to_owned(),
            opaque: challenge.param("opaque").map(str::to_owned),
            algorithm,
            session,
            algorithm_name,
            qop_auth,
            stale: challenge
                .param("stale")
                .is_some_and(|s| s.eq_ignore_ascii_case("true")),
            count: 0,
        })
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    pub fn is_stale(&self) -> bool {
        self.stale
    }

    fn hash(&self, text: &str) -> String {
        match self.algorithm {
            Algorithm::Md5 => hex(&Md5::digest(text.as_bytes())),
            Algorithm::Sha256 => hex(&Sha256::digest(text.as_bytes())),
        }
    }

    /// The `Authorization` value for one request.
    pub fn header(&mut self, user: &str, password: &str, method: &str, uri: &str) -> String {
        self.count += 1;
        let cnonce = new_cnonce();
        self.header_with(user, password, method, uri, &cnonce)
    }

    fn header_with(
        &self,
        user: &str,
        password: &str,
        method: &str,
        uri: &str,
        cnonce: &str,
    ) -> String {
        let nc = format!("{:08x}", self.count);
        let mut ha1 = self.hash(&format!("{user}:{}:{password}", self.realm));
        if self.session {
            ha1 = self.hash(&format!("{ha1}:{}:{cnonce}", self.nonce));
        }
        let ha2 = self.hash(&format!("{method}:{uri}"));
        let response = if self.qop_auth {
            self.hash(&format!("{ha1}:{}:{nc}:{cnonce}:auth:{ha2}", self.nonce))
        } else {
            self.hash(&format!("{ha1}:{}:{ha2}", self.nonce))
        };
        let mut header = format!(
            "Digest username=\"{}\", realm=\"{}\", nonce=\"{}\", uri=\"{}\", response=\"{response}\"",
            quote(user),
            quote(&self.realm),
            quote(&self.nonce),
            quote(uri)
        );
        if let Some(name) = &self.algorithm_name {
            let _ = write!(header, ", algorithm={name}");
        }
        if self.qop_auth {
            let _ = write!(header, ", qop=auth, nc={nc}, cnonce=\"{cnonce}\"");
        }
        if let Some(opaque) = &self.opaque {
            let _ = write!(header, ", opaque=\"{}\"", quote(opaque));
        }
        header
    }
}

fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// A client nonce: randomly keyed hash of the time (unpredictable enough
/// for a nonce, without a random-number dependency).
fn new_cnonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let a = RandomState::new().hash_one(nanos);
    let b = RandomState::new().hash_one(a);
    format!("{a:016x}{b:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_7616: &str = "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", \
        algorithm=SHA-256, nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", \
        opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\"";

    fn rfc_answer(challenge: &str) -> String {
        let challenges = Challenge::parse_all(&[challenge]);
        let mut state = DigestState::from_challenge(&challenges[0]).unwrap();
        state.count = 1;
        state.header_with(
            "Mufasa",
            "Circle of Life",
            "GET",
            "/dir/index.html",
            "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
        )
    }

    /// RFC 7616 §3.9.1, SHA-256 and MD5.
    #[test]
    fn digest_answers_match_the_rfc_example() {
        let sha = rfc_answer(RFC_7616);
        assert!(
            sha.contains(
                "response=\"753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1\""
            ),
            "{sha}"
        );
        assert!(sha.contains("qop=auth, nc=00000001"));
        assert!(sha.contains("opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""));
        let md5 = rfc_answer(&RFC_7616.replace("SHA-256", "MD5"));
        assert!(
            md5.contains("response=\"8ca523f5e9506fed4657c9700eebdbec\""),
            "{md5}"
        );
    }

    #[test]
    fn several_challenges_in_one_header() {
        let all = Challenge::parse_all(&[
            "Negotiate abc==, Basic realm=\"nas, home\", Digest realm=\"r\", nonce=\"n\\\"x\", stale=TRUE",
        ]);
        let schemes: Vec<&str> = all.iter().map(|c| c.scheme.as_str()).collect();
        assert_eq!(schemes, ["Negotiate", "Basic", "Digest"]);
        assert_eq!(all[1].param("realm"), Some("nas, home"));
        assert_eq!(all[2].param("nonce"), Some("n\"x"));
        let state = DigestState::from_challenge(&all[2]).unwrap();
        assert!(state.is_stale());
        assert_eq!(state.nonce(), "n\"x");
    }

    #[test]
    fn unsupported_digest_variants_are_refused() {
        let only_int = Challenge::parse_all(&["Digest nonce=\"n\", qop=\"auth-int\""]);
        assert!(DigestState::from_challenge(&only_int[0]).is_none());
        let unknown = Challenge::parse_all(&["Digest nonce=\"n\", algorithm=SHA-512-256"]);
        assert!(DigestState::from_challenge(&unknown[0]).is_none());
    }

    #[test]
    fn basic_is_base64_of_user_and_password() {
        assert_eq!(
            basic_header("Aladdin", "open sesame"),
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }

    #[test]
    fn client_nonces_differ() {
        assert_ne!(new_cnonce(), new_cnonce());
    }
}
