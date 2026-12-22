//! `SameBoy` (Game Boy, Game Boy Color).
//!
//! `SameBoy` writes the battery save next to the ROM, with the extension
//! replaced (`SDL/main.c`, `replace_extension`: `Tetris.gb` →
//! `Tetris.sav`); it has no save folder setting and remembers no ROM
//! folder. Its settings file `prefs.bin` (next to the executable, else
//! `SDL_GetPrefPath("", "SameBoy")`: `%APPDATA%\SameBoy`, Linux
//! `~/.local/share/SameBoy`) is the `configuration_t` struct written as it
//! is in memory (`SDL/configuration.h`); its only folder is the boot ROM
//! folder (`bootrom_path`, a NUL-terminated text field), which many users
//! keep with their ROMs. 3.x looked for path texts in that file the same way.
//!
//! The folders looked at, in order (each real folder once):
//! - the folders of the paths in `prefs.bin` (every copy of the file:
//!   next to the executable, the `SDL` folder, and 3.x's
//!   `~/.config/sameboy`);
//! - the executable's folder and its `ROMs`, `Saves`, `GB`, ... (3.x);
//! - the folders 3.x guessed: `Documents`, `Downloads`, `Desktop` with
//!   `ROMs\GB`, `GameBoy`, ...; on Windows the same on every drive plus
//!   `Program Files\SameBoy`, `Emulators\SameBoy`, ...; `%APPDATA%\SameBoy`.
//!   They are only checked for existence (a fixed list, no disk scan).
//!
//! In each folder, the `.sav` and `.srm` files; when there are none, the
//! ones in its sub-folders down to [`WALK`] (3.x walked the whole tree,
//! which on a drive root could take minutes). Every save is a game; a
//! `.sav` and a `.srm` of the same game in one folder are one profile.

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::consoles::Console;
use crate::toolbox::saves::{self, WalkLimit};
use crate::toolbox::{names, notes, places, rom_folder, rom_saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan, RomSaves, Roms};

/// The `SameBoy` adapter of the registry.
pub struct SameBoy;

pub static SAMEBOY: SameBoy = SameBoy;

/// Save file extensions (3.x: `.sav` and `.srm`).
const SAVE_EXTENSIONS: [&str; 2] = ["sav", "srm"];
/// How far below a folder saves are looked for when the folder itself has
/// none (3.x: the whole tree).
pub const WALK: WalkLimit = WalkLimit {
    depth: 3,
    folders: 2000,
};

/// 3.x folder names, kept identical.
const EXE_SUBFOLDERS: [&str; 7] = ["ROMs", "Saves", "roms", "saves", "GB", "GBC", "GameBoy"];
const COMMON_ROM_FOLDERS: [&str; 8] = [
    "ROMs",
    "ROM",
    "Games",
    "Emulation",
    "Emulator ROMs",
    "My ROMs",
    "Game Roms",
    "",
];
const GAMEBOY_FOLDERS: [&str; 7] = [
    "GameBoy",
    "GB",
    "GameBoyColor",
    "GBC",
    "Game Boy Color",
    "Nintendo GameBoy",
    "Nintendo GBC",
];
const APP_FOLDERS: [&str; 2] = ["SameBoy", "sameboy"];
const PROGRAM_FOLDERS: [&str; 5] = [
    "Program Files",
    "Program Files (x86)",
    "Games",
    "Emulators",
    "",
];
const APP_SUBFOLDERS: [&str; 4] = ["ROMs", "Saves", "roms", "saves"];
/// The Flatpak id 3.x looked for.
const FLATPAK_ID: &str = "io.github.sameboy";

/// `base` joined with `parts`, empty parts skipped (3.x `os.path.join`
/// with `""`).
fn join(base: &Path, parts: &[&str]) -> PathBuf {
    let mut out = base.to_path_buf();
    out.extend(parts.iter().filter(|p| !p.is_empty()));
    out
}

