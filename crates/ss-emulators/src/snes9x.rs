//! Snes9x (SNES).
//!
//! Snes9x writes a battery save per game, `<ROM name>.srm`, in its SRAM
//! folder. Where that folder is:
//! - Windows (`win32/wconfig.cpp`): the settings file `snes9x.conf` (or
//!   `snes9x.cfg`) next to the executable, `[Settings\Win\Files]
//!   Dir:SRAM`, default `.\Saves` (relative to the executable's folder);
//! - Linux, the GTK build (`gtk/src/gtk_config.cpp`): `snes9x.conf` in
//!   `$XDG_CONFIG_HOME/snes9x` (default `~/.config/snes9x`, also the
//!   Flatpak `com.snes9x.Snes9x`), `[Files] SRAMDirectory`; empty = next to
//!   the ROM (`gtk_file.cpp`), so `[Files] LastDirectory` (the folder of
//!   the last ROM opened) is looked at too.
//!
//! Then the folders 3.x looked at: `Saves` and `saves` next to the
//! executable, `%APPDATA%\Snes9x\Saves` (Linux `~/.local/share/snes9x`,
//! `~/.config/snes9x`, Flatpak; macOS `~/Library/Application
//! Support/Snes9x`). Every `.srm` of those folders is a game (3.x too); a
//! save name found in two folders is listed from the first.

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::consoles::Console;
use crate::toolbox::{names, notes, places, rom_folder, rom_saves, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan, RomSaves, Roms};

/// The Snes9x adapter of the registry.
pub struct Snes9x;

pub static SNES9X: Snes9x = Snes9x;

/// Flathub id of Snes9x.
const FLATPAK_ID: &str = "com.snes9x.Snes9x";
/// The names of the Windows settings file, in the order Snes9x tries them.
const WINDOWS_CONF: [&str; 2] = ["snes9x.conf", "snes9x.cfg"];
/// The folder names 3.x looked for inside each place.
const SAVE_NAMES: [&str; 2] = ["Saves", "saves"];

/// A Snes9x settings file (`conffile.cpp`, `ConfigFile`), read as Snes9x
/// reads it: lines trimmed, `#` and `;` lines are comments, `[Section]`,
/// a line ending in `\` goes on with the next line, `key = value` split at
/// the first `=`, the value ends at a single `#` (the comment Snes9x
/// writes after it; `##` is a `#` of the value), trimmed, one pair of
/// surrounding quotes removed.
#[derive(Debug, Default)]
struct Conf {
    /// `(section, key, value)` in file order.
    entries: Vec<(String, String, String)>,
}

impl Conf {
    fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        notes::settings(path);
        Some(Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        let mut section = String::new();
        let mut lines = text.lines();
        while let Some(first) = lines.next() {
            let mut line = first.trim().to_owned();
            while line.ends_with('\\') {
                line.pop();
                match lines.next() {
                    Some(next) => line.push_str(next.trim()),
                    None => break,
                }
            }
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if line.starts_with('[') {
                if line.ends_with(']') {
                    line[1..line.len() - 1].clone_into(&mut section);
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let mut kept = String::new();
            let mut chars = value.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '#' {
                    if chars.peek() == Some(&'#') {
                        chars.next();
                    } else {
                        break;
                    }
                }
                kept.push(c);
            }
            let kept = kept.trim();
            let kept = if kept.len() >= 2 && kept.starts_with('"') && kept.ends_with('"') {
                &kept[1..kept.len() - 1]
            } else {
                kept
            };
            entries.push((section.clone(), key.trim().to_owned(), kept.to_owned()));
        }
        Self { entries }
    }

    /// The last value of `key` in `section` (names compared without case).
    fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find(|(s, k, _)| s.eq_ignore_ascii_case(section) && k.eq_ignore_ascii_case(key))
            .map(|(_, _, v)| v.as_str())
    }
}

/// The Windows SRAM folder of the copy in `exe_dir`: `Dir:SRAM` of its
/// settings file, relative paths from the executable's folder; the
/// default `.\Saves` when the file or the key is missing.
fn windows_sram_dir(exe_dir: &Path, ctx: &EmuContext) -> PathBuf {
    let value = WINDOWS_CONF
        .iter()
        .find_map(|name| Conf::read(&exe_dir.join(name)))
        .and_then(|conf| {
            conf.get(r"Settings\Win\Files", "Dir:SRAM")
                .map(str::to_owned)
        })
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| r".\Saves".to_owned());
    places::path_from_config(ctx, &value).unwrap_or_else(|| {
        let relative = value
            .trim()
            .trim_start_matches(".\\")
            .trim_start_matches("./");
        places::join_rel(exe_dir, &relative.replace('\\', "/"))
    })
}

