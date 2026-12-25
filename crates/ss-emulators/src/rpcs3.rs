//! RPCS3 (PS3).
//!
//! Where RPCS3 keeps its data (`Utilities/File.cpp`, `fs::get_config_dir`):
//! on Windows the folder of the executable (or `%RPCS3_CONFIG_DIR%`); on
//! Linux `$XDG_CONFIG_HOME/rpcs3` (default `~/.config/rpcs3`, Flatpak
//! `~/.var/app/net.rpcs3.RPCS3/config/rpcs3`); on macOS
//! `~/Library/Application Support/rpcs3`. 3.x also looked in
//! `%APPDATA%\rpcs3`, which is kept.
//!
//! The PS3 hard disk is `<data>/dev_hdd0`, unless `config/vfs.yml` (older
//! builds: `vfs.yml`) moves it (`/dev_hdd0/: $(EmulatorDir)dev_hdd0/`).
//! Saves are in `dev_hdd0/home/<8-digit user>/savedata/<save>`, one folder
//! per save slot named after the game id (`BLUS30443-SAVE00`,
//! `BLUS30443-SYS`), each with a `PARAM.SFO`. The folders of one game form
//! one entry, named by the `TITLE` of their `PARAM.SFO`, else the game id.
//!
//! A game saved by two PS3 users says which one (see
//! [`crate::toolbox::users`]): the name of a user is the only content of
//! `home/<user>/localusername`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{notes, places, saves, sfo, users, yaml};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The RPCS3 adapter of the registry.
pub struct Rpcs3;

pub static RPCS3: Rpcs3 = Rpcs3;

/// Flathub id of RPCS3.
const FLATPAK_ID: &str = "net.rpcs3.RPCS3";
/// The folder name of the standard data folders.
const FOLDER: &str = "rpcs3";
/// The variable that may move the data folder on Windows.
const CONFIG_DIR_VAR: &str = "RPCS3_CONFIG_DIR";
/// The `vfs.yml` placeholder for the data folder.
const EMULATOR_DIR: &str = "$(EmulatorDir)";
/// The file with the name of a PS3 user, in its folder.
const USER_NAME: &str = "localusername";

impl Rpcs3 {
    /// The data folders RPCS3 may use, the dropped one first.
    fn data_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = exe_dir.map(Path::to_path_buf).into_iter().collect();
        let home = places::home(ctx);
        match ctx.os {
            Os::Windows => {
                out.extend(ctx.environ.get_non_empty(CONFIG_DIR_VAR).map(PathBuf::from));
                out.extend(
                    ctx.environ
                        .get_non_empty("APPDATA")
                        .map(|a| Path::new(a).join(FOLDER)),
                );
            }
            Os::Linux => {
                out.extend(places::xdg_config_home(ctx).map(|p| p.join(FOLDER)));
                out.extend(home.map(|h| {
                    h.join(".var")
                        .join("app")
                        .join(FLATPAK_ID)
                        .join("config")
                        .join(FOLDER)
                }));
            }
            Os::MacOs => {
                out.extend(
                    home.map(|h| h.join("Library").join("Application Support").join(FOLDER)),
                );
            }
        }
        places::existing(out)
    }

    /// The games found for RPCS3: every user of every data folder.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let homes: Vec<PathBuf> = Self::data_dirs(exe_dir, ctx)
            .iter()
            .map(|dir| dev_hdd0(dir, ctx).join("home"))
            .collect();
        let mut games = Vec::new();
        let mut names = BTreeMap::new();
        let mut seen = HashSet::new();
        for home in places::existing(homes) {
            for (user, user_dir) in saves::subdirs(&home) {
                if user.len() != 8 || !user.bytes().all(|b| b.is_ascii_digit()) {
                    notes::left_out(&user_dir, notes::NOT_A_USER);
                    continue;
                }
                let Ok(number) = user.parse::<u32>() else {
                    continue;
                };
                if let Some(name) = users::name_in_file(&user_dir.join(USER_NAME)) {
                    names.entry(number).or_insert(name);
                }
                let savedata = user_dir.join("savedata");
                for (title_id, folders) in saves::folders_by_title_id(&savedata) {
                    // A save folder without PARAM.SFO is not a save (RPCS3
                    // does not list it either).
                    let folders: Vec<PathBuf> = folders
                        .into_iter()
                        .filter(|f| f.join("PARAM.SFO").is_file())
                        .filter(|f| seen.insert(places::same_folder_key(f)))
                        .collect();
                    let Some((save_folder, extra)) = folders.split_first() else {
                        notes::left_out(
                            &savedata.join(&title_id),
                            "no PARAM.SFO inside, or already found",
                        );
                        continue;
                    };
                    let game = EmulatorGame {
                        emulator: RPCS3.key(),
                        game_name: sfo::first_title(&folders, "PARAM.SFO")
                            .unwrap_or_else(|| title_id.clone()),
                        title_id,
                        folder_label: String::new(),
                        label_in_name: false,
                        save_folder: save_folder.clone(),
                        extra_folders: extra.to_vec(),
                    };
                    games.push((number, game));
                }
            }
        }
        users::tell_apart(games, &names)
    }
}

