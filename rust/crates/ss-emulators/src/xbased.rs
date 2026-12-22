//! xbased (original Xbox, by crazyriddler).
//!
//! What xbased itself does (github.com/crazyriddler/xbased, `main` of
//! 2026-12-18, `439b049`, read on 2026-12-20):
//! - unlike xemu, the Xbox hard disk is a plain folder: partition `E:` is
//!   `<hdd>/Partition1`, and the saves are `E:\UDATA\<title id>\<save>`
//!   (`native/app/ui/dash_memory.c`, `udata_dir`), one folder per game,
//!   named by its title id in hex, small letters as the games write it
//!   (`xemu_import.c`, `copy_title`); xbased finds it in any case. The
//!   game's name is `TitleName=` of `TitleMeta.xbx` in that folder
//!   (UTF-16 LE, an `FF FE` BOM or none, `Key=Value` lines; `meta_value`
//!   takes the value as it is up to the end of the line, the text ends at
//!   the first NUL), else the dashboard shows the folder name;
//! - `<hdd>` is the `hdd=` line of the settings file, else `<data
//!   folder>/hdd` (`dash_memory.c` `hdd_dir`, `win_main.c`). The settings
//!   file (`config.c`, `cfg_global_path`) is the `XBASED_CONFIG`
//!   variable when set, else `<data folder>/xbased.ini`; one option a
//!   line, `#` comments, key and value trimmed, the last line of a key
//!   wins (`cfg_load`, `cfg_get`). The value is used as written: a
//!   relative one is relative to the folder xbased was started in (the
//!   executable's folder when started from Explorer or a shortcut; 4.0
//!   looks there, then in the data folder as 3.x did);
//! - the data folder (`config.c`, `cfg_data_dir`): Windows the
//!   executable's folder when it can be written (the zip unpacked
//!   anywhere), else `%APPDATA%\xbased` (`SDL_GetPrefPath("", "xbased")`:
//!   a copy in Program Files); Linux (the `AppImage`) the executable's
//!   folder with a `portable.txt` in it, else `$XDG_DATA_HOME/xbased`
//!   (default `~/.local/share/xbased`). The Xbox Series build keeps them
//!   on the console (not a PC folder); there is no macOS build.
//!
//! A game in the list is one `UDATA/<title id>` folder, backed up whole
//! (its saves, `TitleMeta.xbx`, `TitleImage.xbx`) as plain files. Saves
//! are signed with the disk key of `<hdd>/eeprom.bin`, the same default
//! key for every new install, so a restored save is accepted.
//!
//! The data folders looked at, in order: Windows the executable's folder
//! then `%APPDATA%\xbased`; Linux the executable's folder with
//! `portable.txt`, `$XDG_DATA_HOME/xbased`, then the executable's folder
//! without it (3.x looked there first); macOS (3.x only) the executable's
//! folder then `~/Library/Application Support/xbased`. Only the first
//! with a `Partition1/UDATA` counts (xbased uses one, 3.x too). Names:
//! `TitleName`, else the small Xbox table of xemu
//! (`ss_xemu::game_display_name`), else `Unknown (<TITLE ID>)` as in 3.x;
//! two games with the same name get their title id after it.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The xbased adapter of the registry.
pub struct Xbased;

pub static XBASED: Xbased = Xbased;

/// The settings file in the data folder.
const SETTINGS: &str = "xbased.ini";
/// The variable that names another settings file (`-c`, `--config`).
const CONFIG_VAR: &str = "XBASED_CONFIG";
/// The file that keeps the Linux build portable.
const PORTABLE_MARK: &str = "portable.txt";
/// The game's name file in its `UDATA` folder.
pub const TITLE_META: &str = "TitleMeta.xbx";

/// The value of `key` in an `xbased.ini` text, as `cfg_load` reads it
/// (see the module notes). `None` when absent or empty.
fn setting(text: &str, key: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let trim = |s: &str| s.trim_matches([' ', '\t', '\r', '\n']).to_owned();
    // The last line of the key wins.
    text.lines()
        .rev()
        .map(trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (trim(k) == key).then(|| trim(v))
        })
        .filter(|value| !value.is_empty())
}

/// The data folders to look at, best first (see the module notes).
fn data_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let exe = exe_dir.map(Path::to_path_buf);
    let mut out = Vec::new();
    match ctx.os {
        Os::Windows => {
            out.extend(exe);
            out.extend(
                ctx.environ
                    .get_non_empty("APPDATA")
                    .map(|a| Path::new(a).join("xbased")),
            );
        }
        Os::Linux => {
            let portable = exe
                .as_ref()
                .is_some_and(|dir| dir.join(PORTABLE_MARK).is_file());
            if portable {
                out.extend(exe.clone());
            }
            out.extend(places::xdg_data_home(ctx).map(|p| p.join("xbased")));
            // 3.x looked at the executable's folder without `portable.txt`
            // too (first); xbased does not use it then.
            if !portable {
                out.extend(exe);
            }
        }
        Os::MacOs => {
            // No macOS build: the SDL folder 3.x looked at.
            out.extend(exe);
            out.extend(
                places::home(ctx)
                    .map(|h| h.join("Library").join("Application Support").join("xbased")),
            );
        }
    }
    out
}