impl Snes9x {
    /// The folders that may hold saves, best first (see the module notes).
    fn save_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let home = places::home(ctx);
        let mut out = Vec::new();
        if ctx.os == Os::Windows
            && let Some(dir) = exe_dir
        {
            out.push(windows_sram_dir(dir, ctx));
        }
        if ctx.os == Os::Linux {
            let mut configs: Vec<PathBuf> = Vec::new();
            configs.extend(places::xdg_config_home(ctx).map(|p| p.join("snes9x")));
            configs.extend(home.as_ref().map(|h| {
                h.join(".var")
                    .join("app")
                    .join(FLATPAK_ID)
                    .join("config")
                    .join("snes9x")
            }));
            for conf in configs
                .iter()
                .filter_map(|dir| Conf::read(&dir.join("snes9x.conf")))
            {
                for key in ["SRAMDirectory", "LastDirectory"] {
                    out.extend(
                        conf.get("Files", key)
                            .and_then(|v| places::path_from_config(ctx, v)),
                    );
                }
            }
        }
        let mut places_3x: Vec<PathBuf> = Vec::new();
        places_3x.extend(exe_dir.map(Path::to_path_buf));
        match ctx.os {
            Os::Windows => {
                places_3x.extend(
                    ctx.environ
                        .get_non_empty("APPDATA")
                        .map(|a| PathBuf::from(a).join("Snes9x")),
                );
            }
            Os::Linux => {
                if let Some(home) = &home {
                    places_3x.push(home.join(".local").join("share").join("snes9x"));
                    places_3x.push(home.join(".config").join("snes9x"));
                    places_3x.push(
                        home.join(".var")
                            .join("app")
                            .join(FLATPAK_ID)
                            .join("data")
                            .join("snes9x"),
                    );
                }
            }
            Os::MacOs => {
                if let Some(home) = &home {
                    places_3x.push(
                        home.join("Library")
                            .join("Application Support")
                            .join("Snes9x"),
                    );
                    places_3x.push(home.join(".config").join("snes9x"));
                }
            }
        }
        for place in places_3x {
            out.extend(SAVE_NAMES.iter().map(|name| place.join(name)));
        }
        out
    }

    /// The games found for Snes9x.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let folders = places::existing(Self::save_dirs(exe_dir, ctx));
        let files = folders
            .iter()
            .flat_map(|folder| saves::files_with_extensions(folder, &["srm"]));
        match rom_saves::games(SNES9X.key(), files, names::sanitize_display_name) {
            // 3.x asked for the ROM folder here: the SRAM folder may be
            // empty (next to the ROM) or the saves may sit with the ROMs.
            EmulatorScan::Games(games) if games.is_empty() => EmulatorScan::SavesNextToRoms,
            scan => scan,
        }
    }
}

/// The ROMs Snes9x opens (`win32/wsnes9x.cpp` open filter, plus the
/// archives it reads).
const ROMS: [&str; 9] = ["sfc", "smc", "swc", "fig", "bs", "st", "jma", "zip", "gz"];

fn save_stem(name: &str) -> Option<&str> {
    rom_folder::strip_ending(name, &[".srm"])
}

impl EmulatorAdapter for Snes9x {
    fn key(&self) -> &'static str {
        "snes9x"
    }

    fn display_name(&self) -> &'static str {
        "Snes9x"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// `<ROM name>.srm` next to the ROM.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem,
            roms: Roms::Extensions(&ROMS),
            consoles: &[Console::Snes],
            name: names::sanitize_display_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn names_of(scan: &EmulatorScan) -> Vec<String> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games.iter().map(|g| g.game_name.clone()).collect()
    }

    #[test]
    fn conf_read_like_snes9x() {
        let conf = Conf::parse(
            "# Config file output by snes9x\n\n[Settings\\Win\\Files]\n\
             Dir:SRAM               = D:\\SNES ## Saves  # directory where battery saves go\n\
             Dir:Roms = \" D:\\Roms \"\n; Dir:Lock = TRUE\n[Files]\nSRAMDirectory = /home/u/a\\\nb\n",
        );
        assert_eq!(
            conf.get(r"Settings\Win\Files", "Dir:SRAM"),
            Some(r"D:\SNES # Saves")
        );
        assert_eq!(
            conf.get(r"settings\win\files", "dir:roms"),
            Some(r" D:\Roms ")
        );
        assert_eq!(conf.get(r"Settings\Win\Files", "Dir:Lock"), None);
        assert_eq!(conf.get("Files", "SRAMDirectory"), Some("/home/u/ab"));
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn windows_sram_folder_from_conf() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("emus").join("snes9x");
        let ctx = EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([(
                "APPDATA",
                root.join("appdata").to_str().expect("utf-8"),
            )]),
        };
        // No settings file: the default `.\Saves`.
        assert_eq!(windows_sram_dir(&exe, &ctx), exe.join("Saves"));
        write(
            &exe.join("snes9x.conf"),
            "[Settings\\Win\\Files]\nDir:SRAM = .\\Battery\\SNES  # directory\n",
        );
        assert_eq!(
            windows_sram_dir(&exe, &ctx),
            exe.join("Battery").join("SNES")
        );
        let elsewhere = root.join("SNES Saves");
        write(
            &exe.join("snes9x.conf"),
            &format!(
                "[Settings\\Win\\Files]\nDir:SRAM = {}\n",
                elsewhere.display()
            ),
        );
        write(&elsewhere.join("Super_Metroid (USA).srm"), "a");
        write(&exe.join("Saves").join("Chrono Trigger.srm"), "b");
        assert_eq!(
            names_of(&Snes9x::find_games(Some(&exe), &ctx)),
            ["Super Metroid", "Chrono Trigger"]
        );
    }

    #[test]
    fn nothing_found_asks_for_the_rom_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([(
                "APPDATA",
                tmp.path().join("appdata").to_str().expect("utf-8"),
            )]),
        };
        let exe = tmp.path().join("snes9x");
        assert_eq!(
            Snes9x::find_games(Some(&exe), &ctx),
            EmulatorScan::SavesNextToRoms
        );
    }
}
