//! Cemu (Wii U).
//!
//! Where the data lives, as Cemu decides it (`CemuApp.cpp`
//! `DeterminePaths`, `ActiveSettings::GetMlcPath`): a `portable` folder
//! next to the executable; else, on Windows, the executable's folder when
//! it holds `settings.xml` (Cemu before 2.0-89 was always portable), else
//! `%APPDATA%\Cemu`; Linux `$XDG_DATA_HOME/Cemu` with the settings in
//! `$XDG_CONFIG_HOME/Cemu` (Flatpak `info.cemu.Cemu` alike); macOS
//! `~/Library/Application Support/Cemu`. The Wii U storage (`mlc01`) is
//! the folder in `settings.xml` (`<content><mlc_path>`) or `mlc01` in the
//! data folder. From 3.x also: `mlc01` next to the executable,
//! `%LOCALAPPDATA%\Cemu\mlc01`, a few more Linux and macOS folders, and
//! the Windows Cemu run with Wine on Linux (`drive_c/users/<user>/AppData`
//! of the prefix the executable is in; 3.x meant to, but never got that
//! far). 3.x also meant to look at `mlc01` one folder above the
//! executable's (dead code there too); no Cemu layout puts it there, so
//! 4.0 does not.
//!
//! Every storage folder found is searched, best first; a game in two of
//! them is taken from the first. Saves are
//! `mlc01/usr/save/00050000/<8 hex digits>/user/<account>`: one folder per
//! Wii U account (`80000001`, ...) and `common` (data shared by every
//! account), all in one profile.
//!
//! The game name, in 3.x order: the installed title's `meta/meta.xml`
//! (`longname_en`, then the other languages), the save's `meta/meta.xml`,
//! a `title.txt` next to them; then (new) Cemu's game list cache
//! (`title_list_cache.xml`, which knows games that are not installed in
//! `mlc01`); else the id.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves, xml};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The Cemu adapter.
#[derive(Debug)]
pub struct Cemu;

pub static CEMU: Cemu = Cemu;

const FLATPAK_ID: &str = "info.cemu.Cemu";
/// `meta.xml` name tags, in 3.x order.
const LONGNAME_TAGS: [&str; 12] = [
    "longname_en",
    "longname_fr",
    "longname_de",
    "longname_es",
    "longname_it",
    "longname_nl",
    "longname_pt",
    "longname_ru",
    "longname_ja",
    "longname_ko",
    "longname_zhcn",
    "longname_zhtw",
];

/// One place Cemu keeps data in: its `settings.xml`, the default storage
/// folder and the game list cache (any may be missing).
struct DataDir {
    settings: Option<PathBuf>,
    mlc: PathBuf,
    cache: Option<PathBuf>,
}

impl DataDir {
    /// A Cemu data folder: everything in one folder (portable, Windows,
    /// macOS).
    fn whole(dir: &Path) -> Self {
        Self {
            settings: Some(dir.join("settings.xml")),
            mlc: dir.join("mlc01"),
            cache: Some(dir.join("title_list_cache.xml")),
        }
    }

    /// Only a storage folder (3.x extra places).
    fn mlc_only(mlc: PathBuf) -> Self {
        Self {
            settings: None,
            mlc,
            cache: None,
        }
    }

    /// The Linux layout: settings under config, the rest under data.
    fn xdg(config: Option<PathBuf>, data: &Path) -> Self {
        Self {
            settings: config.map(|c| c.join("settings.xml")),
            mlc: data.join("mlc01"),
            cache: Some(data.join("title_list_cache.xml")),
        }
    }
}

/// The `drive_c` folder of a Wine prefix the executable is in (3.x looked
/// up to 10 folders up).
fn wine_drive_c(exe_dir: &Path) -> Option<&Path> {
    exe_dir.ancestors().take(10).find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("drive_c"))
    })
}

