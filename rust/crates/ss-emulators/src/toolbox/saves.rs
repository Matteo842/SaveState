//! Listing save folders.
//!
//! Folder listings are sorted by name, so the same disk always gives the
//! same list on every system (3.x used the order of `os.listdir`, which
//! depends on the file system).

use std::path::{Path, PathBuf};

use super::notes;

/// The sub-folders of `dir` as `(name, path)`, sorted by name. Empty when
/// `dir` cannot be read; entries whose name is not valid Unicode are
/// skipped (emulators only write ASCII ids).
pub fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    ss_log::looking_in(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path = entry.path();
            path.is_dir().then_some((name, path))
        })
        .collect();
    out.sort();
    out
}

/// True when `name` is exactly `len` hexadecimal digits (any case).
pub fn is_hex_id(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// True when `name` is a `PlayStation` title id: four upper-case letters and
/// five digits (`CUSA00001` PS4, `PPSA01234` PS5, `NPUB30001` PS3).
pub fn is_sony_title_id(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 9
        && bytes[..4].iter().all(u8::is_ascii_uppercase)
        && bytes[4..].iter().all(u8::is_ascii_digit)
}

/// The sub-folders of `dir` whose name starts with a `PlayStation` title id
/// (`ULUS10041DATA00`, `BLUS30443-SAVE00`: PSP and PS3 keep one folder per
/// save slot), grouped by that id; ids and folders in name order.
pub fn folders_by_title_id(dir: &Path) -> Vec<(String, Vec<PathBuf>)> {
    let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for (name, path) in subdirs(dir) {
        let Some(id) = name.get(..9).filter(|id| is_sony_title_id(id)) else {
            notes::left_out(&path, notes::NOT_A_GAME_ID);
            continue;
        };
        match groups.iter_mut().find(|(known, _)| known == id) {
            Some((_, folders)) => folders.push(path),
            None => groups.push((id.to_owned(), vec![path])),
        }
    }
    groups
}

/// The first file called `file_name` under `root` (depth first, folders
/// in name order), like 3.x's `os.walk` search but in a fixed order.
pub fn find_file(root: &Path, file_name: &str) -> Option<PathBuf> {
    let candidate = root.join(file_name);
    if candidate.is_file() {
        return Some(candidate);
    }
    subdirs(root)
        .into_iter()
        .find_map(|(_, dir)| find_file(&dir, file_name))
}

/// True when `path` has one of `extensions` (without the dot, compared
/// without case: `GAME.SAV` is a save on Windows, where 3.x's `glob` matched
/// it too).
fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The files of `dir` (not its sub-folders) with one of `extensions`,
/// sorted by name. Empty when `dir` cannot be read.
pub fn files_with_extensions(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    ss_log::looking_in(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| has_extension(path, extensions) && path.is_file())
        .collect();
    out.sort();
    out
}

/// How far [`files_with_extensions_below`] looks: never the whole disk
/// (a config file may point at a drive root, and 3.x's unbounded
/// `os.walk` there could take minutes).
#[derive(Debug, Clone, Copy)]
pub struct WalkLimit {
    /// Folder levels below the start folder (1 = its sub-folders).
    pub depth: usize,
    /// Folders read at most, the start folder included.
    pub folders: usize,
}

/// The files with one of `extensions` in `dir` and in its sub-folders up
/// to `limit`, level by level (the files of `dir` first), each folder in
/// name order.
pub fn files_with_extensions_below(
    dir: &Path,
    extensions: &[&str],
    limit: WalkLimit,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut level = vec![dir.to_path_buf()];
    let mut read = 0;
    for depth in 0..=limit.depth {
        let mut next = Vec::new();
        for folder in level {
            if read >= limit.folders {
                notes::left_out(&folder, "too many folders, the search stopped before it");
                return out;
            }
            read += 1;
            out.extend(files_with_extensions(&folder, extensions));
            if depth < limit.depth {
                next.extend(subdirs(&folder).into_iter().map(|(_, path)| path));
            }
        }
        level = next;
    }
    out
}

/// Save files grouped into games, for emulators that keep one file per
/// game named after the ROM (`Pokemon Red.sav`): files with the same name
/// before the extension in the same folder (`Game.sav` and `Game.srm`)
/// are one game; a name already taken by an earlier folder is skipped
/// (the first folder wins, as for the other emulators); the same file
/// reached twice is listed once. Returns `(name, files)` in the order
/// first seen.
pub fn group_by_stem(files: impl IntoIterator<Item = PathBuf>) -> Vec<(String, Vec<PathBuf>)> {
    let mut groups: Vec<(String, PathBuf, Vec<PathBuf>)> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for file in files {
        let key = super::places::same_folder_key(&file);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let Some(stem) = file.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        let parent = super::places::same_folder_key(file.parent().unwrap_or(Path::new("")));
        match groups.iter_mut().find(|(name, _, _)| *name == stem) {
            Some((_, folder, list)) if *folder == parent => list.push(file),
            Some(_) => notes::left_out(&file, notes::ALREADY_FOUND),
            None => groups.push((stem, parent, vec![file])),
        }
    }
    groups
        .into_iter()
        .map(|(name, _, files)| (name, files))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_ids() {
        assert!(is_hex_id("0100000000010000", 16));
        assert!(is_hex_id("0100abcdef010000", 16));
        assert!(!is_hex_id("0100000000010000A", 16));
        assert!(!is_hex_id("010000000001000G", 16));
    }

    #[test]
    fn sony_title_ids() {
        assert!(is_sony_title_id("CUSA00001"));
        assert!(is_sony_title_id("PPSA01234"));
        assert!(!is_sony_title_id("cusa00001"));
        assert!(!is_sony_title_id("CUSA0001"));
        assert!(!is_sony_title_id("UNKNOWN"));
        assert!(!is_sony_title_id("CUSA00001A"));
    }

    #[test]
    fn folders_grouped_by_title_id() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for name in [
            "ULUS10041PROFILE00",
            "ULUS10041DATA00",
            "ULUS1004",
            "NPUB30001-SAVE",
            "x",
        ] {
            std::fs::create_dir_all(tmp.path().join(name)).expect("mkdir");
        }
        let groups = folders_by_title_id(tmp.path());
        let ids: Vec<(&str, usize)> = groups
            .iter()
            .map(|(id, f)| (id.as_str(), f.len()))
            .collect();
        assert_eq!(ids, [("NPUB30001", 1), ("ULUS10041", 2)]);
        assert!(groups[1].1[0].ends_with("ULUS10041DATA00"));
    }

    #[test]
    fn listing_is_sorted_and_finds_files() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for name in ["b", "a", "c/d"] {
            std::fs::create_dir_all(tmp.path().join(name)).expect("mkdir");
        }
        std::fs::write(tmp.path().join("file"), b"x").expect("write");
        std::fs::write(tmp.path().join("c/d/control.nacp"), b"x").expect("write");
        let names: Vec<_> = subdirs(tmp.path()).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(
            find_file(tmp.path(), "control.nacp"),
            Some(tmp.path().join("c").join("d").join("control.nacp"))
        );
        assert_eq!(find_file(tmp.path(), "missing"), None);
    }

    #[test]
    fn save_files_by_extension_and_bounded_walk() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for name in [
            "b.sav",
            "A.SAV",
            "c.gba",
            "sub/d.sav",
            "sub/deep/e.sav",
            "sub/deep/x/f.sav",
        ] {
            let path = tmp.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, b"x").expect("write");
        }
        let names = |files: Vec<PathBuf>| -> Vec<String> {
            files
                .iter()
                .map(|f| f.file_name().expect("name").to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            names(files_with_extensions(tmp.path(), &["sav"])),
            ["A.SAV", "b.sav"]
        );
        let limit = WalkLimit {
            depth: 2,
            folders: 100,
        };
        assert_eq!(
            names(files_with_extensions_below(tmp.path(), &["sav"], limit)),
            ["A.SAV", "b.sav", "d.sav", "e.sav"]
        );
        let tight = WalkLimit {
            depth: 5,
            folders: 2,
        };
        assert_eq!(
            names(files_with_extensions_below(tmp.path(), &["sav"], tight)),
            ["A.SAV", "b.sav", "d.sav"]
        );
    }

    #[test]
    fn save_files_grouped_by_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let files = [
            a.join("Game.sav"),
            a.join("Game.srm"),
            a.join("Other.sav"),
            b.join("Game.sav"),
            a.join("Game.sav"),
        ];
        let groups = group_by_stem(files.clone());
        assert_eq!(
            groups,
            [
                ("Game".to_owned(), vec![files[0].clone(), files[1].clone()]),
                ("Other".to_owned(), vec![files[2].clone()]),
            ]
        );
    }
}
