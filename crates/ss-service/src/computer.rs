//! Where the searches look: the Steam folder, the environment variables
//! (`APPDATA`, `HOME`, ...: Minecraft, launchers, emulators, save folders)
//! and the Steam store.
//!
//! Normally that is the real computer. A sandbox can bring a pretended one,
//! so Steam games, Minecraft worlds and launcher libraries can be tried
//! without reading anything real: when the sandbox holds a folder `pc/`,
//! every search looks only there, and the registry is not read.
//!
//! ```text
//! <sandbox>/pc/Steam                   the Steam folder
//! <sandbox>/pc/Users/Player            USERPROFILE and HOME
//! <sandbox>/pc/Users/Player/AppData    APPDATA (Roaming) and LOCALAPPDATA (Local)
//! <sandbox>/pc/Users/Public            PUBLIC
//! <sandbox>/pc/ProgramData             ProgramData
//! <sandbox>/steam-test.json            {"url": "http://127.0.0.1:<port>/..."}
//! <sandbox>/list-test.json             the same for the list of save folders
//! ```
//!
//! With `pc/` the real Steam store is never asked: only the local one of
//! `steam-test.json`, or none (the list of save folders: `list-test.json`). A sandbox without `pc/` (a copy of the real
//! configuration) reads the real computer, as before.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::{EmuContext, Emulators};
use ss_sources::py::{Environ, Os};
use ss_store::Env;

use crate::save_list::SaveListSource;
use crate::service::AppService;
use crate::steam::{SteamStore, steam_folder};

/// The pretended computer inside a sandbox.
pub const SANDBOX_COMPUTER_DIR: &str = "pc";
/// The address of a pretended Steam store, in the root of a sandbox.
pub const SANDBOX_STEAM_FILE_NAME: &str = "steam-test.json";
/// The address of a pretended list of save folders, in the same place.
pub const SANDBOX_LIST_FILE_NAME: &str = "list-test.json";

/// The folder where a sandbox pretends the program is installed: the
/// pointer of portable mode goes there.
pub const SANDBOX_PROGRAM_DIR: &str = "app";

/// The computer as the window sees it in a sandbox: `config_dir` is the
/// per-user folder and `<sandbox>/app` the folder of the program, so the
/// first launch, portable mode and their restarts work as on a real
/// computer without looking at it.
pub fn sandbox_env(root: &Path, config_dir: &Path) -> Env {
    let root = plain(root);
    Env {
        config_dir_arg: None,
        exe_dir: Some(root.join(SANDBOX_PROGRAM_DIR)),
        appimage: None,
        app_data_dir: Some(config_dir.to_path_buf()),
        default_backup_dir: root.join("backups"),
    }
}

impl AppService {
    /// `<sandbox>/pc`, when there is one.
    fn sandbox_computer(&self) -> Option<PathBuf> {
        let dir = plain(self.sandbox()?.root()).join(SANDBOX_COMPUTER_DIR);
        dir.is_dir().then_some(dir)
    }

    /// The Steam folder: the registry on Windows and the usual folders on
    /// Linux (read only), or `pc/Steam` of the sandbox. `None`: no Steam.
    pub fn steam_path(&self) -> Option<String> {
        match self.sandbox_computer() {
            Some(computer) => {
                let steam = computer.join("Steam");
                steam.is_dir().then(|| steam.display().to_string())
            }
            None => steam_folder(),
        }
    }

    /// The environment variables the searches use.
    pub(crate) fn environ(&self) -> Environ {
        self.sandbox_computer()
            .map_or_else(Environ::from_process, |computer| pretended(&computer))
    }

    /// The emulator rules, on the same computer.
    pub(crate) fn emulators(&self) -> Emulators {
        match self.sandbox_computer() {
            Some(computer) => Emulators::new(EmuContext {
                os: Os::HOST,
                environ: pretended(&computer),
            }),
            None => Emulators::from_process(),
        }
    }

    /// The Steam store to ask, `None` when it must not be asked.
    pub fn steam_store(&self) -> Option<SteamStore> {
        if self.sandbox_computer().is_none() {
            return Some(SteamStore::steam());
        }
        self.sandbox_url(SANDBOX_STEAM_FILE_NAME)
            .map(|url| SteamStore::at(&url))
    }

    /// Where the list of save folders is downloaded from, `None` when it
    /// must not be.
    pub fn save_list_source(&self) -> Option<SaveListSource> {
        if self.sandbox_computer().is_none() {
            return Some(SaveListSource::ludusavi());
        }
        self.sandbox_url(SANDBOX_LIST_FILE_NAME)
            .map(|url| SaveListSource::at(&url))
    }

    /// The address in a file of the sandbox: only one on this computer.
    fn sandbox_url(&self, file: &str) -> Option<String> {
        let file = self.sandbox()?.root().join(file);
        let value: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        let url = value.get("url")?.as_str()?;
        url.starts_with("http://127.0.0.1:").then(|| url.to_owned())
    }
}

/// The variables of the pretended computer, and no others.
fn pretended(computer: &Path) -> Environ {
    let user = computer.join("Users").join("Player");
    let data = user.join("AppData");
    let folders = [
        ("USERPROFILE", user.clone()),
        ("HOME", user),
        ("APPDATA", data.join("Roaming")),
        ("LOCALAPPDATA", data.join("Local")),
        ("PUBLIC", computer.join("Users").join("Public")),
        ("ProgramData", computer.join("ProgramData")),
    ];
    let mut environ = Environ::from_pairs([]);
    for (name, folder) in folders {
        environ.set(name, &folder.display().to_string());
    }
    environ
}

/// `\\?\D:\x` as `D:\x`: a resolved Windows path has the prefix, and the
/// searches compare and show paths without it.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_windows_paths_lose_their_prefix() {
        assert_eq!(plain(Path::new(r"\\?\D:\box")), Path::new(r"D:\box"));
        assert_eq!(
            plain(Path::new(r"\\?\UNC\server\x")),
            Path::new(r"\\?\UNC\server\x")
        );
        assert_eq!(plain(Path::new("/home/box")), Path::new("/home/box"));
    }
}