fn data_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<DataDir> {
    let mut out = Vec::new();
    if let Some(exe_dir) = exe_dir {
        out.push(DataDir::whole(&exe_dir.join("portable")));
        out.push(DataDir::whole(exe_dir));
        if ctx.os == Os::Linux
            && let Some(drive_c) = wine_drive_c(exe_dir)
        {
            let users = saves::subdirs(&drive_c.join("users"));
            for (_, user) in &users {
                out.push(DataDir::whole(&user.join("AppData/Roaming/Cemu")));
            }
            for (_, user) in &users {
                out.push(DataDir::mlc_only(user.join("AppData/Local/Cemu/mlc01")));
            }
        }
    }
    let home = places::home(ctx);
    match ctx.os {
        Os::Windows => {
            if let Some(appdata) = ctx.environ.get_non_empty("APPDATA") {
                out.push(DataDir::whole(&Path::new(appdata).join("Cemu")));
            }
            if let Some(local) = ctx.environ.get_non_empty("LOCALAPPDATA") {
                out.push(DataDir::mlc_only(Path::new(local).join("Cemu/mlc01")));
            }
        }
        Os::Linux => {
            if let Some(data) = places::xdg_data_home(ctx) {
                let config = places::xdg_config_home(ctx).map(|c| c.join("Cemu"));
                out.push(DataDir::xdg(config, &data.join("Cemu")));
            }
            if let Some(home) = &home {
                let app = home.join(".var/app").join(FLATPAK_ID);
                out.push(DataDir::xdg(
                    Some(app.join("config/Cemu")),
                    &app.join("data/Cemu"),
                ));
                for rel in [".local/share/cemu", ".config/Cemu", ".config/cemu", ".cemu"] {
                    out.push(DataDir::mlc_only(places::join_rel(home, rel).join("mlc01")));
                }
            }
        }
        Os::MacOs => {
            if let Some(home) = &home {
                out.push(DataDir::whole(
                    &home.join("Library/Application Support/Cemu"),
                ));
                for rel in [".config/Cemu", ".cemu"] {
                    out.push(DataDir::mlc_only(places::join_rel(home, rel).join("mlc01")));
                }
            }
        }
    }
    out
}

/// The storage folder set in a `settings.xml` (`<content><mlc_path>`).
fn custom_mlc(settings: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let root = xml::read(settings)?;
    let value = root.find("mlc_path")?;
    places::path_from_config(ctx, &value.text)
}

/// Game names from Cemu's game list cache: `<title titleId="…"><name>`.
fn cache_names(cache: &Path) -> Vec<(String, String)> {
    let Some(root) = xml::read(cache) else {
        return Vec::new();
    };
    root.children
        .iter()
        .filter(|t| t.name == "title")
        .filter_map(|t| {
            let id = t.attribute("titleId")?.get(..16)?.to_ascii_lowercase();
            let name = names::clean_title(&t.child("name")?.text);
            (!name.is_empty()).then_some((id, name))
        })
        .collect()
}

/// The first `longname_*` of a `meta.xml` that is not empty, in 3.x tag
/// order; line breaks become spaces.
fn meta_xml_name(path: &Path) -> Option<String> {
    let root = xml::read(path)?;
    LONGNAME_TAGS.iter().find_map(|tag| {
        let name = names::clean_title(&root.find(tag)?.text);
        (!name.is_empty()).then_some(name)
    })
}

