//! Listing save folders.
//!
//! Folder listings are sorted by name, so the same disk always gives the
//! same list on every system (3.x used the order of `os.listdir`, which
//! depends on the file system).

use std::path::{Path, PathBuf};

/// The sub-folders of `dir` as `(name, path)`, sorted by name. Empty when
/// `dir` cannot be read; entries whose name is not valid Unicode are
/// skipped (emulators only write ASCII ids).
pub fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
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
}
