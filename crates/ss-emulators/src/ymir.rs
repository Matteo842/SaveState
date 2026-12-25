//! Ymir (Sega Saturn).
//!
//! Ymir keeps every save of every game in backup RAM images: the memory
//! inside the console (`bup-int.bin`, 32 KiB) and the backup RAM
//! cartridges (`bup-ext-<size>M.bin`). A game in the list is one save on
//! one image; its profile backs up only that save
//! (`EmulatorSave::YmirBup`, the `ss-engine` handler built on
//! `ss-saturn-bup`), never the whole image.
//!
//! What Ymir itself does (github.com/StrikerX3/Ymir, `main` 96a86c1 of
//! 2026-12-19, read on 2026-12-20):
//! - **Profile folder** (`apps/ymir-sdl3/src/app/app.cpp`, `profile.cpp`):
//!   the current folder, then the executable's folder, when it holds the
//!   settings file `Ymir.toml` (portable); else the user folder
//!   `SDL_GetPrefPath("StrikerX3", "Ymir")`: Windows
//!   `%APPDATA%\StrikerX3\Ymir`, Linux `$XDG_DATA_HOME/StrikerX3/Ymir`
//!   (default `~/.local/share`; the Flatpak `io.github.strikerx3.ymir`
//!   always uses it, inside `~/.var/app/<id>/data`), macOS
//!   `~/Library/Application Support/StrikerX3/Ymir`. The `-p` option of a
//!   shortcut can name any folder: not known here.
//! - **Sub-folders** (`profile.hpp`): `backup/` (backup memory),
//!   `backup/exported/` (saves exported one by one), `state/` (persistent
//!   state). `Ymir.toml` `[General.PathOverrides]` `BackupMemory`,
//!   `ExportedBackups` and `PersistentState` move them (Settings >
//!   General).
//! - **Images** (`shared_context.cpp`, `events/emu_event_factory.cpp`,
//!   `settings.cpp`): the internal one is `[System]
//!   InternalBackupRAMImagePath`, default `state/bup-int.bin`; with
//!   "Create internal backup memory images per game"
//!   (`InternalBackupRAMPerGame`) one per game,
//!   `backup/games/bup-int-<title> [<product number>].bin`. The cartridge
//!   is `[Cartridge.BackupRAM] ImagePath`, default
//!   `state/bup-ext-<4|8|16|32>M.bin`; games that want a cartridge get
//!   `backup/games/bup-ext-32M-<game>.bin`. Relative setting paths are
//!   relative to the state folder. Images may be "interleaved" (other
//!   emulators' format, read by Ymir).
//! - **Exported saves** (`ui/views/backup_memory_view.cpp`):
//!   `<save name>_<YYYYMMDD>_<HHMM>.bup` (or `.ymbup`) in the exported
//!   folder.
//!
//! Every image found in the profile folder, its `state`, `backup` and
//! `backup/games` folders (and the folders the settings name) is listed:
//! an image of an older setting keeps its saves. A file is an image when it
//! is `.bin` or `.sav` with a backup RAM size and the Saturn format (so
//! BIOS and disc images next to the executable are skipped without being
//! read). Names: [`game_name`], as 3.x.
//!
//! Then what 3.x listed too, as plain files: the exported saves (one entry
//! per folder) and save files of other Saturn emulators left in those
//! folders (`.bcr`, `.bkr`, `.srm`, `.smpc`, `.ram`, one entry per name).
//! Kept from 3.x: the executable's folder is always looked at (3.x did not
//! need `Ymir.toml`), Linux `~/.local/share/Ymir` and
//! `$XDG_DATA_HOME/Ymir`, and a dropped Linux `.desktop` file
//! (its `Exec` program's folder).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_model::EmulatorSave;
use ss_saturn_bup::{BackupRam, Capacity, SaveFile, SaveHeader};
use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves, toml};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The Ymir adapter of the registry.
pub struct Ymir;