/// The `prefs.bin` files `SameBoy` may use, in order.
fn prefs_files(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = exe_dir.map(|d| d.join("prefs.bin")).into_iter().collect();
    let home = places::home(ctx);
    match ctx.os {
        Os::Windows => out.extend(
            ctx.environ
                .get_non_empty("APPDATA")
                .map(|a| join(Path::new(a), &["SameBoy", "prefs.bin"])),
        ),
        Os::Linux => {
            out.extend(places::xdg_data_home(ctx).map(|d| join(&d, &["SameBoy", "prefs.bin"])));
            let mut configs: Vec<PathBuf> = home.iter().map(|h| h.join(".config")).collect();
            configs.extend(places::xdg_config_home(ctx));
            for config in configs {
                for name in ["sameboy", "SameBoy"] {
                    out.push(join(&config, &[name, "prefs.bin"]));
                }
            }
        }
        Os::MacOs => out.extend(home.map(|h| {
            join(
                &h,
                &["Library", "Application Support", "SameBoy", "prefs.bin"],
            )
        })),
    }
    out
}

/// The absolute paths written in a `prefs.bin` (`bootrom_path` and any
/// other text field): each NUL-terminated text, without the bytes of the
/// number fields just before it (the printable end of the piece, from
/// where an absolute path starts: `X:\`, `\\`, `/`).
pub fn prefs_paths(bytes: &[u8], os: Os) -> Vec<String> {
    let mut out = Vec::new();
    for piece in bytes.split(|b| *b == 0) {
        let tail = piece
            .iter()
            .rposition(|b| *b < 0x20 || *b == 0x7f)
            .map_or(piece, |last| &piece[last + 1..]);
        let Ok(text) = std::str::from_utf8(tail) else {
            continue;
        };
        let start = match os {
            Os::Windows => tail.windows(3).position(|w| {
                (w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'\\' | b'/'))
                    || w[..2] == *b"\\\\"
            }),
            // A host path is accepted as it is (Linux rules run on Windows
            // in the parity tests).
            Os::Linux | Os::MacOs if Path::new(text).is_absolute() => Some(0),
            Os::Linux | Os::MacOs => text.find('/'),
        };
        if let Some(start) = start {
            out.push(text[start..].to_owned());
        }
    }
    out
}

/// A `prefs.bin` like the one `SameBoy` writes, with `boot_roms` as its
/// boot ROM folder (fixtures and tests): some number fields, then the text
/// fields of `configuration_t` in order (`filter[32]`,
/// `bootrom_path[4096]`, `audio_driver[16]`, `dmg_palette_name[25]`).
pub fn prefs_bytes(boot_roms: &str) -> Vec<u8> {
    let field = |text: &str, size: usize| {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(size, 0);
        bytes
    };
    let mut out = vec![1, 0, 0, 0, 2, 0, 0, 0, 0x41, 0x7a, 0, 0];
    out.extend(field("NONE", 32));
    out.extend(field(boot_roms, 4096));
    out.extend(field("", 16));
    out.extend(field("Greyscale", 25));
    out.extend([3, 0, 0, 0, 0x7f, 0, 0, 0]);
    out
}