/// The `dev_hdd0` folder of the data folder `dir`: from `vfs.yml` when it
/// sets one, else `<dir>/dev_hdd0`.
fn dev_hdd0(dir: &Path, ctx: &EmuContext) -> PathBuf {
    let default = dir.join("dev_hdd0");
    let Some(text) = ["config/vfs.yml", "vfs.yml"].iter().find_map(|rel| {
        let file = places::join_rel(dir, rel);
        let text = std::fs::read_to_string(&file).ok()?;
        notes::settings(&file);
        Some(text)
    }) else {
        return default;
    };
    let Some(value) = yaml::top_level_string(&text, "/dev_hdd0/") else {
        return default;
    };
    // `$(EmulatorDir)` is the data folder unless vfs.yml sets it.
    let emulator_dir = yaml::top_level_string(&text, EMULATOR_DIR)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("{}/", dir.to_string_lossy()));
    places::path_from_config(ctx, &value.replace(EMULATOR_DIR, &emulator_dir)).unwrap_or(default)
}

impl EmulatorAdapter for Rpcs3 {
    fn key(&self) -> &'static str {
        "rpcs3"
    }

    fn display_name(&self) -> &'static str {
        "RPCS3"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
    }

    fn label_is_user(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn save(dir: &Path, title: Option<&str>) -> PathBuf {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join("DATA.BIN"), b"x").expect("write");
        let values: Vec<(&str, &str)> = title.map(|t| ("TITLE", t)).into_iter().collect();
        fs::write(dir.join("PARAM.SFO"), sfo::build(&values)).expect("write");
        dir.to_path_buf()
    }

    #[test]
    fn every_slot_and_every_user() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("rpcs3");
        let home = exe.join("dev_hdd0/home");
        let slot0 = save(&home.join("00000001/savedata/BLUS30443-SAVE00"), None);
        let sys = save(
            &home.join("00000001/savedata/BLUS30443-SYS"),
            Some("Fixture Souls"),
        );
        let other_user = save(&home.join("00000002/savedata/BLUS30443-SAVE00"), None);
        fs::create_dir_all(home.join("00000001/savedata/BLUS30443-EMPTY")).expect("mkdir");
        fs::create_dir_all(home.join("notauser/savedata/BLES00001-X")).expect("mkdir");
        let games = Rpcs3::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(games.len(), 2);
        // Two users: 3.x gave both the same name.
        assert_eq!(games[0].display_name(), "Fixture Souls (user 1)");
        assert_eq!(games[0].folders().collect::<Vec<_>>(), [&slot0, &sys]);
        assert_eq!(games[1].display_name(), "BLUS30443 (user 2)");
        assert_eq!(games[1].save_folder, other_user);

        // The names RPCS3 shows, when it has them.
        fs::write(home.join("00000002/localusername"), "Anna").expect("write");
        let games = Rpcs3::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(games[0].display_name(), "Fixture Souls (user 1)");
        assert_eq!(games[1].display_name(), "BLUS30443 (Anna)");

        // One user: the name of the game alone, as in 3.x.
        fs::write(home.join("00000001/localusername"), "Matteo").expect("write");
        fs::remove_dir_all(home.join("00000002/savedata")).expect("remove");
        let games = Rpcs3::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].display_name(), "Fixture Souls");
        assert_eq!(games[0].id(), "BLUS30443");
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn hdd_moved_in_vfs_yml() {
        hdd_moved(windows);
    }

    #[test]
    fn linux_hdd_moved_in_vfs_yml() {
        hdd_moved(|root| EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", root.join("home").to_str().expect("utf-8"))]),
        });
    }

    /// `dev_hdd0` moved in `vfs.yml` next to the executable, under the
    /// rules of `system` (the executable's folder is a data folder on
    /// Windows and Linux).
    fn hdd_moved(system: fn(&Path) -> EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("rpcs3");
        fs::create_dir_all(exe.join("config")).expect("mkdir");
        let moved = tmp.path().join("D/PS3 hdd");
        let folder = save(
            &moved.join("home/00000001/savedata/NPUB30001-A"),
            Some("Moved"),
        );
        let yml = format!(
            "$(EmulatorDir): \"\"\n/dev_hdd0/: {}/\n/dev_hdd1/: $(EmulatorDir)dev_hdd1/\n",
            moved.to_string_lossy().replace('\\', "/")
        );
        fs::write(exe.join("config/vfs.yml"), yml).expect("write");
        let games = Rpcs3::find_games(Some(&exe), &system(tmp.path()));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, folder);

        // `$(EmulatorDir)` itself moved.
        let yml = format!(
            "$(EmulatorDir): {}/\n/dev_hdd0/: $(EmulatorDir)PS3 hdd/\n",
            tmp.path().join("D").to_string_lossy().replace('\\', "/")
        );
        fs::write(exe.join("config/vfs.yml"), yml).expect("write");
        assert_eq!(Rpcs3::find_games(Some(&exe), &system(tmp.path())).len(), 1);
    }

    #[test]
    fn linux_xdg_config() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        save(
            &home.join(".config/rpcs3/dev_hdd0/home/00000001/savedata/BLES00001-A"),
            Some("X"),
        );
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        assert_eq!(Rpcs3::find_games(None, &ctx).len(), 1);
    }
}
