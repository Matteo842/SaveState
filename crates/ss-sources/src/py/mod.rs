//! Small parts of the Python standard library, rewritten so that the Rust
//! code reaches the same answers as the 3.x code that called them.
//!
//! 3.x passes paths around as strings and builds them with `os.path`; the
//! strings it produces (install folders, targets) are what later code
//! compares and stores. To give the same strings, the Windows (`ntpath`) and
//! Linux (`posixpath`) rules are both here, as pure string functions, and
//! [`host`] picks the one of the running system.

pub mod ntpath;
pub mod posixpath;
pub mod text;
pub mod urlsplit;

use std::collections::BTreeMap;

use crate::flatpak;

/// The environment variables a function may read, passed in explicitly so
/// tests never depend on the real environment (`os.environ` in 3.x).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environ {
    vars: BTreeMap<String, String>,
    /// Windows variable names ignore case (`Path` and `PATH` are the same).
    ignore_case: bool,
}

impl Environ {
    /// The variables of this process. Names or values that are not valid
    /// UTF-8 are skipped. Inside a Flatpak the folders are the user's, not
    /// the private ones of the sandbox (see [`crate::flatpak`]).
    pub fn from_process() -> Self {
        let mut environ = Self {
            vars: BTreeMap::new(),
            ignore_case: cfg!(windows),
        };
        for (name, value) in std::env::vars_os() {
            if let (Some(name), Some(value)) = (name.to_str(), value.to_str()) {
                environ.set(name, value);
            }
        }
        if flatpak::is_inside() {
            for name in flatpak::PRIVATE_FOLDERS {
                environ.remove(name);
                if let Some(value) = flatpak::host_var(name)
                    && let Some(value) = value.to_str()
                {
                    environ.set(name, value);
                }
            }
        }
        environ
    }

    /// Variables given by hand, with the name rules of the running system.
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut environ = Self {
            vars: BTreeMap::new(),
            ignore_case: cfg!(windows),
        };
        for (name, value) in pairs {
            environ.set(name, value);
        }
        environ
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.vars.insert(self.key(name), value.to_owned());
    }

    pub fn remove(&mut self, name: &str) {
        let key = self.key(name);
        self.vars.remove(&key);
    }

    /// `os.environ.get(name)`.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(&self.key(name)).map(String::as_str)
    }

    /// `os.getenv(name)` used as a condition: set and not empty.
    pub fn get_non_empty(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|value| !value.is_empty())
    }

    fn key(&self, name: &str) -> String {
        if self.ignore_case {
            name.to_uppercase()
        } else {
            name.to_owned()
        }
    }
}

/// `genericpath._splitext`: the extension starts at the last dot of the
/// last path part, unless that part is only dots up to there (".lnk" has no
/// extension).
fn splitext_generic(p: &str, is_sep: impl Fn(char) -> bool) -> (&str, &str) {
    let sep_index = p.rfind(&is_sep);
    let Some(dot_index) = p.rfind('.') else {
        return (p, "");
    };
    let name_start = match sep_index {
        Some(sep) if sep >= dot_index => return (p, ""),
        Some(sep) => sep + p[sep..].chars().next().map_or(1, char::len_utf8),
        None => 0,
    };
    if p[name_start..dot_index].chars().all(|c| c == '.') {
        return (p, "");
    }
    p.split_at(dot_index)
}

/// The system whose path rules a function follows. The Linux rules can be
/// tested on Windows with forward-slash paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    MacOs,
}

impl Os {
    /// The running system.
    pub const HOST: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Linux
    };

    /// `os.path.join`.
    pub fn join(self, a: &str, parts: &[&str]) -> String {
        match self {
            Self::Windows => ntpath::join(a, parts),
            Self::Linux | Self::MacOs => posixpath::join(a, parts),
        }
    }

    /// `os.path.basename`.
    pub fn basename(self, p: &str) -> &str {
        match self {
            Self::Windows => ntpath::basename(p),
            Self::Linux | Self::MacOs => posixpath::basename(p),
        }
    }

    /// `os.path.splitext`.
    pub fn splitext(self, p: &str) -> (&str, &str) {
        match self {
            Self::Windows => ntpath::splitext(p),
            Self::Linux | Self::MacOs => posixpath::splitext(p),
        }
    }

    /// `os.path.isabs`.
    pub fn isabs(self, p: &str) -> bool {
        match self {
            Self::Windows => ntpath::isabs(p),
            Self::Linux | Self::MacOs => posixpath::isabs(p),
        }
    }

    /// `os.sep`.
    pub fn sep(self) -> char {
        match self {
            Self::Windows => '\\',
            Self::Linux | Self::MacOs => '/',
        }
    }

    /// `os.path.dirname`.
    pub fn dirname(self, p: &str) -> String {
        match self {
            Self::Windows => ntpath::dirname(p),
            Self::Linux | Self::MacOs => posixpath::dirname(p).to_owned(),
        }
    }

    /// `os.path.normpath`.
    pub fn normpath(self, p: &str) -> String {
        match self {
            Self::Windows => ntpath::normpath(p),
            Self::Linux | Self::MacOs => posixpath::normpath(p),
        }
    }

    /// `os.path.expanduser` on Linux and macOS (`HOME`); on Windows the path
    /// is returned unchanged (3.x never expanded `~` there in this crate).
    pub fn expanduser(self, p: &str, environ: &Environ) -> String {
        match self {
            Self::Windows => p.to_owned(),
            Self::Linux | Self::MacOs => posixpath::expanduser(p, environ),
        }
    }
}

/// `os.path` of the running system.
pub mod host {
    #[cfg(windows)]
    pub use super::ntpath::{basename, isabs, join, normpath, splitext};
    #[cfg(not(windows))]
    pub use super::posixpath::{basename, isabs, join, normpath, splitext};

    /// `os.path.dirname`, as an owned string on both systems.
    pub fn dirname(p: &str) -> String {
        #[cfg(windows)]
        {
            super::ntpath::dirname(p)
        }
        #[cfg(not(windows))]
        {
            super::posixpath::dirname(p).to_owned()
        }
    }

    /// `os.path.join(a, b)` for the common two-part case.
    pub fn join2(a: &str, b: &str) -> String {
        join(a, &[b])
    }

    /// `os.sep`.
    pub const SEP: char = if cfg!(windows) { '\\' } else { '/' };

    /// `os.pathsep`.
    pub const PATHSEP: char = if cfg!(windows) { ';' } else { ':' };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitext_rules() {
        assert_eq!(splitext_generic("a/b.c/d", |c| c == '/'), ("a/b.c/d", ""));
        assert_eq!(splitext_generic("a/..b", |c| c == '/'), ("a/..b", ""));
        assert_eq!(splitext_generic("a/..b.c", |c| c == '/'), ("a/..b", ".c"));
        assert_eq!(splitext_generic("x.", |c| c == '/'), ("x", "."));
        assert_eq!(splitext_generic("...", |c| c == '/'), ("...", ""));
    }

    #[test]
    fn environ_names() {
        let env = Environ::from_pairs([("Path", "x")]);
        assert_eq!(env.get("PATH").is_some(), cfg!(windows));
        assert_eq!(env.get("Path"), Some("x"));
    }
}
