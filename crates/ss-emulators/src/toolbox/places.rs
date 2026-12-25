//! Where emulators keep their data.
//!
//! Every emulator stores its data either next to its executable (portable
//! install) or in the standard per-user folder of the system:
//! - Windows: `%APPDATA%\<name>` (roaming) or `%LOCALAPPDATA%\<name>`;
//! - Linux: `$XDG_DATA_HOME/<name>` (default `~/.local/share`) and
//!   `$XDG_CONFIG_HOME/<name>` (default `~/.config`); Flatpak builds use
//!   `~/.var/app/<app id>/data/<name>` and `.../config/<name>`;
//! - macOS: `~/Library/Application Support/<name>`.
//!
//! The functions return candidates in priority order; [`existing`] keeps the
//! ones that are folders on disk, each real folder once.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use super::{notes, win_registry};
use crate::EmuContext;

/// The user's home folder (Python `os.path.expanduser("~")`): `USERPROFILE`
/// on Windows, `HOME` elsewhere.
pub fn home(ctx: &EmuContext) -> Option<PathBuf> {
    let var = match ctx.os {
        Os::Windows => "USERPROFILE",
        Os::Linux | Os::MacOs => "HOME",
    };
    ctx.environ.get_non_empty(var).map(PathBuf::from)
}

/// An XDG base folder: the variable when it is an absolute path (the XDG
/// rule: relative values are ignored), else `~/<default>`.
fn xdg(ctx: &EmuContext, var: &str, default: &[&str]) -> Option<PathBuf> {
    if let Some(value) = ctx.environ.get_non_empty(var)
        && (Path::new(value).is_absolute() || value.starts_with('/'))
    {
        return Some(PathBuf::from(value));
    }
    let mut path = home(ctx)?;
    path.extend(default);
    Some(path)
}

/// `$XDG_DATA_HOME` (default `~/.local/share`).
pub fn xdg_data_home(ctx: &EmuContext) -> Option<PathBuf> {
    xdg(ctx, "XDG_DATA_HOME", &[".local", "share"])
}

/// `$XDG_CONFIG_HOME` (default `~/.config`).
pub fn xdg_config_home(ctx: &EmuContext) -> Option<PathBuf> {
    xdg(ctx, "XDG_CONFIG_HOME", &[".config"])
}

/// The standard data folders of an emulator that names its folder `name`,
/// for the system of `ctx`, best first. `flatpak_id` is the Flatpak app id
/// of the emulator, when it has one.
///
/// On Linux the data folder comes first, then the config folder: most Qt
/// emulators keep saves under data and settings under config, but some
/// builds (and old 3.x layouts) keep everything under config.
pub fn standard_data_dirs(ctx: &EmuContext, name: &str, flatpak_id: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    match ctx.os {
        Os::Windows => {
            if let Some(appdata) = ctx.environ.get_non_empty("APPDATA") {
                out.push(Path::new(appdata).join(name));
            }
        }
        Os::Linux => {
            out.extend(xdg_data_home(ctx).map(|p| p.join(name)));
            out.extend(xdg_config_home(ctx).map(|p| p.join(name)));
            if let (Some(id), Some(home)) = (flatpak_id, home(ctx)) {
                let app = home.join(".var").join("app").join(id);
                out.push(app.join("data").join(name));
                out.push(app.join("config").join(name));
            }
        }
        Os::MacOs => {
            if let Some(home) = home(ctx) {
                out.push(home.join("Library").join("Application Support").join(name));
            }
        }
    }
    out
}

/// Joins a relative path written with `/` (`"user"`, `"Release/user"`) to
/// `base`; `"."` is `base` itself.
pub fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    path.extend(
        rel.split('/')
            .filter(|part| !part.is_empty() && *part != "."),
    );
    path
}

/// The key used to see that two paths are the same folder: the canonical
/// path when it exists (links resolved; case folded on Windows, where
/// names are case-insensitive), else the path as given.
pub fn same_folder_key(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) {
        PathBuf::from(canonical.to_string_lossy().to_lowercase())
    } else {
        canonical
    }
}

/// The candidates that are folders on disk, each real folder once, in the
/// given order.
pub fn existing(candidates: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter(|path| notes::is_dir(path) && seen.insert(same_folder_key(path)))
        .collect()
}

