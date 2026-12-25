//! yuzu and all its forks (Citron, Eden, Eglantine, Lichii): one family,
//! one file. The forks differ only in data (the table [`MEMBERS`]).
//!
//! Where the data lives (each place that exists is searched, best first):
//! 1. the portable folder of the dropped executable: `nand` next to it, in
//!    `user/` (the real yuzu portable layout) or in `Release/user/`
//!    (Citron builds);
//! 2. the standard folders of each folder name of the member, own first
//!    (see [`crate::toolbox::places::standard_data_dirs`]);
//! 3. the NAND folder chosen in the emulator's settings
//!    (`qt-config.ini`, `[Data Storage] nand_directory`), for each data
//!    folder found above.
//!
//! Saves are in `<nand>/user/save/0000000000000000/<user id>/<title id>`.
//! Each NAND folder is searched once; the first place that finds it gives
//! the label.
//!
//! The game name comes from the Switch title database, else from a
//! `control.nacp` inside the save folder, else `Game (<title id>)`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::toolbox::{nacp, names, notes, places, qt_ini::QtIni, saves, titles};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// One emulator of the family.
#[derive(Debug)]
pub struct Member {
    /// Registry key.
    pub key: &'static str,
    pub display_name: &'static str,
    /// Data folder names to search, own first. Every member also looks at
    /// the folders of the emulators it came from, so saves made before the
    /// switch to a fork are found (3.x did this for the Eden family).
    pub folders: &'static [&'static str],
    /// Folders whose saves are shown without the `(… Folder)` label: the
    /// emulator's own folders in the Eden family (Matteo's request in 3.x).
    /// yuzu and Citron always show the label, as in 3.x.
    pub unlabeled: &'static [&'static str],
}

/// The family. Lichii is a rebrand of Eglantine and keeps its folders; a
/// `lichii` folder is searched too in case future builds create one.
pub static MEMBERS: [Member; 5] = [
    Member {
        key: "yuzu",
        display_name: "Yuzu",
        folders: &["yuzu", "citron"],
        unlabeled: &[],
    },
    Member {
        key: "lichii",
        display_name: "Lichii",
        folders: &["lichii", "eglantine", "eden", "yuzu"],
        unlabeled: &["lichii", "eglantine"],
    },
    Member {
        key: "eglantine",
        display_name: "Eglantine",
        folders: &["eglantine", "eden", "yuzu"],
        unlabeled: &["eglantine"],
    },
    Member {
        key: "eden",
        display_name: "Eden",
        folders: &["eden", "yuzu"],
        unlabeled: &["eden"],
    },
    Member {
        key: "citron",
        display_name: "Citron",
        folders: &["citron", "yuzu"],
        unlabeled: &[],
    },
];

/// Flatpak app id of a data folder name (only the ones known to exist).
fn flatpak_id(folder: &str) -> Option<&'static str> {
    match folder {
        "yuzu" => Some("org.yuzu_emu.yuzu"),
        _ => None,
    }
}

/// Portable layouts, relative to the executable's folder, in the order
/// they are tried; the first one holding a `nand` folder is used.
const PORTABLE_DIRS: [&str; 3] = [".", "user", "Release/user"];

/// The member with this registry key.
pub fn member(key: &str) -> Option<&'static Member> {
    MEMBERS.iter().find(|m| m.key == key)
}

/// A data folder found, with the folder name it stands for.
struct DataDir {
    path: PathBuf,
    folder: &'static str,
}

impl Member {
    fn data_dirs(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<DataDir> {
        let mut out = Vec::new();
        if let Some(exe_dir) = exe_dir {
            let portable = PORTABLE_DIRS
                .iter()
                .map(|rel| places::join_rel(exe_dir, rel))
                .find(|dir| notes::is_dir(&dir.join("nand")));
            out.extend(portable.map(|path| DataDir {
                path,
                folder: self.key,
            }));
        }
        for &folder in self.folders {
            for path in
                places::existing(places::standard_data_dirs(ctx, folder, flatpak_id(folder)))
            {
                out.push(DataDir { path, folder });
            }
        }
        out
    }

    fn label(folder: &str) -> String {
        let mut chars = folder.chars();
        let capitalized: String = chars
            .next()
            .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect());
        format!("{capitalized} Folder")
    }

