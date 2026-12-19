//! shadPS4 (PS4).
//!
//! Where shadPS4 keeps its data (`src/common/path_util.cpp`): a `user`
//! folder next to the executable when it exists (portable), else
//! `%APPDATA%\shadPS4` on Windows, `$XDG_DATA_HOME/shadPS4` (default
//! `~/.local/share/shadPS4`) on Linux, `~/Library/Application
//! Support/shadPS4` on macOS.
//!
//! Inside it the saves have had two layouts
//! (`src/core/libraries/save_data/save_instance.cpp`):
//! - up to v0.20: `savedata/<user id>/<title id>/<save>`; the folder can
//!   be moved in `config.toml` (`[GUI] saveDataPath`);
//! - from v0.21: `home/<user id>/savedata/<title id>/<save>`; the `home`
//!   folder can be moved in `config.json` (`"General": {"home_dir"}`).
//!
//! Both are searched: an update does not move the old saves. One game per
//! `<title id>` folder of each user; the name comes from the PS4 title
//! database, else the title id (as in 3.x).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::toolbox::{names, places, saves, titles};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The shadPS4 adapter of the registry.
pub struct ShadPs4;

pub static SHADPS4: ShadPs4 = ShadPs4;

/// The folder name of the standard data folders.
const FOLDER: &str = "shadPS4";
/// Flathub id of the shadPS4 build.
const FLATPAK_ID: &str = "net.shadps4.shadPS4";
/// The portable data folder next to the executable (`PORTABLE_DIR`).
const PORTABLE_DIR: &str = "user";

impl ShadPs4 {
    /// The data folders (`user`), portable first.
    fn user_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut candidates: Vec<PathBuf> = exe_dir
            .map(|dir| dir.join(PORTABLE_DIR))
            .into_iter()
            .collect();
        candidates.extend(places::standard_data_dirs(ctx, FOLDER, Some(FLATPAK_ID)));
        places::existing(candidates)
    }

    /// The games found for shadPS4.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let mut games = Vec::new();
        let mut seen = HashSet::new();
        for user_dir in Self::user_dirs(exe_dir, ctx) {
            // Up to v0.20: <savedata>/<user>/<title id>.
            let old_roots = [
                Some(user_dir.join("savedata")),
                save_data_setting(&user_dir, ctx),
            ];
            for root in places::existing(old_roots.into_iter().flatten()) {
                for (_, user) in saves::subdirs(&root) {
                    add_titles(&user, &mut games, &mut seen);
                }
            }
            // From v0.21: <home>/<user>/savedata/<title id>.
            let homes = [Some(user_dir.join("home")), home_setting(&user_dir, ctx)];
            for home in places::existing(homes.into_iter().flatten()) {
                for (_, user) in saves::subdirs(&home) {
                    add_titles(&user.join("savedata"), &mut games, &mut seen);
                }
            }
        }
        games
    }
}

/// One game per title id folder of `dir`, each real folder once.
fn add_titles(dir: &Path, games: &mut Vec<EmulatorGame>, seen: &mut HashSet<PathBuf>) {
    for (title_id, save_folder) in saves::subdirs(dir) {
        if !saves::is_sony_title_id(&title_id)
            || !seen.insert(places::same_folder_key(&save_folder))
        {
            continue;
        }
        let game_name = titles::ps4()
            .get(&title_id)
            .map(names::clean_title)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| title_id.clone());
        games.push(EmulatorGame {
            emulator: SHADPS4.key(),
            title_id,
            game_name,
            folder_label: String::new(),
            label_in_name: false,
            save_folder,
            extra_folders: Vec::new(),
        });
    }
}

/// `saveDataPath` of the `[GUI]` table in `<user>/config.toml` (shadPS4
/// up to v0.20), when set.
fn save_data_setting(user_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let text = std::fs::read_to_string(user_dir.join("config.toml")).ok()?;
    let value = toml_string(&text, "GUI", "saveDataPath")?;
    places::path_from_config(ctx, &value)
}

/// `General.home_dir` in `<user>/config.json` (shadPS4 from v0.21), when
/// set. `nlohmann::json` writes the path as a UTF-8 string.
fn home_setting(user_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let bytes = std::fs::read(user_dir.join("config.json")).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let value = json.get("General")?.get("home_dir")?.as_str()?;
    places::path_from_config(ctx, value)
}

/// The string `key` of table `table` in a TOML file, as toml11 writes it
/// (`key = "C:\\Games"` or a literal `'C:\Games'`). Only what shadPS4
/// writes is read; move this to the toolbox when a second emulator
/// (Xenia) needs TOML.
fn toml_string(text: &str, table: &str, key: &str) -> Option<String> {
    let mut in_table = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_table = line.trim_start_matches('[').trim_end_matches(']').trim() == table;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim().trim_matches('"') != key {
            continue;
        }
        return toml_value(value.trim());
    }
    None
}

