//! `KytyPS5` (PS5).
//!
//! Kyty is portable only: saves are written to `_SaveData` in the working
//! folder, which the launcher sets to the folder of `kyty_emulator(.exe)`
//! (next to the launcher or one folder up). Layout (Kyty
//! `src/libs/libSaveData.cpp`):
//! - `_SaveData/<title id>/<save>/sce_sys/param.bin`;
//! - `_SaveData/<title id>/sce_sdmemory/<user id>/param.bin` + `memory.dat`.
//!
//! One game per `<title id>` folder (every save of the game is backed up
//! together). The name is, in order: the installed game's name
//! (`sce_sys/param.json` of a game in the launcher's game folders, set in
//! `Kyty.ini`), the save title of a `param.bin` without the "Save Data 1"
//! part, the title id.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_sources::py::Os;

use crate::toolbox::qt_ini::QtIni;
use crate::toolbox::{names, notes, places, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The `KytyPS5` adapter of the registry.
pub struct Kyty;

pub static KYTY: Kyty = Kyty;

const SAVE_DATA_DIR: &str = "_SaveData";
/// `param.bin` is Kyty's raw `SaveDataParam`: `title[128]`,
/// `sub_title[128]`, `detail[1024]`, `user_param`, padding, `mtime`,
/// `reserved[32]`.
const PARAM_BIN_SIZE: usize = 1328;
const PARAM_TITLE_SIZE: usize = 128;
/// How deep the launcher's game folders are searched for games.
const MAX_GAME_SCAN_DEPTH: usize = 6;

impl Kyty {
    /// The games found. Without a dropped folder there is nothing to find
    /// (portable only).
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let Some(base) = exe_dir else {
            return Vec::new();
        };
        let Some(save_data) = [Some(base), base.parent()]
            .into_iter()
            .flatten()
            .map(|dir| dir.join(SAVE_DATA_DIR))
            .find(|dir| notes::is_dir(dir))
        else {
            return Vec::new();
        };
        let titles: Vec<(String, PathBuf)> = saves::subdirs(&save_data)
            .into_iter()
            .filter(|(name, path)| {
                let is_game = saves::is_sony_title_id(name);
                if !is_game {
                    notes::left_out(path, notes::NOT_A_GAME_ID);
                }
                is_game
            })
            .collect();
        if titles.is_empty() {
            return Vec::new();
        }
        let emulator_dir = save_data.parent().unwrap_or(base);
        let wanted: Vec<&str> = titles.iter().map(|(id, _)| id.as_str()).collect();
        let installed = ini_path(base, emulator_dir, ctx).map_or_else(Vec::new, |ini| {
            installed_titles(&game_dirs(&ini, ctx), &wanted)
        });
        titles
            .into_iter()
            .map(|(title_id, save_folder)| {
                let game_name = installed
                    .iter()
                    .find(|(id, _)| *id == title_id)
                    .map(|(_, name)| name.clone())
                    .or_else(|| save_title(&save_folder).and_then(|t| clean_save_title(&t)))
                    .unwrap_or_else(|| title_id.clone());
                EmulatorGame {
                    emulator: KYTY.key(),
                    title_id,
                    game_name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder,
                    extra_folders: Vec::new(),
                }
            })
            .collect()
    }
}

/// The launcher settings (`Kyty.ini`): next to the launcher (the dropped
/// folder or the emulator's folder), else `%PROGRAMDATA%\Kyty\Kyty.ini` on
/// Windows, `$XDG_CONFIG_HOME/Kyty/Kyty.ini` elsewhere.
fn ini_path(base: &Path, emulator_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let mut candidates = vec![base.join("Kyty.ini"), emulator_dir.join("Kyty.ini")];
    let system = match ctx.os {
        Os::Windows => ctx.environ.get_non_empty("PROGRAMDATA").map(PathBuf::from),
        Os::Linux | Os::MacOs => places::xdg_config_home(ctx),
    };
    candidates.extend(system.map(|dir| dir.join("Kyty").join("Kyty.ini")));
    candidates.into_iter().find(|path| path.is_file())
}

/// The game folders of the launcher (`[Launcher] game_dirs`, a Qt string
/// list; older launchers wrote one folder in `game_dir`).
fn game_dirs(ini_path: &Path, ctx: &EmuContext) -> Vec<PathBuf> {
    let Some(ini) = QtIni::read(ini_path) else {
        return Vec::new();
    };
    let mut dirs = ini.get_list("Launcher", "game_dirs");
    if dirs.iter().all(String::is_empty) {
        dirs = ini.get_list("Launcher", "game_dir");
    }
    dirs.iter()
        .filter_map(|dir| places::path_from_config(ctx, dir))
        .collect()
}

