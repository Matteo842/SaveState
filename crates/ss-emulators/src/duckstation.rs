//! `DuckStation` (PS1).
//!
//! `DuckStation` keeps the PS1 memory cards as files (`.mcd`, 128 KB): a
//! shared card per slot (`shared_card_1.mcd`) or one card per game
//! (`<game>_1.mcd`, with a second controller port `<game>_2.mcd`, up to
//! `_8` with two multitaps). A card is backed up whole as a plain file (3.x
//! did the same; no card handler is needed). The cards of one game are one
//! game in the list and one profile, named after the first card (3.x: one
//! entry per card, and the second one could not become a profile when both
//! were cleaned to the same name). The shared cards hold different games
//! and stay one entry each.
//!
//! Where the cards are, as `DuckStation` decides (`EmuFolders`,
//! `SetDataDirectory`):
//! - the data folder: the executable's folder when `portable.txt` or
//!   `settings.ini` is next to it; else Windows
//!   `%LOCALAPPDATA%\DuckStation` (newer builds) and `Documents\DuckStation`
//!   (older builds, still used when it exists; the real `Documents`, then
//!   `~\Documents`), Linux `$XDG_DATA_HOME/duckstation` (default
//!   `~/.local/share`, also the Flatpak `org.duckstation.DuckStation`) and
//!   the config folders 3.x looked at, macOS
//!   `~/Library/Application Support/DuckStation` (and 3.x's
//!   `~/.config/duckstation`);
//! - the card folder: `settings.ini` `[MemoryCards] Directory`, default
//!   `memcards` (relative to the data folder); `memcards` is looked at
//!   too when another folder is set (cards left there; 3.x looked only
//!   there);
//! - cards kept elsewhere: `[MemoryCards] Card1Path` and `Card2Path`
//!   (relative to the card folder, or a full path).
//!
//! Every data folder that exists is looked at (3.x: only the first); a card
//! name already listed from an earlier folder is skipped. Names: the file
//! name cleaned as 3.x does (`sanitize_profile_display_name`).

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::ini::Ini;
use crate::toolbox::{names, notes, places, rom_saves, saves, win_registry};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The `DuckStation` adapter of the registry.
pub struct DuckStation;

pub static DUCKSTATION: DuckStation = DuckStation;

/// Flathub id of `DuckStation`.
const FLATPAK_ID: &str = "org.duckstation.DuckStation";
/// Files next to the executable that make `DuckStation` portable.
const PORTABLE_MARKERS: [&str; 2] = ["portable.txt", "settings.ini"];
/// The settings file in the data folder.
const SETTINGS: &str = "settings.ini";
/// Memory card files.
const CARD_EXTENSIONS: [&str; 1] = ["mcd"];
/// The card folder when the settings name none.
const DEFAULT_CARD_FOLDER: &str = "memcards";
/// Cards of the two slots that may be kept outside the card folder.
const CARD_KEYS: [&str; 2] = ["Card1Path", "Card2Path"];
/// The start of the names of the cards shared by every game.
const SHARED_CARD: &str = "shared_card";

/// The data folders that exist, each real folder once, best first.
fn data_roots(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe_dir
        && PORTABLE_MARKERS.iter().any(|m| dir.join(m).is_file())
    {
        out.push(dir.to_path_buf());
    }
    let home = places::home(ctx);
    match ctx.os {
        Os::Windows => {
            out.extend(
                ctx.environ
                    .get_non_empty("LOCALAPPDATA")
                    .map(|l| Path::new(l).join("DuckStation")),
            );
            if let Some(documents) = win_registry::get(ctx, win_registry::DOCUMENTS)
                .and_then(|v| places::path_from_config(ctx, &v))
            {
                out.push(documents.join("DuckStation"));
            }
            out.extend(home.map(|h| h.join("Documents").join("DuckStation")));
        }
        Os::Linux => out.extend(places::standard_data_dirs(
            ctx,
            "duckstation",
            Some(FLATPAK_ID),
        )),
        Os::MacOs => {
            if let Some(home) = home {
                out.push(
                    home.join("Library")
                        .join("Application Support")
                        .join("DuckStation"),
                );
                out.push(home.join(".config").join("duckstation"));
            }
        }
    }
    places::existing(out)
}

