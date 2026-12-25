//! PCSX2 (PS2).
//!
//! PCSX2 keeps every save of every game in memory card files (`.ps2`, 8 MB
//! each). A game in the list is one save folder on one card; its profile
//! backs up only that folder (`EmulatorSave::Pcsx2Memcard`, the
//! `ss-engine` card handler), never the whole card.
//!
//! Where the cards are, as PCSX2 decides (`pcsx2/Pcsx2Config.cpp`
//! `EmuFolders`):
//! - the data folder: the executable's folder when `portable.ini` or
//!   `portable.txt` is next to it; else Windows `Documents\PCSX2` (the
//!   real `Documents`, which may be moved, then `~\Documents`), Linux
//!   `$XDG_CONFIG_HOME/PCSX2` (default `~/.config/PCSX2`, also the Flatpak
//!   `net.pcsx2.PCSX2`), macOS `~/Library/Application Support/PCSX2`;
//! - the card folder: `inis/PCSX2.ini` (PCSX2 1.7 and later) `[Folders]
//!   MemoryCards`, default `memcards` (relative to the data folder); PCSX2
//!   1.6 wrote `inis/PCSX2_ui.ini`, `[Folders] MemoryCards` used when
//!   `UseDefaultMemoryCards` is `disabled`; the default `memcards` is
//!   looked at too (cards left there before the setting changed);
//! - the cards in the slots, `[MemoryCards] Slot1_Filename` and
//!   `Slot2_Filename` (relative to the card folder, or a full path).
//!
//! Every `.ps2` file of every card folder is listed (3.x too), plus the
//! slot cards kept elsewhere, and the cards of a dropped folder (3.x: a
//! dropped `memcards` folder). Folder memory cards (a folder named
//! `Mcd001.ps2`) cannot be read and are left out.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_model::EmulatorSave;
use ss_ps2mc::MemoryCard;
use ss_sources::py::Os;

use crate::toolbox::ini::Ini;
use crate::toolbox::{notes, places, saves, win_registry};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The PCSX2 adapter of the registry.
pub struct Pcsx2;

pub static PCSX2: Pcsx2 = Pcsx2;

/// Flathub id of PCSX2.
const FLATPAK_ID: &str = "net.pcsx2.PCSX2";
/// Files next to the executable that make PCSX2 portable.
const PORTABLE_MARKERS: [&str; 2] = ["portable.ini", "portable.txt"];
/// The name of the data folder.
const DATA_NAME: &str = "PCSX2";
/// Memory card files.
const CARD_EXTENSIONS: [&str; 1] = ["ps2"];
/// The card folder when the settings name none.
const DEFAULT_CARD_FOLDER: &str = "memcards";
/// The settings of PCSX2 1.7 and later (Qt), in `inis/`.
const QT_SETTINGS: &str = "PCSX2.ini";
/// The settings of PCSX2 1.6 and older (wxWidgets), in `inis/`.
const WX_SETTINGS: &str = "PCSX2_ui.ini";
/// The cards in the two console slots.
const SLOT_KEYS: [&str; 2] = ["Slot1_Filename", "Slot2_Filename"];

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
            if let Some(documents) = win_registry::get(ctx, win_registry::DOCUMENTS)
                .and_then(|v| places::path_from_config(ctx, &v))
            {
                out.push(documents.join(DATA_NAME));
            }
            out.extend(home.map(|h| h.join("Documents").join(DATA_NAME)));
        }
        Os::Linux => {
            out.extend(places::xdg_config_home(ctx).map(|c| c.join(DATA_NAME)));
            out.extend(home.map(|h| {
                h.join(".var")
                    .join("app")
                    .join(FLATPAK_ID)
                    .join("config")
                    .join(DATA_NAME)
            }));
        }
        Os::MacOs => {
            out.extend(home.map(|h| {
                h.join("Library")
                    .join("Application Support")
                    .join(DATA_NAME)
            }));
        }
    }
    places::existing(out)
}