/// `(title id, name)` of the installed games among `wanted`: every game
/// folder (one with `eboot.bin`) in the launcher's game folders, its
/// `sce_sys/param.json` read. `.zar` archives are not read.
fn installed_titles(game_dirs: &[PathBuf], wanted: &[&str]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for dir in game_dirs {
        scan_games(dir, 0, wanted, &mut found);
    }
    found
}

fn scan_games(dir: &Path, depth: usize, wanted: &[&str], found: &mut Vec<(String, String)>) {
    if found.len() == wanted.len() {
        return;
    }
    ss_log::looking_in(dir);
    let has_eboot = std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry.file_name().eq_ignore_ascii_case("eboot.bin")
                && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
    });
    if has_eboot {
        if let Some((id, name)) = param_json_title(&dir.join("sce_sys").join("param.json"))
            && wanted.contains(&id.as_str())
            && !found.iter().any(|(known, _)| *known == id)
        {
            found.push((id, name));
        }
        return;
    }
    if depth < MAX_GAME_SCAN_DEPTH {
        for (_, sub) in saves::subdirs(dir) {
            scan_games(&sub, depth + 1, wanted, found);
        }
    }
}

/// `(titleId, name)` from a PS5 `sce_sys/param.json`. The name in the
/// launcher's language order: the default language, `en-US`, then the
/// first one with a name.
fn param_json_title(path: &Path) -> Option<(String, String)> {
    let bytes = std::fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let json: Value = serde_json::from_slice(bytes).ok()?;
    let title_id = json.get("titleId")?.as_str()?.trim().to_owned();
    let localized = json.get("localizedParameters")?.as_object()?;
    let name_for = |language: &str| {
        localized
            .get(language)
            .and_then(|entry| entry.get("titleName"))
            .and_then(Value::as_str)
            .map(names::clean_title)
            .filter(|name| !name.is_empty())
    };
    let default = localized
        .get("defaultLanguage")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = name_for(default)
        .or_else(|| name_for("en-US"))
        .or_else(|| localized.keys().find_map(|language| name_for(language)))?;
    Some((title_id, name))
}

/// The title of the first save of a game: `<save>/sce_sys/param.bin`, or
/// `sce_sdmemory/<user id>/param.bin`, folders in name order.
fn save_title(title_dir: &Path) -> Option<String> {
    saves::subdirs(title_dir)
        .into_iter()
        .find_map(|(name, dir)| {
            let mut params = vec![dir.join("sce_sys").join("param.bin")];
            if name.starts_with("sce_sdmemory") {
                params.extend(
                    saves::subdirs(&dir)
                        .into_iter()
                        .map(|(_, user)| user.join("param.bin")),
                );
            }
            params.iter().find_map(|param| param_bin_title(param))
        })
}

/// The save title in a `param.bin` (first 128 bytes, UTF-8, ends at the
/// first zero). Files of another size are not Kyty's.
fn param_bin_title(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    if data.len() != PARAM_BIN_SIZE {
        return None;
    }
    let title = &data[..PARAM_TITLE_SIZE];
    let end = title.iter().position(|&b| b == 0).unwrap_or(title.len());
    // A title cut at 128 bytes may end inside a character: drop the
    // broken bytes (3.x `errors='ignore'`).
    let text = String::from_utf8_lossy(&title[..end]).replace('\u{FFFD}', "");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The save title without the "save" part chosen by the game:
/// `GoW_SoS_Save_Data_999` → `GoW SoS`. `None` if nothing is left. (3.x
/// `clean_save_title`: `_` as space, then a trailing "save data", "save"
/// or "slot" word with its number removed.)
fn clean_save_title(title: &str) -> Option<String> {
    let cleaned = names::clean_title(&title.replace('_', " "));
    let is_sep = |c: char| c.is_whitespace() || matches!(c, '-' | ':' | '#');
    let rest = cleaned
        .trim_end_matches(|c: char| c.is_numeric())
        .trim_end_matches(is_sep);
    let lower = rest.to_lowercase();
    let keyword = ["save data", "savedata", "save", "slot"]
        .into_iter()
        .find(|word| lower.ends_with(word));
    let result = match keyword {
        Some(word) => {
            let head = &rest[..rest.len() - word.len()];
            // The word must start a word (regex `\b`).
            if head
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                cleaned.as_str()
            } else {
                head.trim_end_matches(is_sep)
            }
        }
        None => cleaned.as_str(),
    };
    let result = result.trim();
    (!result.is_empty()).then(|| result.to_owned())
}

impl EmulatorAdapter for Kyty {
    fn key(&self) -> &'static str {
        "kyty"
    }

    fn display_name(&self) -> &'static str {
        "KytyPS5"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
    }
}

