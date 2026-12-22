//! A ROM folder the user chose, for the emulators that write saves next to
//! the ROMs (mGBA, `SameBoy`, Snes9x, melonDS, ares, `RetroArch`).
//!
//! 4.0 never looks for ROM folders on its own: 3.x guessed them for melonDS
//! (every drive) and froze the PC. Here the user picks the folder, and it
//! is read with firm limits (approved with Matteo on 2026-12-20):
//! - the folder itself plus at most [`LIMIT`]`.depth` levels of
//!   sub-folders;
//! - links are never followed: symbolic links, junctions and every other
//!   reparse point (also cloud placeholders, which could start a
//!   download);
//! - hidden and system folders are skipped (Windows attributes, names
//!   starting with `.` or `$`, and the Windows system folders in
//!   [`SKIPPED_FOLDERS`]);
//! - at most [`LIMIT`]`.entries` entries are read in all, so a whole drive
//!   cannot freeze anything (the listing then says it is not complete);
//! - only names are read, never file contents.
//!
//! Each emulator says which files near a ROM are its saves with a
//! [`RomSaves`] (`EmulatorAdapter::rom_folder_saves`); [`games`] turns
//! them into the game list. A save of another console is left out: its ROM
//! is next to it, or the folder is clearly of that console
//! ([`super::consoles`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{DirEntry, FileType};
use std::path::{Path, PathBuf};

use super::consoles::{self, Console};
use crate::EmulatorGame;

/// How much of a ROM folder is read.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    /// Folder levels below the chosen folder (1 = its sub-folders).
    pub depth: usize,
    /// Entries (files and folders) read at most, in all folders together.
    pub entries: usize,
}

/// The limit used by the app: the folder and two levels below it
/// (`ROMs/Nintendo/GBA`), at most 20 000 entries.
pub const LIMIT: Limit = Limit {
    depth: 2,
    entries: 20_000,
};

/// Folder names never entered (compared without case): Windows system
/// folders, met when the user picks a drive root. The 3.x save search has
/// a long list of banned names (`config`, `common`, `content`, ...) made
/// for game folders; many of them are fine names for a ROM folder, so it
/// is not reused here.
pub const SKIPPED_FOLDERS: [&str; 12] = [
    "$recycle.bin",
    "system volume information",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "recovery",
    "perflogs",
    "msocache",
    "config.msi",
    "node_modules",
];

/// One folder that was read: its path and its file names, in name order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    pub files: Vec<String>,
}

/// What was read of a ROM folder: the folder and its sub-folders level by
/// level, each level in name order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RomFolder {
    root: PathBuf,
    folders: Vec<Folder>,
    complete: bool,
}

/// Windows file attributes (`winnt.h`).
#[cfg(windows)]
mod attributes {
    pub const HIDDEN: u32 = 0x2;
    pub const SYSTEM: u32 = 0x4;
    pub const REPARSE_POINT: u32 = 0x400;
}

/// The Windows attributes of the entry itself (a link is not followed).
#[cfg(windows)]
fn has_attribute(entry: &DirEntry, mask: u32) -> bool {
    use std::os::windows::fs::MetadataExt;
    entry
        .metadata()
        .is_ok_and(|meta| meta.file_attributes() & mask != 0)
}

/// True for an entry that is a link of any kind (never followed).
fn is_link(entry: &DirEntry, kind: FileType) -> bool {
    #[cfg(windows)]
    if has_attribute(entry, attributes::REPARSE_POINT) {
        return true;
    }
    #[cfg(not(windows))]
    let _ = entry;
    kind.is_symlink()
}

/// True for a folder that is not entered: hidden, system, or a known
/// system folder name.
fn is_skipped_folder(entry: &DirEntry, name: &str) -> bool {
    #[cfg(windows)]
    if has_attribute(entry, attributes::HIDDEN | attributes::SYSTEM) {
        return true;
    }
    #[cfg(not(windows))]
    let _ = entry;
    name.starts_with(['.', '$']) || SKIPPED_FOLDERS.contains(&name.to_lowercase().as_str())
}

impl RomFolder {
    /// Reads `root` with [`LIMIT`].
    pub fn read(root: &Path) -> Self {
        Self::read_with(root, LIMIT)
    }

