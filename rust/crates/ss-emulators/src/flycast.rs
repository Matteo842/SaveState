//! Flycast standalone (Sega Dreamcast, Naomi, Atomiswave). The `RetroArch`
//! Flycast core is in [`crate::retroarch`].
//!
//! What Flycast itself does (github.com/flyinghead/flycast, `master` of
//! 2026-12-19, read on 2026-12-20):
//! - **Folders** (`core/windows/winmain.cpp` `setupPath`,
//!   `core/linux-dist/main.cpp`, `shell/apple/emulator-osx/.../osx-main.mm`,
//!   `core/stdclass.cpp`): a config folder (`emu.cfg`) and a data folder
//!   (saves, BIOS). Windows: the executable's folder and its `data`
//!   sub-folder (always portable; there is no `%APPDATA%` folder). Linux:
//!   `$XDG_CONFIG_HOME/flycast` (default `~/.config/flycast`) and
//!   `$XDG_DATA_HOME/flycast` (default `~/.local/share/flycast`); the
//!   Flatpak `org.flycast.Flycast` the same under `~/.var/app/<id>/config`
//!   and `data`. macOS: `~/.flycast/` if it exists, else
//!   `~/Library/Application Support/Flycast/`, data in its `data`.
//! - **Settings** (`core/cfg/cfg.cpp`, `core/cfg/ini.cpp`,
//!   `core/cfg/option.cpp`): `emu.cfg` in the config folder, INI lines
//!   `key = value` read as [`parse_config`] does. Section `[config]`:
//!   `Dreamcast.VMUPath` (VMU folder, empty = data folder) and
//!   `Dreamcast.SavePath` (arcade saves folder, empty = data folder), set
//!   in Settings > General.
//! - **VMUs** (`core/oslib/oslib.cpp` `hostfs::getVmuPath`): a 128 KiB
//!   image per VMU, `vmu_save_<port><slot>.bin` (`A1`...`D2`), shared by
//!   every game. With "Per-game VMU A1" (`PerGameVmu`, on by default) the
//!   VMU in A1 is one per game: `<game id>_vmu_save_A1.bin` (the product
//!   number of the disc, `MK-51035`, with ` /\:*?|<>"` turned into `_`),
//!   before that `<ROM file name>_vmu_save_A1.bin`
//!   (`Crazy Taxi (USA).gdi_vmu_save_A1.bin`, still read). Written in the
//!   VMU folder, else the data folder; old VMUs are also read from the
//!   config folder ("VMU saves used to be stored in .reicast") and next to
//!   the ROM (only read, never written there: not looked at).
//! - **Arcade saves** (Naomi, Naomi 2, Atomiswave, System SP;
//!   `hostfs::getArcadeFlashPath` = `<SavePath or data folder>/<ROM file
//!   name>`): `.nvmem` (`core/hw/flashrom/nvmem.cpp`; `-main.nvmem` for
//!   the Derby Owners Club main board), `.nvmem2` (Atomiswave),
//!   `.eeprom`, `-main.eeprom` (`core/hw/maple/maple_jvs.cpp`),
//!   `-jp|-us|-exp.eeprom` and `.rfid<n>` (`core/hw/naomi/systemsp.cpp`,
//!   `dinokich.cpp`), `.card`, `-p<n>.card` (card readers), `-hopper.bin`
//!   (`hopper.cpp`). `mvsc2.zip` gives `mvsc2.zip.nvmem` and
//!   `mvsc2.zip.eeprom`.
//! - Never next to the ROMs: there is no such choice, so no
//!   [`EmulatorScan::SavesNextToRoms`]. Not saves: save states
//!   (`<ROM>.state`, 3.x did not keep them either), the Dreamcast system
//!   flash `dc_nvmem.bin` (clock and console settings), BIOS files.
//!
//! One game = every file of one ROM (or one game id) in those folders;
//! the shared VMUs (all games on the same files) are one entry,
//! `vmu_save`, as for the `RetroArch` core. A file name found in two
//! folders is taken from the first, the one Flycast uses. Names: the ROM
//! file name cleaned as for the other emulators (`Crazy Taxi (USA).gdi` →
//! `Crazy Taxi`); a per-game VMU of a game id gets the name the game wrote
//! in its save ([`vmu`]), else the game id.
//!
//! Then the folders 3.x looked at: `data`, `saves`, `VMU`, `save`, `user`
//! next to the executable, Windows `Documents\Flycast\saves|data`,
//! `AppData\Roaming\Flycast\saves|data`, `%LOCALAPPDATA%\Flycast\saves|data`,
//! Linux `~/.local/share/flycast/data`, `~/.flycast/data`,
//! `~/.config/flycast/data`, macOS `~/Library/Application
//! Support/Flycast/data`. Its `RetroArch` folders are left to the
//! `RetroArch` port.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, vmu};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The Flycast adapter of the registry.
pub struct Flycast;