/// A path from the settings: a full path as it is, else relative to
/// `base`. `None` when empty.
fn setting_path(ctx: &EmuContext, base: &Path, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let path = places::path_from_config(ctx, value)
        .unwrap_or_else(|| places::join_rel(base, &value.replace('\\', "/")));
    notes::named_in_settings(&path);
    Some(path)
}

/// The card files, each card folder by name, and the slot cards kept
/// elsewhere.
fn card_files(exe_dir: Option<&Path>, ctx: &EmuContext) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut folders = Vec::new();
    let mut slots = Vec::new();
    for root in data_roots(exe_dir, ctx) {
        let ini = Ini::read(&root.join(SETTINGS));
        let default = root.join(DEFAULT_CARD_FOLDER);
        let custom = ini
            .as_ref()
            .and_then(|ini| ini.get("MemoryCards", "Directory"))
            .and_then(|v| setting_path(ctx, &root, v));
        let folder = custom.clone().unwrap_or_else(|| default.clone());
        if let Some(ini) = &ini {
            slots.extend(
                CARD_KEYS
                    .iter()
                    .filter_map(|key| ini.get("MemoryCards", key))
                    .filter_map(|v| setting_path(ctx, &folder, v)),
            );
        }
        folders.extend(custom);
        folders.push(default);
    }
    let files = places::existing(folders)
        .iter()
        .flat_map(|folder| saves::files_with_extensions(folder, &CARD_EXTENSIONS))
        .collect();
    slots.retain(|path| {
        path.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(CARD_EXTENSIONS[0]))
    });
    (files, slots)
}

/// The game and the slot of a card made by `DuckStation` for one game:
/// `Tekken 3 (USA)_2` is slot 2 of `Tekken 3 (USA)`.
fn game_and_slot(card: &str) -> Option<(&str, u8)> {
    let (game, slot) = card.rsplit_once('_')?;
    let slot = match slot.as_bytes() {
        [digit @ b'1'..=b'8'] => digit - b'0',
        _ => return None,
    };
    (!game.is_empty() && !game.eq_ignore_ascii_case(SHARED_CARD)).then_some((game, slot))
}

/// The cards of one game with their slots; no game: a card of its own.
type GameCards = (Option<String>, Vec<(u8, EmulatorGame)>);

/// Puts the cards of one game together, in the place of the first one
/// listed: the lowest slot gives the id and the name, as when it was alone.
fn join_cards(cards: Vec<EmulatorGame>) -> Vec<EmulatorGame> {
    let mut out: Vec<GameCards> = Vec::new();
    for card in cards {
        let (game, slot) = match game_and_slot(&card.title_id) {
            Some((game, slot)) => (Some(game.to_owned()), slot),
            None => (None, 0),
        };
        match out
            .iter_mut()
            .find(|(known, _)| game.is_some() && *known == game)
        {
            Some((_, cards)) => cards.push((slot, card)),
            None => out.push((game, vec![(slot, card)])),
        }
    }
    out.into_iter()
        .filter_map(|(_, mut cards)| {
            cards.sort_by_key(|(slot, _)| *slot);
            let mut cards = cards.into_iter().map(|(_, card)| card);
            let mut first = cards.next()?;
            for card in cards {
                first.extra_folders.push(card.save_folder);
                first.extra_folders.extend(card.extra_folders);
            }
            Some(first)
        })
        .collect()
}

impl EmulatorAdapter for DuckStation {
    fn key(&self) -> &'static str {
        "duckstation"
    }

    fn display_name(&self) -> &'static str {
        "DuckStation"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let (in_folders, slots) = card_files(exe_dir, ctx);
        let scan = rom_saves::games(
            self.key(),
            in_folders.iter().cloned().chain(slots),
            names::sanitize_display_name,
        );
        let EmulatorScan::Games(mut games) = scan else {
            return scan;
        };
        // The cards kept elsewhere have a name the user chose: it says
        // nothing about their game.
        let elsewhere = games.split_off(
            games
                .iter()
                .position(|game| !in_folders.contains(&game.save_folder))
                .unwrap_or(games.len()),
        );
        let mut games = join_cards(games);
        games.extend(elsewhere);
        EmulatorScan::Games(games)
    }
}