    /// Reads `root` and its sub-folders level by level within `limit` (see
    /// the module notes). A folder that cannot be read is skipped.
    pub fn read_with(root: &Path, limit: Limit) -> Self {
        let mut out = Self {
            root: root.to_path_buf(),
            folders: Vec::new(),
            complete: true,
        };
        let mut left = limit.entries;
        let mut level = vec![root.to_path_buf()];
        for depth in 0..=limit.depth {
            let mut next = Vec::new();
            for dir in level {
                ss_log::looking_in(&dir);
                let Ok(listing) = std::fs::read_dir(&dir) else {
                    tracing::debug!("Left out {}: it cannot be read", dir.display());
                    continue;
                };
                let mut entries: Vec<(String, DirEntry)> = Vec::new();
                for entry in listing {
                    if left == 0 {
                        out.complete = false;
                        break;
                    }
                    left -= 1;
                    // Emulators write names that are valid Unicode.
                    if let Ok(entry) = entry
                        && let Ok(name) = entry.file_name().into_string()
                    {
                        entries.push((name, entry));
                    }
                }
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                let mut files = Vec::new();
                for (name, entry) in entries {
                    let Ok(kind) = entry.file_type() else {
                        continue;
                    };
                    if is_link(&entry, kind) {
                        continue;
                    }
                    if kind.is_dir() {
                        if depth < limit.depth && !is_skipped_folder(&entry, &name) {
                            next.push(entry.path());
                        } else {
                            tracing::debug!(
                                "Did not enter {}: too deep, hidden or a system folder",
                                entry.path().display()
                            );
                        }
                    } else if kind.is_file() {
                        files.push(name);
                    }
                }
                out.folders.push(Folder { path: dir, files });
                if !out.complete {
                    return out;
                }
            }
            level = next;
        }
        out
    }

    /// The folder the user chose.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folders read, the chosen one first.
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// False when [`LIMIT`] stopped the reading before the end.
    pub fn is_complete(&self) -> bool {
        self.complete
    }
}

/// Which ROMs an emulator runs, to tell its saves from the saves of other
/// emulators in a shared ROM folder (`ROMs/GBA`, `ROMs/NDS`, ...).
#[derive(Debug, Clone, Copy)]
pub enum Roms {
    /// The ROM extensions (lower case, without the first dot; may have
    /// more parts: `nds.zst`). A save is kept unless files with the same
    /// ROM name are next to it and none of them is one of these ROMs
    /// (`Game.sav` next to `Game.nds` is not an mGBA save).
    Extensions(&'static [&'static str]),
    /// The emulator runs ROMs of many kinds (`RetroArch`, ares).
    Any,
}

/// What one emulator writes next to its ROMs.
#[derive(Debug, Clone, Copy)]
pub struct RomSaves {
    /// The ROM name of a save file name (`Tetris.sav` → `Tetris`), `None`
    /// for files that are not its saves. Files with the same ROM name in
    /// one folder are one game (`Game.sav` and `Game.sav.2`).
    pub save_stem: fn(&str) -> Option<&str>,
    /// The ROMs it runs.
    pub roms: Roms,
    /// The consoles it runs; empty when it can be any (`RetroArch`). A save
    /// alone is kept, its ROM may have been moved, unless its folder is
    /// clearly of consoles that are not here (see [`other_console`]).
    pub consoles: &'static [Console],
    /// The name shown for a ROM name (cleaned as the emulator's other
    /// games are).
    pub name: fn(&str) -> String,
}

/// `name` without one of `endings` (compared without case: `GAME.SAV` is
/// a save on Windows); `None` when it has none of them or nothing is left.
pub fn strip_ending<'a>(name: &'a str, endings: &[&str]) -> Option<&'a str> {
    endings.iter().find_map(|ending| {
        let cut = name.len().checked_sub(ending.len())?;
        (cut > 0 && name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(ending))
            .then(|| &name[..cut])
    })
}

/// One game found: the save files of one ROM name in one folder.
struct Found<'a> {
    folder: &'a Path,
    stem: String,
    files: Vec<PathBuf>,
}

