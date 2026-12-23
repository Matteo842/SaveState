//! xemu (original Xbox).
//!
//! xemu keeps every save on its hard disk image (QCOW2, `xbox_hdd.qcow2`),
//! in `E:\UDATA\<title id>`. A game in the list is one title on the disk;
//! its profile backs up only that title (`EmulatorSave::XemuTitle`, the
//! `ss-engine` disk handler), never the whole disk.
//!
//! The disk is the one `xemu.toml` names (`[sys.files] hdd_path`, written
//! by toml++; a relative path is relative to the settings file, as in
//! 3.x). The settings file, as xemu finds it (`xemu-settings.cc`, SDL
//! `SDL_GetBasePath`/`SDL_GetPrefPath("xemu", "xemu")`): `xemu.toml` next
//! to the executable (portable), else Windows
//! `%APPDATA%\xemu\xemu\xemu.toml`, Linux `$XDG_DATA_HOME/xemu/xemu`
//! (default `~/.local/share`, also the Flatpak `app.xemu.xemu`; then
//! `$XDG_CONFIG_HOME/xemu/xemu`, where 3.x looked too), macOS
//! `~/Library/Application Support/xemu/xemu`. Only the first that exists
//! counts (xemu uses one).
//!
//! Names: the one the game wrote on the disk (`TitleMeta.xbx` in its
//! folder, a few bytes read inside the image, never written), then the small
//! table of 3.x `xemu_lab` (`ss_xemu::game_display_name`), then `Unknown
//! (<id>)`. A profile is recognised by its disk and title id, so a name that
//! changes here makes no second profile.

use std::fs::File;
use std::path::{Path, PathBuf};

use ss_model::{EmulatorSave, TitleId};
use ss_sources::py::Os;
use ss_xemu::Qcow2;

use crate::toolbox::{notes, places, toml};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The xemu adapter of the registry.
pub struct Xemu;

pub static XEMU: Xemu = Xemu;

/// Flathub id of xemu.
const FLATPAK_ID: &str = "app.xemu.xemu";
/// The settings file.
const SETTINGS: &str = "xemu.toml";
/// The area of the disk with the saves (3.x lists only this one).
const SAVE_AREAS: [&str; 1] = ["UDATA"];

/// The places of `xemu.toml`, in xemu's order.
fn settings_candidates(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = exe_dir.map(|dir| dir.join(SETTINGS)).into_iter().collect();
    let pref = |base: PathBuf| base.join("xemu").join("xemu").join(SETTINGS);
    match ctx.os {
        Os::Windows => {
            out.extend(ctx.environ.get_non_empty("APPDATA").map(|a| pref(a.into())));
        }
        Os::Linux => {
            out.extend(places::xdg_data_home(ctx).map(pref));
            out.extend(
                places::home(ctx)
                    .map(|h| pref(h.join(".var").join("app").join(FLATPAK_ID).join("data"))),
            );
            // 3.x looked here too ("some builds"); xemu itself does not.
            out.extend(places::xdg_config_home(ctx).map(pref));
        }
        Os::MacOs => {
            out.extend(
                places::home(ctx).map(|h| pref(h.join("Library").join("Application Support"))),
            );
        }
    }
    out
}

/// The disk image of the first `xemu.toml`, when it names one that exists.
fn hdd_path(exe_dir: Option<&Path>, ctx: &EmuContext) -> Option<PathBuf> {
    let settings = settings_candidates(exe_dir, ctx)
        .into_iter()
        .find(|path| path.is_file())?;
    let text = String::from_utf8_lossy(&std::fs::read(&settings).ok()?).into_owned();
    notes::settings(&settings);
    let value = toml::string(&text, "sys.files", "hdd_path")?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let hdd = places::path_from_config(ctx, value).unwrap_or_else(|| {
        places::join_rel(
            settings.parent().unwrap_or_else(|| Path::new("")),
            &value.replace('\\', "/"),
        )
    });
    notes::named_in_settings(&hdd);
    notes::looked(&hdd, hdd.is_file());
    hdd.is_file().then_some(hdd)
}

/// The titles with saves on the disk. A disk that cannot be read gives
/// none (3.x too).
fn disk_games(hdd: &Path) -> Vec<EmulatorGame> {
    let Ok(file) = File::open(hdd) else {
        notes::left_out(hdd, notes::NOT_READABLE);
        return Vec::new();
    };
    let Ok(listed) =
        Qcow2::open(file).and_then(|mut disk| ss_xemu::list_games(&mut disk, &SAVE_AREAS))
    else {
        notes::left_out(hdd, "it is not a readable Xbox disk image");
        return Vec::new();
    };
    listed
        .into_iter()
        .map(|game| EmulatorGame {
            emulator: XEMU.key(),
            title_id: game.title_id.to_lowercase(),
            game_name: game.name,
            folder_label: String::new(),
            label_in_name: false,
            save_folder: hdd.to_path_buf(),
            extra_folders: Vec::new(),
        })
        .collect()
}