    /// The games found for this member.
    pub fn find_games(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let data_dirs = self.data_dirs(exe_dir, ctx);
        // Default NAND folders first, then the ones set in the settings:
        // on duplicates the default place keeps its label.
        let mut nands: Vec<(PathBuf, &'static str)> = data_dirs
            .iter()
            .map(|d| (d.path.join("nand"), d.folder))
            .collect();
        for dir in &data_dirs {
            if let Some(custom) = custom_nand(&dir.path, ctx) {
                nands.push((custom, dir.folder));
            }
        }
        let mut seen = HashSet::new();
        let mut games = Vec::new();
        for (nand, folder) in nands {
            if !notes::is_dir(&nand) || !seen.insert(places::same_folder_key(&nand)) {
                continue;
            }
            let save_root = nand.join("user").join("save").join("0000000000000000");
            let label = Self::label(folder);
            let label_in_name = !self.unlabeled.contains(&folder);
            for (_user, user_dir) in saves::subdirs(&save_root) {
                for (name, save_folder) in saves::subdirs(&user_dir) {
                    if !saves::is_hex_id(&name, 16) {
                        notes::left_out(&save_folder, notes::NOT_A_GAME_ID);
                        continue;
                    }
                    let title_id = name.to_ascii_uppercase();
                    games.push(EmulatorGame {
                        emulator: self.key,
                        game_name: game_name(&title_id, &save_folder),
                        title_id,
                        folder_label: label.clone(),
                        label_in_name,
                        save_folder,
                        extra_folders: Vec::new(),
                    });
                }
            }
        }
        games
    }
}

impl EmulatorAdapter for Member {
    fn key(&self) -> &'static str {
        self.key
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(self.find_games(exe_dir, ctx))
    }

    /// As in 3.x: the forks list the games of each other.
    fn asks_folder(&self) -> bool {
        true
    }
}

/// The NAND folder set in the settings of a data folder, when the user
/// changed it. yuzu writes `<data>/config/qt-config.ini` on Windows and in
/// portable mode, and `~/.config/<name>/qt-config.ini` on Linux (the data
/// folder list includes `~/.config/<name>`).
fn custom_nand(data_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    [
        data_dir.join("config").join("qt-config.ini"),
        data_dir.join("qt-config.ini"),
    ]
    .iter()
    .find_map(|file| {
        let ini = QtIni::read(file)?;
        if ini.get_bool("Data Storage", "nand_directory/default") != Some(false) {
            return None;
        }
        places::path_from_config(ctx, &ini.get("Data Storage", "nand_directory")?)
    })
}