pub static YMIR: Ymir = Ymir;

/// `SDL_GetPrefPath` organization and application.
const ORGANIZATION: &str = "StrikerX3";
const APP: &str = "Ymir";
/// Flathub id of Ymir.
const FLATPAK_ID: &str = "io.github.strikerx3.ymir";
/// The settings file in the profile folder.
const SETTINGS_FILE: &str = "Ymir.toml";
/// The internal backup RAM image.
const INTERNAL_IMAGE: &str = "bup-int.bin";
/// Backup RAM images (Ymir writes `.bin`; 3.x also took `.sav`).
const IMAGE_EXTENSIONS: [&str; 2] = ["bin", "sav"];
/// Saves exported one by one.
const EXPORT_EXTENSIONS: [&str; 2] = ["bup", "ymbup"];
/// Save files of other Saturn emulators (SSF, Mednafen, ...) that 3.x
/// listed when they were in Ymir's folders.
const OTHER_EXTENSIONS: [&str; 5] = ["bcr", "bkr", "srm", "smpc", "ram"];

/// The 3.x `SATURN_GAME_NAMES` table (save name without its trailing
/// number → game), without its two catch-all entries `SEGA` → `Sega Game`
/// and `VIRTUA` → `Virtua Game` (see [`game_name`]).
const GAME_NAMES: [(&str, &str); 29] = [
    ("SEGARALLY", "Sega Rally Championship"),
    ("SONIC_R", "Sonic R"),
    ("NIGHTS", "NiGHTS into Dreams"),
    ("PANZER", "Panzer Dragoon"),
    ("PANZERSAGA", "Panzer Dragoon Saga"),
    ("VF2", "Virtua Fighter 2"),
    ("DAYTONA", "Daytona USA"),
    ("SAKURA", "Sakura Taisen"),
    ("GRANDIA", "Grandia"),
    ("SHINING", "Shining Force III"),
    ("DRAGONFORCE", "Dragon Force"),
    ("GUARDIAN", "Guardian Heroes"),
    ("RADIANT", "Radiant Silvergun"),
    ("DIEHARD", "Die Hard Arcade"),
    ("HOUSEDEAD", "House of the Dead"),
    ("VIRTUACOP", "Virtua Cop"),
    ("BURNINGR", "Burning Rangers"),
    ("CLOCKWORK", "Clockwork Knight"),
    ("FIGHTERS", "Fighters Megamix"),
    ("LASTBRONX", "Last Bronx"),
    ("MARVEL", "Marvel Super Heroes"),
    ("XMEN", "X-Men vs Street Fighter"),
    ("STREETF", "Street Fighter"),
    ("DARKSTALK", "Darkstalkers"),
    ("SATBOMB", "Saturn Bomberman"),
    ("BOMBERMAN", "Bomberman"),
    ("DECATHLET", "Decathlete"),
    ("WINTER", "Winter Heat"),
    ("STEEP", "Steep Slope Sliders"),
];

/// The folders of one Ymir profile.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Profile {
    root: PathBuf,
    state: PathBuf,
    backup: PathBuf,
    exported: PathBuf,
    /// The images the settings name (internal, cartridge), when set.
    configured: Vec<PathBuf>,
}

/// The profile folders that exist, each real folder once, best first.
fn profile_roots(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir {
        out.push(dir.to_path_buf());
        out.extend(desktop_program_dirs(dir));
    }
    let home = places::home(ctx);
    let pref = |base: PathBuf| base.join(ORGANIZATION).join(APP);
    match ctx.os {
        Os::Windows => {
            if let Some(appdata) = ctx.environ.get_non_empty("APPDATA") {
                out.push(pref(PathBuf::from(appdata)));
            }
        }
        Os::Linux => {
            let standard = home.as_ref().map(|h| h.join(".local").join("share"));
            let data = places::xdg_data_home(ctx);
            out.extend(data.clone().map(pref));
            out.extend(standard.clone().map(pref));
            out.extend(
                home.as_ref()
                    .map(|h| pref(h.join(".var").join("app").join(FLATPAK_ID).join("data"))),
            );
            // 3.x also looked without the organization folder.
            out.extend(standard.map(|s| s.join(APP)));
            out.extend(data.map(|d| d.join(APP)));
        }
        Os::MacOs => {
            out.extend(home.map(|h| pref(h.join("Library").join("Application Support"))));
        }
    }
    places::existing(out)
}