impl EmulatorAdapter for Xemu {
    fn key(&self) -> &'static str {
        "xemu"
    }

    fn display_name(&self) -> &'static str {
        "xemu"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(hdd_path(exe_dir, ctx).map_or_default(|hdd| disk_games(&hdd)))
    }

    /// The title `title_id` on the disk image (the first path).
    fn save(&self, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
        Some(EmulatorSave::XemuTitle {
            hdd: paths.into_iter().next()?,
            title_id: TitleId::parse(title_id)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use ss_sources::py::Environ;

    use super::*;

    #[test]
    fn hdd_from_the_settings_relative_to_them() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let appdata = tmp.path().join("appdata");
        let ctx = EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([("APPDATA", appdata.to_str().expect("utf-8"))]),
        };
        let dir = appdata.join("xemu").join("xemu");
        std::fs::create_dir_all(dir.join("disks")).expect("mkdir");
        std::fs::write(
            dir.join(SETTINGS),
            "[sys.files]\nbootrom_path = 'mcpx.bin'\nhdd_path = 'disks\\xbox_hdd.qcow2'\n",
        )
        .expect("write");
        assert_eq!(hdd_path(None, &ctx), None, "the disk does not exist");
        let hdd = dir.join("disks").join("xbox_hdd.qcow2");
        std::fs::write(&hdd, b"").expect("write");
        assert_eq!(hdd_path(None, &ctx), Some(hdd));
    }

    #[test]
    fn linux_hdd_from_the_settings_absolute() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let dir = home.join(".local/share/xemu/xemu");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let hdd = tmp.path().join("Xbox disks").join("xbox_hdd.qcow2");
        std::fs::create_dir_all(hdd.parent().expect("parent")).expect("mkdir");
        std::fs::write(&hdd, b"").expect("write");
        std::fs::write(
            dir.join(SETTINGS),
            format!("[sys.files]\nhdd_path = '{}'\n", hdd.display()),
        )
        .expect("write");
        assert_eq!(hdd_path(None, &ctx), Some(hdd));
    }

    /// 3.x showed `Unknown (<id>)` for every game out of its table of six
    /// names, although the Xbox writes the name of each game on the disk.
    #[test]
    fn differs_from_3x_names_come_from_the_disk() {
        use crate::fixture::{with_xemu_title_meta, xemu_disk_bytes};

        let tmp = tempfile::tempdir().expect("tempdir");
        let hdd = tmp.path().join("xbox_hdd.qcow2");
        let names = |image: &[u8]| {
            std::fs::write(&hdd, image).expect("write");
            let games: Vec<(String, String)> = disk_games(&hdd)
                .into_iter()
                .map(|game| (game.title_id, game.game_name))
                .collect();
            assert_eq!(std::fs::read(&hdd).expect("read"), image, "only read");
            games
        };
        let basic = xemu_disk_bytes("basic").expect("disk");
        let before = names(&basic);
        assert!(before.contains(&("4c410015".into(), "Mercenaries".into())));
        let name = "Mercenaries: Playground of Destruction";
        let meta = ss_xemu::title_meta_bytes(name);
        let written = with_xemu_title_meta(basic.clone(), "4c410015", &meta).expect("disk");
        let after = names(&written);
        assert!(after.contains(&("4c410015".into(), name.into())));
        // The other games as before; a file that says nothing changes no name.
        let ids = |games: &[(String, String)]| -> Vec<String> {
            games.iter().map(|(id, _)| id.clone()).collect()
        };
        assert_eq!(ids(&before), ids(&after));
        let broken = with_xemu_title_meta(basic, "4c410015", &[0xD8; 900]).expect("disk");
        assert_eq!(names(&broken), before);
    }

    #[test]
    fn profile_save_is_one_title_of_the_disk() {
        let hdd = PathBuf::from("xbox_hdd.qcow2");
        assert_eq!(
            XEMU.save("4D530064", vec![hdd.clone()]),
            Some(EmulatorSave::XemuTitle {
                hdd,
                title_id: TitleId::parse("4d530064").expect("id"),
            })
        );
        assert_eq!(XEMU.save("halo", vec![PathBuf::from("x.qcow2")]), None);
    }
}