pub static FLYCAST: Flycast = Flycast;

/// Flathub id of Flycast.
const FLATPAK_ID: &str = "org.flycast.Flycast";
/// The settings file in the config folder.
const CONFIG_FILE: &str = "emu.cfg";
/// The section of the settings that are not per game.
const SECTION: &str = "config";
/// Title id and name of the shared VMUs (as the `RetroArch` port).
pub const SHARED_VMU: &str = "vmu_save";
/// The end of a per-game VMU (lower case).
const GAME_VMU_END: &str = "_vmu_save_a1.bin";
/// The folders 3.x looked at next to the executable.
const EXE_FOLDERS_3X: [&str; 5] = ["data", "saves", "VMU", "save", "user"];
/// What an arcade save adds after the ROM file name before its extension
/// (Derby main board, System SP regions).
const ARCADE_TAGS: [&str; 4] = ["-main", "-jp", "-us", "-exp"];

/// `emu.cfg` as Flycast's `IniFile::load` reads it: `(section, key)` →
/// value, names compared with case, the last line of a key wins. Lines
/// starting with `;` (after white space) are comments; the key is trimmed;
/// the value is the rest of the line after `=` without one space, and
/// without its quotes when it starts with `"` (up to the last `"`).
pub fn parse_config(text: &str) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    let mut section = String::new();
    for line in text.split('\n') {
        // The file is opened as text: Windows drops the `\r`.
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                rest[..end].clone_into(&mut section);
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim_matches([' ', '\t']);
        if key.is_empty() {
            continue;
        }
        let value = value.strip_prefix(' ').unwrap_or(value);
        let value = match value.strip_prefix('"') {
            Some(inner) => match inner.rfind('"') {
                Some(end) => &inner[..end],
                None => inner,
            },
            None => value,
        };
        out.insert((section.clone(), key.to_owned()), value.to_owned());
    }
    out
}

/// Whose save a file of a Flycast folder is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owner {
    /// The shared VMUs `vmu_save_<port><slot>.bin`.
    SharedVmu,
    /// The game started from this ROM file (`mvsc2.zip`,
    /// `Crazy Taxi (USA).gdi`).
    Rom(String),
    /// The Dreamcast game with this game id (`MK-51035`).
    GameId(String),
}

/// `name` without `end`, compared without case.
fn strip_end_ci<'a>(name: &'a str, end: &str) -> Option<&'a str> {
    let cut = name.len().checked_sub(end.len())?;
    (name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(end)).then(|| &name[..cut])
}

/// A ROM file name: something before an extension.
fn is_rom_file(name: &str) -> bool {
    name.rfind('.')
        .is_some_and(|dot| dot > 0 && dot + 1 < name.len())
}

/// The ROM file name of an arcade save name without its extension
/// (`mvsc2.zip-main` → `mvsc2.zip`).
fn arcade_rom(base: &str) -> &str {
    let tagged = ARCADE_TAGS
        .iter()
        .find_map(|tag| strip_end_ci(base, tag))
        .or_else(|| {
            // `-p1.card`: the player of a card reader.
            let bytes = base.as_bytes();
            let n = bytes.len();
            (n > 3
                && bytes[n - 3] == b'-'
                && bytes[n - 2].eq_ignore_ascii_case(&b'p')
                && bytes[n - 1].is_ascii_digit())
            .then(|| &base[..n - 3])
        });
    tagged.filter(|rom| is_rom_file(rom)).unwrap_or(base)
}