/// The folders of the programs that the Linux `.desktop` files of Ymir in
/// `dir` start (3.x `_parse_desktop_file`): a dropped `.desktop` file
/// gives its folder here, not the program's.
fn desktop_program_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().to_lowercase());
            name.ends_with(".desktop") && name.contains("ymir")
        })
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .filter_map(|text| desktop_exec(&text))
        .filter(|program| program.is_file())
        .filter_map(|program| program.parent().map(Path::to_path_buf))
        .collect()
}

/// The program of the first `Exec=` line of a `.desktop` file: the quoted
/// path, else the first word, without field codes (`%f`, `%U`, ...).
fn desktop_exec(text: &str) -> Option<PathBuf> {
    let line = text
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("Exec="))?
        .trim();
    let program = if let Some(rest) = line.strip_prefix('"') {
        rest.split_once('"').map_or(rest, |(path, _)| path)
    } else {
        line.split_whitespace().next().unwrap_or_default()
    };
    let mut out = String::new();
    let mut chars = program.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' && chars.peek().is_some_and(|n| "fFuUdDnNickvm".contains(*n)) {
            chars.next();
        } else {
            out.push(c);
        }
    }
    let out = out.trim();
    (!out.is_empty()).then(|| PathBuf::from(out))
}

/// A path from `Ymir.toml`: a full path as it is, else relative to
/// `base`. `None` when empty.
fn setting_path(ctx: &EmuContext, base: &Path, value: Option<String>) -> Option<PathBuf> {
    let value = value?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let path = places::path_from_config(ctx, value)
        .unwrap_or_else(|| places::join_rel(base, &value.replace('\\', "/")));
    notes::named_in_settings(&path);
    Some(path)
}

/// The folders and configured images of the profile in `root`.
fn profile(root: &Path, ctx: &EmuContext) -> Profile {
    let file = root.join(SETTINGS_FILE);
    let settings = std::fs::read_to_string(&file).unwrap_or_default();
    if !settings.is_empty() {
        notes::settings(&file);
    }
    let get = |table: &str, key: &str| toml::string(&settings, table, key);
    let folder = |key: &str, default: PathBuf| {
        setting_path(ctx, root, get("General.PathOverrides", key)).unwrap_or(default)
    };
    let backup = folder("BackupMemory", root.join("backup"));
    let state = folder("PersistentState", root.join("state"));
    let exported = folder("ExportedBackups", root.join("backup").join("exported"));
    let configured = [
        get("System", "InternalBackupRAMImagePath"),
        get("Cartridge.BackupRAM", "ImagePath"),
    ]
    .into_iter()
    .filter_map(|value| setting_path(ctx, &state, value))
    .collect();
    Profile {
        root: root.to_path_buf(),
        state,
        backup,
        exported,
        configured,
    }
}

/// The folders whose files are looked at, in order.
fn save_folders(profile: &Profile) -> Vec<PathBuf> {
    places::existing([
        profile.state.clone(),
        profile.backup.clone(),
        profile.backup.join("games"),
        profile.root.clone(),
    ])
}

/// True when the file has the size of a backup RAM image (plain or
/// interleaved), checked before reading it.
fn has_image_size(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(len) = usize::try_from(meta.len()) else {
        return false;
    };
    meta.is_file()
        && Capacity::ALL
            .iter()
            .any(|capacity| len == capacity.bytes() || len == 2 * capacity.bytes())
}

