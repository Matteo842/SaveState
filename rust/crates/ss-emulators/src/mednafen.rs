//! Mednafen (multi-system: PS1, Saturn, PC Engine, Game Boy, GBA, NES,
//! SNES, Mega Drive, ...).
//!
//! What Mednafen itself does (source of 1.32.1, `mednafen.github.io`,
//! read on 2026-12-19):
//! - base folder (`src/drivers/main.cpp`, `GetBaseDirectory`): the
//!   `MEDNAFEN_HOME` variable when set; else `$HOME/.mednafen` (on
//!   Windows too, when `HOME` is set); else on Windows the folder of
//!   `mednafen.exe`;
//! - settings (`LoadSettings`): `<base>/mednafen.cfg`; when it is missing
//!   or written by 0.8.x (first line has `;VERSION 0.`), the 0.9.x file
//!   `mednafen-09x.cfg` is read instead. One setting per line, `name value`
//!   (`src/settings.cpp`, `ParseSettingLine`): the name up to the first
//!   space, the value is the rest of the line as it is (no quotes, no
//!   comment after it); lines starting with `;` or `#` are comments; the
//!   last line of a name wins. Override files, read when a game starts
//!   (`src/mednafen.cpp`, `LoadCommonPost`), can set any setting for one
//!   system (`<base>/<system>.cfg`, e.g. `psx.cfg`) or one game
//!   (`<base>/<filesys.path_pgconfig, default pgconfig>/<game>.<system>.cfg`);
//! - saves (`src/general.cpp`, `MDFN_MakeFName`): in `filesys.path_sav`
//!   (default `sav`; relative = to the base folder, empty = the base
//!   folder itself) with the name `filesys.fname_sav` (default `%f.%M%x`):
//!   `<ROM file name without extension>.<x>` when that file already
//!   exists, else `<ROM file name>.<MD5 of the game, 32 hex>.<x>`. `<x>`
//!   depends on the system and may hold dots: [`SAVE_EXTENSIONS`] and
//!   [`COUNTED_EXTENSIONS`]. Save backups Mednafen makes itself
//!   (`filesys.path_savbackup`, default `b`), save states (`mcs`) and
//!   movies are not saves of the game and stay out (3.x neither).
//!
//! One game = every save file of one name (`<ROM>.<hash>`): the two memory
//! cards of a PS1 game, the backup RAM and the cartridge RAM of a Saturn
//! game are one profile. A file without the hash belongs to the same game
//! when only one hashed name has that ROM name. The shown name is the ROM
//! file name cleaned like 3.x (`Final Fantasy VII (USA)` → `Final Fantasy
//! VII`); when two games get the same cleaned name, the whole ROM file name
//! is shown (`(Disc 1)`, `(Disc 2)`), and the start of the hash when even
//! that is the same (two dumps of one ROM).
//!
//! Folders 3.x looked at are still looked at: the folder of the dropped
//! executable as base folder (also when Mednafen would use another one),
//! the `filesys.path_sav` of the other settings file and `<base>/sav` when
//! the configured folder does not exist.
//!
//! Mednaffe (`github.com/AmatCoder/mednaffe`, read on 2026-12-19) is a
//! window for Mednafen: it starts `mednafen`, so the saves are Mednafen's
//! (3.x used the same finder). Where it finds Mednafen (`src/medprocess.c`
//! `med_process_new`, `src/mainwindow.c`): on Windows `mednafen.exe` found
//! like a program (first the folder of `mednaffe.exe`), else the folder
//! the user picked, kept as `[GUI] MedBaseDir` in `mednaffe.conf` next to
//! `mednaffe.exe` (`GKeyFile` text); on Linux `mednafen` on the `PATH`,
//! whose base folder is `MEDNAFEN_HOME` or `~/.mednafen` as above (the
//! Flatpak `com.github.AmatCoder.mednaffe` sees the real home folder).
//! The two are one family: the differences are data ([`MEDNAFEN`],
//! [`MEDNAFFE`]).

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// One member of the Mednafen family (Mednafen, or its window Mednaffe).
pub struct Mednafen {
    /// The registry key.
    pub key: &'static str,
    /// The name shown to the user.
    pub display_name: &'static str,
    /// A front end that keeps the folder of `mednafen.exe` in its own
    /// `mednaffe.conf` (Windows).
    pub frontend_conf: bool,
}