/// Whose save the file `name` is; `None` when Flycast does not write it
/// as a save.
pub fn owner(name: &str) -> Option<Owner> {
    let lower = name.to_ascii_lowercase();
    if let Some(port) = lower
        .strip_prefix("vmu_save_")
        .and_then(|rest| rest.strip_suffix(".bin"))
        && let [port, slot] = port.as_bytes()
        && (b'a'..=b'd').contains(port)
        && matches!(slot, b'1' | b'2')
    {
        return Some(Owner::SharedVmu);
    }
    if let Some(prefix) = strip_end_ci(name, GAME_VMU_END).filter(|p| !p.is_empty()) {
        return Some(if is_rom_file(prefix) {
            Owner::Rom(prefix.to_owned())
        } else {
            Owner::GameId(prefix.to_owned())
        });
    }
    let (base, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    let rom = match ext.as_str() {
        "nvmem" | "nvmem2" | "eeprom" | "card" => arcade_rom(base),
        rfid if rfid.len() > 4
            && rfid.starts_with("rfid")
            && rfid[4..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            arcade_rom(base)
        }
        "bin" => strip_end_ci(base, "-hopper")?,
        _ => return None,
    };
    is_rom_file(rom).then(|| Owner::Rom(rom.to_owned()))
}

/// The config and data folders of one Flycast.
struct Install {
    config: PathBuf,
    data: PathBuf,
}

/// The Flycast installs of this system (see the module notes).
fn installs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<Install> {
    let home = places::home(ctx);
    match ctx.os {
        Os::Windows => exe_dir
            .map(|dir| Install {
                config: dir.to_path_buf(),
                data: dir.join("data"),
            })
            .into_iter()
            .collect(),
        Os::Linux => {
            let mut out = Vec::new();
            if let (Some(config), Some(data)) =
                (places::xdg_config_home(ctx), places::xdg_data_home(ctx))
            {
                out.push(Install {
                    config: config.join("flycast"),
                    data: data.join("flycast"),
                });
            }
            if let Some(home) = &home {
                let app = home.join(".var").join("app").join(FLATPAK_ID);
                out.push(Install {
                    config: app.join("config").join("flycast"),
                    data: app.join("data").join("flycast"),
                });
            }
            out
        }
        Os::MacOs => home
            .map(|home| {
                let dot = home.join(".flycast");
                let config = if dot.exists() {
                    dot
                } else {
                    home.join("Library")
                        .join("Application Support")
                        .join("Flycast")
                };
                Install {
                    data: config.join("data"),
                    config,
                }
            })
            .into_iter()
            .collect(),
    }
}

/// A folder of `emu.cfg`: absolute as Flycast writes it; on Windows a
/// relative one (written by hand) is taken from the executable's folder,
/// where Flycast starts.
fn config_folder(ctx: &EmuContext, value: &str, exe_dir: Option<&Path>) -> Option<PathBuf> {
    if value.trim().is_empty() {
        return None;
    }
    places::path_from_config(ctx, value).or_else(|| match (ctx.os, exe_dir) {
        (Os::Windows, Some(dir)) => Some(places::join_rel(dir, &value.trim().replace('\\', "/"))),
        _ => None,
    })
}

/// The folders 3.x looked at (see the module notes).
fn folders_3x(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        exe_dir.map_or_default(|dir| EXE_FOLDERS_3X.iter().map(|name| dir.join(name)).collect());
    let Some(home) = places::home(ctx) else {
        return out;
    };
    match ctx.os {
        Os::Windows => {
            let mut bases = vec![
                home.join("Documents").join("Flycast"),
                home.join("AppData").join("Roaming").join("Flycast"),
            ];
            if let Some(local) = ctx.environ.get_non_empty("LOCALAPPDATA") {
                bases.push(Path::new(local).join("Flycast"));
            }
            for base in bases {
                out.push(base.join("saves"));
                out.push(base.join("data"));
            }
        }
        Os::Linux => {
            out.push(
                home.join(".local")
                    .join("share")
                    .join("flycast")
                    .join("data"),
            );
            out.push(home.join(".flycast").join("data"));
            out.push(home.join(".config").join("flycast").join("data"));
        }
        Os::MacOs => out.push(
            home.join("Library")
                .join("Application Support")
                .join("Flycast")
                .join("data"),
        ),
    }
    out
}

impl Flycast {
    /// The folders that may hold saves, best first.
    fn save_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for install in installs(exe_dir, ctx) {
            let file = install.config.join(CONFIG_FILE);
            let config = std::fs::read(&file)
                .inspect(|_| notes::settings(&file))
                .map_or_default(|bytes| parse_config(&String::from_utf8_lossy(&bytes)));
            for key in ["Dreamcast.VMUPath", "Dreamcast.SavePath"] {
                if let Some(value) = config.get(&(SECTION.to_owned(), key.to_owned())) {
                    out.extend(config_folder(ctx, value, exe_dir));
                }
            }
            out.push(install.data);
            out.push(install.config);
        }
        out.extend(folders_3x(exe_dir, ctx));
        out
    }

    /// The games found for Flycast.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        // Files by owner (the key without case), from the first folder
        // that has each file name.
        let mut found: BTreeMap<(u8, String), (Owner, Vec<PathBuf>)> = BTreeMap::new();
        let mut seen = HashSet::new();
        for folder in places::existing(Self::save_dirs(exe_dir, ctx)) {
            let Ok(read) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut files: Vec<PathBuf> = read
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for file in files {
                let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !seen.insert(name.to_lowercase()) {
                    notes::left_out(&file, notes::ALREADY_FOUND);
                    continue;
                }
                let Some(owner) = owner(name) else {
                    continue;
                };
                if is_empty_vmu(&owner, name, &file) {
                    notes::left_out(&file, "it is a memory card with nothing on it");
                    continue;
                }
                let key = match &owner {
                    Owner::SharedVmu => (0, String::new()),
                    Owner::Rom(rom) => (1, rom.to_lowercase()),
                    Owner::GameId(id) => (2, id.to_lowercase()),
                };
                found
                    .entry(key)
                    .or_insert_with(|| (owner, Vec::new()))
                    .1
                    .push(file);
            }
        }
        let mut games: Vec<(Owner, EmulatorGame)> = found
            .into_values()
            .filter_map(|(owner, files)| Some((owner.clone(), game(&owner, files)?)))
            .collect();
        unique_names(&mut games);
        let mut games: Vec<EmulatorGame> = games.into_iter().map(|(_, game)| game).collect();
        games.sort_by(|a, b| {
            (a.game_name.to_lowercase(), &a.title_id)
                .cmp(&(b.game_name.to_lowercase(), &b.title_id))
        });
        EmulatorScan::Games(games)
    }
}