/// Archives: they do not say which console the ROM inside is of.
const ARCHIVES: [&str; 6] = ["7z", "gz", "rar", "tar", "zip", "zst"];

/// The consoles `folder` is clearly for, when none of them is one of
/// `own`; `None` when a save without its ROM there may be of the emulator.
/// - A ROM of the emulator in the folder: the folder is its own.
/// - Else the name of the folder, or of the nearest folder above it with a
///   console in its name, below the folder the user chose (`root`): that
///   one was chosen for this emulator, so its name alone is no proof.
/// - Else the ROMs in it, when they can all be of one console.
fn other_console(folder: &Folder, root: &Path, own: &[Console]) -> Option<Vec<Console>> {
    if own.is_empty() {
        return None;
    }
    let is_own = |consoles: &[Console]| consoles.iter().any(|one| own.contains(one));
    let roms: Vec<&[Console]> = folder
        .files
        .iter()
        .map(|name| consoles::of_rom(name))
        .filter(|consoles| !consoles.is_empty())
        .collect();
    if roms
        .iter()
        .any(|consoles| consoles.iter().all(|one| own.contains(one)))
    {
        return None;
    }
    let named = folder
        .path
        .ancestors()
        .take_while(|path| *path != root)
        .filter_map(|path| Some(consoles::of_folder_name(path.file_name()?.to_str()?)))
        .find(|consoles| !consoles.is_empty());
    if let Some(named) = named {
        return (!is_own(&named)).then_some(named);
    }
    let (first, rest) = roms.split_first()?;
    let shared: Vec<Console> = first
        .iter()
        .filter(|one| rest.iter().all(|consoles| consoles.contains(one)))
        .copied()
        .collect();
    (!shared.is_empty() && !roms.iter().any(|consoles| is_own(consoles))).then_some(shared)
}

/// The saves of one folder grouped by ROM name, those of the emulator (see
/// [`Roms`] and [`other_console`]).
fn saves_in<'a>(folder: &'a Folder, root: &Path, rule: &RomSaves) -> Vec<Found<'a>> {
    let mut groups: BTreeMap<&str, Vec<PathBuf>> = BTreeMap::new();
    // ROM names that other files have, and those of a ROM of the emulator,
    // of an archive it reads, of a ROM of another console.
    let mut others: HashSet<String> = HashSet::new();
    let mut roms: HashSet<String> = HashSet::new();
    let mut archives: HashSet<String> = HashSet::new();
    let mut foreign: HashSet<String> = HashSet::new();
    for name in &folder.files {
        if let Some(stem) = (rule.save_stem)(name) {
            groups.entry(stem).or_default().push(folder.path.join(name));
            continue;
        }
        let lower = name.to_lowercase();
        if let Some(dot) = lower.rfind('.') {
            others.insert(lower[..dot].to_owned());
            let consoles = consoles::of_rom(&lower);
            if !consoles.is_empty()
                && !rule.consoles.is_empty()
                && !consoles.iter().any(|one| rule.consoles.contains(one))
            {
                foreign.insert(lower[..dot].to_owned());
            }
        }
        if let Roms::Extensions(extensions) = rule.roms {
            for ext in extensions {
                if let Some(stem) = lower
                    .strip_suffix(ext)
                    .and_then(|rest| rest.strip_suffix('.'))
                {
                    others.insert(stem.to_owned());
                    if ARCHIVES.contains(ext) {
                        archives.insert(stem.to_owned());
                    } else {
                        roms.insert(stem.to_owned());
                    }
                }
            }
        }
    }
    let other = other_console(folder, root, rule.consoles);
    let mut elsewhere: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for (stem, files) in groups {
        let lower = stem.to_lowercase();
        if !roms.contains(&lower) {
            let any = matches!(rule.roms, Roms::Any);
            if foreign.contains(&lower)
                || (!any && others.contains(&lower) && !archives.contains(&lower))
            {
                tracing::debug!(
                    "Left out '{stem}' in {}: the ROM next to it is not of this emulator",
                    folder.path.display()
                );
                continue;
            }
            if other.is_some() {
                elsewhere.push(stem);
                continue;
            }
        }
        out.push(Found {
            folder: &folder.path,
            stem: stem.to_owned(),
            files,
        });
    }
    if let Some(consoles) = other
        && !elsewhere.is_empty()
    {
        tracing::info!(
            "Left out {} without a ROM in {}, a folder of {}: {}",
            ss_log::count(elsewhere.len(), "save"),
            folder.path.display(),
            match consoles.as_slice() {
                [one] => one.to_string(),
                _ => "other consoles".to_owned(),
            },
            elsewhere.join(", ")
        );
    }
    out
}