/// The folders 3.x guessed, in its order.
fn guessed_folders(ctx: &EmuContext) -> Vec<PathBuf> {
    let home = places::home(ctx);
    let mut out = Vec::new();
    let rom_and_gb = |out: &mut Vec<PathBuf>, base: &Path| {
        for rom in COMMON_ROM_FOLDERS {
            for gb in GAMEBOY_FOLDERS {
                out.push(join(base, &[rom, gb]));
                out.push(join(base, &[gb]));
            }
        }
    };
    if let Some(home) = &home {
        for doc in ["Documents", "Downloads", "Desktop"] {
            rom_and_gb(&mut out, &home.join(doc));
        }
    }
    match ctx.os {
        Os::Windows => {
            for drive in places::windows_drives(ctx) {
                rom_and_gb(&mut out, &drive);
                for program in PROGRAM_FOLDERS {
                    for app in APP_FOLDERS {
                        let base = join(&drive, &[program, app]);
                        out.push(base.clone());
                        for sub in APP_SUBFOLDERS.iter().chain(&GAMEBOY_FOLDERS) {
                            out.push(base.join(sub));
                        }
                    }
                }
            }
            for var in ["APPDATA", "LOCALAPPDATA"] {
                if let Some(dir) = ctx.environ.get_non_empty(var) {
                    out.push(join(Path::new(dir), &["SameBoy", "Saves"]));
                    out.push(join(Path::new(dir), &["SameBoy"]));
                }
            }
            if let Some(home) = &home {
                out.push(join(home, &["Documents", "SameBoy", "Saves"]));
                out.push(join(home, &["Documents", "SameBoy"]));
            }
        }
        Os::MacOs => {
            if let Some(home) = &home {
                for base in ["Documents", "Applications"] {
                    for rom in COMMON_ROM_FOLDERS {
                        for gb in GAMEBOY_FOLDERS {
                            out.push(join(home, &[base, rom, gb]));
                        }
                    }
                }
                let support = join(home, &["Library", "Application Support", "SameBoy"]);
                out.push(support.join("Saves"));
                out.push(support);
            }
            out.push(PathBuf::from(
                "/Applications/SameBoy.app/Contents/Resources/ROMs",
            ));
        }
        Os::Linux => {
            let mut bases: Vec<PathBuf> = Vec::new();
            if let Some(home) = &home {
                bases.push(home.clone());
                bases.push(join(home, &[".local", "share"]));
                bases.push(home.join(".config"));
            }
            bases.push(PathBuf::from("/usr/share"));
            bases.push(PathBuf::from("/usr/local/share"));
            for base in &bases {
                for rom in COMMON_ROM_FOLDERS {
                    for gb in GAMEBOY_FOLDERS {
                        out.push(join(base, &[rom, gb]));
                    }
                }
                for app in APP_FOLDERS {
                    out.push(join(base, &[app, "Saves"]));
                    out.push(base.join(app));
                }
            }
            if let Some(home) = &home {
                let data = join(home, &[".var", "app", FLATPAK_ID, "data"]);
                out.push(data.join("Saves"));
                out.push(data.join("ROMs"));
                out.push(data);
            }
        }
    }
    out
}

impl SameBoy {
    /// Every folder that may hold saves, in order (see the module notes).
    fn folders(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for prefs in prefs_files(exe_dir, ctx) {
            let Ok(bytes) = std::fs::read(&prefs) else {
                continue;
            };
            notes::settings(&prefs);
            out.extend(
                prefs_paths(&bytes, ctx.os)
                    .iter()
                    .filter_map(|text| places::path_from_config(ctx, text))
                    .filter_map(|path| rom_saves::folder_of(&path)),
            );
        }
        if let Some(dir) = exe_dir {
            out.push(dir.to_path_buf());
            out.extend(EXE_SUBFOLDERS.iter().map(|sub| dir.join(sub)));
        }
        out.extend(guessed_folders(ctx));
        places::existing(out)
    }

    /// The games found for `SameBoy`.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let files = Self::folders(exe_dir, ctx).into_iter().flat_map(|folder| {
            let top = saves::files_with_extensions(&folder, &SAVE_EXTENSIONS);
            if top.is_empty() {
                saves::files_with_extensions_below(&folder, &SAVE_EXTENSIONS, WALK)
            } else {
                top
            }
        });
        match rom_saves::games(SAMEBOY.key(), files, names::strip_language_list) {
            // SameBoy always saves next to the ROM: ask for the ROM folder.
            EmulatorScan::Games(games) if games.is_empty() => EmulatorScan::SavesNextToRoms,
            scan => scan,
        }
    }
}

/// The ROMs `SameBoy` opens (`SDL/main.c` and the Cocoa document types).
const ROMS: [&str; 4] = ["gb", "gbc", "sgb", "isx"];

