//! `Vita3K` (PS Vita).
//!
//! Where `Vita3K` keeps the Vita file system (`vita3k/app/src/app_init.cpp`,
//! `init_paths`):
//! - portable: `portable/fs` next to the executable when `portable`
//!   exists (settings in `portable/config.yml`);
//! - Windows: `%APPDATA%\Vita3K\Vita3K` (`SDL_GetPrefPath`), settings in
//!   `config.yml` next to the executable;
//! - Linux: `$XDG_DATA_HOME/Vita3K/Vita3K` (default
//!   `~/.local/share/Vita3K/Vita3K`, Flatpak
//!   `~/.var/app/org.vita3k.Vita3K/data/Vita3K/Vita3K`), settings in
//!   `$XDG_CONFIG_HOME/Vita3K/config.yml`;
//! - macOS: `~/Library/Application Support/Vita3K/Vita3K` (or its `fs`).
//!
//! The folder can be moved in the settings (`config.yml`, `pref-path`).
//! 3.x also looked in `ux0` and `Vita3K/Vita3K/ux0` next to the executable,
//! `%LOCALAPPDATA%\Vita3K\Vita3K` and `~/.config/Vita3K/Vita3K`; those are
//! kept, after the real ones.
//!
//! `Vita3K` uses one file system, but old ones may still hold saves: every
//! one with `ux0/user/00/savedata` is listed, a title id found twice only
//! from the first (the one `Vita3K` itself would use). One game per `<title id>` folder;
//! the name is the `TITLE` (else `STITLE`) of the installed game
//! (`ux0/app/<id>/sce_sys/param.sfo`), else of the save's own
//! `sce_sys/param.sfo`, else `Game (<id>)` (as in 3.x).

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves, sfo, yaml};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The `Vita3K` adapter of the registry.
pub struct Vita3k;

pub static VITA3K: Vita3k = Vita3k;

/// Flathub id of `Vita3K`.
const FLATPAK_ID: &str = "org.vita3k.Vita3K";
/// `SDL_GetPrefPath("Vita3K", "Vita3K")`: organization and app folders.
const PREF: &str = "Vita3K/Vita3K";
/// The saves inside a Vita file system.
const SAVEDATA: &str = "ux0/user/00/savedata";
/// The keys holding the game name, best first.
const TITLE_KEYS: [&str; 2] = ["TITLE", "STITLE"];

impl Vita3k {
    /// The settings files `Vita3K` may read, in its order.
    fn config_files(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(dir) = exe_dir {
            out.push(dir.join("portable").join("config.yml"));
            out.push(dir.join("config.yml"));
        }
        match ctx.os {
            Os::Windows => {}
            Os::Linux => {
                out.extend(
                    places::xdg_config_home(ctx).map(|p| p.join("Vita3K").join("config.yml")),
                );
            }
            Os::MacOs => {
                out.extend(pref_dirs(ctx).into_iter().map(|p| p.join("config.yml")));
            }
        }
        out
    }

    /// The Vita file systems `Vita3K` may use, best first.
    fn file_systems(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Self::config_files(exe_dir, ctx)
            .iter()
            .filter_map(|file| {
                let text = std::fs::read_to_string(file).ok()?;
                notes::settings(file);
                Some(text)
            })
            .filter_map(|text| yaml::top_level_string(&text, "pref-path"))
            .filter_map(|value| places::path_from_config(ctx, &value))
            .collect();
        if let Some(dir) = exe_dir {
            out.push(dir.join("portable").join("fs"));
        }
        let standard = pref_dirs(ctx);
        if ctx.os == Os::MacOs {
            out.extend(standard.iter().map(|p| p.join("fs")));
        }
        out.extend(standard);
        // Kept from 3.x.
        if let Some(dir) = exe_dir {
            out.push(dir.to_path_buf());
            out.push(places::join_rel(dir, PREF));
        }
        if ctx.os == Os::Windows
            && let Some(local) = ctx.environ.get_non_empty("LOCALAPPDATA")
        {
            out.push(places::join_rel(Path::new(local), PREF));
        }
        out
    }