/// The games of emulator `emulator` in `folder`, sorted by name. Each is
/// the save files of one ROM name in one folder (the first file is the
/// save, the others go with it). Two games that get the same name keep
/// their whole ROM name; when that is the same too (one game in two
/// sub-folders), the sub-folder goes after the name and in the id, so
/// both can become a profile.
pub fn games(emulator: &'static str, folder: &RomFolder, rule: &RomSaves) -> Vec<EmulatorGame> {
    let found: Vec<Found<'_>> = folder
        .folders()
        .iter()
        .flat_map(|f| saves_in(f, folder.root(), rule))
        .collect();
    let mut games: Vec<EmulatorGame> = found
        .iter()
        .map(|f| {
            let mut files = f.files.iter().cloned();
            EmulatorGame {
                emulator,
                title_id: f.stem.clone(),
                game_name: (rule.name)(&f.stem),
                folder_label: String::new(),
                label_in_name: false,
                save_folder: files.next().unwrap_or_default(),
                extra_folders: files.collect(),
            }
        })
        .collect();
    let clashing = |games: &[EmulatorGame], key: fn(&EmulatorGame) -> String| {
        let mut count: HashMap<String, usize> = HashMap::new();
        for game in games {
            *count.entry(key(game)).or_default() += 1;
        }
        games.iter().map(|g| count[&key(g)] > 1).collect::<Vec<_>>()
    };
    let by_name = clashing(&games, |g| g.game_name.to_lowercase());
    for ((game, f), clash) in games.iter_mut().zip(&found).zip(by_name) {
        if clash {
            game.game_name.clone_from(&f.stem);
        }
    }
    let by_id = clashing(&games, |g| g.title_id.to_lowercase());
    for ((game, f), clash) in games.iter_mut().zip(&found).zip(by_id) {
        if clash {
            // The sub-folder below the chosen one; for the chosen folder
            // itself, its name.
            let place = f
                .folder
                .strip_prefix(folder.root())
                .ok()
                .filter(|rel| !rel.as_os_str().is_empty())
                .or_else(|| f.folder.file_name().map(Path::new))
                .unwrap_or(f.folder);
            let place = place.to_string_lossy().replace('\\', "/");
            game.game_name = format!("{} ({place})", game.game_name);
            game.title_id = format!("{place}/{}", f.stem);
        }
    }
    games.sort_by(|a, b| {
        (a.game_name.to_lowercase(), &a.title_id).cmp(&(b.game_name.to_lowercase(), &b.title_id))
    });
    games
}

