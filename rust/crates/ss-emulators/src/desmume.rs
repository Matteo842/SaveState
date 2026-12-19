//! `DeSmuME` (Nintendo DS).
//!
//! What `DeSmuME` itself does (github.com/TASEmulators/desmume, `master`
//! of 2026-11-22, read on 2026-12-20):
//! - one battery save per game, `<ROM name without extension>.dsv`, in
//!   the battery folder (`mc.cpp`, `BackupDevice::reset`:
//!   `path.getpathnoext(path.BATTERY, ...)` + `.dsv`). With the "backup
//!   save" option it also copies the old save to `<name>.dsv.bak` when a
//!   game starts: a copy, not backed up. A no$gba `<name>.sav` there is
//!   only read once and turned into the `.dsv`;
//! - Windows (`path.cpp`, `frontend/windows/winutil.cpp`): the settings
//!   file is `desmume.ini` next to the executable (UTF-16 with a BOM: the
//!   file is created with `FF FE` and written with
//!   `WritePrivateProfileStringW`), `[PathSettings] Battery`, default
//!   `.\Battery`; a value that is not rooted (no `\`, `/` or `X:` at the
//!   start) is relative to the executable's folder, an empty one is that
//!   folder itself. There is no "next to the ROM" choice: the folder is
//!   always this one (the user may pick the ROM folder in the dialog;
//!   then only the `.dsv` files of that one folder are listed, never its
//!   sub-folders). Run from the temp folder (a zip opened in Explorer)
//!   it uses `%LOCALAPPDATA%\DeSmuME` instead: not followed, such a copy
//!   is gone once the zip is closed;
//! - Linux, the GTK and CLI builds (`path.cpp`, `LoadModulePath`,
//!   `GetDefaultPath`): every folder is `g_get_user_config_dir()/desmume`,
//!   `$XDG_CONFIG_HOME/desmume` (default `~/.config/desmume`), saves
//!   straight in it; the Flatpak `org.desmume.DeSmuME` (no access to the
//!   home folder) has `~/.var/app/org.desmume.DeSmuME/config/desmume`;
//! - macOS, the Cocoa app (`frontend/cocoa/cocoa_file.mm`,
//!   `FileTypeInfo.plist`): `~/Library/Application
//!   Support/DeSmuME/<version>/Battery` (`0.9.14`, `0.9.13`, ...), newest
//!   version first. Only 0.9.7 (2011) saved next to the ROM: not
//!   followed, the ROM folders are not looked at (see melonDS).
//!
//! Then the folders 3.x looked at: `Battery`, `battery`, `Saves`, `saves`
//! next to the executable, `%APPDATA%\DeSmuME\Battery|Saves` (Linux
//! `~/.config/desmume/Battery|saves` and the Flatpak ones, macOS
//! `~/Library/Application Support/DeSmuME|org.desmume.DeSmuME/Battery|
//! Saves`). Every `.dsv` of those folders is a game; a save name found in
//! two folders is listed from the first. Names are cleaned as for the
//! other emulators that name saves after the ROM (mGBA, Snes9x,
//! Mednafen); two saves that would get the same name keep their whole
//! ROM name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{ini::Ini, names, places, rom_saves, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan};

/// The `DeSmuME` adapter of the registry.
pub struct Desmume;

pub static DESMUME: Desmume = Desmume;

/// Flathub id of `DeSmuME`.
const FLATPAK_ID: &str = "org.desmume.DeSmuME";
/// Bundle id of the macOS app (a folder name 3.x looked at).
const BUNDLE_ID: &str = "org.desmume.DeSmuME";
/// The extension of a `DeSmuME` battery save.
pub const SAVE_EXTENSION: &str = "dsv";
/// The folder names 3.x looked for next to the executable.
const PORTABLE_NAMES_3X: [&str; 4] = ["Battery", "battery", "Saves", "saves"];

/// The text of a Windows settings file as `GetPrivateProfileStringW`
/// reads it: UTF-16 (little endian) after an `FF FE` BOM, else the bytes
/// as text (UTF-8, its BOM skipped by [`Ini::parse`]).
fn profile_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// `Path::IsPathRooted` of `DeSmuME` on Windows: starts with `\` or `/`,
/// or has a `:` as second character.
fn is_rooted(value: &str) -> bool {
    value.starts_with(['\\', '/']) || value.as_bytes().get(1) == Some(&b':')
}