/// Mednafen itself.
pub static MEDNAFEN: Mednafen = Mednafen {
    key: "mednafen",
    display_name: "Mednafen",
    frontend_conf: false,
};

/// Mednaffe, the window for Mednafen.
pub static MEDNAFFE: Mednafen = Mednafen {
    key: "mednaffe",
    display_name: "Mednaffe",
    frontend_conf: true,
};

/// The `<x>` of the save files Mednafen 1.32 writes, one word (`.sav`,
/// `.bkr`): GB/GBC/GBA/NES/PCE/PC-FX/SMS/GG/MD/VB/WonderSwan `sav`, GBA
/// `eep` (EEPROM) and `type` (the save type the user picked for a game),
/// NES Famicom Disk System `fds` (the written disk), Neo Geo Pocket and
/// `WonderSwan` `flash`, PC-FX `fxb` (backup memory card), SNES `srm`,
/// `rtc` (clock), `psr` (BS-X), Saturn `bkr` (internal backup RAM), `bcr`
/// (backup RAM cartridge), `arp` (Action Replay), `seep` (cartridge
/// EEPROM), `smpc` (clock and language).
pub const SAVE_EXTENSIONS: [&str; 14] = [
    "sav", "eep", "type", "fds", "flash", "fxb", "srm", "rtc", "psr", "bkr", "bcr", "arp", "seep",
    "smpc",
];

/// The `<x>` that carry a number: PS1 memory cards `<n>.mcr` (`0.mcr`,
/// `1.mcr`, more with a multitap), Apple II written disks `<n>.afd.gz`
/// and hard disk `<n>.ahd.gz`. Written as the text after the number.
pub const COUNTED_EXTENSIONS: [&str; 3] = ["mcr", "afd.gz", "ahd.gz"];

/// PC Engine Games Express / Memory Base cards: `mg<n>`.
const MEMORY_BASE_PREFIX: &str = "mg";

/// Hex digits of the MD5 hash in a save name.
const HASH_LEN: usize = 32;
/// Hex digits of the hash shown in the name of two dumps of one ROM.
const SHORT_HASH_LEN: usize = 8;

/// Systems with an override settings file (`<base>/<system>.cfg`): the
/// short names of the Mednafen 1.32 modules.
const SYSTEMS: [&str; 22] = [
    "apple2",
    "cdplay",
    "demo",
    "gb",
    "gba",
    "gg",
    "lynx",
    "md",
    "nes",
    "ngp",
    "pce",
    "pce_fast",
    "pcfx",
    "psx",
    "sasplay",
    "sms",
    "snes",
    "snes_faust",
    "ss",
    "ssfplay",
    "vb",
    "wswan",
];

/// Settings files larger than this are not Mednafen's: not read.
const MAX_SETTINGS_SIZE: u64 = 4 * 1024 * 1024;

/// Splits a save file name into the name Mednafen gave the game
/// (`<ROM>` or `<ROM>.<hash>`) and the `<x>` (`Crash.<hash>.0.mcr` →
/// `("Crash.<hash>", "0.mcr")`). `None` when the file is not a Mednafen
/// save. Case is ignored (Windows).
pub fn split_save_file(file_name: &str) -> Option<(&str, &str)> {
    let lower = file_name.to_ascii_lowercase();
    for ext in COUNTED_EXTENSIONS {
        let Some(head) = lower.strip_suffix(&format!(".{ext}")) else {
            continue;
        };
        let (_, number) = head.rsplit_once('.')?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let cut = head.len() - number.len() - 1;
        return non_empty(file_name, cut);
    }
    let (_, ext) = lower.rsplit_once('.')?;
    let known = SAVE_EXTENSIONS.contains(&ext)
        || ext
            .strip_prefix(MEMORY_BASE_PREFIX)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !known {
        return None;
    }
    non_empty(file_name, file_name.len() - ext.len() - 1)
}

