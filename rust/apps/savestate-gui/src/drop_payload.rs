//! From what the page received in a drop to the `DropPayload` of
//! `ss-sources`, and where Steam is (the drop needs its game list).

use serde::Deserialize;
use ss_sources::drop::{DropPayload, DroppedItem};

/// What the page sends after a drop.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DropArgs {
    /// `text/plain` of the drop (a link dragged from a browser).
    #[serde(default)]
    pub text: Option<String>,
    /// Real file paths (Windows: from WebView2, see `webview2_files.rs`).
    #[serde(default)]
    pub paths: Vec<String>,
    /// The lines of `text/uri-list`.
    #[serde(default)]
    pub uris: Vec<String>,
}

/// Files win: with real paths the uri list is ignored (on Windows a `.url`
/// file also comes with the link it holds as a uri, which would count as a
/// second item). Without paths, `file://` uris are files (Linux), the other
/// uris are links.
pub fn payload(args: DropArgs) -> DropPayload {
    let items = if args.paths.is_empty() {
        args.uris
            .iter()
            .map(|uri| uri.trim())
            .filter(|uri| !uri.is_empty() && !uri.starts_with('#'))
            .map(|uri| {
                file_uri_path(uri)
                    .map_or_else(|| DroppedItem::Url(uri.to_string()), DroppedItem::Local)
            })
            .collect()
    } else {
        args.paths.into_iter().map(DroppedItem::Local).collect()
    };
    DropPayload {
        text: args.text.filter(|text| !text.trim().is_empty()),
        items,
    }
}

/// `file:///home/me/My%20Game.desktop` -> `/home/me/My Game.desktop`.
/// `None` for other uris and for `file://host/...` (not a local file).
fn file_uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                index += 3;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `file:///C:/Games/x.lnk` on Windows.
    if cfg!(windows) && path.as_bytes().get(2) == Some(&b':') {
        return Some(path[1..].replace('/', "\\"));
    }
    Some(path)
}

/// The Steam folder: the registry on Windows (3.x `_find_steam_windows`),
/// the usual folders on Linux. Read only.
pub fn steam_path() -> Option<String> {
    #[cfg(windows)]
    {
        use ss_sources::steam::{SteamRegistryKey, steam_path_windows};
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let read = |hive| {
            let key = RegKey::predef(hive)
                .open_subkey(r"Software\Valve\Steam")
                .ok()?;
            Some(SteamRegistryKey {
                steam_path: key.get_value("SteamPath").ok(),
                install_path: key.get_value("InstallPath").ok(),
            })
        };
        steam_path_windows(
            read(HKEY_CURRENT_USER).as_ref(),
            read(HKEY_LOCAL_MACHINE).as_ref(),
        )
    }
    #[cfg(not(windows))]
    {
        ss_sources::steam::steam_path_linux(&ss_sources::py::Environ::from_process())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_win_over_uris() {
        let payload = payload(DropArgs {
            text: None,
            paths: vec![r"C:\Desktop\Game.url".into()],
            uris: vec!["steam://rungameid/70".into()],
        });
        assert_eq!(
            payload.items,
            [DroppedItem::Local(r"C:\Desktop\Game.url".into())]
        );
    }

    #[test]
    fn uris_become_files_or_links() {
        let payload = payload(DropArgs {
            text: Some("  ".into()),
            paths: Vec::new(),
            uris: vec![
                "# comment".into(),
                "file:///home/me/My%20Game.desktop".into(),
                "steam://rungameid/70".into(),
                "file://server/share/x".into(),
            ],
        });
        assert_eq!(payload.text, None);
        assert_eq!(
            payload.items,
            [
                DroppedItem::Local("/home/me/My Game.desktop".into()),
                DroppedItem::Url("steam://rungameid/70".into()),
                DroppedItem::Url("file://server/share/x".into()),
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_file_uri() {
        assert_eq!(
            file_uri_path("file:///C:/Games/Hollow%20Knight.lnk").as_deref(),
            Some(r"C:\Games\Hollow Knight.lnk")
        );
    }
}