    /// The games found for `Vita3K`: every file system with saves, in
    /// `Vita3K`'s order; a title id found twice is listed from the first.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let roots = places::existing(
            Self::file_systems(exe_dir, ctx)
                .into_iter()
                .filter(|root| notes::is_dir(&places::join_rel(root, SAVEDATA))),
        );
        let mut games: Vec<EmulatorGame> = Vec::new();
        for fs_root in roots {
            let apps = places::join_rel(&fs_root, "ux0/app");
            for (title_id, save_folder) in saves::subdirs(&places::join_rel(&fs_root, SAVEDATA)) {
                if !is_vita_title_id(&title_id) {
                    notes::left_out(&save_folder, notes::NOT_A_GAME_ID);
                    continue;
                }
                if games.iter().any(|g| g.title_id == title_id) {
                    notes::left_out(&save_folder, notes::ALREADY_FOUND);
                    continue;
                }
                let game_name = [apps.join(&title_id), save_folder.clone()]
                    .iter()
                    .filter_map(|dir| sfo::Sfo::read(&dir.join("sce_sys").join("param.sfo")))
                    .find_map(|param| param.title(&TITLE_KEYS))
                    .unwrap_or_else(|| names::fallback_name(&title_id));
                games.push(EmulatorGame {
                    emulator: VITA3K.key(),
                    title_id,
                    game_name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder,
                    extra_folders: Vec::new(),
                });
            }
        }
        games
    }
}

/// The standard `SDL_GetPrefPath` folders (`<data>/Vita3K/Vita3K`).
fn pref_dirs(ctx: &EmuContext) -> Vec<PathBuf> {
    places::standard_data_dirs(ctx, "Vita3K", Some(FLATPAK_ID))
        .into_iter()
        .map(|dir| dir.join("Vita3K"))
        .collect()
}

/// A Vita title id: nine upper-case letters or digits (`PCSB00001`,
/// homebrew `VITASHELL`).
fn is_vita_title_id(name: &str) -> bool {
    name.len() == 9
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

impl EmulatorAdapter for Vita3k {
    fn key(&self) -> &'static str {
        "vita3k"
    }

    fn display_name(&self) -> &'static str {
        "Vita3K"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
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

    fn save(fs_root: &Path, id: &str) -> PathBuf {
        let dir = fs_root.join("ux0/user/00/savedata").join(id);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("data.bin"), b"x").expect("write");
        dir
    }

    fn param(dir: &Path, values: &[(&str, &str)]) {
        fs::create_dir_all(dir.join("sce_sys")).expect("mkdir");
        fs::write(dir.join("sce_sys/param.sfo"), sfo::build(values)).expect("write");
    }

    #[test]
    fn appdata_with_names_from_the_installed_game() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fs_root = tmp.path().join("appdata/Vita3K/Vita3K");
        save(&fs_root, "PCSB00001");
        let named_by_save = save(&fs_root, "PCSE00002");
        save(&fs_root, "VITASHELL");
        save(&fs_root, "notes");
        param(
            &fs_root.join("ux0/app/PCSB00001"),
            &[("STITLE", "Short"), ("TITLE", "Fixture\nVita")],
        );
        param(&named_by_save, &[("STITLE", "Only short")]);
        let games = Vita3k::find_games(None, &windows(tmp.path()));
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(names, ["Fixture Vita", "Only short", "Game (VITASHELL)"]);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn portable_and_moved_in_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("vita3k");
        let portable = save(&exe.join("portable/fs"), "PCSB00001");
        save(&tmp.path().join("appdata/Vita3K/Vita3K"), "PCSE00002");
        let ctx = windows(tmp.path());
        let games = Vita3k::find_games(Some(&exe), &ctx);
        assert_eq!(games[0].save_folder, portable);
        assert_eq!(games.len(), 2);

        let moved = tmp.path().join("E/Mattèo Vita");
        let folder = save(&moved, "PCSA00003");
        let value = moved.to_string_lossy().replace('\\', "/");
        fs::write(
            exe.join("portable/config.yml"),
            format!("pref-path: {value}/\n"),
        )
        .expect("write");
        assert_eq!(Vita3k::find_games(Some(&exe), &ctx)[0].save_folder, folder);
    }

    #[test]
    fn linux_moved_in_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        save(&home.join(".local/share/Vita3K/Vita3K"), "PCSE00002");
        let moved = tmp.path().join("MattÃ¨o Vita");
        let folder = save(&moved, "PCSA00003");
        let config = home.join(".config/Vita3K");
        fs::create_dir_all(&config).expect("mkdir");
        let value = moved.to_string_lossy().replace('\\', "/");
        fs::write(config.join("config.yml"), format!("pref-path: {value}/\n")).expect("write");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = Vita3k::find_games(None, &ctx);
        assert_eq!(games[0].save_folder, folder);
        assert_eq!(games.len(), 2);
    }

    #[test]
    fn linux_xdg_data() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        save(&home.join(".local/share/Vita3K/Vita3K"), "PCSB00001");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        assert_eq!(Vita3k::find_games(None, &ctx).len(), 1);
    }
}