/// The backup RAM images of all profiles, each file once, with the label
/// of their saves: the configured images, the default internal image,
/// then every image of the save folders. The label is the file name
/// (`bup-int.bin`); a name already used by an earlier image is the whole
/// path instead, so the two stay apart.
fn images(profiles: &[Profile]) -> Vec<(PathBuf, BackupRam, String)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for profile in profiles {
        candidates.extend(profile.configured.iter().cloned());
        candidates.push(profile.state.join(INTERNAL_IMAGE));
        for folder in save_folders(profile) {
            candidates.extend(saves::files_with_extensions(&folder, &IMAGE_EXTENSIONS));
        }
    }
    let mut seen = HashSet::new();
    let mut labels = HashSet::new();
    let mut out = Vec::new();
    for path in candidates {
        if !has_image_size(&path) || !seen.insert(places::same_folder_key(&path)) {
            continue;
        }
        let Some(ram) = std::fs::read(&path)
            .ok()
            .and_then(|image| BackupRam::open(image).ok())
        else {
            notes::left_out(&path, "it is not a readable backup memory image");
            continue;
        };
        let mut label = file_name(&path);
        if labels.contains(&label.to_lowercase()) {
            label = path.display().to_string();
        }
        labels.insert(label.to_lowercase());
        out.push((path, ram, label));
    }
    out
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The shown name of a save (3.x `_format_saturn_game_name`): the save
/// name without its trailing number (`SEGARALLY_0` → `SEGARALLY`), looked
/// up in [`GAME_NAMES`] (the whole name, else the longest entry it starts
/// with: `SHINING_A` → `Shining Force III`), else made readable
/// (`SONIC_JAM` → `Sonic Jam`, words of one or two letters in capitals),
/// then cleaned as every game name. The comment 3.x added in brackets was
/// always cut by that cleaning, so it is not added.
///
/// Differs from 3.x: 3.x also took an entry found anywhere in the name,
/// or containing the name, and had two catch-all entries; that named
/// unrelated games wrong (`VIRTUAON_01` → `Virtua Game`, `SEGAAGES_GF` →
/// `Sega Game`, `DAY` → `Daytona USA`).
pub fn game_name(save_name: &str) -> String {
    let base = strip_number(save_name).trim();
    let upper = base.to_uppercase();
    let known = GAME_NAMES
        .iter()
        .find(|(key, _)| *key == upper)
        .or_else(|| {
            GAME_NAMES
                .iter()
                .filter(|(key, _)| upper.starts_with(key))
                .max_by_key(|(key, _)| key.len())
        });
    if let Some((_, name)) = known {
        return names::sanitize_display_name(name);
    }
    let words: Vec<String> = base
        .replace(['_', '-'], " ")
        .split_whitespace()
        .map(|word| {
            if word.chars().count() <= 2 {
                word.to_uppercase()
            } else {
                capitalize(word)
            }
        })
        .collect();
    names::sanitize_display_name(&words.join(" "))
}

/// The name without one trailing `_<digits>` or `-<digits>` (3.x regex
/// `[_\-]\d+$`).
fn strip_number(name: &str) -> &str {
    let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if digits.len() < name.len()
        && let Some(base) = digits.strip_suffix(['_', '-'])
    {
        return base;
    }
    name
}

/// Python `str.capitalize`: the first letter in capitals, the rest small.
fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

