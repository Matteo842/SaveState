//! Comparing paths the way the file system does: part by part (never as
//! text, so `D:\Backup2` is not inside `D:\Backup`) and, on Windows,
//! without case. Used by restore and rotation here, and by the engine's
//! checks before a backup.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The path with every link and junction resolved, also when its last
/// parts do not exist yet (Python's `realpath`).
///
/// # Errors
/// A link to nothing is an error: replacing it would lose where it
/// pointed. Other errors come from the system.
pub fn physical_path(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                return Err(io::Error::other(
                    "it is a link to something that does not exist",
                ));
            }
            match (path.parent(), path.file_name()) {
                (Some(parent), Some(name)) => Ok(physical_path(parent)?.join(name)),
                _ => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

/// Names compare without case on Windows, as the file system does.
pub(crate) fn same_name(a: &OsStr, b: &OsStr) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn parts(path: &Path) -> Vec<Component<'_>> {
    path.components().collect()
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b) = (parts(a), parts(b));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(x, y)| same_name(x.as_os_str(), y.as_os_str()))
}

/// `path` is `folder` or below it. Both should be physical paths (see
/// [`physical_path`]), so links and `..` cannot hide where they are.
pub fn is_inside(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (parts(path), parts(folder));
    path.len() >= folder.len()
        && folder
            .iter()
            .zip(&path)
            .all(|(x, y)| same_name(x.as_os_str(), y.as_os_str()))
}

/// Same file on disk. 3.x compares the paths ignoring case; when both files
/// exist the system decides instead.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ if cfg!(windows) => {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_inside_itself_and_not_inside_a_sibling() {
        let base = if cfg!(windows) { r"C:\Saves" } else { "/saves" };
        let base = Path::new(base);
        assert!(is_inside(&base.join("Game"), base));
        assert!(is_inside(base, base));
        assert!(!is_inside(base, &base.join("Game")));
        assert!(!is_inside(&base.with_file_name("Saves2"), base));
    }
}
