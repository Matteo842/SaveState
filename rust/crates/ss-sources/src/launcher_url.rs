//! Launcher links: is this a Steam link, a link of a known launcher, which
//! Steam `AppID` does it start. Port of `common/launcher_urls.py`.

use crate::py::text;
use crate::py::urlsplit::{SplitUrl, urlsplit};

/// URL schemes of the launchers 3.x recognizes.
const LAUNCHER_SCHEMES: &[&str] = &[
    "steam",
    "com.epicgames.launcher",
    "uplay",
    "goggalaxy",
    "battlenet",
    "origin",
];

const STEAM_STORE_HOST: &str = "store.steampowered.com";

/// `_parse_launcher_url`: the split link, or `None` when it is not a
/// well-formed launcher link (spaces, control characters, `\`, no host,
/// user or password, a port on a launcher scheme, anything Python's
/// `urlsplit` refuses).
fn parse_launcher_url(value: &str) -> Option<SplitUrl> {
    let value = text::strip(value);
    if value.is_empty()
        || value.contains('\\')
        || value
            .chars()
            .any(|c| text::is_space(c) || u32::from(c) < 32)
    {
        return None;
    }
    let parsed = urlsplit(value).ok()?;
    if parsed.hostname().is_none() || parsed.has_username() || parsed.has_password() {
        return None;
    }
    let port = parsed.port().ok()?;
    if LAUNCHER_SCHEMES.contains(&parsed.scheme.as_str()) && port.is_some() {
        return None;
    }
    Some(parsed)
}

fn is_steam_parsed(parsed: &SplitUrl) -> bool {
    parsed.scheme == "steam"
        || (matches!(parsed.scheme.as_str(), "http" | "https")
            && parsed.hostname().as_deref() == Some(STEAM_STORE_HOST))
}

/// `is_steam_url`: a `steam://` link, or an HTTP(S) link on the Steam store.
pub fn is_steam_url(value: &str) -> bool {
    parse_launcher_url(value).is_some_and(|parsed| is_steam_parsed(&parsed))
}

/// `is_known_launcher_url`: a known launcher scheme or a Steam store link.
pub fn is_known_launcher_url(value: &str) -> bool {
    parse_launcher_url(value).is_some_and(|parsed| {
        LAUNCHER_SCHEMES.contains(&parsed.scheme.as_str()) || is_steam_parsed(&parsed)
    })
}

/// `get_steam_app_id`: the `AppID` of `steam://rungameid/<id>[/...]` or of a
/// store page `https://store.steampowered.com/app/<id>[/...]`.
pub fn steam_app_id(value: &str) -> Option<String> {
    let parsed = parse_launcher_url(value)?;
    let digits_then_rest = |path: &str| -> Option<String> {
        let len = path.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, rest) = path.split_at(len);
        (!digits.is_empty() && (rest.is_empty() || rest.starts_with('/')))
            .then(|| digits.to_owned())
    };
    let host = parsed.hostname();
    if parsed.scheme == "steam" && host.as_deref() == Some("rungameid") {
        digits_then_rest(parsed.path.strip_prefix('/')?)
    } else if matches!(parsed.scheme.as_str(), "http" | "https")
        && host.as_deref() == Some(STEAM_STORE_HOST)
    {
        digits_then_rest(parsed.path.strip_prefix("/app/")?)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_and_store_links() {
        assert!(is_steam_url("steam://rungameid/945360"));
        assert_eq!(
            steam_app_id("steam://rungameid/945360").as_deref(),
            Some("945360")
        );
        assert_eq!(
            steam_app_id(" steam://rungameid/10/extra ").as_deref(),
            Some("10")
        );
        assert_eq!(
            steam_app_id("https://store.steampowered.com/app/620/Portal_2/").as_deref(),
            Some("620")
        );
        assert!(is_steam_url("steam://open/games"));
        assert_eq!(steam_app_id("steam://open/games"), None);
        assert_eq!(steam_app_id("steam://rungameid/12a"), None);
        assert!(!is_steam_url("steam://rungameid:80/1"));
        assert!(!is_steam_url(
            "https://store.steampowered.com.evil.com/app/1"
        ));
        assert!(!is_steam_url("steam://user@rungameid/1"));
        assert!(!is_steam_url("steam://rungameid/1 2"));
    }

    #[test]
    fn other_launchers() {
        assert!(is_known_launcher_url(
            "com.epicgames.launcher://apps/abc%3Adef%3AGame?action=launch&silent=true"
        ));
        assert!(is_known_launcher_url("uplay://launch/635/0"));
        assert!(!is_known_launcher_url("https://example.com/"));
        assert!(!is_known_launcher_url("file:///C:/x"));
    }
}