fn save_stem(name: &str) -> Option<&str> {
    rom_folder::strip_ending(name, &[".sav", ".srm"])
}

impl EmulatorAdapter for SameBoy {
    fn key(&self) -> &'static str {
        "sameboy"
    }

    fn display_name(&self) -> &'static str {
        "SameBoy"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// `<ROM name>.sav` (or `.srm`) next to the ROM.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem,
            roms: Roms::Extensions(&ROMS),
            consoles: &[Console::GameBoy],
            name: names::strip_language_list,
        })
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

    fn games(scan: &EmulatorScan) -> Vec<(String, String, Vec<PathBuf>)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
            .iter()
            .map(|g| {
                (
                    g.title_id.clone(),
                    g.game_name.clone(),
                    g.folders().cloned().collect(),
                )
            })
            .collect()
    }

    fn windows(root: &Path, drives: &[&Path]) -> EmuContext {
        let drives: Vec<String> = drives.iter().map(|d| d.display().to_string()).collect();
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
                (places::DRIVES_VAR, drives.join(";").as_str()),
            ]),
        }
    }

    #[test]
    fn prefs_paths_are_the_text_fields() {
        let bytes = prefs_bytes(r"D:\GB ROMs\boot");
        assert_eq!(prefs_paths(&bytes, Os::Windows), [r"D:\GB ROMs\boot"]);
        let bytes = prefs_bytes("/home/u/gb/boot");
        assert_eq!(prefs_paths(&bytes, Os::Linux), ["/home/u/gb/boot"]);
        assert_eq!(
            prefs_paths(&prefs_bytes(""), Os::Windows),
            Vec::<String>::new()
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn saves_next_to_roms_from_prefs_and_drives() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let roms = root.join("GB Collection");
        write(
            &root.join("appdata").join("SameBoy").join("prefs.bin"),
            &prefs_bytes(&roms.join("boot").display().to_string()),
        );
        fs::create_dir_all(roms.join("boot")).expect("mkdir");
        // The boot ROM folder holds no saves: the ones below it count.
        let sav = roms
            .join("boot")
            .join("Red")
            .join("Pokemon Red (En,Fr).sav");
        let srm = roms
            .join("boot")
            .join("Red")
            .join("Pokemon Red (En,Fr).srm");
        write(&sav, b"a");
        write(&srm, b"b");
        // A drive with `ROMs\GB` (3.x guess).
        let drive = root.join("D");
        let tetris = drive.join("ROMs").join("GB").join("Tetris.sav");
        write(&tetris, b"c");
        let found = games(&SameBoy::find_games(None, &windows(root, &[&drive])));
        assert_eq!(
            found,
            [
                (
                    "Pokemon Red (En,Fr)".into(),
                    "Pokemon Red".into(),
                    vec![sav, srm]
                ),
                ("Tetris".into(), "Tetris".into(), vec![tetris]),
            ]
        );
    }

    #[test]
    fn differs_from_3x_walk_is_bounded() {
        // 3.x walked the whole tree below a folder named in `prefs.bin`
        // (a boot ROM folder on a drive root would scan the drive). 4.0
        // looks [`WALK`] levels down at most.
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("emus").join("SameBoy");
        fs::create_dir_all(&exe).expect("mkdir");
        let near = exe.join("a").join("b").join("c").join("Near.sav");
        write(&near, b"a");
        write(
            &exe.join("a").join("b").join("c").join("d").join("Far.sav"),
            b"b",
        );
        let found = games(&SameBoy::find_games(Some(&exe), &windows(root, &[])));
        assert_eq!(found, [("Near".into(), "Near".into(), vec![near])]);
    }

    #[test]
    fn nothing_found_asks_for_the_rom_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            SameBoy::find_games(None, &windows(tmp.path(), &[])),
            EmulatorScan::SavesNextToRoms
        );
    }
}