/// A folder path read from an emulator's config file, made usable here:
/// `~` expanded, `/` turned into the system separator on Windows, trailing
/// separators removed. `None` when the value is empty or not absolute
/// (emulators always write absolute paths; a relative one would be
/// relative to an unknown folder).
pub fn path_from_config(ctx: &EmuContext, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let expanded = match value.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') => {
            let mut path = home(ctx)?.to_string_lossy().into_owned();
            path.push_str(rest);
            path
        }
        _ => value.to_owned(),
    };
    let mut text = match ctx.os {
        Os::Windows => expanded.replace('/', "\\"),
        Os::Linux | Os::MacOs => expanded,
    };
    while text.len() > 1 && (text.ends_with('/') || text.ends_with('\\')) && !text.ends_with(":\\")
    {
        text.pop();
    }
    let absolute = match ctx.os {
        Os::Windows => {
            let bytes = text.as_bytes();
            text.starts_with("\\\\")
                || (bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && bytes[2] == b'\\')
        }
        // A host path is accepted too (Linux rules run on Windows in the
        // parity tests).
        Os::Linux | Os::MacOs => text.starts_with('/') || Path::new(&text).is_absolute(),
    };
    let path = absolute.then(|| PathBuf::from(text))?;
    // Two values come from the Windows registry, not from a settings file.
    if ![
        win_registry::DOCUMENTS,
        win_registry::DOLPHIN_USER_CONFIG_PATH,
    ]
    .iter()
    .any(|key| ctx.environ.get(key).is_some_and(|known| known == value))
    {
        notes::named_in_settings(&path);
    }
    Some(path)
}

/// The variable of the context that lists the drives of a Windows system,
/// separated by `;` (`C:\;D:\`). Filled by
/// [`EmuContext::from_process`](crate::EmuContext::from_process) only for
/// the real user folders (see [`super::win_registry::read_into`]); tests and
/// parity worlds give their own folders as drives, so the real disks are
/// never looked at by them.
pub const DRIVES_VAR: &str = "system:drives";

/// The drive roots of a Windows system (3.x: every letter `C:` to `Z:`
/// that exists), from [`DRIVES_VAR`]. Empty elsewhere and when unknown.
pub fn windows_drives(ctx: &EmuContext) -> Vec<PathBuf> {
    if ctx.os != Os::Windows {
        return Vec::new();
    }
    ctx.environ
        .get_non_empty(DRIVES_VAR)
        .map_or_else(Vec::new, |list| {
            list.split(';')
                .filter(|d| !d.is_empty())
                .map(PathBuf::from)
                .collect()
        })
}

#[cfg(test)]
mod tests {
    use ss_sources::py::Environ;

    use super::*;

    fn ctx(os: Os, pairs: &[(&str, &str)]) -> EmuContext {
        EmuContext {
            os,
            environ: Environ::from_pairs(pairs.iter().copied()),
        }
    }

    #[test]
    fn linux_defaults_follow_xdg() {
        let c = ctx(Os::Linux, &[("HOME", "/home/u")]);
        let dirs = standard_data_dirs(&c, "yuzu", Some("org.yuzu_emu.yuzu"));
        let shown: Vec<_> = dirs
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(
            shown,
            [
                "/home/u/.local/share/yuzu",
                "/home/u/.config/yuzu",
                "/home/u/.var/app/org.yuzu_emu.yuzu/data/yuzu",
                "/home/u/.var/app/org.yuzu_emu.yuzu/config/yuzu",
            ]
        );
    }

    #[test]
    fn linux_xdg_variables_are_used_when_absolute() {
        let c = ctx(
            Os::Linux,
            &[
                ("HOME", "/home/u"),
                ("XDG_DATA_HOME", "/data"),
                ("XDG_CONFIG_HOME", "rel"),
            ],
        );
        let dirs = standard_data_dirs(&c, "eden", None);
        let shown: Vec<_> = dirs
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(shown, ["/data/eden", "/home/u/.config/eden"]);
    }

    #[test]
    fn windows_uses_roaming_appdata() {
        let c = ctx(Os::Windows, &[("APPDATA", r"C:\Users\u\AppData\Roaming")]);
        let dirs = standard_data_dirs(&c, "citron", None);
        assert_eq!(
            dirs,
            [Path::new(r"C:\Users\u\AppData\Roaming").join("citron")]
        );
        assert_eq!(
            standard_data_dirs(&ctx(Os::Windows, &[]), "citron", None),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn config_paths_are_cleaned() {
        let w = ctx(Os::Windows, &[("USERPROFILE", r"C:\Users\u")]);
        assert_eq!(
            path_from_config(&w, "D:/Switch/nand/"),
            Some(PathBuf::from(r"D:\Switch\nand"))
        );
        assert_eq!(
            path_from_config(&w, r"\\nas\switch\nand"),
            Some(PathBuf::from(r"\\nas\switch\nand"))
        );
        assert_eq!(path_from_config(&w, "nand"), None);
        assert_eq!(path_from_config(&w, ""), None);
        let l = ctx(Os::Linux, &[("HOME", "/home/u")]);
        assert_eq!(
            path_from_config(&l, "~/Switch/nand/").map(|p| p.to_string_lossy().replace('\\', "/")),
            Some("/home/u/Switch/nand".to_owned())
        );
    }
}