/// `(name[..cut], name[cut + 1..])` when the part before the dot is not
/// empty.
fn non_empty(name: &str, cut: usize) -> Option<(&str, &str)> {
    let (stem, ext) = (name.get(..cut)?, name.get(cut + 1..)?);
    (!stem.trim().is_empty()).then_some((stem, ext))
}

/// The ROM name and the MD5 hash of a save name (`Crash.<hash>` →
/// `("Crash", Some(hash))`); the whole name and `None` when there is no
/// hash (the file without hash Mednafen uses when it exists).
pub fn split_hash(stem: &str) -> (&str, Option<&str>) {
    if let Some((name, hash)) = stem.rsplit_once('.')
        && saves::is_hex_id(hash, HASH_LEN)
        && !name.trim().is_empty()
    {
        return (name, Some(hash));
    }
    (stem, None)
}

/// The value of setting `name` in a Mednafen settings text (see the
/// module notes): the last line `name value`, the value as it is (a
/// Windows line end removed). `Some("")` for a line `name ` with an empty
/// value.
pub fn setting<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter(|line| !line.starts_with(';') && !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .filter(|(key, _)| *key == name)
        .map(|(_, value)| value.strip_suffix('\r').unwrap_or(value))
        .next_back()
}

/// The text of a settings file, `None` when it is missing, too large or
/// cannot be read. Bytes that are not UTF-8 (0.9.x on Windows wrote the
/// ANSI code page) are replaced.
fn read_settings(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SETTINGS_SIZE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    notes::settings(path);
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A path setting made a folder the way Mednafen does (`NativeVFS`
/// `is_absolute_path`): absolute as it is (Windows: starting with `\` or
/// `/`, or a drive letter), else inside `base` (empty = `base`).
fn folder_setting(ctx: &EmuContext, base: &Path, value: &str) -> PathBuf {
    let bytes = value.as_bytes();
    let absolute = match ctx.os {
        Os::Windows => {
            value.starts_with(['\\', '/'])
                || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        }
        // A host path is accepted too (Linux rules run on Windows in the
        // parity tests).
        Os::Linux | Os::MacOs => value.starts_with('/') || Path::new(value).is_absolute(),
    };
    if absolute {
        let path = PathBuf::from(value);
        notes::named_in_settings(&path);
        path
    } else if value.is_empty() {
        base.to_path_buf()
    } else {
        base.join(value)
    }
}

/// The settings file Mednafen reads in `base` (see the module notes) and
/// the other one (3.x read both).
fn settings_files(base: &Path) -> (PathBuf, PathBuf) {
    let current = base.join("mednafen.cfg");
    let old = base.join("mednafen-09x.cfg");
    let current_is_old = match read_settings(&current) {
        Some(text) => text
            .lines()
            .next()
            .is_some_and(|l| l.contains(";VERSION 0.")),
        None => true,
    };
    if current_is_old && old.is_file() {
        (old, current)
    } else {
        (current, old)
    }
}

/// The value of `key` in `[group]` of a `GKeyFile` text (glib
/// `g_key_file_get_string`): `#` comments, `key=value` with the spaces
/// around `=` and at the end removed, escapes `\s` `\n` `\t` `\r` `\\`
/// decoded.
pub fn key_file_string(text: &str, group: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in text.lines() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[') {
            current = name.trim_end().strip_suffix(']').unwrap_or(name);
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if current != group || name.trim_end() != key {
            continue;
        }
        let mut out = String::new();
        let mut chars = value.trim().chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => {}
            }
        }
        return Some(out);
    }
    None
}

