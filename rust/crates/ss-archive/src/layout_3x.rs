//! Where 3.x put a source path inside its zips, computed from the path
//! written in its manifest. Needed to restore 3.x backups on another
//! computer, and those made with its bug: for a path right below the disk
//! root 3.x cuts the first letter (`D:\Saves` is stored as `aves/...`).
//!
//! 3.x computes `path[len(dirname(path)) + 1:]` with Python's `os.path` of
//! the computer that made the backup. This module repeats that calculation,
//! for Windows (`ntpath`) and Linux (`posixpath`) paths, counting characters
//! like Python does.

/// The two places a source path can have in a 3.x zip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Names3x {
    /// Top folder of the entries when the path is a folder (`Saves`).
    pub folder: String,
    /// The entry when the path is a single file (`Game/save.dat`).
    pub file: String,
}

/// `windows`: the backup was made on Windows (`platform` in the manifest).
pub(crate) fn names_3x(path: &str, windows: bool) -> Names3x {
    let parent = dirname(path, windows);
    let grandparent = dirname(parent, windows);
    Names3x {
        folder: to_zip_name(skip_one_char(&path[parent.len()..]), windows),
        file: to_zip_name(skip_one_char(&path[grandparent.len()..]), windows),
    }
}

/// Python's `+ 1` after `len(...)`: one character, whatever it is.
fn skip_one_char(text: &str) -> &str {
    let mut chars = text.chars();
    chars.next();
    chars.as_str()
}

/// `zipfile` turns the Windows separator into `/`.
fn to_zip_name(name: &str, windows: bool) -> String {
    if windows {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    }
}

/// Python's `os.path.dirname`, as a prefix of `path`.
fn dirname(path: &str, windows: bool) -> &str {
    if windows {
        nt_dirname(path)
    } else {
        posix_dirname(path)
    }
}

/// `posixpath.dirname`: up to the last `/`, without trailing `/` unless
/// only slashes are left.
fn posix_dirname(path: &str) -> &str {
    let head = path.rfind('/').map_or("", |at| &path[..=at]);
    if head.is_empty() || head.chars().all(|c| c == '/') {
        head
    } else {
        head.trim_end_matches('/')
    }
}

/// `ntpath.dirname`: drive and root are kept, then up to the last separator
/// without trailing separators.
fn nt_dirname(path: &str) -> &str {
    let is_sep = |c: char| c == '\\' || c == '/';
    let root_len = nt_root_len(path);
    let tail = &path[root_len..];
    let head = tail.rfind(is_sep).map_or("", |at| &tail[..=at]);
    let head = head.trim_end_matches(is_sep);
    &path[..root_len + head.len()]
}

/// Length of drive plus root in `ntpath.splitroot`: `D:\`, `D:`, `\`,
/// `\\server\share\`.
fn nt_root_len(path: &str) -> usize {
    let is_sep = |c: char| c == '\\' || c == '/';
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        // `D:` then an optional separator.
        return if path[2..].starts_with(is_sep) { 3 } else { 2 };
    }
    if path.starts_with(is_sep) && path[1..].starts_with(is_sep) {
        // UNC: `\\server\share\`.
        let rest = &path[2..];
        let Some(server_end) = rest.find(is_sep) else {
            return path.len();
        };
        let share = &rest[server_end + 1..];
        let share_end = share.find(is_sep).map_or(share.len(), |at| at + 1);
        return 2 + server_end + 1 + share_end;
    }
    usize::from(path.starts_with(is_sep))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(path: &str, windows: bool) -> (String, String) {
        let names = names_3x(path, windows);
        (names.folder, names.file)
    }

    #[test]
    fn normal_paths_give_the_last_names() {
        assert_eq!(
            names(r"C:\Users\Player\Saved Games\Lantern Keep", true),
            ("Lantern Keep".into(), "Saved Games/Lantern Keep".into())
        );
        assert_eq!(
            names("/home/player/.local/share/Moss Garden/save.dat", false),
            ("save.dat".into(), "Moss Garden/save.dat".into())
        );
        assert_eq!(
            names(r"\\nas\games\Saves\Tide Archive\save.dat", true),
            ("save.dat".into(), "Tide Archive/save.dat".into())
        );
    }

    #[test]
    fn paths_below_the_root_lose_their_first_letter_like_in_3x() {
        assert_eq!(names(r"D:\Saves", true).0, "aves");
        assert_eq!(names(r"D:\Game\save.dat", true).1, "ame/save.dat");
        assert_eq!(names(r"D:\save.dat", true).1, "ave.dat");
        assert_eq!(names("/saves", false).0, "aves");
        assert_eq!(names("/game/save.dat", false).1, "ame/save.dat");
        // A network share counts as a root too.
        assert_eq!(names(r"\\nas\games\Saves", true).0, "aves");
        assert_eq!(names(r"\\nas\games\Game\save.dat", true).1, "ame/save.dat");
    }

    #[test]
    fn python_counts_characters_not_bytes() {
        assert_eq!(names(r"D:\Città", true).0, "ittà");
        assert_eq!(names(r"D:\Ärger\save.dat", true).1, "rger/save.dat");
        assert_eq!(
            names(r"C:\Giochi\Città ☃\save.dat", true).1,
            "Città ☃/save.dat"
        );
    }
}