/// The Windows battery folder of the copy in `exe_dir` (see the module
/// notes). `None` for a rooted value that is not a full path (`\Saves`:
/// relative to the current drive, unknown here).
fn windows_battery_dir(exe_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let value = std::fs::read(exe_dir.join("desmume.ini"))
        .ok()
        .map(|bytes| Ini::parse(&profile_text(&bytes)))
        .and_then(|ini| ini.get("PathSettings", "Battery").map(str::to_owned))
        .unwrap_or_else(|| r".\Battery".to_owned());
    let value = value.trim();
    if is_rooted(value) {
        return places::path_from_config(ctx, value);
    }
    Some(places::join_rel(exe_dir, &value.replace('\\', "/")))
}

/// The version folders of the Cocoa app in `base`
/// (`~/Library/Application Support/DeSmuME`), newest first.
fn cocoa_version_dirs(base: &Path) -> Vec<PathBuf> {
    let mut versions: Vec<(Vec<u64>, PathBuf)> = saves::subdirs(base)
        .into_iter()
        .filter_map(|(name, path)| {
            let parts: Option<Vec<u64>> = name.split('.').map(|p| p.parse().ok()).collect();
            parts.filter(|p| p.len() > 1).map(|p| (p, path))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().map(|(_, path)| path).collect()
}

impl Desmume {
    /// The folders that may hold saves, best first (see the module notes).
    fn save_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let home = places::home(ctx);
        let mut out = Vec::new();
        // DeSmuME's own folder.
        match ctx.os {
            Os::Windows => out.extend(exe_dir.and_then(|dir| windows_battery_dir(dir, ctx))),
            Os::Linux => {
                out.extend(places::xdg_config_home(ctx).map(|p| p.join("desmume")));
                out.extend(home.as_ref().map(|h| {
                    h.join(".var")
                        .join("app")
                        .join(FLATPAK_ID)
                        .join("config")
                        .join("desmume")
                }));
            }
            Os::MacOs => {
                if let Some(home) = &home {
                    let base = home
                        .join("Library")
                        .join("Application Support")
                        .join("DeSmuME");
                    out.extend(
                        cocoa_version_dirs(&base)
                            .into_iter()
                            .map(|dir| dir.join("Battery")),
                    );
                }
            }
        }
        // The folders 3.x looked at.
        if let Some(dir) = exe_dir {
            out.extend(PORTABLE_NAMES_3X.iter().map(|name| dir.join(name)));
        }
        match ctx.os {
            Os::Windows => {
                if let Some(appdata) = ctx.environ.get_non_empty("APPDATA") {
                    let base = Path::new(appdata).join("DeSmuME");
                    out.push(base.join("Battery"));
                    out.push(base.join("Saves"));
                }
            }
            Os::Linux => {
                if let Some(home) = &home {
                    let flatpak = home
                        .join(".var")
                        .join("app")
                        .join(FLATPAK_ID)
                        .join("config")
                        .join("desmume");
                    for base in [home.join(".config").join("desmume"), flatpak] {
                        out.push(base.join("Battery"));
                        out.push(base.join("saves"));
                    }
                }
            }
            Os::MacOs => {
                if let Some(home) = &home {
                    let support = home.join("Library").join("Application Support");
                    for name in ["DeSmuME", BUNDLE_ID] {
                        out.push(support.join(name).join("Battery"));
                        out.push(support.join(name).join("Saves"));
                    }
                }
            }
        }
        out
    }

    /// The games found for `DeSmuME`.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let folders = places::existing(Self::save_dirs(exe_dir, ctx));
        let files = folders
            .iter()
            .flat_map(|folder| saves::files_with_extensions(folder, &[SAVE_EXTENSION]));
        let scan = rom_saves::games(DESMUME.key(), files, names::sanitize_display_name);
        let EmulatorScan::Games(mut games) = scan else {
            return scan;
        };
        // Two ROM names cleaned to the same name (`(USA)` and `(Europe)`
        // of one game): each keeps its whole ROM name.
        let mut count: HashMap<String, usize> = HashMap::new();
        for game in &games {
            *count.entry(game.game_name.clone()).or_default() += 1;
        }
        for game in &mut games {
            if count[&game.game_name] > 1 {
                game.game_name.clone_from(&game.title_id);
            }
        }
        EmulatorScan::Games(games)
    }
}

