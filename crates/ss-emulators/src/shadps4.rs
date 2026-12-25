//! shadPS4 (PS4).
//!
//! Where shadPS4 keeps its data (`src/common/path_util.cpp`): a `user`
//! folder next to the executable when it exists (portable), else
//! `%APPDATA%\shadPS4` on Windows, `$XDG_DATA_HOME/shadPS4` (default
//! `~/.local/share/shadPS4`) on Linux, `~/Library/Application
//! Support/shadPS4` on macOS.
//!
//! Inside it the saves have had two layouts
//! (`src/core/libraries/save_data/save_instance.cpp`):
//! - up to v0.20: `savedata/<user id>/<title id>/<save>`; the folder can
//!   be moved in `config.toml` (`[GUI] saveDataPath`);
//! - from v0.21: `home/<user id>/savedata/<title id>/<save>`; the `home`
//!   folder can be moved in `config.json` (`"General": {"home_dir"}`).
//!
//! Both are searched: an update does not move the old saves. One game per
//! `<title id>` folder of each user; the name comes from the PS4 title
//! database, else from the title the game gave to its saves
//! (`<save>/sce_sys/param.sfo`, `MAINTITLE`: `Ember Trials SaveData`), else
//! it is the title id (as in 3.x). The same game of one user in both
//! layouts is one row, with the two folders to choose from.
//!
//! A game saved by two PS4 users says which one (see
//! [`crate::toolbox::users`]). The user names are in `users.json` of the
//! data folder (`user_manager.cpp`). That file also holds the password and
//! the token of the user's shadNet account: only the id and the name are
//! taken out of it, and nothing of it is ever logged.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::toolbox::{names, notes, places, saves, sfo, titles, toml, users};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan, Place, PlaceKind};

/// The shadPS4 adapter of the registry.
pub struct ShadPs4;

pub static SHADPS4: ShadPs4 = ShadPs4;

/// The folder name of the standard data folders.
const FOLDER: &str = "shadPS4";
/// Flathub id of the shadPS4 build.
const FLATPAK_ID: &str = "net.shadps4.shadPS4";
/// The portable data folder next to the executable (`PORTABLE_DIR`).
const PORTABLE_DIR: &str = "user";
/// The file with the users, in the data folder.
const USERS_FILE: &str = "users.json";
/// The first PS4 user of shadPS4 from v0.21 (`home/1000`).
const FIRST_USER: u32 = 1000;

impl ShadPs4 {
    /// The data folders (`user`), portable first.
    fn user_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut candidates: Vec<PathBuf> = exe_dir
            .map(|dir| dir.join(PORTABLE_DIR))
            .into_iter()
            .collect();
        candidates.extend(places::standard_data_dirs(ctx, FOLDER, Some(FLATPAK_ID)));
        places::existing(candidates)
    }

    /// The games found for shadPS4.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let mut games = Vec::new();
        let mut names = BTreeMap::new();
        let mut seen = HashSet::new();
        for user_dir in Self::user_dirs(exe_dir, ctx) {
            for (user, name) in user_names(&user_dir) {
                names.entry(user).or_insert(name);
            }
            // From v0.21, the folder shadPS4 uses now, so first:
            // <home>/<user>/savedata/<title id>.
            let homes = [Some(user_dir.join("home")), home_setting(&user_dir, ctx)];
            for home in places::existing(homes.into_iter().flatten()) {
                for (id, user) in saves::subdirs(&home) {
                    add_titles(&id, &user.join("savedata"), &mut games, &mut seen);
                }
            }
            // Up to v0.20: <savedata>/<user>/<title id>.
            let old_roots = [
                Some(user_dir.join("savedata")),
                save_data_setting(&user_dir, ctx),
            ];
            for root in places::existing(old_roots.into_iter().flatten()) {
                for (id, user) in saves::subdirs(&root) {
                    add_titles(&id, &user, &mut games, &mut seen);
                }
            }
        }
        users::tell_apart(games, &names)
    }
}

/// The number of a user, counted from 1. The first user was `1` up to
/// v0.20 and is `1000` from v0.21, which offers to copy the saves of the
/// one to the other: they are the same person.
fn user_number(id: u32) -> u32 {
    if id >= FIRST_USER {
        id - FIRST_USER + 1
    } else {
        id
    }
}