/// The name of a Switch game: title database, else `control.nacp` in the
/// save folder, else `Game (<title id>)`.
fn game_name(title_id: &str, save_folder: &Path) -> String {
    let name = titles::switch()
        .get(title_id)
        .map(names::clean_title)
        .filter(|n| !n.is_empty())
        .or_else(|| {
            saves::find_file(save_folder, "control.nacp")
                .and_then(|path| nacp::read_title(&path))
                .map(|n| names::clean_title(&n))
        });
    name.unwrap_or_else(|| names::fallback_name(title_id))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::{Environ, Os};

    use super::*;

    const USER: &str = "97A1DAE861CD445AB9645267B3AB99BE";
    const MARIO: &str = "0100000000010000";

    fn save(nand: &Path, title: &str) -> PathBuf {
        let dir = nand
            .join("user/save/0000000000000000")
            .join(USER)
            .join(title);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("file"), b"x").expect("write");
        dir
    }

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn shown(games: &[EmulatorGame]) -> Vec<String> {
        games.iter().map(EmulatorGame::display_name).collect()
    }

    #[test]
    fn family_order_and_keys() {
        let keys: Vec<_> = MEMBERS.iter().map(|m| m.key).collect();
        assert_eq!(keys, ["yuzu", "lichii", "eglantine", "eden", "citron"]);
        assert_eq!(member("eden").map(|m| m.display_name), Some("Eden"));
        assert!(member("ryujinx").is_none());
    }

    #[test]
    fn eden_own_folder_has_no_label_yuzu_folder_has_one() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        save(&tmp.path().join("appdata/eden/nand"), MARIO);
        save(&tmp.path().join("appdata/yuzu/nand"), MARIO);
        let games = member("eden").expect("eden").find_games(None, &ctx);
        assert_eq!(
            shown(&games),
            ["Super Mario Odyssey™", "Super Mario Odyssey™ (Yuzu Folder)"]
        );
        assert_eq!(games[0].folder_label, "Eden Folder");
        assert_eq!(games[1].id(), "0100000000010000_Yuzu_Folder");
    }

    #[test]
    fn portable_user_folder_is_found() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe_dir = tmp.path().join("emus/yuzu");
        let folder = save(&exe_dir.join("user/nand"), "0100abcdef000000");
        let games = member("yuzu")
            .expect("yuzu")
            .find_games(Some(&exe_dir), &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, folder);
        assert_eq!(games[0].title_id, "0100ABCDEF000000");
        assert_eq!(
            games[0].display_name(),
            "Game (0100ABCDEF000000) (Yuzu Folder)"
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn custom_nand_from_settings_is_searched_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let custom = tmp.path().join("Switch Data/nand");
        save(&custom, MARIO);
        let config = tmp.path().join("appdata/eglantine/config");
        fs::create_dir_all(&config).expect("mkdir");
        let value = custom.to_str().expect("utf-8").replace('\\', "/");
        fs::write(
            config.join("qt-config.ini"),
            format!("[Data%20Storage]\nnand_directory\\default=false\nnand_directory={value}/\n"),
        )
        .expect("write");
        // The same folder set twice (Eden points there too).
        let eden_config = tmp.path().join("appdata/eden/config");
        fs::create_dir_all(&eden_config).expect("mkdir");
        fs::copy(
            config.join("qt-config.ini"),
            eden_config.join("qt-config.ini"),
        )
        .expect("copy");
        let games = member("eglantine")
            .expect("eglantine")
            .find_games(None, &ctx);
        assert_eq!(shown(&games), ["Super Mario Odyssey™"]);
        assert_eq!(games[0].folder_label, "Eglantine Folder");
    }

    #[test]
    fn default_nand_setting_is_ignored() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        save(&tmp.path().join("elsewhere/nand"), MARIO);
        let config = tmp.path().join("appdata/yuzu/config");
        fs::create_dir_all(&config).expect("mkdir");
        let value = tmp.path().join("elsewhere/nand");
        fs::write(
            config.join("qt-config.ini"),
            format!(
                "[Data%20Storage]\nnand_directory\\default=true\nnand_directory={}\n",
                value.display()
            ),
        )
        .expect("write");
        assert_eq!(
            member("yuzu").expect("yuzu").find_games(None, &ctx),
            Vec::new()
        );
    }

    #[test]
    fn differs_from_3x_portable_label_does_not_depend_on_the_folder_name() {
        // 3.x made the label from the path ("citron" or "yuzu" in it), so a
        // portable yuzu in `D:\Switch` had no label and its saves were not
        // grouped with the same game found elsewhere.
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe_dir = tmp.path().join("Switch");
        save(&exe_dir.join("nand"), MARIO);
        let games = member("yuzu")
            .expect("yuzu")
            .find_games(Some(&exe_dir), &ctx);
        assert_eq!(shown(&games), ["Super Mario Odyssey™ (Yuzu Folder)"]);
    }

    #[test]
    fn name_from_nacp_and_non_hex_folders_skipped() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let nand = tmp.path().join("appdata/citron/nand");
        let folder = save(&nand, "01FFFFFFFFFFF000");
        fs::write(
            folder.join("control.nacp"),
            nacp::build(&["Fixture Quest"], "SaveState"),
        )
        .expect("write");
        save(&nand, "notes");
        let games = member("citron").expect("citron").find_games(None, &ctx);
        assert_eq!(shown(&games), ["Fixture Quest (Citron Folder)"]);
    }
}