/// The saves of every image. Saves of different games that would get the
/// same name get their save name too (`Sakura Taisen (SAKURA_02)`), so
/// each can become a profile (3.x skipped all but the first).
fn image_games(images: &[(PathBuf, BackupRam, String)]) -> Vec<EmulatorGame> {
    let mut games: Vec<EmulatorGame> = images
        .iter()
        .flat_map(|(path, ram, label)| {
            ram.saves().iter().map(move |save| {
                let save_name = save.name();
                EmulatorGame {
                    emulator: YMIR.key(),
                    game_name: game_name(&save_name),
                    title_id: save_name,
                    folder_label: label.clone(),
                    label_in_name: false,
                    save_folder: path.clone(),
                    extra_folders: Vec::new(),
                }
            })
        })
        .collect();
    let clashing: HashSet<String> = games
        .iter()
        .filter(|game| {
            games.iter().any(|other| {
                other.game_name.to_lowercase() == game.game_name.to_lowercase()
                    && other.title_id != game.title_id
            })
        })
        .map(|game| game.title_id.clone())
        .collect();
    for game in &mut games {
        if clashing.contains(&game.title_id) {
            game.game_name = format!("{} ({})", game.game_name, game.title_id);
        }
    }
    games
}

/// The exported saves: one entry per exported folder (the folder, so
/// later exports are backed up too), and one per save folder for `.bup` /
/// `.ymbup` files left there (those files). Named after the saves
/// (3.x: after the first one, `SEGARALLY (Exported)`).
fn exported_games(profiles: &[Profile]) -> Vec<EmulatorGame> {
    let mut entries: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    let mut seen = HashSet::new();
    for profile in profiles {
        let folders = save_folders(profile);
        let mut exported: Vec<PathBuf> = vec![profile.exported.clone()];
        exported.extend(folders.iter().map(|f| f.join("exported")));
        for folder in places::existing(exported) {
            if !seen.insert(places::same_folder_key(&folder)) {
                continue;
            }
            let files = saves::files_with_extensions(&folder, &EXPORT_EXTENSIONS);
            if !files.is_empty() {
                entries.push((folder.clone(), vec![folder]));
            }
        }
        for folder in folders {
            let files = saves::files_with_extensions(&folder, &EXPORT_EXTENSIONS);
            if !files.is_empty() && seen.insert(places::same_folder_key(&folder)) {
                entries.push((folder, files));
            }
        }
    }
    entries
        .into_iter()
        .map(|(folder, paths)| {
            let files = if paths.len() == 1 && paths[0].is_dir() {
                saves::files_with_extensions(&paths[0], &EXPORT_EXTENSIONS)
            } else {
                paths.clone()
            };
            let mut saves_named: Vec<String> = Vec::new();
            for file in &files {
                let name = exported_save_name(file);
                if !saves_named.contains(&name) {
                    saves_named.push(name);
                }
            }
            let shown = match saves_named.as_slice() {
                [one] => one.clone(),
                [a, b] => format!("{a}, {b}"),
                [a, b, c] => format!("{a}, {b}, {c}"),
                [a, b, c, ..] => format!("{a}, {b}, {c}, ..."),
                [] => String::new(),
            };
            let mut paths = paths.into_iter();
            EmulatorGame {
                emulator: YMIR.key(),
                title_id: format!("ymir_exported_{}", id_part(&file_name(&folder))),
                game_name: format!("{shown} (Exported)"),
                folder_label: String::new(),
                label_in_name: false,
                save_folder: paths.next().unwrap_or_default(),
                extra_folders: paths.collect(),
            }
        })
        .collect()
}

/// The save name of an exported file, cleaned (3.x: the file name without
/// the date and time Ymir adds, `SEGARALLY_0_20261220_1030`).
fn exported_save_name(file: &Path) -> String {
    let stem = file
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let parts: Vec<&str> = stem.rsplitn(3, '_').collect();
    let name = if parts.len() == 3 { parts[2] } else { &stem };
    names::sanitize_display_name(name)
}