/// The names in `users.json`, by user number.
fn user_names(user_dir: &Path) -> Vec<(u32, String)> {
    let users = std::fs::read(user_dir.join(USERS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let Some(users) = users
        .as_ref()
        .and_then(|json| json.pointer("/Users/user")?.as_array())
    else {
        return Vec::new();
    };
    users
        .iter()
        .filter_map(|user| {
            let id = u32::try_from(user.get("user_id")?.as_u64()?).ok()?;
            let name = users::clean_name(user.get("user_name")?.as_str()?)?;
            Some((user_number(id), name))
        })
        .collect()
}

/// One game per title id folder of `dir`, the saves of the user `user`,
/// each real folder once.
fn add_titles(
    user: &str,
    dir: &Path,
    games: &mut Vec<users::UserGame>,
    seen: &mut HashSet<PathBuf>,
) {
    let user = user.parse().map_or(users::NOT_A_USER, user_number);
    for (title_id, save_folder) in saves::subdirs(dir) {
        if !saves::is_sony_title_id(&title_id) {
            notes::left_out(&save_folder, notes::NOT_A_GAME_ID);
            continue;
        }
        if !seen.insert(places::same_folder_key(&save_folder)) {
            notes::left_out(&save_folder, notes::SAME_FOLDER);
            continue;
        }
        let game_name = titles::ps4()
            .get(&title_id)
            .map(names::clean_title)
            .filter(|name| !name.is_empty())
            .or_else(|| save_title(&save_folder))
            .unwrap_or_else(|| title_id.clone());
        let game = EmulatorGame {
            emulator: SHADPS4.key(),
            title_id,
            game_name,
            folder_label: String::new(),
            label_in_name: false,
            save_folder,
            extra_folders: Vec::new(),
        };
        games.push((user, game));
    }
}

/// The game's name in its first save that has it (`param.sfo`). The title
/// is the game's choice: one without a name (`GAME DATA`) is passed over.
fn save_title(title_dir: &Path) -> Option<String> {
    let name = saves::subdirs(title_dir)
        .into_iter()
        .find_map(|(_, save)| {
            let param = sfo::Sfo::read(&save.join("sce_sys").join("param.sfo"))?;
            names::game_of_save_title(param.text("MAINTITLE")?)
        })?;
    tracing::debug!(
        "The name '{name}' is from the saves in {}",
        title_dir.display()
    );
    Some(name)
}

/// `saveDataPath` of the `[GUI]` table in `<user>/config.toml` (shadPS4
/// up to v0.20), when set.
fn save_data_setting(user_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let file = user_dir.join("config.toml");
    let text = std::fs::read_to_string(&file).ok()?;
    notes::settings(&file);
    let value = toml::string(&text, "GUI", "saveDataPath")?;
    places::path_from_config(ctx, &value)
}

/// `General.home_dir` in `<user>/config.json` (shadPS4 from v0.21), when
/// set. `nlohmann::json` writes the path as a UTF-8 string.
fn home_setting(user_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let file = user_dir.join("config.json");
    let bytes = std::fs::read(&file).ok()?;
    notes::settings(&file);
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let value = json.get("General")?.get("home_dir")?.as_str()?;
    places::path_from_config(ctx, value)
}

impl EmulatorAdapter for ShadPs4 {
    fn key(&self) -> &'static str {
        "shadps4"
    }

    fn display_name(&self) -> &'static str {
        "ShadPS4"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
    }

    fn label_is_user(&self) -> bool {
        true
    }

    /// The layout the save is in: `<user>/savedata/<title id>` from v0.21.
    fn place(&self, game: &EmulatorGame, _: &[EmulatorGame]) -> Place {
        let folder = game.save_folder.parent().and_then(Path::file_name);
        let kind = if folder.is_some_and(|name| name.eq_ignore_ascii_case("savedata")) {
            PlaceKind::Newer
        } else {
            PlaceKind::Older
        };
        Place::of(kind, self.display_name())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::{Environ, Os};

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

    fn save(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join("sdata.bin"), b"x").expect("write");
        dir.to_path_buf()
    }

    fn found(games: &[EmulatorGame]) -> Vec<(String, PathBuf)> {
        games
            .iter()
            .map(|g| (g.display_name(), g.save_folder.clone()))
            .collect()
    }

    #[test]
    fn portable_old_and_new_layouts() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("shadps4");
        let old = save(&exe.join("user/savedata/1/CUSA00001/SAVEDATA00"));
        let new = save(&exe.join("user/home/1/savedata/CUSA00004/SAVEDATA00"));
        fs::create_dir_all(exe.join("user/savedata/1/notes")).expect("mkdir");
        let games = ShadPs4::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(
            found(&games),
            [
                (
                    "inFAMOUS Second Son".to_owned(),
                    new.parent().expect("p").to_owned()
                ),
                (
                    "THE PLAYROOM".to_owned(),
                    old.parent().expect("p").to_owned()
                ),
            ]
        );
        assert!(games.iter().all(|g| g.folder_label.is_empty()));
    }

    #[test]
    fn appdata_and_unknown_title() {
        let tmp = tempfile::tempdir().expect("tempdir");
        save(
            &tmp.path()
                .join("appdata/shadPS4/home/1/savedata/CUSA99999/A"),
        );
        let games = ShadPs4::find_games(None, &windows(tmp.path()));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].display_name(), "CUSA99999");
        assert_eq!(games[0].id(), "CUSA99999");
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn moved_folders_from_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        moved_folders(tmp.path(), &tmp.path().join("appdata/shadPS4"), &ctx);
    }

    #[test]
    fn linux_moved_folders_from_the_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        moved_folders(tmp.path(), &home.join(".local/share/shadPS4"), &ctx);
    }

    /// Both save folders moved in the settings of the user folder `user`,
    /// under the rules of `ctx`.
    fn moved_folders(tmp: &Path, user: &Path, ctx: &EmuContext) {
        fs::create_dir_all(user).expect("mkdir");
        let old_root = tmp.join("D/PS4 saves");
        let new_home = tmp.join("E/Mattèo/home");
        save(&old_root.join("1/CUSA00001/A"));
        save(&new_home.join("1/savedata/CUSA00002/A"));
        let toml_path = old_root.to_str().expect("utf-8").replace('\\', "\\\\");
        fs::write(
            user.join("config.toml"),
            format!(
                "[General]\nsaveDataPath = \"nope\"\n\n[GUI]\nsaveDataPath = \"{toml_path}\"\n"
            ),
        )
        .expect("write");
        let json = serde_json::json!({"General": {"home_dir": new_home}});
        fs::write(user.join("config.json"), json.to_string()).expect("write");
        let games = ShadPs4::find_games(None, ctx);
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(names, ["KILLZONE SHADOW FALL", "THE PLAYROOM"]);
    }

    #[test]
    fn toml_strings_as_toml11_writes_them() {
        let text = "[GUI]\nsaveDataPath = \"C:\\\\Users\\\\Matt\\u00e8o\"\nother = 'x'\n";
        assert_eq!(
            toml::string(text, "GUI", "saveDataPath").as_deref(),
            Some("C:\\Users\\Mattèo")
        );
        assert_eq!(toml::string(text, "GUI", "other").as_deref(), Some("x"));
        assert_eq!(toml::string(text, "General", "saveDataPath"), None);
    }

    #[test]
    fn differs_from_3x_other_users_are_not_overwritten() {
        // 3.x keyed the games by title id only: the same game saved by
        // two PS4 users kept only the last folder listed. Both are found,
        // each with its user.
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("shadps4");
        save(&exe.join("user/savedata/1/CUSA00001/A"));
        save(&exe.join("user/savedata/2/CUSA00001/A"));
        let shown = || {
            ShadPs4::find_games(Some(&exe), &windows(tmp.path()))
                .iter()
                .map(EmulatorGame::display_name)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(), ["THE PLAYROOM (user 1)", "THE PLAYROOM (user 2)"]);
        // The names of shadPS4 (`users.json` has more, not used).
        let users = serde_json::json!({"Users": {"user": [
            {"user_id": 1000, "user_name": "Matteo", "shadnet_password": "x"},
            {"user_id": 1001, "user_name": "Anna"},
        ]}});
        fs::write(exe.join("user/users.json"), users.to_string()).expect("write");
        assert_eq!(shown(), ["THE PLAYROOM (Matteo)", "THE PLAYROOM (Anna)"]);
        fs::write(exe.join("user/users.json"), "{\"Users\": 3}").expect("write");
        assert_eq!(shown(), ["THE PLAYROOM (user 1)", "THE PLAYROOM (user 2)"]);
    }

    #[test]
    fn one_user_keeps_the_name_also_with_both_layouts() {
        // `savedata/1` of old versions and `home/1000` of new ones: the
        // same person.
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("shadps4");
        save(&exe.join("user/savedata/1/CUSA00001/A"));
        save(&exe.join("user/home/1000/savedata/CUSA00001/A"));
        save(&exe.join("user/home/1001/savedata/CUSA00002/A"));
        let games = ShadPs4::find_games(Some(&exe), &windows(tmp.path()));
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(
            names,
            ["THE PLAYROOM", "KILLZONE SHADOW FALL", "THE PLAYROOM"]
        );
        assert!(games.iter().all(|g| g.id() == g.title_id));
    }
}
