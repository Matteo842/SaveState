//! Disk checks with the meaning of Python's `os.path` functions.

use std::path::{Path, PathBuf};

/// `os.path.exists`.
pub fn exists(path: &str) -> bool {
    !path.is_empty() && Path::new(path).exists()
}

/// `os.path.isfile`.
pub fn isfile(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_file()
}

/// `os.path.isdir`.
pub fn isdir(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_dir()
}

/// `os.access(path, os.X_OK)`. On Windows this only checks that the path
/// exists (Python does the same: Windows has no "executable" permission).
pub fn is_executable(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    #[cfg(unix)]
    {
        rustix::fs::access(Path::new(path), rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        Path::new(path).exists()
    }
}

/// `os.path.realpath` used only to compare two paths: the canonical path
/// when it exists, else the path as given.
pub fn realpath_key(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// A path read from the disk as a string. Linux names that are not valid
/// UTF-8 get replacement characters (Python keeps them as surrogates).
pub fn to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `os.listdir(path)`: entry names in the order the system returns them
/// (the same order Python sees), or `None` when the folder cannot be read.
pub fn listdir(path: &str) -> Option<Vec<String>> {
    let entries = std::fs::read_dir(path).ok()?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Some(names)
}