/// `path` with `.` and `..` resolved by name (`emus/xbased/../hdd` is
/// `emus/hdd`), as 3.x `os.path.normpath`.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(part);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// The places of a path written in the settings: itself when absolute,
/// else relative to each of `bases`.
fn resolve(ctx: &EmuContext, value: &str, bases: &[&Path]) -> Vec<PathBuf> {
    if let Some(path) = places::path_from_config(ctx, value) {
        return vec![normalize(&path)];
    }
    let rel = value.replace('\\', "/");
    bases
        .iter()
        .map(|base| normalize(&places::join_rel(base, &rel)))
        .collect()
}

/// The hard disk folders of the data folder `data_dir`, best first. A
/// relative `hdd=` (or `XBASED_CONFIG`) is relative to the executable's
/// folder (where xbased is started), then to the data folder (3.x).
fn hdd_dirs(data_dir: &Path, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let bases: Vec<&Path> = exe_dir.into_iter().chain([data_dir]).collect();
    let settings = ctx.environ.get_non_empty(CONFIG_VAR).map_or_else(
        || vec![data_dir.join(SETTINGS)],
        |v| resolve(ctx, v, &bases),
    );
    let value = settings
        .iter()
        .find_map(|file| {
            let bytes = std::fs::read(file).ok()?;
            notes::settings(file);
            Some(bytes)
        })
        .and_then(|bytes| setting(&String::from_utf8_lossy(&bytes), "hdd"));
    value.map_or_else(|| vec![data_dir.join("hdd")], |v| resolve(ctx, &v, &bases))
}

/// The `UDATA` folder xbased uses: the first data folder that has one.
fn udata_dir(exe_dir: Option<&Path>, ctx: &EmuContext) -> Option<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    data_dirs(exe_dir, ctx)
        .into_iter()
        .filter(|dir| seen.insert(places::same_folder_key(dir)))
        .flat_map(|dir| hdd_dirs(&dir, exe_dir, ctx))
        .map(|hdd| hdd.join("Partition1").join("UDATA"))
        .find(|udata| notes::is_dir(udata))
}

/// `TitleName` of a `TitleMeta.xbx` file, as xbased reads it (see the
/// module notes); white space cleaned. `None` when missing or empty.
pub fn title_name(bytes: &[u8]) -> Option<String> {
    let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&units);
    text.split(['\r', '\n'])
        .find_map(|line| line.strip_prefix("TitleName="))
        .map(names::clean_title)
        .filter(|name| !name.is_empty())
}

/// The name of the game `title_id` (upper case) with its folder `dir`.
fn game_name(title_id: &str, dir: &Path) -> String {
    if let Some(name) = std::fs::read(dir.join(TITLE_META))
        .ok()
        .and_then(|bytes| title_name(&bytes))
    {
        return name;
    }
    let known = ss_xemu::game_display_name(title_id);
    if known.starts_with("Unknown (") {
        format!("Unknown ({title_id})")
    } else {
        known
    }
}

impl Xbased {
    /// The games found for xbased.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let Some(udata) = udata_dir(exe_dir, ctx) else {
            return EmulatorScan::Games(Vec::new());
        };
        let mut games: Vec<EmulatorGame> = saves::subdirs(&udata)
            .into_iter()
            .filter(|(name, _)| saves::is_hex_id(name, 8))
            .map(|(name, dir)| {
                let title_id = name.to_ascii_uppercase();
                EmulatorGame {
                    emulator: XBASED.key(),
                    game_name: game_name(&title_id, &dir),
                    title_id,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder: dir,
                    extra_folders: Vec::new(),
                }
            })
            .collect();
        // Two games with the same name (two regions of one game): each
        // gets its title id, so both can become a profile.
        let mut count: HashMap<String, usize> = HashMap::new();
        for game in &games {
            *count.entry(game.game_name.to_lowercase()).or_default() += 1;
        }
        for game in &mut games {
            if count[&game.game_name.to_lowercase()] > 1 {
                game.game_name = format!("{} ({})", game.game_name, game.title_id);
            }
        }
        games.sort_by(|a, b| {
            (a.game_name.to_lowercase(), &a.title_id)
                .cmp(&(b.game_name.to_lowercase(), &b.title_id))
        });
        EmulatorScan::Games(games)
    }
}

impl EmulatorAdapter for Xbased {
    fn key(&self) -> &'static str {
        "xbased"
    }

    fn display_name(&self) -> &'static str {
        "xbased"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }
}