/// A VMU with no file on it: Flycast creates one for every game started
/// (and for every VMU plugged in), there is nothing to back up. A file
/// that is not a readable VMU is kept.
fn is_empty_vmu(owner: &Owner, name: &str, path: &Path) -> bool {
    let vmu_file = matches!(owner, Owner::SharedVmu) || strip_end_ci(name, GAME_VMU_END).is_some();
    vmu_file
        && std::fs::read(path)
            .ok()
            .and_then(|image| vmu::files(&image))
            .is_some_and(|files| files.is_empty())
}

/// The ROM file name without its extension.
fn rom_stem(rom: &str) -> &str {
    rom.rfind('.')
        .filter(|d| *d > 0)
        .map_or(rom, |dot| &rom[..dot])
}

/// The name a game wrote in the per-game VMU `path` (its first save that
/// is not a VMU mini-game, else any file), as the description of its
/// header, else the file name on the VMU.
fn vmu_game_name(path: &Path) -> Option<String> {
    let files = vmu::files(&std::fs::read(path).ok()?)?;
    let file = files
        .iter()
        .find(|f| !f.mini_game)
        .or_else(|| files.first())?;
    let name = if file.description.is_empty() {
        &file.name
    } else {
        &file.description
    };
    Some(names::clean_title(name))
}