/// A TOML basic (`"..."`, with escapes) or literal (`'...'`) string.
fn toml_value(value: &str) -> Option<String> {
    if let Some(rest) = value.strip_prefix('\'') {
        return rest.split_once('\'').map(|(text, _)| text.to_owned());
    }
    let mut chars = value.strip_prefix('"')?.chars();
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'e' => out.push('\u{1b}'),
                'u' => out.push(hex_char(&mut chars, 4)?),
                'U' => out.push(hex_char(&mut chars, 8)?),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

fn hex_char(chars: &mut std::str::Chars<'_>, digits: usize) -> Option<char> {
    let hex: String = chars.by_ref().take(digits).collect();
    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)
}

impl EmulatorAdapter for ShadPs4 {
    fn key(&self) -> &'static str {
        "shadps4"
    }

    fn display_name(&self) -> &'static str {
        "ShadPS4"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::{Environ, Os};

    use super::*;

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn save(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join("sdata.bin"), b"x").expect("write");
        dir.to_path_buf()
    }

    fn found(games: &[EmulatorGame]) -> Vec<(String, PathBuf)> {
        games
            .iter()
            .map(|g| (g.display_name(), g.save_folder.clone()))
            .collect()
    }

    #[test]
    fn portable_old_and_new_layouts() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("shadps4");
        let old = save(&exe.join("user/savedata/1/CUSA00001/SAVEDATA00"));
        let new = save(&exe.join("user/home/1/savedata/CUSA00004/SAVEDATA00"));
        fs::create_dir_all(exe.join("user/savedata/1/notes")).expect("mkdir");
        let games = ShadPs4::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(
            found(&games),
            [
                (
                    "THE PLAYROOM".to_owned(),
                    old.parent().expect("p").to_owned()
                ),
                (
                    "inFAMOUS Second Son".to_owned(),
                    new.parent().expect("p").to_owned()
                ),
            ]
        );
        assert!(games.iter().all(|g| g.folder_label.is_empty()));
    }

    #[test]
    fn appdata_and_unknown_title() {
        let tmp = tempfile::tempdir().expect("tempdir");
        save(
            &tmp.path()
                .join("appdata/shadPS4/home/1/savedata/CUSA99999/A"),
        );
        let games = ShadPs4::find_games(None, &windows(tmp.path()));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].display_name(), "CUSA99999");
        assert_eq!(games[0].id(), "CUSA99999");
    }

    #[test]
    fn moved_folders_from_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let user = tmp.path().join("appdata/shadPS4");
        fs::create_dir_all(&user).expect("mkdir");
        let old_root = tmp.path().join("D/PS4 saves");
        let new_home = tmp.path().join("E/Mattèo/home");
        save(&old_root.join("1/CUSA00001/A"));
        save(&new_home.join("1/savedata/CUSA00002/A"));
        let toml_path = old_root.to_str().expect("utf-8").replace('\\', "\\\\");
        fs::write(
            user.join("config.toml"),
            format!(
                "[General]\nsaveDataPath = \"nope\"\n\n[GUI]\nsaveDataPath = \"{toml_path}\"\n"
            ),
        )
        .expect("write");
        let json = serde_json::json!({"General": {"home_dir": new_home}});
        fs::write(user.join("config.json"), json.to_string()).expect("write");
        let games = ShadPs4::find_games(None, &windows(tmp.path()));
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(names, ["THE PLAYROOM", "KILLZONE SHADOW FALL"]);
    }

    #[test]
    fn toml_strings_as_toml11_writes_them() {
        let text = "[GUI]\nsaveDataPath = \"C:\\\\Users\\\\Matt\\u00e8o\"\nother = 'x'\n";
        assert_eq!(
            toml_string(text, "GUI", "saveDataPath").as_deref(),
            Some("C:\\Users\\Mattèo")
        );
        assert_eq!(toml_string(text, "GUI", "other").as_deref(), Some("x"));
        assert_eq!(toml_string(text, "General", "saveDataPath"), None);
    }

    #[test]
    fn differs_from_3x_other_users_are_not_overwritten() {
        // 3.x keyed the games by title id only: the same game saved by
        // two PS4 users kept only the last folder listed. Both are found.
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("shadps4");
        save(&exe.join("user/savedata/1/CUSA00001/A"));
        save(&exe.join("user/savedata/2/CUSA00001/A"));
        assert_eq!(
            ShadPs4::find_games(Some(&exe), &windows(tmp.path())).len(),
            2
        );
    }
}