/// A path from the settings: a full path as it is, else relative to
/// `base` (PCSX2 `Path::Combine`). `None` when empty.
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

/// The card folder of a data folder (the one of the settings, then the
/// default `memcards`: cards left there by an older setting are still
/// listed, 3.x looked only there) and the slot cards its settings name.
fn card_places(root: &Path, ctx: &EmuContext) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let inis = root.join("inis");
    let (folder, ini) = if let Some(ini) = Ini::read(&inis.join(QT_SETTINGS)) {
        let folder = ini
            .get("Folders", "MemoryCards")
            .and_then(|v| setting_path(ctx, root, v));
        (folder, Some(ini))
    } else if let Some(ini) = Ini::read(&inis.join(WX_SETTINGS)) {
        let custom = ini
            .get("Folders", "UseDefaultMemoryCards")
            .is_some_and(|v| v.eq_ignore_ascii_case("disabled"));
        let folder = ini
            .get("Folders", "MemoryCards")
            .filter(|_| custom)
            .and_then(|v| setting_path(ctx, root, v));
        (folder, Some(ini))
    } else {
        (None, None)
    };
    let default = root.join(DEFAULT_CARD_FOLDER);
    let slot_base = folder.clone().unwrap_or_else(|| default.clone());
    let slots = ini.map_or_default(|ini| {
        SLOT_KEYS
            .iter()
            .filter_map(|key| ini.get("MemoryCards", key))
            .filter_map(|v| setting_path(ctx, &slot_base, v))
            .collect()
    });
    (folder.into_iter().chain([default]).collect(), slots)
}

