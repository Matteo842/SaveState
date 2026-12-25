//! Ryujinx (Switch). One family, one file: Ryubing and `ryujinx-ldn` keep
//! Ryujinx's folders and executable name, and 3.x routes only the key
//! `ryujinx` here (`ryubing` and the other forks are recognized as "not
//! supported", Matteo's list, kept identical in [`crate::registry`]).
//!
//! Where the data lives, as Ryujinx itself decides it
//! (`Ryujinx.Common/Configuration/AppDataManager.cs`); every place that
//! exists is searched, best first:
//! 1. the `portable` folder next to the executable (Ryujinx's portable
//!    mode);
//! 2. the executable's own folder when it holds `bis` (3.x accepted this
//!    layout, kept so those saves are still found);
//! 3. the standard folder `Ryujinx`: Windows `%APPDATA%`, Linux
//!    `$XDG_CONFIG_HOME` (.NET `ApplicationData`) and the Flatpak builds of
//!    Ryujinx and Ryubing, macOS `~/Library/Application Support`.
//!
//! Saves are `bis/user/save/<save data id>` (16 hex digits). Which game a
//! save belongs to is written in the save index,
//! `bis/system/save/8000000000000000/0/imkvdb.arc` (a `LibHac`
//! key-value archive, see [`read_index`]). All the saves of one game (one
//! per Switch user, plus the device save) are one entry with every folder.
//! A game found in a better place is not listed again from a later one.
//!
//! The game name: Ryujinx's own `games/<title id>/gui/metadata.json`
//! (`title`), else the Switch title database, else the 3.x texts
//! `Game (Title ID: …)` / `Game Data (Save ID: …)`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::toolbox::{names, notes, places, saves, titles};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The Ryujinx adapter.
pub struct Ryujinx;

pub static RYUJINX: Ryujinx = Ryujinx;

/// The data folder name on every system.
const FOLDER: &str = "Ryujinx";

/// Flatpak app ids: Ryujinx (until 2024) and Ryubing.
const FLATPAK_IDS: [&str; 2] = ["org.ryujinx.Ryujinx", "io.github.ryubing.Ryujinx"];

/// `LibHac` `KeyValueArchive` magics: `IMKV` (file) and `IMEN` (entry).
const ARCHIVE_MAGIC: &[u8; 4] = b"IMKV";
const ENTRY_MAGIC: &[u8; 4] = b"IMEN";

/// One save of the index: the save data id (the folder name) and the
/// program (title) id of its game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexEntry {
    pub save_id: u64,
    pub program_id: u64,
}

/// The data folders (`BaseDirPath` of Ryujinx) that exist, best first.
fn data_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(exe_dir) = exe_dir {
        candidates.push(exe_dir.join("portable"));
        if exe_dir.join("bis").is_dir() {
            candidates.push(exe_dir.to_path_buf());
        }
    }
    for id in FLATPAK_IDS {
        candidates.extend(places::standard_data_dirs(ctx, FOLDER, Some(id)));
    }
    places::existing(candidates)
}