#[cfg(test)]
mod tests {
    use ss_sources::py::Environ;

    use super::*;

    /// The card folder and a slot card of `settings.ini` next to the
    /// executable (portable on every system), under the rules of `ctx`.
    fn card_folder_and_slot_cards(ctx: &EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe_dir = tmp.path().join("duckstation");
        let cards = tmp.path().join("PS1 cards");
        let other = tmp.path().join("other");
        std::fs::create_dir_all(&cards).expect("mkdir");
        std::fs::create_dir_all(&other).expect("mkdir");
        std::fs::create_dir_all(&exe_dir).expect("mkdir");
        std::fs::write(
            exe_dir.join(SETTINGS),
            format!(
                "[MemoryCards]\nCard1Type = Shared\nDirectory = {}\nCard2Path = {}\n",
                cards.display(),
                other.join("Slot 2.mcd").display()
            ),
        )
        .expect("write");
        std::fs::write(cards.join("Final Fantasy VII (USA)_1.mcd"), b"").expect("write");
        std::fs::write(other.join("Slot 2.mcd"), b"").expect("write");
        let EmulatorScan::Games(games) = DUCKSTATION.find(Some(&exe_dir), ctx) else {
            panic!("games");
        };
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(names, ["Final Fantasy VII", "Slot 2"]);
    }

    fn listed(files: &[&str]) -> Vec<(String, String, Vec<String>)> {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(tmp.path().join("portable.txt"), b"").expect("write");
        let cards = tmp.path().join("memcards");
        std::fs::create_dir_all(&cards).expect("mkdir");
        for file in files {
            std::fs::write(cards.join(file), b"").expect("write");
        }
        let ctx = EmuContext {
            os: Os::HOST,
            environ: Environ::from_pairs([("HOME", ""), ("USERPROFILE", "")]),
        };
        let EmulatorScan::Games(games) = DUCKSTATION.find(Some(tmp.path()), &ctx) else {
            panic!("games");
        };
        games
            .iter()
            .map(|game| {
                let files = game
                    .folders()
                    .map(|file| {
                        let name = file.file_name().expect("name");
                        name.to_string_lossy().into_owned()
                    })
                    .collect();
                (game.id(), game.display_name(), files)
            })
            .collect()
    }

    #[test]
    fn differs_from_3x_the_cards_of_one_game_are_one_game() {
        // 3.x listed `_1` and `_2` as two games. With the region in the
        // name both were called the same, so the second card could never
        // be backed up.
        assert_eq!(
            listed(&[
                "Tekken 3 (USA)_1.mcd",
                "Tekken 3 (USA)_2.mcd",
                "Vib_Ribbon_2.mcd"
            ]),
            [
                (
                    "Tekken 3 (USA)_1".to_owned(),
                    "Tekken 3".to_owned(),
                    vec![
                        "Tekken 3 (USA)_1.mcd".to_owned(),
                        "Tekken 3 (USA)_2.mcd".to_owned()
                    ]
                ),
                (
                    "Vib_Ribbon_2".to_owned(),
                    "Vib Ribbon 2".to_owned(),
                    vec!["Vib_Ribbon_2.mcd".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn shared_cards_and_other_games_are_not_joined() {
        let files = [
            "Gran Turismo 2.mcd",
            "Gran Turismo_1.mcd",
            "Gran Turismo_9.mcd",
            "Tekken 3 (Europe)_1.mcd",
            "Tekken 3 (USA)_2.mcd",
            "shared_card_1.mcd",
            "shared_card_2.mcd",
        ];
        let games = listed(&files);
        assert_eq!(games.len(), files.len(), "{games:?}");
        assert!(games.iter().all(|(_, _, cards)| cards.len() == 1));
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn card_folder_and_slot_cards_from_the_settings() {
        card_folder_and_slot_cards(&EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([("USERPROFILE", "")]),
        });
    }

    #[test]
    fn linux_card_folder_and_slot_cards_from_the_settings() {
        card_folder_and_slot_cards(&EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", "")]),
        });
    }
}