impl EmulatorAdapter for Desmume {
    fn key(&self) -> &'static str {
        "desmume"
    }

    fn display_name(&self) -> &'static str {
        "DeSmuME"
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

    /// `text` as `DeSmuME` writes `desmume.ini`: BOM `FF FE`, UTF-16 LE.
    fn utf16(text: &str) -> Vec<u8> {
        let mut out = vec![0xFF, 0xFE];
        out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        out
    }

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([(
                "APPDATA",
                root.join("appdata").to_str().expect("utf-8"),
            )]),
        }
    }

    fn games_of(scan: EmulatorScan) -> Vec<crate::EmulatorGame> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
    }

    #[test]
    fn ini_read_like_windows() {
        let text = profile_text(&utf16(
            "[PathSettings]\r\nRoms=D:\\Giochi DS\r\nBattery=  E:\\Salvataggi DS  \r\n",
        ));
        let ini = Ini::parse(&text);
        assert_eq!(
            ini.get("pathsettings", "battery"),
            Some(r"E:\Salvataggi DS")
        );
        // An ANSI file (written by hand) is read too.
        let ini = Ini::parse(&profile_text(b"[PathSettings]\nBattery=.\\Saves\n"));
        assert_eq!(ini.get("PathSettings", "Battery"), Some(r".\Saves"));
        assert!(is_rooted(r"D:\DS"));
        assert!(is_rooted(r"\\nas\ds"));
        assert!(is_rooted("/ds"));
        assert!(!is_rooted(r".\Battery"));
        assert!(!is_rooted("Battery"));
    }

    #[test]
    fn windows_battery_folder_from_ini() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("emus").join("desmume");
        let ctx = windows(root);
        // No settings file: the default `.\Battery`.
        assert_eq!(windows_battery_dir(&exe, &ctx), Some(exe.join("Battery")));
        write(
            &exe.join("desmume.ini"),
            &utf16("[PathSettings]\r\nBattery=.\\Saves\\DS\r\n"),
        );
        assert_eq!(
            windows_battery_dir(&exe, &ctx),
            Some(exe.join("Saves").join("DS"))
        );
        // Empty: the executable's folder itself.
        write(
            &exe.join("desmume.ini"),
            &utf16("[PathSettings]\r\nBattery=\r\n"),
        );
        assert_eq!(windows_battery_dir(&exe, &ctx), Some(exe.clone()));
        // Rooted but without a drive: unknown here.
        write(
            &exe.join("desmume.ini"),
            &utf16("[PathSettings]\r\nBattery=\\DS\r\n"),
        );
        assert_eq!(windows_battery_dir(&exe, &ctx), None);
    }

    #[test]
    fn same_clean_name_keeps_the_rom_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("desmume");
        let battery = exe.join("Battery");
        write(&battery.join("Pokemon Platinum (USA).dsv"), b"x");
        write(&battery.join("Pokemon Platinum (Europe).dsv"), b"x");
        write(&battery.join("Mario Kart DS (USA, Australia).dsv"), b"x");
        write(
            &battery.join("Mario Kart DS (USA, Australia).dsv.bak"),
            b"x",
        );
        let games = games_of(Desmume::find_games(Some(&exe), &windows(tmp.path())));
        let names: Vec<String> = games.iter().map(|g| g.game_name.clone()).collect();
        assert_eq!(
            names,
            [
                "Mario Kart DS",
                "Pokemon Platinum (Europe)",
                "Pokemon Platinum (USA)",
            ]
        );
    }

    #[test]
    fn macos_version_folders_newest_first() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let support = home.join("Library/Application Support/DeSmuME");
        write(
            &support.join("0.9.9/Battery/Chrono Trigger (USA).dsv"),
            b"old",
        );
        write(
            &support.join("0.9.10/Battery/Chrono Trigger (USA).dsv"),
            b"new",
        );
        write(
            &support.join("0.9.10/Battery/Kirby Mass Attack (USA).dsv"),
            b"x",
        );
        fs::create_dir_all(support.join("Logs")).expect("mkdir");
        let ctx = EmuContext {
            os: Os::MacOs,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = games_of(Desmume::find_games(None, &ctx));
        let found: Vec<(String, PathBuf)> = games
            .iter()
            .map(|g| (g.game_name.clone(), g.save_folder.clone()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "Chrono Trigger".to_owned(),
                    support.join("0.9.10/Battery/Chrono Trigger (USA).dsv")
                ),
                (
                    "Kirby Mass Attack".to_owned(),
                    support.join("0.9.10/Battery/Kirby Mass Attack (USA).dsv")
                ),
            ]
        );
    }
}