/// The list entry of one owner's files.
fn game(owner: &Owner, files: Vec<PathBuf>) -> Option<EmulatorGame> {
    let (title_id, game_name) = match owner {
        Owner::SharedVmu => (SHARED_VMU.to_owned(), SHARED_VMU.to_owned()),
        Owner::Rom(rom) => (rom.clone(), names::sanitize_display_name(rom_stem(rom))),
        Owner::GameId(id) => (
            id.clone(),
            vmu_game_name(&files[0])
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| id.clone()),
        ),
    };
    let mut files = files.into_iter();
    Some(EmulatorGame {
        emulator: FLYCAST.key(),
        title_id,
        game_name,
        folder_label: String::new(),
        label_in_name: false,
        save_folder: files.next()?,
        extra_folders: files.collect(),
    })
}

/// Two games with the same name: a ROM keeps its whole name
/// (`Crazy Taxi (USA)`), a game id is added to the name
/// (`Sonic Adventure (MK-51000)`).
fn unique_names(games: &mut [(Owner, EmulatorGame)]) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for (_, game) in games.iter() {
        *count.entry(game.game_name.to_lowercase()).or_default() += 1;
    }
    for (owner, game) in games.iter_mut() {
        if count[&game.game_name.to_lowercase()] < 2 {
            continue;
        }
        game.game_name = match owner {
            Owner::Rom(rom) => rom_stem(rom).to_owned(),
            Owner::SharedVmu | Owner::GameId(_) => {
                format!("{} ({})", game.game_name, game.title_id)
            }
        };
    }
}

