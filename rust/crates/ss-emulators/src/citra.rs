//! Citra and its forks (3DS): one family, one file. 3.x routes `citra`
//! and `azahar` here (`Lime3DS` is recognized as "not supported", Matteo's
//! list, kept identical in [`crate::registry`]). The members differ only
//! in data (the table [`MEMBERS`]).
//!
//! Where the data lives, as the emulators decide it (Azahar
//! `common/file_util.cpp` `SetUserPath`, inherited from Citra); every
//! place that exists is searched, best first:
//! 1. the portable `user` folder next to the executable;
//! 2. the standard folder of each data folder of the member, own first:
//!    Windows `%APPDATA%\<Name>`, Linux `$XDG_DATA_HOME/<name>-emu` (the
//!    settings in `$XDG_CONFIG_HOME/<name>-emu`) and Flatpak, macOS
//!    `~/Library/Application Support/<Name>`. Azahar takes over the data
//!    of Citra and `Lime3DS` (it offers to copy them on first start), so
//!    every member also looks at the other folders;
//! 3. the SD card folder chosen in the settings (`qt-config.ini`,
//!    `[Data Storage] use_custom_storage` and `sdmc_directory`).
//!
//! Saves are `sdmc/Nintendo 3DS/<id0>/<id1>/title/00040000/<low id>/data/00000001`
//! (or `data` when `00000001` is missing, as 3.x). Each SD card folder is
//! searched once. Saves from another emulator's folder carry its label
//! (`Zelda (Citra Folder)`); the member's own folders have none, as in
//! 3.x.
//!
//! The game name comes from the 3DS title database, else the full title
//! id (the 3.x text).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, places, qt_ini::QtIni, saves, titles};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// One data folder of the family.
#[derive(Debug)]
pub struct DataFolder {
    /// The name in labels (`Citra Folder`).
    pub label: &'static str,
    /// The folder name on Windows and macOS.
    pub name: &'static str,
    /// The folder name in the XDG folders (Linux).
    pub xdg_name: &'static str,
    pub flatpak_id: &'static str,
}

pub static CITRA_FOLDER: DataFolder = DataFolder {
    label: "Citra",
    name: "Citra",
    xdg_name: "citra-emu",
    flatpak_id: "org.citra_emu.citra",
};

pub static AZAHAR_FOLDER: DataFolder = DataFolder {
    label: "Azahar",
    name: "Azahar",
    xdg_name: "azahar-emu",
    flatpak_id: "org.azahar_emu.Azahar",
};

pub static LIME3DS_FOLDER: DataFolder = DataFolder {
    label: "Lime3DS",
    name: "Lime3DS",
    xdg_name: "lime3ds-emu",
    flatpak_id: "io.github.lime3ds.Lime3DS",
};

/// One emulator of the family.
#[derive(Debug)]
pub struct Member {
    /// Registry key.
    pub key: &'static str,
    pub display_name: &'static str,
    /// Data folders to search, own first.
    pub folders: &'static [&'static DataFolder],
}

pub static MEMBERS: [Member; 2] = [
    Member {
        key: "citra",
        display_name: "Citra",
        folders: &[&CITRA_FOLDER, &AZAHAR_FOLDER, &LIME3DS_FOLDER],
    },
    Member {
        key: "azahar",
        display_name: "Azahar",
        folders: &[&AZAHAR_FOLDER, &LIME3DS_FOLDER, &CITRA_FOLDER],
    },
];

/// The member with this registry key.
pub fn member(key: &str) -> Option<&'static Member> {
    MEMBERS.iter().find(|m| m.key == key)
}

/// A data folder found, and whether it is the member's own.
struct Found {
    path: PathBuf,
    own: bool,
    folder: &'static DataFolder,
}