impl Mednafen {
    /// The base folders, best first: the one Mednafen uses, then (front
    /// end on Windows) the Mednafen folder in `mednaffe.conf`, then the
    /// folder of the dropped executable (3.x; Mednaffe's first place).
    fn base_dirs(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(home) = ctx.environ.get_non_empty("MEDNAFEN_HOME") {
            out.push(PathBuf::from(home));
        } else if let Some(home) = ctx.environ.get_non_empty("HOME") {
            out.push(Path::new(home).join(".mednafen"));
        }
        if self.frontend_conf
            && ctx.os == Os::Windows
            && let Some(dir) = exe_dir
            && let Some(picked) = read_settings(&dir.join("mednaffe.conf"))
                .and_then(|text| key_file_string(&text, "GUI", "MedBaseDir"))
                .and_then(|value| places::path_from_config(ctx, &value))
        {
            out.push(picked);
        }
        out.extend(exe_dir.map(Path::to_path_buf));
        places::existing(out)
    }

    /// The save folders of one base folder, best first.
    fn save_dirs(base: &Path, ctx: &EmuContext) -> Vec<PathBuf> {
        let (used, other) = settings_files(base);
        let text = read_settings(&used).unwrap_or_default();
        let main = folder_setting(
            ctx,
            base,
            setting(&text, "filesys.path_sav").unwrap_or("sav"),
        );
        let mut out = vec![main.clone()];
        // Override files: one system, then every game.
        let mut overrides: Vec<PathBuf> = SYSTEMS
            .iter()
            .map(|system| base.join(format!("{system}.cfg")))
            .collect();
        let pgconfig = folder_setting(
            ctx,
            base,
            setting(&text, "filesys.path_pgconfig").unwrap_or("pgconfig"),
        );
        overrides.extend(saves::files_with_extensions(&pgconfig, &["cfg"]));
        for file in overrides {
            if let Some(value) = read_settings(&file)
                .and_then(|t| setting(&t, "filesys.path_sav").map(str::to_owned))
            {
                out.push(folder_setting(ctx, base, &value));
            }
        }
        // 3.x: the other settings file, then `sav`, when the folder does
        // not exist.
        if !main.is_dir() {
            if let Some(value) = read_settings(&other)
                .and_then(|t| setting(&t, "filesys.path_sav").map(str::to_owned))
            {
                out.push(folder_setting(ctx, base, &value));
            }
            out.push(base.join("sav"));
        }
        out
    }