/// A Kyty `param.bin` with `title` (tests and fixtures).
#[doc(hidden)]
pub fn param_bin(title: &str) -> Vec<u8> {
    let mut data = vec![0u8; PARAM_BIN_SIZE];
    let bytes = title.as_bytes();
    let len = bytes.len().min(PARAM_TITLE_SIZE);
    data[..len].copy_from_slice(&bytes[..len]);
    data
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                (
                    "PROGRAMDATA",
                    root.join("programdata").to_str().expect("utf-8"),
                ),
            ]),
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    #[test]
    fn save_titles_are_cleaned() {
        let cases = [
            ("GoW_SoS_Save_Data_999", Some("GoW SoS")),
            ("Astro Bot Slot 2", Some("Astro Bot")),
            ("Demon's Souls - Save #01", Some("Demon's Souls")),
            ("Returnal savedata", Some("Returnal")),
            ("MySave 1", Some("MySave 1")),
            ("Save Data Save 1", Some("Save Data")),
            ("Save 01", None),
            ("Ratchet", Some("Ratchet")),
        ];
        for (title, want) in cases {
            assert_eq!(clean_save_title(title).as_deref(), want, "{title}");
        }
    }

    #[test]
    fn param_bin_title_and_size() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let good = tmp.path().join("good.bin");
        write(&good, &param_bin("Astro Bot Slot 2"));
        assert_eq!(param_bin_title(&good).as_deref(), Some("Astro Bot Slot 2"));
        let short = tmp.path().join("short.bin");
        write(&short, b"Astro Bot");
        assert_eq!(param_bin_title(&short), None);
        // A character cut at byte 128 is dropped.
        let cut = tmp.path().join("cut.bin");
        let mut data = param_bin(&"a".repeat(127));
        data[127] = 0xC3;
        write(&cut, &data);
        assert_eq!(param_bin_title(&cut), Some("a".repeat(127)));
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn names_from_installed_games_saves_and_ids() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let emu = tmp.path().join("emu");
        write(&emu.join("kyty_emulator.exe"), b"");
        let saves = emu.join(SAVE_DATA_DIR);
        // Installed game: name from param.json.
        write(
            &saves.join("PPSA00001/SAVE0/sce_sys/param.bin"),
            &param_bin("x_Save_1"),
        );
        let game = tmp.path().join("games/PS5/Astro/PPSA00001-app");
        write(&game.join("eboot.bin"), b"");
        write(
            &game.join("sce_sys/param.json"),
            "\u{feff}{\"titleId\":\"PPSA00001\",\"localizedParameters\":{\"defaultLanguage\":\"it-IT\",\"en-US\":{\"titleName\":\"Astro Bot\"},\"it-IT\":{\"titleName\":\"\"}}}".as_bytes(),
        );
        // Memory save only: name from its param.bin.
        write(
            &saves.join("PPSA00002/sce_sdmemory/1/param.bin"),
            &param_bin("Returnal_Save_Data_1"),
        );
        // Nothing: the title id.
        fs::create_dir_all(saves.join("PPSA00003/SAVE0")).expect("mkdir");
        fs::create_dir_all(saves.join("UNKNOWN")).expect("mkdir");
        let games_dir = tmp
            .path()
            .join("games")
            .to_str()
            .expect("utf-8")
            .replace('\\', "/");
        write(
            &tmp.path().join("programdata/Kyty/Kyty.ini"),
            format!("[Launcher]\ngame_dirs=C:/missing, {games_dir}\n").as_bytes(),
        );
        let games = Kyty::find_games(Some(&emu), &windows(tmp.path()));
        let names: Vec<(String, String)> = games
            .iter()
            .map(|g| (g.title_id.clone(), g.display_name()))
            .collect();
        assert_eq!(
            names,
            [
                ("PPSA00001".to_owned(), "Astro Bot".to_owned()),
                ("PPSA00002".to_owned(), "Returnal".to_owned()),
                ("PPSA00003".to_owned(), "PPSA00003".to_owned()),
            ]
        );
        assert_eq!(games[0].save_folder, saves.join("PPSA00001"));
    }

    #[test]
    fn save_data_one_folder_up_and_no_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let launcher = tmp.path().join("kyty/launcher");
        fs::create_dir_all(&launcher).expect("mkdir");
        fs::create_dir_all(tmp.path().join("kyty/_SaveData/CUSA00001")).expect("mkdir");
        let ctx = windows(tmp.path());
        assert_eq!(Kyty::find_games(Some(&launcher), &ctx).len(), 1);
        assert_eq!(Kyty::find_games(None, &ctx), []);
        assert_eq!(Kyty::find_games(Some(&tmp.path().join("other")), &ctx), []);
    }
}
