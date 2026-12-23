//! PPSSPP (PSP).
//!
//! Where PPSSPP keeps its memory stick (`Core/System.cpp`,
//! `InitSysDirectories`, and the SDL/Qt builds):
//! - Windows: when `installed.txt` sits next to the executable, the folder
//!   written on its first line (Settings, "Memory Stick folder"), or
//!   `Documents\PPSSPP` when the file is empty; without `installed.txt`,
//!   `memstick` next to the executable (portable);
//! - Linux: `$XDG_CONFIG_HOME/ppsspp` (default `~/.config/ppsspp`), Flatpak
//!   `~/.var/app/org.ppsspp.PPSSPP/config/ppsspp`;
//! - macOS: `~/Library/Application Support/PPSSPP` or `~/.config/ppsspp`.
//!
//! PPSSPP uses one memory stick, but a portable and an installed copy may
//! both be there: every stick is listed, a game found in two sticks only
//! from the first (the one PPSSPP itself would use). Each save is a folder named after the
//! game id plus a save name (`ULUS10041DATA00`, `ULUS10041PROFILE00`); the
//! folders of one game form one entry (3.x grouping), named by the `TITLE`
//! of their `PARAM.SFO`, else the game id.

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{notes, places, saves, sfo};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The PPSSPP adapter of the registry.
pub struct Ppsspp;

pub static PPSSPP: Ppsspp = Ppsspp;

/// Flathub id of PPSSPP.
const FLATPAK_ID: &str = "org.ppsspp.PPSSPP";
/// The save folder inside a memory stick.
const SAVEDATA: &str = "PSP/SAVEDATA";

impl Ppsspp {
    /// The memory stick folders PPSSPP may use, in its own order.
    fn memsticks(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let home = places::home(ctx);
        let mut out = Vec::new();
        if let Some(dir) = exe_dir {
            if ctx.os == Os::Windows
                && let Some(chosen) = installed_txt(&dir.join("installed.txt"), ctx)
            {
                out.push(chosen);
            }
            out.push(dir.join("memstick"));
        }
        match ctx.os {
            Os::Windows => {
                out.extend(home.map(|h| h.join("Documents").join("PPSSPP")));
            }
            Os::Linux => {
                out.extend(places::xdg_config_home(ctx).map(|p| p.join("ppsspp")));
                out.extend(home.map(|h| {
                    h.join(".var")
                        .join("app")
                        .join(FLATPAK_ID)
                        .join("config")
                        .join("ppsspp")
                }));
            }
            Os::MacOs => {
                if let Some(home) = home {
                    out.push(
                        home.join("Library")
                            .join("Application Support")
                            .join("PPSSPP"),
                    );
                    out.push(home.join(".config").join("ppsspp"));
                }
            }
        }
        out
    }

    /// The games found for PPSSPP: every memory stick, in PPSSPP's order;
    /// a game id found twice is listed from the first stick only.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let sticks = places::existing(
            Self::memsticks(exe_dir, ctx)
                .iter()
                .map(|stick| places::join_rel(stick, SAVEDATA)),
        );
        let mut games: Vec<EmulatorGame> = Vec::new();
        for savedata in sticks {
            for (title_id, folders) in saves::folders_by_title_id(&savedata) {
                if games.iter().any(|g| g.title_id == title_id) {
                    notes::left_out(&savedata.join(&title_id), notes::ALREADY_FOUND);
                    continue;
                }
                let game_name =
                    sfo::first_title(&folders, "PARAM.SFO").unwrap_or_else(|| title_id.clone());
                let mut folders = folders.into_iter();
                let save_folder = folders.next().unwrap_or_default();
                games.push(EmulatorGame {
                    emulator: PPSSPP.key(),
                    title_id,
                    game_name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder,
                    extra_folders: folders.collect(),
                });
            }
        }
        games
    }
}

/// The memory stick chosen by `installed.txt` (Windows): the folder on its
/// first line, or `Documents\PPSSPP` when that line is no folder: empty, or
/// the notice of the file PPSSPP comes with (`notinstalled.txt`: "This gets
/// renamed to ..."). `None` when the file does not exist (portable install). PPSSPP reads the first line
/// as UTF-8, skipping a BOM.
fn installed_txt(path: &Path, ctx: &EmuContext) -> Option<PathBuf> {
    let bytes = std::fs::read(path).ok()?;
    notes::settings(path);
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    text.lines()
        .next()
        .and_then(|line| places::path_from_config(ctx, line.trim()))
        .or_else(|| places::home(ctx).map(|h| h.join("Documents").join("PPSSPP")))
}