    /// The save files of `dir` (not its sub-folders), sorted by name.
    fn save_files(dir: &Path) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| split_save_file(n).is_some())
                    && path.is_file()
            })
            .collect();
        out.sort();
        out
    }

    /// The games found for this member.
    pub fn find_games(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let folders = places::existing(
            self.base_dirs(exe_dir, ctx)
                .iter()
                .flat_map(|base| Self::save_dirs(base, ctx)),
        );
        // `(save name, files)`, in the order first seen; a save name of an
        // earlier folder wins (as for the other emulators).
        let mut groups: Vec<(String, PathBuf, Vec<PathBuf>)> = Vec::new();
        for folder in &folders {
            let key = places::same_folder_key(folder);
            for file in Self::save_files(folder) {
                let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some((stem, _)) = split_save_file(name) else {
                    continue;
                };
                match groups.iter_mut().find(|(s, _, _)| s == stem) {
                    Some((_, dir, list)) if *dir == key => list.push(file),
                    Some(_) => notes::left_out(&file, notes::ALREADY_FOUND),
                    None => groups.push((stem.to_owned(), key.clone(), vec![file])),
                }
            }
        }
        // Files without the hash join the only hashed save of that ROM in
        // the same folder.
        let targets: Vec<Option<usize>> = groups
            .iter()
            .map(|(stem, dir, _)| {
                let (rom, None) = split_hash(stem) else {
                    return None;
                };
                let mut hits = groups
                    .iter()
                    .enumerate()
                    .filter(|(_, (other, other_dir, _))| {
                        other_dir == dir && matches!(split_hash(other), (r, Some(_)) if r == rom)
                    });
                match (hits.next(), hits.next()) {
                    (Some((index, _)), None) => Some(index),
                    _ => None,
                }
            })
            .collect();
        let mut merged: Vec<Option<(String, Vec<PathBuf>)>> = groups
            .into_iter()
            .map(|(stem, _, files)| Some((stem, files)))
            .collect();
        for (from, to) in targets.into_iter().enumerate() {
            if let Some(to) = to
                && let Some((_, files)) = merged[from].take()
                && let Some((_, list)) = merged[to].as_mut()
            {
                list.extend(files);
                list.sort();
            }
        }
        EmulatorScan::Games(self.named(merged.into_iter().flatten().collect()))
    }

    /// The games of `(save name, files)` with names that tell them apart
    /// (see the module notes).
    fn named(&self, groups: Vec<(String, Vec<PathBuf>)>) -> Vec<EmulatorGame> {
        let rom_of = |stem: &str| split_hash(stem).0.trim().to_owned();
        let mut shown: Vec<String> = groups
            .iter()
            .map(|(stem, _)| names::sanitize_display_name(&rom_of(stem)))
            .collect();
        let count = |shown: &[String], name: &str| shown.iter().filter(|n| *n == name).count();
        let firsts = shown.clone();
        for (index, (stem, _)) in groups.iter().enumerate() {
            if count(&firsts, &firsts[index]) > 1 {
                shown[index] = rom_of(stem);
            }
        }
        let seconds = shown.clone();
        for (index, (stem, _)) in groups.iter().enumerate() {
            if count(&seconds, &seconds[index]) > 1
                && let (_, Some(hash)) = split_hash(stem)
            {
                shown[index] = format!("{} ({})", seconds[index], &hash[..SHORT_HASH_LEN]);
            }
        }
        groups
            .into_iter()
            .zip(shown)
            .map(|((stem, files), game_name)| {
                let mut files = files.into_iter();
                EmulatorGame {
                    emulator: self.key,
                    title_id: stem,
                    game_name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder: files.next().unwrap_or_default(),
                    extra_folders: files.collect(),
                }
            })
            .collect()
    }
}