/// Adds the games `more` (found in a ROM folder) to `games` (found where
/// the emulator's settings point): a save already listed is skipped; a
/// game whose name is taken gets its folder's name after it, so both can
/// become a profile.
pub fn add_new_games(games: &mut Vec<EmulatorGame>, more: Vec<EmulatorGame>) {
    let mut listed: HashSet<PathBuf> = games
        .iter()
        .flat_map(EmulatorGame::folders)
        .map(|path| super::places::same_folder_key(path))
        .collect();
    let mut taken: HashSet<String> = games
        .iter()
        .map(|g| g.display_name().to_lowercase())
        .collect();
    for mut game in more {
        let keys: Vec<PathBuf> = game
            .folders()
            .map(|p| super::places::same_folder_key(p))
            .collect();
        if keys.iter().any(|key| listed.contains(key)) {
            tracing::debug!(
                "Left out {}: already in the list",
                game.save_folder.display()
            );
            continue;
        }
        if taken.contains(&game.display_name().to_lowercase())
            && let Some(parent) = game.save_folder.parent().and_then(Path::file_name)
        {
            let parent = parent.to_string_lossy();
            game.game_name = format!("{} ({parent})", game.game_name);
            game.title_id = format!("{parent}/{}", game.title_id);
        }
        listed.extend(keys);
        taken.insert(game.display_name().to_lowercase());
        games.push(game);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn touch(root: &Path, rel: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, b"x").expect("write");
    }

    fn sav(name: &str) -> Option<&str> {
        strip_ending(name, &[".sav"])
    }

    const GBA: RomSaves = RomSaves {
        save_stem: sav,
        roms: Roms::Extensions(&["gba", "gb", "zip"]),
        consoles: &[Console::GameBoy, Console::GameBoyAdvance],
        name: str::to_owned,
    };

    fn names(games: &[EmulatorGame]) -> Vec<(String, String)> {
        games
            .iter()
            .map(|g| (g.game_name.clone(), g.title_id.clone()))
            .collect()
    }

    #[test]
    fn endings_without_case() {
        assert_eq!(strip_ending("Tetris.SAV", &[".sav"]), Some("Tetris"));
        assert_eq!(strip_ending(".sav", &[".sav"]), None);
        assert_eq!(strip_ending("Tetris.srm", &[".sav"]), None);
        assert_eq!(
            strip_ending("Zelda.external.eeprom", &[".external.eeprom", ".eeprom"]),
            Some("Zelda")
        );
    }

    #[test]
    fn reads_two_levels_below_and_no_more() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in ["a.sav", "GBA/b.sav", "GBA/USA/c.sav", "GBA/USA/old/d.sav"] {
            touch(tmp.path(), rel);
        }
        let folder = RomFolder::read(tmp.path());
        assert!(folder.is_complete());
        let found: Vec<&str> = folder
            .folders()
            .iter()
            .flat_map(|f| f.files.iter().map(String::as_str))
            .collect();
        assert_eq!(found, ["a.sav", "b.sav", "c.sav"]);
    }

    #[test]
    fn skips_hidden_and_system_folders() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in [
            ".hidden/a.sav",
            "$RECYCLE.BIN/b.sav",
            "System Volume Information/c.sav",
            "Windows/d.sav",
            "GBA/e.sav",
        ] {
            touch(tmp.path(), rel);
        }
        let found = games("mgba", &RomFolder::read(tmp.path()), &GBA);
        assert_eq!(names(&found), [("e".to_owned(), "e".to_owned())]);
    }

    #[cfg(windows)]
    #[test]
    fn skips_folders_with_the_hidden_attribute() {
        let tmp = tempfile::tempdir().expect("tempdir");
        touch(tmp.path(), "Secret/a.sav");
        touch(tmp.path(), "GBA/b.sav");
        let status = std::process::Command::new("attrib")
            .arg("+h")
            .arg(tmp.path().join("Secret"))
            .status()
            .expect("attrib");
        assert!(status.success());
        let found = games("mgba", &RomFolder::read(tmp.path()), &GBA);
        assert_eq!(names(&found), [("b".to_owned(), "b".to_owned())]);
    }

    #[test]
    fn never_follows_links() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let elsewhere = tempfile::tempdir().expect("tempdir");
        touch(elsewhere.path(), "far.sav");
        touch(tmp.path(), "near.sav");
        let link = tmp.path().join("link");
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(elsewhere.path())
            .status()
            .is_ok_and(|s| s.success());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(elsewhere.path(), &link).is_ok();
        assert!(made, "link not made");
        assert!(link.join("far.sav").is_file());
        let found = games("mgba", &RomFolder::read(tmp.path()), &GBA);
        assert_eq!(names(&found), [("near".to_owned(), "near".to_owned())]);
    }

    #[test]
    fn stops_at_the_entry_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in ["a.sav", "b.sav", "sub/c.sav", "sub/d.sav"] {
            touch(tmp.path(), rel);
        }
        let limit = Limit {
            depth: 2,
            entries: 4,
        };
        let folder = RomFolder::read_with(tmp.path(), limit);
        assert!(!folder.is_complete());
        let total: usize = folder.folders().iter().map(|f| f.files.len()).sum();
        assert!(total <= 4);
        assert!(RomFolder::read(tmp.path()).is_complete());
    }

    #[test]
    fn saves_of_other_systems_are_left_out() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in [
            "GBA/Pokemon.gba",
            "GBA/Pokemon.sav",
            "GBA/Moved.sav",
            "NDS/Mario.nds",
            "NDS/Mario.sav",
            "Zip/Kirby.ZIP",
            "Zip/Kirby.sav",
        ] {
            touch(tmp.path(), rel);
        }
        let found = games("mgba", &RomFolder::read(tmp.path()), &GBA);
        assert_eq!(
            names(&found),
            [
                ("Kirby".to_owned(), "Kirby".to_owned()),
                ("Moved".to_owned(), "Moved".to_owned()),
                ("Pokemon".to_owned(), "Pokemon".to_owned()),
            ]
        );
        let any = RomSaves {
            roms: Roms::Any,
            consoles: &[],
            ..GBA
        };
        let found = games("retroarch", &RomFolder::read(tmp.path()), &any);
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn a_save_alone_in_the_folder_of_another_console_is_left_out() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in [
            // Between disc images, and by the name of the folder.
            "Discs/Galaxy.iso",
            "Discs/one.sav",
            "NDS/two.sav",
            "NDS/old/three.sav",
            // The archive with the save's name does not say more.
            "NDS/Four.zip",
            "NDS/Four.sav",
            // Kept: nothing says that they are of another console.
            "Moved/five.sav",
            "GBA/six.sav",
            "Mixed/Kart.nds",
            "Mixed/Kart.sfc",
            "Mixed/seven.sav",
            "N64/Tetris.gb",
            "N64/eight.sav",
            "Zipped/Nine.zip",
            "Zipped/Nine.sav",
        ] {
            touch(tmp.path(), rel);
        }
        let kept = |root: &Path| -> Vec<String> {
            games("mgba", &RomFolder::read(root), &GBA)
                .into_iter()
                .map(|game| game.game_name)
                .collect()
        };
        assert_eq!(kept(tmp.path()), ["eight", "five", "Nine", "seven", "six"]);
        // The folder chosen for this emulator: its name alone is no proof,
        // the ROMs in it are.
        assert_eq!(kept(&tmp.path().join("NDS")), ["Four", "three", "two"]);
        assert_eq!(kept(&tmp.path().join("Discs")), [""; 0]);
    }

    #[test]
    fn same_name_in_two_folders_gets_the_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in ["Tetris.sav", "Europe/Tetris.sav", "USA/Tetris.sav"] {
            touch(tmp.path(), rel);
        }
        let clean = RomSaves {
            name: |stem: &str| stem.to_uppercase(),
            ..GBA
        };
        let found = games("mgba", &RomFolder::read(tmp.path()), &clean);
        let root_name = tmp
            .path()
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let mut want = vec![
            ("Tetris (Europe)".to_owned(), "Europe/Tetris".to_owned()),
            ("Tetris (USA)".to_owned(), "USA/Tetris".to_owned()),
            (
                format!("Tetris ({root_name})"),
                format!("{root_name}/Tetris"),
            ),
        ];
        want.sort_by_key(|(name, _)| name.to_lowercase());
        assert_eq!(names(&found), want);
        assert!(found.iter().all(|g| g.save_folder.is_file()));
    }

    #[test]
    fn games_from_the_rom_folder_are_added_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for rel in ["Saves/Kirby.sav", "ROMs/Kirby.sav", "ROMs/Zelda.sav"] {
            touch(tmp.path(), rel);
        }
        let mut known = games("mgba", &RomFolder::read(&tmp.path().join("Saves")), &GBA);
        let roms = RomFolder::read(&tmp.path().join("ROMs"));
        add_new_games(&mut known, games("mgba", &roms, &GBA));
        // Read twice: nothing new.
        add_new_games(&mut known, games("mgba", &roms, &GBA));
        assert_eq!(
            names(&known),
            [
                ("Kirby".to_owned(), "Kirby".to_owned()),
                ("Kirby (ROMs)".to_owned(), "ROMs/Kirby".to_owned()),
                ("Zelda".to_owned(), "Zelda".to_owned()),
            ]
        );
    }
}