/// 3.x profile id part: lower case, every other character than letters,
/// digits and `_` turned into `_`.
fn id_part(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Save files of other Saturn emulators in the save folders, one entry
/// per file name (3.x).
fn other_games(profiles: &[Profile]) -> Vec<EmulatorGame> {
    let files = profiles
        .iter()
        .flat_map(save_folders)
        .flat_map(|folder| saves::files_with_extensions(&folder, &OTHER_EXTENSIONS));
    saves::group_by_stem(files)
        .into_iter()
        .map(|(stem, files)| {
            let mut files = files.into_iter();
            EmulatorGame {
                emulator: YMIR.key(),
                title_id: format!("ymir_saturn_{}", id_part(&stem)),
                game_name: names::sanitize_display_name(&stem),
                folder_label: String::new(),
                label_in_name: false,
                save_folder: files.next().unwrap_or_default(),
                extra_folders: files.collect(),
            }
        })
        .collect()
}

/// True when `path` is a backup RAM image by its extension (`.bin`,
/// `.sav`): the entries of [`image_games`]. Exported and other saves are
/// never such files.
fn is_image_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

impl EmulatorAdapter for Ymir {
    fn key(&self) -> &'static str {
        "ymir"
    }

    fn display_name(&self) -> &'static str {
        "Ymir"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let profiles: Vec<Profile> = profile_roots(exe_dir, ctx)
            .iter()
            .map(|root| profile(root, ctx))
            .collect();
        let mut games = image_games(&images(&profiles));
        games.extend(exported_games(&profiles));
        games.extend(other_games(&profiles));
        EmulatorScan::Games(games)
    }

    /// One save (`title_id`, the 3.x `saturn_save_id`) of the backup RAM
    /// image (the only path); the exported and other saves are plain
    /// files.
    fn save(&self, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
        if let [image] = paths.as_slice()
            && is_image_path(image)
        {
            return (!title_id.is_empty()).then(|| EmulatorSave::YmirBup {
                backup_ram: image.clone(),
                save_id: title_id.to_owned(),
            });
        }
        Some(EmulatorSave::Plain {
            emulator: ss_model::EmulatorKey::new(self.key()),
            paths,
        })
    }
}

/// A synthetic backup RAM image for tests and fixtures: `capacity` is
/// `int`, `4M`, `8M`, `16M` or `32M`; each save is `(name, comment, data
/// size)`, with data made from its name. `None` for another capacity or
/// saves that do not fit.
#[doc(hidden)]
pub fn ram_bytes(
    capacity: &str,
    interleaved: bool,
    saves: &[(&str, &str, usize)],
) -> Option<Vec<u8>> {
    let capacity = match capacity {
        "int" => Capacity::Internal,
        "4M" => Capacity::External4Mbit,
        "8M" => Capacity::External8Mbit,
        "16M" => Capacity::External16Mbit,
        "32M" => Capacity::External32Mbit,
        _ => return None,
    };
    let mut ram = BackupRam::formatted(capacity, interleaved);
    for (name, comment, size) in saves {
        ram.import(&save_file(name, comment, *size), false).ok()?;
    }
    Some(ram.into_image())
}

