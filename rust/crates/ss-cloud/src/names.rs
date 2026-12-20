//! Which remote names may be used on this computer.

use ss_archive::is_backup_file_name;
use ss_model::is_safe_folder_name;

/// A name read from a server that can become one file or folder name here:
/// not empty, not `.`/`..`, no `/`, `\`, `:` or other characters Windows
/// refuses, no control characters.
///
/// 3.x checks folder names before a download (`valid_backup_folder_name`)
/// but not file names: a `WebDAV` listing with `..%5C..%5Cx.zip` would have
/// been written outside the backup folder (test
/// `differs_from_3x_unsafe_remote_file_names_are_refused`).
pub fn is_safe_remote_name(name: &str) -> bool {
    is_safe_folder_name(name)
}

/// The files that are uploaded, downloaded and rotated: backups
/// (`Backup_*.zip`), the same files 4.0 lists as backups.
///
/// 3.x uploads every `*.zip` and downloads every file of the remote folder
/// (`WebDAV`, FTP, network folder; Git only `*.zip`). 4.0 moves backups only:
/// other files are not shown as backups anywhere and a server's own files
/// (`desktop.ini`, `.gitignore`, an upload in progress) must not come down
/// (test `differs_from_3x_only_backups_are_transferred`).
pub fn is_transfer_file(name: &str) -> bool {
    is_safe_remote_name(name) && is_backup_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_from_3x_unsafe_remote_file_names_are_refused() {
        for name in [
            "",
            ".",
            "..",
            "a/b.zip",
            "..\\x.zip",
            "c:x.zip",
            "a\u{1}.zip",
        ] {
            assert!(!is_safe_remote_name(name), "{name:?}");
        }
        assert!(is_safe_remote_name("Backup_Game_20261212_070509.zip"));
    }

    #[test]
    fn differs_from_3x_only_backups_are_transferred() {
        assert!(is_transfer_file("Backup_Game_20261212_070509.zip"));
        for name in [
            "Backup_Game_20261212_070509.zip.tmp",
            "notes.zip",
            ".gitignore",
            "desktop.ini",
        ] {
            assert!(!is_transfer_file(name), "{name}");
        }
    }
}
