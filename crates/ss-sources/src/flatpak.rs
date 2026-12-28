//! SaveState inside a Flatpak. The sandbox changes what a program sees of
//! the computer; this module gives back the values of the real one.
//!
//! - `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, ... name private folders in
//!   `~/.var/app/<id>/`. The games, the emulators, the desktop and the
//!   start with the system use the user's own folders, so the searches must
//!   not follow them. Flatpak keeps the user's value, when there was one,
//!   in `HOST_XDG_DATA_HOME`, ...
//! - The program is `/app/bin/SaveState`, a path that exists only inside.
//!   Outside, SaveState is started by the small script Flatpak makes for
//!   every program: `<installation>/exports/bin/<id>`.
//!
//! The configuration of SaveState itself stays in the private folder (see
//! `ss_store::Env`), as Flatpak programs do.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Flatpak writes it in every sandbox.
const INFO_FILE: &str = "/.flatpak-info";

/// The variables Flatpak points to the private folders.
pub(crate) const PRIVATE_FOLDERS: &[&str] = &[
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
];

/// This program runs inside a Flatpak.
pub fn is_inside() -> bool {
    cfg!(target_os = "linux") && Path::new(INFO_FILE).exists()
}

/// An environment variable as the user's session has it.
pub fn host_var(name: &str) -> Option<OsString> {
    host_var_of(name, is_inside(), &|name| std::env::var_os(name))
}

fn host_var_of(
    name: &str,
    inside: bool,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Option<OsString> {
    if inside && PRIVATE_FOLDERS.contains(&name) {
        var(&format!("HOST_{name}"))
    } else {
        var(name)
    }
}

/// The script that starts SaveState from outside; `None` when this is not a
/// Flatpak.
pub fn launcher() -> Option<PathBuf> {
    if !is_inside() {
        return None;
    }
    launcher_of(&std::fs::read_to_string(INFO_FILE).ok()?)
}

/// `app-path` is `<installation>/app/<id>/<arch>/<branch>/<commit>/files`.
fn launcher_of(info: &str) -> Option<PathBuf> {
    let value = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    };
    let id = value("name")?;
    let (installation, _) = value("app-path")?.split_once(&format!("/app/{id}/"))?;
    Some(Path::new(installation).join("exports/bin").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_private_folders_are_not_the_ones_of_the_user() {
        let var = |name: &str| match name {
            "XDG_DATA_HOME" => Some("/home/me/.var/app/x/data".into()),
            "XDG_CONFIG_HOME" => Some("/home/me/.var/app/x/config".into()),
            "HOST_XDG_CONFIG_HOME" => Some("/data/config".into()),
            "HOME" => Some("/home/me".into()),
            _ => None,
        };
        let host = |name| host_var_of(name, true, &var);
        assert_eq!(host("XDG_CONFIG_HOME"), Some("/data/config".into()));
        // Not set by the user: the default folder is used.
        assert_eq!(host("XDG_DATA_HOME"), None);
        assert_eq!(host("HOME"), Some("/home/me".into()));
        assert_eq!(
            host_var_of("XDG_DATA_HOME", false, &var),
            Some("/home/me/.var/app/x/data".into())
        );
    }

    #[test]
    fn the_launcher_is_in_the_installation() {
        let info = |app_path: &str| {
            format!(
                "[Application]\nname=io.github.x.App\nruntime=runtime/org.gnome.Platform/x86_64/51\n\n\
                 [Instance]\ninstance-id=1\napp-path={app_path}\n"
            )
        };
        assert_eq!(
            launcher_of(&info(
                "/var/lib/flatpak/app/io.github.x.App/x86_64/stable/0a1b/files"
            )),
            Some("/var/lib/flatpak/exports/bin/io.github.x.App".into())
        );
        // Installed only for this user.
        assert_eq!(
            launcher_of(&info(
                "/home/me/.local/share/flatpak/app/io.github.x.App/x86_64/stable/0a1b/files"
            )),
            Some("/home/me/.local/share/flatpak/exports/bin/io.github.x.App".into())
        );
        assert_eq!(launcher_of(&info("/somewhere/else")), None);
        assert_eq!(launcher_of(""), None);
    }
}