impl EmulatorAdapter for Flycast {
    fn key(&self) -> &'static str {
        "flycast"
    }

    fn display_name(&self) -> &'static str {
        "Flycast"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    fn ctx(os: Os, pairs: &[(&str, &Path)]) -> EmuContext {
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (*k, v.to_str().expect("utf-8")))
            .collect();
        EmuContext {
            os,
            environ: Environ::from_pairs(pairs),
        }
    }

    /// `(name, title id, files)` of every game.
    fn found(scan: EmulatorScan) -> Vec<(String, String, Vec<PathBuf>)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("no games");
        };
        games
            .into_iter()
            .map(|g| {
                let files = g.folders().cloned().collect();
                (g.game_name, g.title_id, files)
            })
            .collect()
    }

    #[test]
    fn config_read_as_flycast_reads_it() {
        let config = parse_config(
            "[config]\r\nDreamcast.VMUPath = D:\\VMU \r\n; Dreamcast.SavePath = X:\\\r\n\
             Dreamcast.SavePath = \"E:\\Arcade saves\" \r\n  PerGameVmu = yes\n\
             dreamcast.vmupath = lower\n[audio]\nDreamcast.VMUPath = other\n\
             [config]\nDreamcast.ContentPath = a;b\nDreamcast.ContentPath = c\n",
        );
        let get = |s: &str, k: &str| config.get(&(s.to_owned(), k.to_owned())).cloned();
        // The trailing space is part of the value; quotes up to the last one.
        assert_eq!(get("config", "Dreamcast.VMUPath"), Some(r"D:\VMU ".into()));
        assert_eq!(
            get("config", "Dreamcast.SavePath"),
            Some(r"E:\Arcade saves".into())
        );
        assert_eq!(get("config", "PerGameVmu"), Some("yes".into()));
        assert_eq!(get("audio", "Dreamcast.VMUPath"), Some("other".into()));
        assert_eq!(get("config", "Dreamcast.ContentPath"), Some("c".into()));
    }

    #[test]
    fn owners_of_file_names() {
        let rom = |r: &str| Some(Owner::Rom(r.to_owned()));
        assert_eq!(owner("vmu_save_A1.bin"), Some(Owner::SharedVmu));
        assert_eq!(owner("VMU_SAVE_d2.BIN"), Some(Owner::SharedVmu));
        assert_eq!(owner("vmu_save_E1.bin"), None);
        assert_eq!(owner("vmu_save_A3.bin"), None);
        assert_eq!(
            owner("MK-51035_vmu_save_A1.bin"),
            Some(Owner::GameId("MK-51035".into()))
        );
        assert_eq!(
            owner("Crazy Taxi (USA).gdi_vmu_save_A1.bin"),
            rom("Crazy Taxi (USA).gdi")
        );
        // Only A1 is per game.
        assert_eq!(owner("MK-51035_vmu_save_A2.bin"), None);
        assert_eq!(owner("mvsc2.zip.nvmem"), rom("mvsc2.zip"));
        assert_eq!(owner("mvsc2.zip.eeprom"), rom("mvsc2.zip"));
        assert_eq!(owner("kofxi.zip.nvmem2"), rom("kofxi.zip"));
        assert_eq!(owner("derbyoc.zip-main.nvmem"), rom("derbyoc.zip"));
        assert_eq!(owner("derbyoc.zip-main.eeprom"), rom("derbyoc.zip"));
        assert_eq!(owner("isshoni.zip-jp.eeprom"), rom("isshoni.zip"));
        assert_eq!(owner("dinokich.zip-us.rfid0"), rom("dinokich.zip"));
        assert_eq!(owner("initd.zip.card"), rom("initd.zip"));
        assert_eq!(owner("wccf.zip-p2.card"), rom("wccf.zip"));
        assert_eq!(owner("unomedal.zip-hopper.bin"), rom("unomedal.zip"));
        // Not saves: system flash, BIOS, states, a name without a ROM.
        assert_eq!(owner("dc_nvmem.bin"), None);
        assert_eq!(owner("dc_boot.bin"), None);
        assert_eq!(owner("naomi.zip"), None);
        assert_eq!(owner("Crazy Taxi (USA).state"), None);
        assert_eq!(owner("notes.nvmem"), None);
        assert_eq!(owner(".nvmem"), None);
    }

    #[test]
    fn games_of_the_windows_layout() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("flycast");
        let data = exe.join("data");
        write(&exe.join("flycast.exe"), b"");
        write(&exe.join("emu.cfg"), b"[config]\nDreamcast.VMUPath = \n");
        write(
            &data.join("MK-51035_vmu_save_A1.bin"),
            &vmu::build(&[("CRAZYTAXI___", "CRAZY TAXI")]),
        );
        // Empty VMUs (Flycast makes one for every game started): no save.
        write(&data.join("T-8111D-50_vmu_save_A1.bin"), &vmu::build(&[]));
        write(&data.join("vmu_save_A1.bin"), &vmu::build(&[]));
        let shared = vmu::build(&[("SONICADV_SYS", "SONIC ADVENTURE")]);
        write(&data.join("vmu_save_A2.bin"), &shared);
        // Not a VMU image: kept.
        write(&data.join("vmu_save_C1.bin"), b"x");
        write(&data.join("mvsc2.zip.nvmem"), b"x");
        write(&data.join("mvsc2.zip.eeprom"), b"x");
        write(&data.join("mvsc2.zip.state"), b"x");
        write(&data.join("dc_nvmem.bin"), b"x");
        // An old VMU in the config folder.
        write(&exe.join("vmu_save_B1.bin"), &shared);
        // The same file name in the config folder: the data one is used.
        write(&exe.join("vmu_save_A1.bin"), &shared);
        let ctx = ctx(Os::Windows, &[("USERPROFILE", &tmp.path().join("home"))]);
        assert_eq!(
            found(Flycast::find_games(Some(&exe), &ctx)),
            [
                (
                    "CRAZY TAXI".into(),
                    "MK-51035".into(),
                    vec![data.join("MK-51035_vmu_save_A1.bin")]
                ),
                (
                    "mvsc2".into(),
                    "mvsc2.zip".into(),
                    vec![data.join("mvsc2.zip.eeprom"), data.join("mvsc2.zip.nvmem")]
                ),
                (
                    SHARED_VMU.into(),
                    SHARED_VMU.into(),
                    vec![
                        data.join("vmu_save_A2.bin"),
                        data.join("vmu_save_C1.bin"),
                        exe.join("vmu_save_B1.bin"),
                    ]
                ),
            ]
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn folders_of_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("flycast");
        let vmus = tmp.path().join("VMU");
        write(
            &exe.join("emu.cfg"),
            format!(
                "[config]\nDreamcast.VMUPath = {}\nDreamcast.SavePath = arcade\n",
                vmus.display()
            )
            .as_bytes(),
        );
        write(&vmus.join("vmu_save_A1.bin"), b"new");
        write(&exe.join("data").join("vmu_save_A1.bin"), b"old");
        write(&exe.join("arcade").join("ikaruga.zip.nvmem"), b"x");
        let ctx = ctx(Os::Windows, &[]);
        let games = found(Flycast::find_games(Some(&exe), &ctx));
        let files: Vec<Vec<PathBuf>> = games.into_iter().map(|g| g.2).collect();
        assert_eq!(
            files,
            [
                vec![exe.join("arcade").join("ikaruga.zip.nvmem")],
                vec![vmus.join("vmu_save_A1.bin")],
            ]
        );
    }

    #[test]
    fn linux_folders_of_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let vmus = tmp.path().join("VMU");
        let arcade = tmp.path().join("arcade saves");
        write(
            &home.join(".config/flycast/emu.cfg"),
            format!(
                "[config]\nDreamcast.VMUPath = {}\nDreamcast.SavePath = {}\n",
                vmus.display(),
                arcade.display()
            )
            .as_bytes(),
        );
        write(&vmus.join("vmu_save_A1.bin"), b"new");
        write(&home.join(".local/share/flycast/vmu_save_A1.bin"), b"old");
        write(&arcade.join("ikaruga.zip.nvmem"), b"x");
        let linux = ctx(Os::Linux, &[("HOME", &home)]);
        let games = found(Flycast::find_games(None, &linux));
        let files: Vec<Vec<PathBuf>> = games.into_iter().map(|g| g.2).collect();
        assert_eq!(
            files,
            [
                vec![arcade.join("ikaruga.zip.nvmem")],
                vec![vmus.join("vmu_save_A1.bin")],
            ]
        );
    }

    #[test]
    fn same_names_are_told_apart() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("flycast");
        let data = exe.join("data");
        write(&data.join("Crazy Taxi (USA).gdi_vmu_save_A1.bin"), b"x");
        write(&data.join("Crazy Taxi (Europe).cdi_vmu_save_A1.bin"), b"x");
        let sonic = vmu::build(&[("SONICADV_SYS", "SONIC ADVENTURE")]);
        write(&data.join("MK-51000_vmu_save_A1.bin"), &sonic);
        write(&data.join("HDR-0001_vmu_save_A1.bin"), &sonic);
        let names: Vec<String> = found(Flycast::find_games(Some(&exe), &ctx(Os::Windows, &[])))
            .into_iter()
            .map(|g| g.0)
            .collect();
        assert_eq!(
            names,
            [
                "Crazy Taxi (Europe)",
                "Crazy Taxi (USA)",
                "SONIC ADVENTURE (HDR-0001)",
                "SONIC ADVENTURE (MK-51000)",
            ]
        );
    }

    #[test]
    fn linux_and_macos_folders() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        write(
            &home.join(".local/share/flycast/vmu_save_A1.bin"),
            &vmu::build(&[("CHUCHU_ROCKET", "ChuChu Rocket!")]),
        );
        write(
            &home.join(".var/app/org.flycast.Flycast/data/flycast/ikaruga.zip.nvmem"),
            b"x",
        );
        let linux = ctx(Os::Linux, &[("HOME", &home)]);
        let files: Vec<PathBuf> = found(Flycast::find_games(None, &linux))
            .into_iter()
            .flat_map(|g| g.2)
            .collect();
        assert_eq!(
            files,
            [
                home.join(".var/app/org.flycast.Flycast/data/flycast/ikaruga.zip.nvmem"),
                home.join(".local/share/flycast/vmu_save_A1.bin"),
            ]
        );
        let support = home.join("Library/Application Support/Flycast");
        write(&support.join("data/vmu_save_A1.bin"), b"x");
        let mac = ctx(Os::MacOs, &[("HOME", &home)]);
        assert_eq!(installs(None, &mac)[0].data, support.join("data"));
        // `~/.flycast` wins once it exists.
        fs::create_dir_all(home.join(".flycast")).expect("mkdir");
        assert_eq!(installs(None, &mac)[0].data, home.join(".flycast/data"));
    }
}
