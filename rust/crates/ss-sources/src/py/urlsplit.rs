//! The parts of Python 3.13 `urllib.parse.urlsplit` that 3.x uses to read
//! launcher links (`steam://rungameid/...`, store pages): scheme, host,
//! port, user and password, path. Errors are the cases where Python raises
//! `ValueError`.

use std::net::IpAddr;

/// The pieces of a split URL (`SplitResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitUrl {
    pub scheme: String,
    pub netloc: String,
    pub path: String,
}

/// Python raised `ValueError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UrlError;

const SCHEME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-.";

/// Characters whose NFKC form contains `/ ? # @ :`: Python refuses them in
/// the host part (`_checknetloc`). Generated from Python 3.13.
const NFKC_DELIMITERS: &[char] = &[
    '\u{2047}', '\u{2048}', '\u{2049}', '\u{2100}', '\u{2101}', '\u{2105}', '\u{2106}', '\u{2a74}',
    '\u{fe13}', '\u{fe16}', '\u{fe55}', '\u{fe56}', '\u{fe5f}', '\u{fe6b}', '\u{ff03}', '\u{ff0f}',
    '\u{ff1a}', '\u{ff1f}', '\u{ff20}',
];

/// `urlsplit(url)`. Leading C0 controls and spaces are removed, tabs and
/// line breaks dropped everywhere, as in Python.
///
/// # Errors
/// Where Python raises `ValueError` (a `[` without `]` in the host part,
/// or the other way round).
pub fn urlsplit(url: &str) -> Result<SplitUrl, UrlError> {
    let url: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut scheme = String::new();
    let mut rest = url.as_str();
    if let Some(colon) = rest.find(':') {
        let candidate = &rest[..colon];
        let first_ok = candidate
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic());
        if colon > 0 && first_ok && candidate.chars().all(|c| SCHEME_CHARS.contains(c)) {
            scheme = candidate.to_ascii_lowercase();
            rest = &rest[colon + 1..];
        }
    }
    let mut netloc = String::new();
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        after[..end].clone_into(&mut netloc);
        rest = &after[end..];
        let (open, close) = (netloc.contains('['), netloc.contains(']'));
        if open != close {
            return Err(UrlError);
        }
        if open {
            let bracketed = netloc
                .split_once('[')
                .map_or("", |(_, b)| b.split_once(']').map_or(b, |(host, _)| host));
            check_bracketed_host(bracketed)?;
        }
    }
    let mut path = rest;
    if let Some((before, _fragment)) = path.split_once('#') {
        path = before;
    }
    if let Some((before, _query)) = path.split_once('?') {
        path = before;
    }
    if netloc.chars().any(|c| NFKC_DELIMITERS.contains(&c)) {
        return Err(UrlError);
    }
    Ok(SplitUrl {
        scheme,
        netloc,
        path: path.to_owned(),
    })
}

/// `_check_bracketed_host`: "v<hex>.<anything>" or an IPv6 address
/// (an IPv4 address in brackets is refused).
fn check_bracketed_host(host: &str) -> Result<(), UrlError> {
    if let Some(future) = host.strip_prefix('v') {
        let (hex, rest) = future.split_once('.').ok_or(UrlError)?;
        let valid = !hex.is_empty()
            && hex.chars().all(|c| c.is_ascii_hexdigit())
            && !rest.is_empty()
            && !rest.contains('\n');
        return if valid { Ok(()) } else { Err(UrlError) };
    }
    // Python's ipaddress accepts one non-empty scope after '%'
    // ("fe80::1%eth0"); an IPv4 address in brackets is refused.
    let address = match host.split_once('%') {
        Some((_, scope)) if scope.is_empty() || scope.contains('%') => return Err(UrlError),
        Some((address, _)) => address,
        None => host,
    };
    match address.parse::<IpAddr>() {
        Ok(IpAddr::V6(_)) => Ok(()),
        _ => Err(UrlError),
    }
}

impl SplitUrl {
    fn hostinfo(&self) -> &str {
        self.netloc
            .rsplit_once('@')
            .map_or(self.netloc.as_str(), |(_, host)| host)
    }

    /// (host, port text) like `SplitResult._hostinfo`.
    fn host_and_port(&self) -> (&str, Option<&str>) {
        let hostinfo = self.hostinfo();
        let (host, port) = if let Some((_, bracketed)) = hostinfo.split_once('[') {
            let (host, after) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            (host, after.split_once(':').map_or("", |(_, port)| port))
        } else {
            hostinfo.split_once(':').unwrap_or((hostinfo, ""))
        };
        (host, if port.is_empty() { None } else { Some(port) })
    }

    /// `.hostname`: lowercase, `None` when empty. A scope after `%` keeps
    /// its case.
    pub fn hostname(&self) -> Option<String> {
        let (host, _) = self.host_and_port();
        if host.is_empty() {
            return None;
        }
        Some(match host.split_once('%') {
            Some((name, zone)) => format!("{}%{zone}", name.to_lowercase()),
            None => host.to_lowercase(),
        })
    }

    /// `.username` is not `None`: there is an `@` in the netloc.
    pub fn has_username(&self) -> bool {
        self.netloc.contains('@')
    }

    /// `.password` is not `None`: the user part has a `:`.
    pub fn has_password(&self) -> bool {
        self.netloc
            .rsplit_once('@')
            .is_some_and(|(userinfo, _)| userinfo.contains(':'))
    }

    /// `.port`: the port number, `None` when there is none.
    ///
    /// # Errors
    /// Where Python raises: not ASCII digits, or above 65535.
    pub fn port(&self) -> Result<Option<u32>, UrlError> {
        let (_, port) = self.host_and_port();
        let Some(port) = port else {
            return Ok(None);
        };
        if !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(UrlError);
        }
        // Any number of leading zeros is fine ("0080"); only the value counts.
        let digits = port.trim_start_matches('0');
        if digits.len() > 5 {
            return Err(UrlError);
        }
        let value: u32 = if digits.is_empty() {
            0
        } else {
            digits.parse().map_err(|_| UrlError)?
        };
        if value > 65_535 {
            return Err(UrlError);
        }
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_links() {
        let url = urlsplit("steam://rungameid/945360").unwrap();
        assert_eq!(url.scheme, "steam");
        assert_eq!(url.hostname().as_deref(), Some("rungameid"));
        assert_eq!(url.path, "/945360");
        let store = urlsplit("HTTPS://Store.SteamPowered.com:443/app/620/x?y#z").unwrap();
        assert_eq!(store.scheme, "https");
        assert_eq!(store.hostname().as_deref(), Some("store.steampowered.com"));
        assert_eq!(store.port(), Ok(Some(443)));
        assert_eq!(store.path, "/app/620/x");
    }

    #[test]
    fn python_value_errors() {
        assert_eq!(urlsplit("http://[::1"), Err(UrlError));
        assert_eq!(urlsplit("http://[127.0.0.1]/"), Err(UrlError));
        assert_eq!(urlsplit("http://a\u{ff0f}b/"), Err(UrlError));
        assert!(urlsplit("http://[::1]:80/").is_ok());
        assert_eq!(urlsplit("http://h:x/").unwrap().port(), Err(UrlError));
        assert_eq!(urlsplit("http://h:70000/").unwrap().port(), Err(UrlError));
        assert_eq!(urlsplit("http://h:/").unwrap().port(), Ok(None));
    }
}