impl EmulatorAdapter for Ppsspp {
    fn key(&self) -> &'static str {
        "ppsspp"
    }

    fn display_name(&self) -> &'static str {
        "PPSSPP"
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

    fn save(dir: &Path, title: Option<&str>) -> PathBuf {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join("DATA.BIN"), b"x").expect("write");
        if let Some(title) = title {
            fs::write(dir.join("PARAM.SFO"), sfo::build(&[("TITLE", title)])).expect("write");
        }
        dir.to_path_buf()
    }

    #[test]
    fn portable_folders_of_one_game_are_one_entry() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let sd = tmp.path().join("ppsspp/memstick/PSP/SAVEDATA");
        let data = save(&sd.join("ULUS10041DATA00"), None);
        let profile = save(&sd.join("ULUS10041PROFILE00"), Some("Fixture Racer"));
        let other = save(&sd.join("NPUH10117SLOT0"), None);
        save(
            &tmp.path()
                .join("home/Documents/PPSSPP/PSP/SAVEDATA/ULES00001DATA00"),
            None,
        );
        save(
            &tmp.path()
                .join("home/Documents/PPSSPP/PSP/SAVEDATA/ULUS10041DATA00"),
            None,
        );
        let games = Ppsspp::find_games(Some(&tmp.path().join("ppsspp")), &windows(tmp.path()));
        assert_eq!(games.len(), 3);
        assert_eq!(games[2].title_id, "ULES00001");
        assert_eq!(games[0].display_name(), "NPUH10117");
        assert_eq!(games[0].save_folder, other);
        assert_eq!(games[1].display_name(), "Fixture Racer");
        assert_eq!(games[1].id(), "ULUS10041");
        assert_eq!(games[1].folders().collect::<Vec<_>>(), [&data, &profile]);
        let ss_model::EmulatorSave::Plain { paths, .. } = games[1].to_save() else {
            panic!("plain save");
        };
        assert_eq!(paths, [data, profile]);
    }

    /// `installed.txt` with the notice it comes with: PPSSPP writes in
    /// Documents, an old `memstick` next to it must not win.
    #[test]
    fn installed_txt_without_a_folder_means_documents() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("ppsspp");
        save(&exe.join("memstick/PSP/SAVEDATA/ULUS10041DATA00"), None);
        let docs = save(
            &tmp.path()
                .join("home/Documents/PPSSPP/PSP/SAVEDATA/ULUS10041DATA00"),
            None,
        );
        let notice = "This gets renamed to \"installed.txt\" in the installer.\r\nMore.";
        fs::write(exe.join("installed.txt"), notice).expect("write");
        let games = Ppsspp::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, docs);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn installed_txt_chooses_the_memory_stick() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("ppsspp");
        save(&exe.join("memstick/PSP/SAVEDATA/ULUS10041DATA00"), None);
        let docs = save(
            &tmp.path()
                .join("home/Documents/PPSSPP/PSP/SAVEDATA/ULES00001DATA00"),
            None,
        );
        let custom = save(
            &tmp.path().join("E/Mattèo PSP/PSP/SAVEDATA/ULJM05001DATA00"),
            None,
        );
        let ctx = windows(tmp.path());

        fs::write(exe.join("installed.txt"), b"").expect("write");
        let games = Ppsspp::find_games(Some(&exe), &ctx);
        assert_eq!(games[0].save_folder, docs);
        assert_eq!(games.len(), 2);

        let line = format!("\u{feff}{}\r\n", tmp.path().join("E/Mattèo PSP").display());
        fs::write(exe.join("installed.txt"), line).expect("write");
        assert_eq!(Ppsspp::find_games(Some(&exe), &ctx)[0].save_folder, custom);
    }

    #[test]
    fn linux_flatpak() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let sd = home.join(".var/app/org.ppsspp.PPSSPP/config/ppsspp/PSP/SAVEDATA");
        let folder = save(&sd.join("ULUS10041DATA00"), Some("Fixture"));
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = Ppsspp::find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, folder);
    }
}