/// `TitleMeta.xbx` with `TitleName=name`, as the games write it (UTF-16
/// LE with a BOM). For tests and fixtures.
pub fn title_meta_bytes(name: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    let text = format!("TitleName={name}\r\nTitleImage=TitleImage.xbx\r\n");
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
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
        EmuContext {
            os,
            environ: Environ::from_pairs(
                pairs.iter().map(|(k, v)| (*k, v.to_str().expect("utf-8"))),
            ),
        }
    }

    fn found(scan: EmulatorScan) -> Vec<(String, String, PathBuf)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
            .into_iter()
            .map(|g| (g.title_id, g.game_name, g.save_folder))
            .collect()
    }

    #[test]
    fn settings_read_like_cfg_load() {
        let text =
            "# hdd=commented\r\nscale=2\r\n  hdd = D:\\Xbox HDD  \r\nuncap\r\nhdd=E:\\HDD\r\n";
        assert_eq!(setting(text, "hdd"), Some(r"E:\HDD".to_owned()));
        assert_eq!(setting("hdd=\n", "hdd"), None);
        assert_eq!(setting("HDD=x\nhdde=8\n", "hdd"), None);
        assert_eq!(setting("\u{feff}hdd=x\n", "hdd"), Some("x".to_owned()));
    }

    #[test]
    fn title_name_as_xbased_reads_it() {
        assert_eq!(
            title_name(&title_meta_bytes("Halo")),
            Some("Halo".to_owned())
        );
        // No BOM, a NUL ends the text, `TitleName` only at a line start.
        let mut bytes: Vec<u8> = "XTitleName=No\nTitleName=Jet Set Radio Future\0junk"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        bytes.push(0x41);
        assert_eq!(title_name(&bytes), Some("Jet Set Radio Future".to_owned()));
        assert_eq!(title_name(&title_meta_bytes("  ")), None);
        assert_eq!(title_name(b""), None);
    }

    #[test]
    fn windows_portable_then_appdata() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("emus").join("xbased");
        let appdata = root.join("appdata");
        let c = ctx(Os::Windows, &[("APPDATA", &appdata)]);
        let roaming = appdata.join("xbased/hdd/Partition1/UDATA/4d530004");
        write(&roaming.join("TitleMeta.xbx"), &title_meta_bytes("Halo"));
        assert_eq!(
            found(Xbased::find_games(Some(&exe), &c)),
            [("4D530004".to_owned(), "Halo".to_owned(), roaming)]
        );
        // The executable's folder has a hard disk: only that one counts.
        let portable = exe.join("hdd/Partition1/UDATA/4d530064");
        fs::create_dir_all(&portable).expect("mkdir");
        assert_eq!(
            found(Xbased::find_games(Some(&exe), &c)),
            [("4D530064".to_owned(), "Halo 2".to_owned(), portable)]
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn hdd_line_and_config_variable() {
        hdd_line_and_config_variable_of(Os::Windows);
    }

    #[test]
    fn linux_hdd_line_and_config_variable() {
        hdd_line_and_config_variable_of(Os::Linux);
    }

    /// The same settings under the rules of `os` (the data folders are
    /// given, so only the paths of the settings follow the system).
    fn hdd_line_and_config_variable_of(os: Os) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("xbased");
        write(&exe.join(SETTINGS), b"scale=2\nhdd=disks\\main\n");
        let c = ctx(os, &[]);
        let data = root.join("appdata").join("xbased");
        write(&data.join(SETTINGS), b"hdd=..\\disks\\main\n");
        assert_eq!(
            hdd_dirs(&data, Some(&exe), &c),
            [
                root.join("disks").join("main"),
                data.parent().expect("appdata").join("disks").join("main")
            ]
        );
        assert_eq!(
            hdd_dirs(&exe, Some(&exe), &c)[0],
            exe.join("disks").join("main")
        );
        let other = root.join("other.ini");
        let absolute = root.join("abs hdd");
        write(&other, format!("hdd={}\n", absolute.display()).as_bytes());
        let c = ctx(os, &[(CONFIG_VAR, &other)]);
        assert_eq!(hdd_dirs(&exe, Some(&exe), &c), [absolute]);
    }

    #[test]
    fn same_name_gets_the_title_id() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("xbased");
        let udata = exe.join("hdd/Partition1/UDATA");
        write(
            &udata.join("4d530004/TitleMeta.xbx"),
            &title_meta_bytes("Halo"),
        );
        write(
            &udata.join("4D530005/TitleMeta.xbx"),
            &title_meta_bytes("halo"),
        );
        write(&udata.join("TDATA.txt/x"), b"x");
        fs::create_dir_all(udata.join("4d53000g")).expect("mkdir");
        let names: Vec<String> = found(Xbased::find_games(Some(&exe), &ctx(Os::Windows, &[])))
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        assert_eq!(names, ["Halo (4D530004)", "halo (4D530005)"]);
    }
}
