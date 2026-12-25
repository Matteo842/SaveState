//! Small file helpers shared by the modules that write files for other
//! programs (shortcuts, scripts, the autostart file).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Writes `bytes` to `path` through a temporary file in the same folder,
/// then renames it over the old file: a reader never sees half a file.
///
/// # Errors
/// The temporary file cannot be written or renamed (it is removed then).
pub fn write_replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(
        path,
        bytes,
        fs::File::options().write(true).create(true).truncate(true),
    )
}

/// [`write_replace`] for a file that Explorer should not show (the pointer
/// of portable mode, as 3.x). On Linux the dot in its name hides it.
///
/// The temporary file is made hidden and keeps that when it is renamed, so
/// the file is never seen, and a hidden file already there is replaced
/// (Windows refuses to open one for writing from the start).
///
/// # Errors
/// See [`write_replace`].
pub fn write_hidden(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::File::options();
    options.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        options.attributes(FILE_ATTRIBUTE_HIDDEN);
        // A leftover of a crash is hidden too: it cannot be truncated.
        let _ = fs::remove_file(temporary_name(path));
    }
    write_with(path, bytes, options.create(true).truncate(true))
}

fn write_with(path: &Path, bytes: &[u8], options: &fs::OpenOptions) -> io::Result<()> {
    let tmp = temporary_name(path);
    let written = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

fn temporary_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".savestate-tmp");
    path.with_file_name(name)
}

/// Makes a file executable for its owner, group and others (`0755`), as
/// 3.x did for `.desktop` files and `.sh` scripts. Nothing on Windows.
///
/// # Errors
/// The permissions cannot be changed.
#[cfg(unix)]
pub fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// Nothing to do on Windows (no executable bit).
///
/// # Errors
/// Never; the same signature as on Unix.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
pub fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_replace(&path, b"one").expect("write");
        write_replace(&path, b"two").expect("replace");
        assert_eq!(fs::read(&path).expect("read"), b"two");
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 1);
    }

    #[test]
    fn a_hidden_file_is_written_and_replaced() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(".pointer.json");
        write_hidden(&path, b"one").expect("write");
        write_hidden(&path, b"two").expect("replace");
        assert_eq!(fs::read(&path).expect("read"), b"two");
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 1);
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let attributes = fs::metadata(&path).expect("meta").file_attributes();
            assert_ne!(attributes & 0x2, 0, "hidden");
        }
        fs::remove_file(&path).expect("portable mode off removes it");
    }

    #[test]
    fn failed_write_leaves_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("missing").join("a.txt");
        assert!(write_replace(&path, b"x").is_err());
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 0);
    }
}