/// The first line of a `title.txt` (3.x).
fn title_txt_name(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

impl Cemu {
    /// The games found.
    pub fn find_games(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let dirs = data_dirs(exe_dir, ctx);
        let mut mlcs = Vec::new();
        let mut cached = Vec::new();
        for dir in &dirs {
            mlcs.extend(dir.settings.as_deref().and_then(|s| custom_mlc(s, ctx)));
            mlcs.push(dir.mlc.clone());
            if let Some(cache) = &dir.cache {
                cached.extend(cache_names(cache));
            }
        }
        let mut games: Vec<EmulatorGame> = Vec::new();
        let mut seen_ids = HashSet::new();
        for mlc in places::existing(mlcs) {
            let saves_root = mlc.join("usr/save/00050000");
            for (id, title_dir) in saves::subdirs(&saves_root) {
                if !saves::is_hex_id(&id, 8) {
                    notes::left_out(&title_dir, notes::NOT_A_GAME_ID);
                    continue;
                }
                let accounts: Vec<PathBuf> = saves::subdirs(&title_dir.join("user"))
                    .into_iter()
                    .map(|(_, path)| path)
                    .collect();
                let Some((first, rest)) = accounts.split_first() else {
                    notes::left_out(&title_dir, notes::NOTHING_INSIDE);
                    continue;
                };
                if !seen_ids.insert(id.to_ascii_lowercase()) {
                    notes::left_out(&title_dir, notes::ALREADY_FOUND);
                    continue;
                }
                let full_id = format!("00050000{}", id.to_ascii_lowercase());
                let installed = mlc.join("usr/title/00050000").join(&id).join("meta");
                let save_meta = title_dir.join("meta");
                let name = meta_xml_name(&installed.join("meta.xml"))
                    .or_else(|| meta_xml_name(&save_meta.join("meta.xml")))
                    .or_else(|| title_txt_name(&installed.join("title.txt")))
                    .or_else(|| title_txt_name(&save_meta.join("title.txt")))
                    .or_else(|| {
                        cached
                            .iter()
                            .find(|(cached_id, _)| *cached_id == full_id)
                            .map(|(_, name)| name.clone())
                    })
                    .unwrap_or_else(|| id.clone());
                games.push(EmulatorGame {
                    emulator: "cemu",
                    title_id: id,
                    game_name: name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder: first.clone(),
                    extra_folders: rest.to_vec(),
                });
            }
        }
        games
    }
}

impl EmulatorAdapter for Cemu {
    fn key(&self) -> &'static str {
        "cemu"
    }

    fn display_name(&self) -> &'static str {
        "Cemu"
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

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn write(path: &Path, text: &str) -> PathBuf {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
        path.to_path_buf()
    }

    fn save(mlc: &Path, id: &str, account: &str) -> PathBuf {
        let dir = mlc
            .join("usr/save/00050000")
            .join(id)
            .join("user")
            .join(account);
        write(&dir.join("game.sav"), id);
        dir
    }

    #[test]
    fn every_account_and_common_in_one_profile() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let mlc = tmp.path().join("appdata/Cemu/mlc01");
        let first = save(&mlc, "101c9500", "80000001");
        let second = save(&mlc, "101c9500", "80000002");
        let common = save(&mlc, "101c9500", "common");
        write(
            &mlc.join("usr/title/00050000/101c9500/meta/meta.xml"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<menu type=\"complex\" access=\"777\">\n\
             <longname_en type=\"string\" length=\"512\">The Legend of Zelda\nBreath of the Wild</longname_en>\n</menu>\n",
        );
        let games = CEMU.find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "The Legend of Zelda Breath of the Wild");
        assert_eq!(games[0].title_id, "101c9500");
        assert_eq!(games[0].save_folder, first);
        assert_eq!(games[0].extra_folders, [second, common]);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn custom_mlc_and_title_cache() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let mlc = tmp.path().join("E/Wii U/mlc01");
        let moved = save(&mlc, "10145d00", "80000001");
        write(
            &tmp.path().join("appdata/Cemu/settings.xml"),
            &format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n    <logflag>0</logflag>\n    <mlc_path>{}</mlc_path>\n</content>\n",
                mlc.display()
            ),
        );
        write(
            &tmp.path().join("appdata/Cemu/title_list_cache.xml"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<title_list>\n    <title titleId=\"0005000010145d00\" version=\"0\">\n        <name>Super Mario 3D World</name>\n    </title>\n</title_list>\n",
        );
        // The default storage folder has an older copy of the same game.
        save(
            &tmp.path().join("appdata/Cemu/mlc01"),
            "10145d00",
            "80000001",
        );
        let games = CEMU.find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "Super Mario 3D World");
        assert_eq!(games[0].save_folder, moved);
    }

    #[test]
    fn portable_folder_first() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe_dir = tmp.path().join("emus/cemu");
        let portable = save(&exe_dir.join("portable/mlc01"), "10143500", "80000001");
        save(
            &tmp.path().join("appdata/Cemu/mlc01"),
            "10143500",
            "80000001",
        );
        let games = CEMU.find_games(Some(&exe_dir), &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, portable);
        assert_eq!(games[0].game_name, "10143500");
    }

    #[test]
    fn linux_xdg_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let mlc = tmp.path().join("games/mlc");
        let moved = save(&mlc, "1010ec00", "80000001");
        write(
            &home.join(".config/Cemu/settings.xml"),
            &format!("<content><mlc_path>{}</mlc_path></content>", mlc.display()),
        );
        let games = CEMU.find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, moved);
    }
}