/// Reads the save index: every entry whose key and value hold at least
/// the program id and the save data id. Stops at the first damaged entry
/// (the entries after it cannot be found again). Empty when the file is
/// missing or not an index.
pub fn read_index(path: &Path) -> Vec<IndexEntry> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    parse_index(&bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let slice = bytes.get(at..at.checked_add(8)?)?;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

/// The index format (`LibHac` `KeyValueArchiveHeader` and
/// `KeyValueArchiveEntryHeader`, little endian):
/// `IMKV`, reserved u32, entry count u32; then per entry `IMEN`, key size
/// u32, value size u32, the key (`SaveDataAttribute`: program id u64
/// first) and the value (`SaveDataIndexerValue`: save data id u64 first).
fn parse_index(bytes: &[u8]) -> Vec<IndexEntry> {
    let mut entries = Vec::new();
    if bytes.get(..4) != Some(ARCHIVE_MAGIC.as_slice()) {
        return entries;
    }
    let Some(count) = u32_at(bytes, 8) else {
        return entries;
    };
    let mut at = 12;
    for _ in 0..count {
        if bytes.get(at..at + 4) != Some(ENTRY_MAGIC.as_slice()) {
            break;
        }
        let (Some(key_size), Some(value_size)) = (u32_at(bytes, at + 4), u32_at(bytes, at + 8))
        else {
            break;
        };
        let (Ok(key_size), Ok(value_size)) =
            (usize::try_from(key_size), usize::try_from(value_size))
        else {
            break;
        };
        let key = at + 12;
        let Some(value) = key.checked_add(key_size) else {
            break;
        };
        let Some(next) = value
            .checked_add(value_size)
            .filter(|end| *end <= bytes.len())
        else {
            break;
        };
        if key_size >= 8
            && value_size >= 8
            && let (Some(program_id), Some(save_id)) = (u64_at(bytes, key), u64_at(bytes, value))
        {
            entries.push(IndexEntry {
                save_id,
                program_id,
            });
        }
        at = next;
    }
    entries
}

/// An index file with these entries, as `LibHac` writes it (keys and
/// values of 0x40 bytes). For tests and fixtures.
pub fn index_bytes(entries: &[IndexEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(ARCHIVE_MAGIC);
    out.extend_from_slice(&0u32.to_le_bytes());
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_le_bytes());
    for entry in entries {
        out.extend_from_slice(ENTRY_MAGIC);
        out.extend_from_slice(&0x40u32.to_le_bytes());
        out.extend_from_slice(&0x40u32.to_le_bytes());
        let mut key = [0u8; 0x40];
        key[..8].copy_from_slice(&entry.program_id.to_le_bytes());
        // Save data type: 1 = account save.
        key[0x20] = 1;
        let mut value = [0u8; 0x40];
        value[..8].copy_from_slice(&entry.save_id.to_le_bytes());
        out.extend_from_slice(&key);
        out.extend_from_slice(&value);
    }
    out
}

/// The game title Ryujinx stored for `title_id` (`metadata.json`,
/// written by `System.Text.Json`: `{"title": "...", ...}`).
fn metadata_title(data_dir: &Path, title_id: &str) -> Option<String> {
    let games = data_dir.join("games");
    // Ryujinx writes the folder in lower case; a copy from another system
    // may have upper case.
    [title_id.to_ascii_lowercase(), title_id.to_owned()]
        .iter()
        .find_map(|dir| {
            let text =
                std::fs::read_to_string(games.join(dir).join("gui").join("metadata.json")).ok()?;
            let value: serde_json::Value =
                serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
            let title = names::clean_title(value.get("title")?.as_str()?);
            (!title.is_empty()).then_some(title)
        })
}

fn game_name(data_dir: &Path, title_id: &str) -> String {
    metadata_title(data_dir, title_id)
        .or_else(|| {
            titles::switch()
                .get(title_id)
                .map(names::clean_title)
                .filter(|n| !n.is_empty())
        })
        .unwrap_or_else(|| format!("Game (Title ID: {title_id})"))
}

impl Ryujinx {
    /// The games found.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let mut games: Vec<EmulatorGame> = Vec::new();
        let mut seen_titles: HashSet<String> = HashSet::new();
        for data_dir in data_dirs(exe_dir, ctx) {
            let save_root = data_dir.join("bis").join("user").join("save");
            let index = read_index(
                &data_dir
                    .join("bis")
                    .join("system")
                    .join("save")
                    .join("8000000000000000")
                    .join("0")
                    .join("imkvdb.arc"),
            );
            let mut here: Vec<EmulatorGame> = Vec::new();
            for (name, folder) in saves::subdirs(&save_root) {
                if !saves::is_hex_id(&name, 16) {
                    notes::left_out(&folder, notes::NOT_A_GAME_ID);
                    continue;
                }
                let save_id = name.to_ascii_uppercase();
                let program_id = u64::from_str_radix(&save_id, 16).ok().and_then(|id| {
                    index
                        .iter()
                        .find(|e| e.save_id == id && e.program_id != 0)
                        .map(|e| format!("{:016X}", e.program_id))
                });
                let Some(title_id) = program_id else {
                    here.push(EmulatorGame {
                        emulator: RYUJINX.key(),
                        game_name: format!("Game Data (Save ID: {save_id})"),
                        title_id: save_id,
                        folder_label: String::new(),
                        label_in_name: false,
                        save_folder: folder,
                        extra_folders: Vec::new(),
                    });
                    continue;
                };
                if seen_titles.contains(&title_id) {
                    notes::left_out(&folder, notes::ALREADY_FOUND);
                    continue;
                }
                match here.iter_mut().find(|g| g.title_id == title_id) {
                    Some(game) => game.extra_folders.push(folder),
                    None => here.push(EmulatorGame {
                        emulator: RYUJINX.key(),
                        game_name: game_name(&data_dir, &title_id),
                        title_id,
                        folder_label: String::new(),
                        label_in_name: false,
                        save_folder: folder,
                        extra_folders: Vec::new(),
                    }),
                }
            }
            seen_titles.extend(here.iter().map(|g| g.title_id.clone()));
            games.extend(here);
        }
        games
    }
}

