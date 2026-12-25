//! The icon Steam keeps for an installed game: a small picture in Steam's
//! own cache. Used when the game's program has none (most Linux games).

use std::fs;
use std::path::{Path, PathBuf};

/// The `AppID` of the game installed in `install_dir`
/// (`<library>/steamapps/common/<folder>`), from Steam's
/// `appmanifest_<AppID>.acf` files. `None` for a game that is not Steam's.
pub fn steam_app_id(install_dir: &Path) -> Option<String> {
    let folder = install_dir.file_name()?.to_str()?;
    let common = install_dir.parent()?;
    if !common.file_name()?.eq_ignore_ascii_case("common") {
        return None;
    }
    let mut found = None;
    for entry in fs::read_dir(common.parent()?).ok()?.flatten() {
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|n| n.strip_prefix("appmanifest_"))
            .and_then(|n| n.strip_suffix(".acf"))
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let Ok(text) = fs::read(entry.path()) else {
            continue;
        };
        let same = String::from_utf8_lossy(&text).lines().any(|line| {
            let mut parts = line.split('"').skip(1).step_by(2);
            parts
                .next()
                .is_some_and(|k| k.eq_ignore_ascii_case("installdir"))
                && parts.next().is_some_and(|v| v.eq_ignore_ascii_case(folder))
        });
        if same {
            found = Some(id.to_owned());
            break;
        }
    }
    found
}

/// The icon file of `app_id` below the Steam folder.
///
/// Steam names it `<40 hex digits>.jpg` in `librarycache/<AppID>/`; before
/// 2024 it was `librarycache/<AppID>_icon.jpg`, the only one 3.x knew
/// (test `differs_from_3x_the_new_steam_cache_is_read`). The other
/// pictures there (header, logo, cover) are not icons and are not used:
/// at 16 pixels they are a smudge.
pub fn steam_icon(steam: &Path, app_id: &str) -> Option<PathBuf> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let cache = steam.join("appcache").join("librarycache");
    let is_hash = |path: &Path| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("png"))
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    fs::read_dir(cache.join(app_id))
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .find(|p| is_hash(p))
        })
        .or_else(|| {
            ["jpg", "png"]
                .into_iter()
                .map(|e| cache.join(format!("{app_id}_icon.{e}")))
                .find(|p| p.is_file())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_id_of_an_install_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        let apps = dir.path().join("steamapps");
        let game = apps.join("common").join("Tidal Echo");
        fs::create_dir_all(&game).expect("mkdir");
        let manifest = |id: &str, folder: &str| {
            fs::write(
                apps.join(format!("appmanifest_{id}.acf")),
                format!(
                    "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"installdir\"\t\t\"{folder}\"\n}}\n"
                ),
            )
            .expect("write");
        };
        manifest("10", "Tidal");
        assert_eq!(steam_app_id(&game), None);
        manifest("20", "Tidal Echo");
        assert_eq!(steam_app_id(&game).as_deref(), Some("20"));
        assert_eq!(steam_app_id(&dir.path().join("Tidal Echo")), None);
    }

    #[test]
    fn differs_from_3x_the_new_steam_cache_is_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = dir.path().join("appcache").join("librarycache");
        fs::create_dir_all(cache.join("20")).expect("mkdir");
        fs::write(cache.join("20").join("header.jpg"), "x").expect("write");
        assert_eq!(steam_icon(dir.path(), "20"), None);
        let old = cache.join("20_icon.jpg");
        fs::write(&old, "x").expect("write");
        assert_eq!(steam_icon(dir.path(), "20"), Some(old));
        let new = cache
            .join("20")
            .join("7807d6dcd71d8161465619b4f041794b0353a6d0.jpg");
        fs::write(&new, "x").expect("write");
        assert_eq!(steam_icon(dir.path(), "20"), Some(new));
        assert_eq!(steam_icon(dir.path(), "../20"), None);
    }
}