/// The memory card files, each once, with the label of their saves: the
/// cards of the dropped folder, then of each card folder (by name), then
/// the slot cards kept elsewhere. The label is the file name
/// (`Mcd001.ps2`); a name already used by an earlier card gets its folder
/// too (`Mcd001.ps2 (memcards)`), so the two cards stay apart.
fn card_files(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<(PathBuf, String)> {
    let mut folders: Vec<PathBuf> = exe_dir.map(Path::to_path_buf).into_iter().collect();
    let mut slots = Vec::new();
    for root in data_roots(exe_dir, ctx) {
        let (root_folders, root_slots) = card_places(&root, ctx);
        folders.extend(root_folders);
        slots.extend(root_slots);
    }
    let mut files: Vec<PathBuf> = places::existing(folders)
        .iter()
        .flat_map(|folder| saves::files_with_extensions(folder, &CARD_EXTENSIONS))
        .collect();
    files.extend(slots.into_iter().filter(|path| {
        path.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(CARD_EXTENSIONS[0]))
    }));
    let mut seen_paths = HashSet::new();
    let mut labels = HashSet::new();
    let mut out = Vec::new();
    for path in files {
        if !seen_paths.insert(places::same_folder_key(&path)) {
            notes::left_out(&path, notes::SAME_FOLDER);
            continue;
        }
        let name = file_name(&path);
        let label = if labels.contains(&name.to_lowercase()) {
            let folder = path.parent().map_or_else(String::new, file_name);
            format!("{name} ({folder})")
        } else {
            name
        };
        labels.insert(label.to_lowercase());
        out.push((path, label));
    }
    out
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The save folders of one card. A file that is not a readable card gives
/// none (3.x skipped it too).
fn card_games(card: &Path, label: &str) -> Vec<EmulatorGame> {
    let Ok(image) = std::fs::read(card) else {
        notes::left_out(card, notes::NOT_READABLE);
        return Vec::new();
    };
    let Ok(folders) = MemoryCard::open(image).and_then(|mc| mc.save_folders()) else {
        notes::left_out(card, "it is not a readable memory card");
        return Vec::new();
    };
    folders
        .into_iter()
        .map(|folder| EmulatorGame {
            emulator: PCSX2.key(),
            game_name: folder.display_name(),
            title_id: folder.name,
            folder_label: label.to_owned(),
            label_in_name: false,
            save_folder: card.to_path_buf(),
            extra_folders: Vec::new(),
        })
        .collect()
}

impl EmulatorAdapter for Pcsx2 {
    fn key(&self) -> &'static str {
        "pcsx2"
    }

    fn display_name(&self) -> &'static str {
        "PCSX2"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(
            card_files(exe_dir, ctx)
                .iter()
                .flat_map(|(card, label)| card_games(card, label))
                .collect(),
        )
    }

    /// One save folder (`title_id`) of the card (the first path).
    fn save(&self, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
        let card = paths.into_iter().next()?;
        // 3.x listed folders as `NAME/`; the card handler wants the name.
        let save_dir = title_id.trim_end_matches('/');
        (!save_dir.is_empty()).then(|| EmulatorSave::Pcsx2Memcard {
            card,
            save_dir: save_dir.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use ss_sources::py::Environ;

    use super::*;

    fn windows(root: &Path) -> EmuContext {
        let home = root.join("home");
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([("USERPROFILE", home.to_str().expect("utf-8"))]),
        }
    }

    /// Linux rules: the data folder is given to `card_places`, so only the
    /// paths of the settings follow the system.
    fn linux(root: &Path) -> EmuContext {
        let home = root.join("home");
        EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn card_folder_and_slots_from_the_settings() {
        card_folder_and_slots(windows);
    }

    #[test]
    fn linux_card_folder_and_slots_from_the_settings() {
        card_folder_and_slots(linux);
    }

    fn card_folder_and_slots(system: fn(&Path) -> EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = system(tmp.path());
        let root = tmp.path().join("pcsx2");
        let elsewhere = tmp.path().join("cards");
        write(
            &root.join("inis").join(QT_SETTINGS),
            &format!(
                "[Folders]\nMemoryCards = ../my cards\n\n[MemoryCards]\nSlot1_Enable = true\n\
                 Slot1_Filename = Mcd001.ps2\nSlot2_Filename = {}\n",
                elsewhere.join("Other.ps2").display()
            ),
        );
        let (folders, slots) = card_places(&root, &ctx);
        let folder = root.join("..").join("my cards");
        assert_eq!(folders, [folder.clone(), root.join(DEFAULT_CARD_FOLDER)]);
        assert_eq!(
            slots,
            [folder.join("Mcd001.ps2"), elsewhere.join("Other.ps2")]
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn old_pcsx2_uses_its_folder_only_when_not_default() {
        old_pcsx2_folder(windows);
    }

    #[test]
    fn linux_old_pcsx2_uses_its_folder_only_when_not_default() {
        old_pcsx2_folder(linux);
    }

    fn old_pcsx2_folder(system: fn(&Path) -> EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = system(tmp.path());
        let root = tmp.path().join("pcsx2");
        let custom = tmp.path().join("old cards");
        let settings = |default: &str| {
            format!(
                "[Folders]\nUseDefaultMemoryCards={default}\nMemoryCards={}\n",
                custom.display()
            )
        };
        write(&root.join("inis").join(WX_SETTINGS), &settings("enabled"));
        assert_eq!(card_places(&root, &ctx).0, [root.join(DEFAULT_CARD_FOLDER)]);
        write(&root.join("inis").join(WX_SETTINGS), &settings("disabled"));
        assert_eq!(
            card_places(&root, &ctx).0,
            [custom, root.join(DEFAULT_CARD_FOLDER)]
        );
    }

    #[test]
    fn profile_save_is_one_folder_of_the_card() {
        let card = PathBuf::from("Mcd001.ps2");
        assert_eq!(
            PCSX2.save("BASLUS-20001SAVE/", vec![card.clone()]),
            Some(EmulatorSave::Pcsx2Memcard {
                card,
                save_dir: "BASLUS-20001SAVE".into()
            })
        );
        assert_eq!(PCSX2.save("/", vec![PathBuf::from("a.ps2")]), None);
        assert_eq!(PCSX2.save("A", Vec::new()), None);
    }
}