/// A synthetic save: header from `name` and `comment` (padded with NULs),
/// English, a fixed date, `size` bytes of data made from the name.
#[doc(hidden)]
pub fn save_file(name: &str, comment: &str, size: usize) -> SaveFile {
    let mut filename = [0; ss_saturn_bup::FILENAME_LEN];
    for (slot, byte) in filename.iter_mut().zip(name.bytes()) {
        *slot = byte;
    }
    let mut comment_bytes = [0; ss_saturn_bup::COMMENT_LEN];
    for (slot, byte) in comment_bytes.iter_mut().zip(comment.bytes()) {
        *slot = byte;
    }
    let seed: Vec<u8> = name.bytes().chain(comment.bytes()).collect();
    let data = (0..size)
        .map(|i| seed[i % seed.len().max(1)].wrapping_add(u8::try_from(i % 251).unwrap_or(0)))
        .collect();
    SaveFile {
        header: SaveHeader {
            filename,
            comment: comment_bytes,
            language: 1,
            // 2026-12-20 10:30 in minutes since 1980.
            date: 24_703_830,
        },
        data,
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
            environ: Environ::from_pairs([
                ("USERPROFILE", home.to_str().expect("utf-8")),
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
            ]),
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, bytes).expect("write");
    }

    fn ram(saves: &[(&str, &str, usize)]) -> Vec<u8> {
        ram_bytes("int", false, saves).expect("ram")
    }

    fn found(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<(String, String, PathBuf)> {
        let EmulatorScan::Games(games) = YMIR.find(exe_dir, ctx) else {
            panic!("games");
        };
        games
            .into_iter()
            .map(|g| (g.display_name(), g))
            .map(|(name, g)| (g.title_id, name, g.save_folder))
            .collect()
    }

    #[test]
    fn names_like_3x() {
        assert_eq!(game_name("SEGARALLY_0"), "Sega Rally Championship");
        assert_eq!(game_name("SONIC_R"), "Sonic R");
        assert_eq!(game_name("SONIC_JAM_01"), "Sonic Jam");
        assert_eq!(game_name("GD-2_SAVE"), "GD 2 Save");
        assert_eq!(game_name("NIGHTS-2"), "NiGHTS into Dreams");
        assert_eq!(game_name("SAKURA2"), "Sakura Taisen");
        assert_eq!(game_name("SHINING_A"), "Shining Force III");
        assert_eq!(game_name("PANZERSAGA1"), "Panzer Dragoon Saga");
        assert_eq!(game_name("XSEGARALLY"), "Xsegarally");
        assert_eq!(strip_number("A_1_2"), "A_1");
        assert_eq!(strip_number("_12"), "");
        assert_eq!(strip_number("123"), "123");
    }

    #[test]
    fn desktop_exec_lines() {
        assert_eq!(
            desktop_exec("[Desktop Entry]\nName=Ymir\nExec=/opt/ymir/ymir-sdl3 %f\n"),
            Some(PathBuf::from("/opt/ymir/ymir-sdl3"))
        );
        assert_eq!(
            desktop_exec("Exec=\"/opt/my ymir/ymir-sdl3\" %U\n"),
            Some(PathBuf::from("/opt/my ymir/ymir-sdl3"))
        );
        assert_eq!(desktop_exec("Name=Ymir\n"), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn settings_move_folders_and_images() {
        settings_move(windows);
    }

    #[test]
    fn linux_settings_move_folders_and_images() {
        settings_move(|root| EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", root.join("home").to_str().expect("utf-8"))]),
        });
    }

    /// `Ymir.toml` of a profile folder moving its folders and images, under
    /// the rules of `system`.
    fn settings_move(system: fn(&Path) -> EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = system(tmp.path());
        let root = tmp.path().join("ymir");
        let elsewhere = tmp.path().join("saturn");
        write(
            &root.join(SETTINGS_FILE),
            format!(
                "[General.PathOverrides]\nBackupMemory = '{}'\nPersistentState = ''\n\n\
                 [System]\nInternalBackupRAMImagePath = 'mine.bin'\n\n\
                 [Cartridge.BackupRAM]\nImagePath = '{}'\n",
                elsewhere.join("backup").display(),
                elsewhere.join("cart.bin").display()
            )
            .as_bytes(),
        );
        let profile = profile(&root, &ctx);
        assert_eq!(profile.backup, elsewhere.join("backup"));
        assert_eq!(profile.state, root.join("state"));
        assert_eq!(profile.exported, root.join("backup").join("exported"));
        assert_eq!(
            profile.configured,
            [
                root.join("state").join("mine.bin"),
                elsewhere.join("cart.bin")
            ]
        );
    }

    #[test]
    fn every_image_once_with_its_label() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe = tmp.path().join("emus").join("ymir");
        let appdata = tmp.path().join("appdata").join(ORGANIZATION).join(APP);
        write(&exe.join("ymir-sdl3.exe"), b"");
        write(&exe.join(SETTINGS_FILE), b"");
        write(
            &exe.join("state").join(INTERNAL_IMAGE),
            &ram(&[("SEGARALLY_0", "RECORDS", 100)]),
        );
        write(
            &appdata.join("state").join(INTERNAL_IMAGE),
            &ram(&[("NIGHTS_1", "DREAM", 70)]),
        );
        write(
            &exe.join("backup")
                .join("games")
                .join("bup-int-Grandia [T-4507G].bin"),
            &ram(&[("GRANDIA_01", "", 900)]),
        );
        // Not images: a BIOS-sized file without the format, a state file.
        write(&exe.join("state").join("bios.bin"), &vec![0; 512 * 1024]);
        write(&exe.join("state").join("smpc-us_eu.bin"), &[0; 16]);
        let games = found(Some(&exe), &ctx);
        assert_eq!(
            games,
            [
                (
                    "SEGARALLY_0".to_owned(),
                    "Sega Rally Championship".to_owned(),
                    exe.join("state").join(INTERNAL_IMAGE)
                ),
                (
                    "GRANDIA_01".to_owned(),
                    "Grandia".to_owned(),
                    exe.join("backup")
                        .join("games")
                        .join("bup-int-Grandia [T-4507G].bin")
                ),
                (
                    "NIGHTS_1".to_owned(),
                    "NiGHTS into Dreams".to_owned(),
                    appdata.join("state").join(INTERNAL_IMAGE)
                ),
            ]
        );
        let EmulatorScan::Games(list) = YMIR.find(Some(&exe), &ctx) else {
            panic!("games");
        };
        let labels: Vec<String> = list.iter().map(|g| g.folder_label.clone()).collect();
        assert_eq!(
            labels,
            [
                "bup-int.bin".to_owned(),
                "bup-int-Grandia [T-4507G].bin".to_owned(),
                appdata
                    .join("state")
                    .join(INTERNAL_IMAGE)
                    .display()
                    .to_string()
            ]
        );
    }

    #[test]
    fn same_names_get_the_save_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe = tmp.path().join("ymir");
        write(
            &exe.join("state").join(INTERNAL_IMAGE),
            &ram(&[
                ("SAKURA_01", "", 64),
                ("SAKURA_02", "", 64),
                ("SONIC_R", "", 10),
            ]),
        );
        let names: Vec<String> = found(Some(&exe), &ctx).into_iter().map(|g| g.1).collect();
        assert_eq!(
            names,
            [
                "Sakura Taisen (SAKURA_01)",
                "Sakura Taisen (SAKURA_02)",
                "Sonic R"
            ]
        );
    }

    #[test]
    fn profile_save_is_one_save_of_the_image() {
        let image = PathBuf::from("bup-int.bin");
        assert_eq!(
            YMIR.save("SEGARALLY_0", vec![image.clone()]),
            Some(EmulatorSave::YmirBup {
                backup_ram: image,
                save_id: "SEGARALLY_0".into()
            })
        );
        assert_eq!(YMIR.save("", vec![PathBuf::from("bup-int.bin")]), None);
        let exported = PathBuf::from("exported");
        assert_eq!(
            YMIR.save("ymir_exported_exported", vec![exported.clone()]),
            Some(EmulatorSave::Plain {
                emulator: ss_model::EmulatorKey::new("ymir"),
                paths: vec![exported]
            })
        );
    }

    #[test]
    fn synthetic_images_read_back() {
        let image = ram_bytes("4M", true, &[("A", "B", 2000)]).expect("ram");
        assert_eq!(image.len(), 1024 * 1024);
        let ram = BackupRam::open(image).expect("open");
        assert_eq!(ram.saves()[0].name(), "A");
        assert_eq!(ram.saves()[0].size(), 2000);
        assert!(ram_bytes("int", false, &[("BIG", "", 40_000)]).is_none());
    }
}