impl Member {
    fn data_dirs(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<Found> {
        let mut out = Vec::new();
        if let Some(exe_dir) = exe_dir {
            let portable = exe_dir.join("user");
            if portable.is_dir() {
                out.push(Found {
                    path: portable,
                    own: true,
                    folder: self.folders[0],
                });
            }
        }
        for (i, &folder) in self.folders.iter().enumerate() {
            let name = match ctx.os {
                Os::Linux => folder.xdg_name,
                Os::Windows | Os::MacOs => folder.name,
            };
            for path in places::existing(places::standard_data_dirs(
                ctx,
                name,
                Some(folder.flatpak_id),
            )) {
                out.push(Found {
                    path,
                    own: i == 0,
                    folder,
                });
            }
        }
        out
    }

    /// The games found for this member.
    pub fn find_games(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let data_dirs = self.data_dirs(exe_dir, ctx);
        // Default SD card folders first, then the ones set in the settings:
        // on duplicates the default place keeps its label.
        let mut sdmcs: Vec<(PathBuf, &Found)> =
            data_dirs.iter().map(|d| (d.path.join("sdmc"), d)).collect();
        for dir in &data_dirs {
            if let Some(custom) = custom_sdmc(&dir.path, ctx) {
                sdmcs.push((custom, dir));
            }
        }
        let mut seen = HashSet::new();
        let mut games = Vec::new();
        for (sdmc, found) in sdmcs {
            if !sdmc.is_dir() || !seen.insert(places::same_folder_key(&sdmc)) {
                continue;
            }
            let label = if found.own {
                String::new()
            } else {
                format!("{} Folder", found.folder.label)
            };
            for save_folder in save_folders(&sdmc) {
                let title_id = format!("00040000{}", save_folder.low.to_ascii_lowercase());
                games.push(EmulatorGame {
                    emulator: self.key,
                    game_name: game_name(&title_id),
                    title_id,
                    folder_label: label.clone(),
                    label_in_name: !found.own,
                    save_folder: save_folder.path,
                    extra_folders: Vec::new(),
                });
            }
        }
        games
    }
}

/// A save folder and the low half of its title id.
struct SaveFolder {
    path: PathBuf,
    low: String,
}

/// The save folders of an SD card folder:
/// `Nintendo 3DS/<id0>/<id1>/title/00040000/<8 hex digits>/data/00000001`
/// (`data` when `00000001` is missing).
fn save_folders(sdmc: &Path) -> Vec<SaveFolder> {
    let mut out = Vec::new();
    for (_, id0) in saves::subdirs(&sdmc.join("Nintendo 3DS")) {
        for (_, id1) in saves::subdirs(&id0) {
            let apps = id1.join("title").join("00040000");
            for (low, title) in saves::subdirs(&apps) {
                if !saves::is_hex_id(&low, 8) {
                    continue;
                }
                let data = title.join("data");
                let standard = data.join("00000001");
                let path = if standard.is_dir() {
                    standard
                } else if data.is_dir() {
                    data
                } else {
                    continue;
                };
                out.push(SaveFolder { path, low });
            }
        }
    }
    out
}

/// The SD card folder set in the settings of a data folder, when the user
/// turned on custom storage. The settings are `<data>/config/qt-config.ini`
/// on Windows, macOS and in portable mode, `$XDG_CONFIG_HOME/<name>-emu/qt-config.ini`
/// on Linux (that folder is in the data folder list).
fn custom_sdmc(data_dir: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    [
        data_dir.join("config").join("qt-config.ini"),
        data_dir.join("qt-config.ini"),
    ]
    .iter()
    .find_map(|file| {
        let ini = QtIni::read(file)?;
        if ini.get_bool("Data Storage", "use_custom_storage") != Some(true) {
            return None;
        }
        places::path_from_config(ctx, &ini.get("Data Storage", "sdmc_directory")?)
    })
}

/// The name of a 3DS game: title database, else the full title id (3.x).
fn game_name(title_id: &str) -> String {
    titles::n3ds()
        .get(title_id)
        .map(names::clean_title)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| title_id.to_owned())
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
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    const ZEROS: &str = "00000000000000000000000000000000";

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn save(sdmc: &Path, low: &str) -> PathBuf {
        let dir = sdmc
            .join("Nintendo 3DS")
            .join(ZEROS)
            .join(ZEROS)
            .join("title/00040000")
            .join(low)
            .join("data/00000001");
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("main"), low).expect("write");
        dir
    }

    fn shown(games: &[EmulatorGame]) -> Vec<String> {
        games.iter().map(EmulatorGame::display_name).collect()
    }

    #[test]
    fn own_folder_has_no_label_others_have_one() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        save(&tmp.path().join("appdata/Azahar/sdmc"), "00030100");
        save(&tmp.path().join("appdata/Citra/sdmc"), "00030100");
        let games = member("azahar").expect("azahar").find_games(None, &ctx);
        assert_eq!(
            shown(&games),
            [
                "Kid Icarus™: Uprising",
                "Kid Icarus™: Uprising (Citra Folder)"
            ]
        );
        assert_eq!(games[0].id(), "0004000000030100");
        assert_eq!(games[1].id(), "0004000000030100_Citra_Folder");
    }

    #[test]
    fn portable_user_and_custom_sdmc() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe_dir = tmp.path().join("emus/citra");
        let portable = save(&exe_dir.join("user/sdmc"), "00030700");
        let custom = tmp.path().join("E/3DS sdmc");
        let moved = save(&custom, "0003350A");
        let config = exe_dir.join("user/config");
        fs::create_dir_all(&config).expect("mkdir");
        let value = custom.to_str().expect("utf-8").replace('\\', "/");
        fs::write(
            config.join("qt-config.ini"),
            format!(
                "[Data%20Storage]\nuse_custom_storage\\default=false\nuse_custom_storage=true\nsdmc_directory={value}/\n"
            ),
        )
        .expect("write");
        let games = member("citra")
            .expect("citra")
            .find_games(Some(&exe_dir), &ctx);
        assert_eq!(shown(&games), ["Mario Kart™ 7", "000400000003350a"]);
        assert_eq!(games[0].save_folder, portable);
        assert_eq!(games[1].save_folder, moved);
    }

    #[test]
    fn custom_storage_off_is_ignored() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        save(&tmp.path().join("elsewhere"), "00030700");
        let config = tmp.path().join("appdata/Azahar/config");
        fs::create_dir_all(&config).expect("mkdir");
        fs::write(
            config.join("qt-config.ini"),
            format!(
                "[Data%20Storage]\nuse_custom_storage=false\nsdmc_directory={}\n",
                tmp.path().join("elsewhere").display()
            ),
        )
        .expect("write");
        assert_eq!(
            member("azahar").expect("azahar").find_games(None, &ctx),
            Vec::new()
        );
    }

    #[test]
    fn differs_from_3x_multi_line_names_become_one_line() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        save(&tmp.path().join("appdata/Citra/sdmc"), "00033500");
        let games = member("citra").expect("citra").find_games(None, &ctx);
        assert_eq!(shown(&games), ["The Legend of Zelda™: Ocarina of Time™ 3D"]);
    }
}