impl EmulatorAdapter for Mednafen {
    fn key(&self) -> &'static str {
        self.key
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        self.find_games(exe_dir, ctx)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef";
    const HASH2: &str = "fedcba9876543210fedcba9876543210";

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn games_of(scan: EmulatorScan) -> Vec<EmulatorGame> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
    }

    fn windows(pairs: &[(&str, &str)]) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs(pairs.iter().copied()),
        }
    }

    fn names_of(games: &[EmulatorGame]) -> Vec<String> {
        let mut out: Vec<String> = games.iter().map(|g| g.game_name.clone()).collect();
        out.sort();
        out
    }

    #[test]
    fn save_file_names_like_mednafen_writes_them() {
        assert_eq!(
            split_save_file(&format!("Crash Bandicoot (USA).{HASH}.0.mcr")),
            Some((format!("Crash Bandicoot (USA).{HASH}").as_str(), "0.mcr"))
        );
        assert_eq!(
            split_save_file("Pokemon - Emerald Version (USA).sav"),
            Some(("Pokemon - Emerald Version (USA)", "sav"))
        );
        assert_eq!(
            split_save_file(&format!("Lode Runner.{HASH}.1.afd.gz")),
            Some((format!("Lode Runner.{HASH}").as_str(), "1.afd.gz"))
        );
        assert_eq!(
            split_save_file("Tengai Makyou.mg0"),
            Some(("Tengai Makyou", "mg0"))
        );
        assert_eq!(
            split_save_file("Panzer Dragoon.BKR"),
            Some(("Panzer Dragoon", "BKR"))
        );
        // Not saves: other files, a card without number, no name.
        assert_eq!(split_save_file("desktop.ini"), None);
        assert_eq!(split_save_file(&format!("Crash.{HASH}.mcs")), None);
        assert_eq!(split_save_file("Crash.mcr"), None);
        assert_eq!(split_save_file("Crash.x.mcr"), None);
        assert_eq!(split_save_file(".sav"), None);
        assert_eq!(split_save_file("sav"), None);
        assert_eq!(split_save_file("Game.mg"), None);
    }

    #[test]
    fn hash_is_split_off() {
        assert_eq!(split_hash(&format!("Crash.{HASH}")), ("Crash", Some(HASH)));
        assert_eq!(split_hash("Crash"), ("Crash", None));
        assert_eq!(split_hash("Dr. Mario"), ("Dr. Mario", None));
        assert_eq!(
            split_hash(&format!(".{HASH}")),
            (format!(".{HASH}").as_str(), None)
        );
    }

    /// Mednafen reads `name value` with the value as it is (`ParseSettingLine`):
    /// a `;` or `#` inside the value is part of the path, quotes are kept,
    /// names are exact. 3.x cut the value at `;`/`#`, removed quotes, ignored
    /// the case of the name and expanded `%VAR%`/`~` (Mednafen does not, so
    /// such a folder is not where Mednafen saves).
    #[test]
    fn differs_from_3x_settings_are_read_like_mednafen() {
        let text = "\u{feff};VERSION 1.32.1\r\n\
                    ;Path to directory for save games\r\n\
                    filesys.path_sav sav\r\n\
                    #filesys.path_sav commented\n\
                    filesys.path_sav D:\\My Saves ; not a comment\r\n\
                    Filesys.path_sav wrong case\n";
        assert_eq!(
            setting(text, "filesys.path_sav"),
            Some("D:\\My Saves ; not a comment")
        );
        assert_eq!(setting("filesys.path_sav \n", "filesys.path_sav"), Some(""));
        assert_eq!(setting("filesys.path_sav\n", "filesys.path_sav"), None);
        assert_eq!(setting("path_sav x\n", "filesys.path_sav"), None);
        assert_eq!(
            setting(
                "filesys.path_sav \"%USERPROFILE%\\sav\"\n",
                "filesys.path_sav"
            ),
            Some("\"%USERPROFILE%\\sav\"")
        );
    }

    #[test]
    fn mednafen_home_wins_over_the_exe_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("medhome");
        let exe = tmp.path().join("mednafen");
        write(&home.join(format!("sav/Panzer Dragoon.{HASH}.bkr")), "x");
        write(&exe.join(format!("sav/Panzer Dragoon.{HASH}.bkr")), "x");
        let ctx = windows(&[("MEDNAFEN_HOME", home.to_str().expect("utf-8"))]);
        let games = games_of(MEDNAFEN.find_games(Some(&exe), &ctx));
        assert_eq!(games.len(), 1);
        assert_eq!(
            games[0].save_folder,
            home.join(format!("sav/Panzer Dragoon.{HASH}.bkr"))
        );
    }

    /// `GetBaseDirectory` uses `%HOME%\.mednafen` on Windows too when `HOME`
    /// is set (MSYS, Cygwin, some user setups); 3.x looked only next to the
    /// executable.
    #[test]
    fn differs_from_3x_home_dot_mednafen_also_on_windows() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        write(&home.join(".mednafen/sav/Metroid.sav"), "x");
        let ctx = windows(&[("HOME", home.to_str().expect("utf-8"))]);
        let games = games_of(MEDNAFEN.find_games(None, &ctx));
        assert_eq!(names_of(&games), ["Metroid"]);
    }

    /// `LoadSettings` reads `mednafen-09x.cfg` only when `mednafen.cfg` is
    /// missing or from 0.8.x. 3.x read `mednafen.cfg` and fell back to the
    /// 0.9.x file when its folder did not exist: a 0.8.x `mednafen.cfg` won.
    #[test]
    fn differs_from_3x_old_settings_file_only_when_the_new_one_is_missing_or_0_8() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().join("mednafen");
        write(&base.join("mednafen-09x.cfg"), "filesys.path_sav old\n");
        write(&base.join("old/Zelda.sav"), "x");
        write(&base.join("new/Metroid.sav"), "x");
        let ctx = windows(&[]);
        assert_eq!(
            names_of(&games_of(MEDNAFEN.find_games(Some(&base), &ctx))),
            ["Zelda"]
        );
        write(
            &base.join("mednafen.cfg"),
            ";VERSION 0.8.D\nfilesys.path_sav new\n",
        );
        assert_eq!(
            names_of(&games_of(MEDNAFEN.find_games(Some(&base), &ctx))),
            ["Zelda"]
        );
        write(
            &base.join("mednafen.cfg"),
            ";VERSION 1.32.1\nfilesys.path_sav new\n",
        );
        assert_eq!(
            names_of(&games_of(MEDNAFEN.find_games(Some(&base), &ctx))),
            ["Metroid"]
        );
    }

    /// Override files of a system (`psx.cfg`) and of a game
    /// (`pgconfig/<game>.<system>.cfg`) can move saves; 3.x did not read them.
    #[test]
    fn differs_from_3x_override_files_of_a_system_and_of_a_game() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().join("mednafen");
        write(
            &base.join("mednafen.cfg"),
            "filesys.path_pgconfig per-game\n",
        );
        write(&base.join("psx.cfg"), "filesys.path_sav sav-psx\n");
        write(
            &base.join("per-game/Tetris.gb.cfg"),
            &format!("filesys.path_sav {}\n", tmp.path().join("tetris").display()),
        );
        write(&base.join(format!("sav-psx/Crash.{HASH}.0.mcr")), "x");
        write(&tmp.path().join("tetris/Tetris.sav"), "x");
        write(&base.join("sav/Metroid.sav"), "x");
        let games = games_of(MEDNAFEN.find_games(Some(&base), &windows(&[])));
        assert_eq!(names_of(&games), ["Crash", "Metroid", "Tetris"]);
    }

    /// An empty `filesys.path_sav` puts saves in the base folder itself
    /// (`GeneratePath`); 3.x did not match the empty value and looked in
    /// `sav`.
    #[test]
    fn differs_from_3x_empty_save_folder_is_the_base_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().join("mednafen");
        write(&base.join("mednafen.cfg"), "filesys.path_sav \n");
        write(&base.join("Metroid.sav"), "x");
        write(&base.join("sav/Zelda.sav"), "x");
        let games = games_of(MEDNAFEN.find_games(Some(&base), &windows(&[])));
        assert_eq!(names_of(&games), ["Metroid"]);
    }

    #[test]
    fn one_game_many_files_and_clean_names() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let sav = tmp.path().join("mednafen/sav");
        for name in [
            format!("Crash Bandicoot (USA).{HASH}.0.mcr"),
            format!("Crash Bandicoot (USA).{HASH}.1.mcr"),
            format!("Crash Bandicoot (USA).{HASH}.mcs"),
            format!("Panzer Dragoon Saga (Europe).{HASH2}.bkr"),
            format!("Panzer Dragoon Saga (Europe).{HASH2}.bcr"),
            "Panzer Dragoon Saga (Europe).smpc".to_owned(),
            "desktop.ini".to_owned(),
        ] {
            write(&sav.join(name), "x");
        }
        let games =
            games_of(MEDNAFEN.find_games(Some(&tmp.path().join("mednafen")), &windows(&[])));
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].game_name, "Crash Bandicoot");
        assert_eq!(games[0].title_id, format!("Crash Bandicoot (USA).{HASH}"));
        assert_eq!(games[0].folders().count(), 2);
        assert_eq!(games[1].game_name, "Panzer Dragoon Saga");
        // The file without hash joins the only hashed save of the ROM.
        assert_eq!(
            games[1].folders().cloned().collect::<Vec<_>>(),
            [
                sav.join(format!("Panzer Dragoon Saga (Europe).{HASH2}.bcr")),
                sav.join(format!("Panzer Dragoon Saga (Europe).{HASH2}.bkr")),
                sav.join("Panzer Dragoon Saga (Europe).smpc"),
            ]
        );
    }

    #[test]
    fn same_cleaned_name_shows_more() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let sav = tmp.path().join("mednafen/sav");
        for name in [
            format!("Final Fantasy VII (USA) (Disc 1).{HASH}.0.mcr"),
            format!("Final Fantasy VII (USA) (Disc 2).{HASH2}.0.mcr"),
            format!("Tetris.{HASH}.sav"),
            format!("Tetris.{HASH2}.sav"),
            "Tetris.rtc".to_owned(),
        ] {
            write(&sav.join(name), "x");
        }
        let games =
            games_of(MEDNAFEN.find_games(Some(&tmp.path().join("mednafen")), &windows(&[])));
        assert_eq!(
            names_of(&games),
            [
                "Final Fantasy VII (USA) (Disc 1)",
                "Final Fantasy VII (USA) (Disc 2)",
                "Tetris",
                "Tetris (01234567)",
                "Tetris (fedcba98)",
            ]
        );
    }

    #[test]
    fn key_files_are_read_like_glib() {
        let text = "# Mednaffe\n[GUI]\nWidth=800\nMedBaseDir = C:\\\\Games\\\\Mednafen\\s1.32 \r\n[EMU]\nMedBaseDir=wrong group\n";
        assert_eq!(
            key_file_string(text, "GUI", "MedBaseDir").as_deref(),
            Some("C:\\Games\\Mednafen 1.32")
        );
        assert_eq!(key_file_string(text, "GUI", "Missing"), None);
        assert_eq!(key_file_string("MedBaseDir=x\n", "GUI", "MedBaseDir"), None);
    }

    /// Mednaffe on Windows: next to `mednafen.exe`, or `mednafen.exe` in
    /// the folder kept in its `mednaffe.conf`. Its games carry its key.
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn mednaffe_finds_the_mednafen_it_starts() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let front = tmp.path().join("mednaffe");
        let emu = tmp.path().join("Mednafen 1.32");
        write(&emu.join(format!("sav/Crash.{HASH}.0.mcr")), "x");
        write(&front.join("sav/Metroid.sav"), "x");
        write(
            &front.join("mednaffe.conf"),
            &format!(
                "[GUI]\nMedBaseDir={}\n",
                emu.display().to_string().replace('\\', "\\\\")
            ),
        );
        let games = games_of(MEDNAFFE.find_games(Some(&front), &windows(&[])));
        assert_eq!(names_of(&games), ["Crash", "Metroid"]);
        assert!(games.iter().all(|g| g.emulator == "mednaffe"));
        // Mednafen itself does not read the front end's file.
        let games = games_of(MEDNAFEN.find_games(Some(&front), &windows(&[])));
        assert_eq!(names_of(&games), ["Metroid"]);
    }

    #[test]
    fn linux_home() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        write(&home.join(".mednafen/sav/Sonic.sav"), "x");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = games_of(MEDNAFEN.find_games(Some(Path::new("/usr/bin")), &ctx));
        assert_eq!(names_of(&games), ["Sonic"]);
    }

    #[test]
    fn linux_save_folder_of_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let saves = tmp.path().join("Mednafen saves");
        write(
            &home.join(".mednafen/mednafen.cfg"),
            &format!("filesys.path_sav {}\n", saves.display()),
        );
        write(&saves.join("Sonic.sav"), "x");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = games_of(MEDNAFEN.find_games(Some(Path::new("/usr/bin")), &ctx));
        assert_eq!(names_of(&games), ["Sonic"]);
    }
}