impl EmulatorAdapter for Ryujinx {
    fn key(&self) -> &'static str {
        "ryujinx"
    }

    fn display_name(&self) -> &'static str {
        "Ryujinx"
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

    const MARIO: u64 = 0x0100_0000_0001_0000;

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn save(data: &Path, save_id: &str) -> PathBuf {
        let dir = data.join("bis/user/save").join(save_id);
        fs::create_dir_all(dir.join("0")).expect("mkdir");
        fs::write(dir.join("0/save.bin"), save_id).expect("write");
        dir
    }

    fn index(data: &Path, entries: &[(u64, u64)]) {
        let dir = data.join("bis/system/save/8000000000000000/0");
        fs::create_dir_all(&dir).expect("mkdir");
        let entries: Vec<IndexEntry> = entries
            .iter()
            .map(|&(save_id, program_id)| IndexEntry {
                save_id,
                program_id,
            })
            .collect();
        fs::write(dir.join("imkvdb.arc"), index_bytes(&entries)).expect("write");
    }

    #[test]
    fn index_round_trips_and_damage_stops_reading() {
        let entries = [
            IndexEntry {
                save_id: 1,
                program_id: MARIO,
            },
            IndexEntry {
                save_id: 2,
                program_id: 0x0100_ABCD_0000_0000,
            },
        ];
        let bytes = index_bytes(&entries);
        assert_eq!(parse_index(&bytes), entries);
        // Cut inside the second entry: only the first is read.
        assert_eq!(parse_index(&bytes[..bytes.len() - 1]), entries[..1]);
        assert_eq!(parse_index(b"IMKV"), []);
        assert_eq!(parse_index(b"not an index at all"), []);
    }

    #[test]
    fn saves_of_one_game_are_one_entry() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let data = tmp.path().join("appdata/Ryujinx");
        let first = save(&data, "0000000000000001");
        let second = save(&data, "0000000000000003");
        let other = save(&data, "0000000000000002");
        index(&data, &[(1, MARIO), (3, MARIO)]);
        let games = Ryujinx::find_games(None, &ctx);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].game_name, "Super Mario Odyssey™");
        assert_eq!(games[0].title_id, "0100000000010000");
        assert_eq!(games[0].id(), "0100000000010000");
        assert_eq!(games[0].folders().collect::<Vec<_>>(), [&first, &second]);
        assert_eq!(games[1].game_name, "Game Data (Save ID: 0000000000000002)");
        assert_eq!(games[1].save_folder, other);
    }

    #[test]
    fn metadata_title_comes_first_and_portable_wins() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe_dir = tmp.path().join("emus/ryujinx");
        let portable = exe_dir.join("portable");
        let kept = save(&portable, "0000000000000005");
        index(&portable, &[(5, MARIO)]);
        let meta = portable.join("games/0100000000010000/gui");
        fs::create_dir_all(&meta).expect("mkdir");
        fs::write(
            meta.join("metadata.json"),
            "{\n  \"title\": \"Mario \\u00e8 qui\",\n  \"favorite\": false\n}",
        )
        .expect("write");
        // The same game in AppData is not listed again.
        let appdata = tmp.path().join("appdata/Ryujinx");
        save(&appdata, "0000000000000001");
        index(&appdata, &[(1, MARIO)]);
        let games = Ryujinx::find_games(Some(&exe_dir), &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "Mario è qui");
        assert_eq!(games[0].save_folder, kept);
    }

    #[test]
    fn unknown_title_keeps_the_3x_text() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let data = tmp.path().join("appdata/Ryujinx");
        save(&data, "0000000000000001");
        save(&data, "notes");
        index(&data, &[(1, 0x01FF_FFFF_FFFF_F000)]);
        let games = Ryujinx::find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "Game (Title ID: 01FFFFFFFFFFF000)");
    }
}
