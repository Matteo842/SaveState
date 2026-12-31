//! The disk as the list of save folders needs it: thousands of paths, most
//! of them in the same few folders and most of them not there. Each folder
//! is read once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// The most paths one pattern gives.
const MOST_MATCHES: usize = 100;
/// How far [`newest_file`] looks: enough for saves, and a wrong folder with
/// a whole disk in it does not take minutes.
const MOST_ENTRIES: usize = 5_000;
const MOST_LEVELS: usize = 6;

/// One name of a folder.
struct Entry {
    /// As it is written on the disk.
    name: String,
    is_dir: bool,
}

type Folder = Rc<HashMap<String, Entry>>;

#[derive(Default)]
pub(super) struct Disk {
    folders: HashMap<PathBuf, Folder>,
}

/// Names are compared as the system does.
pub(super) fn compared(name: &str) -> String {
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// A part of a path with `*` or `?`.
pub(super) fn is_pattern(part: &str) -> bool {
    part.contains(['*', '?'])
}

impl Disk {
    /// The names in `folder`; none when it cannot be read.
    fn read(&mut self, folder: &Path) -> Folder {
        if let Some(known) = self.folders.get(folder) {
            return known.clone();
        }
        let entries = std::fs::read_dir(folder).map_or_default(|entries| {
            entries
                .flatten()
                .map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let is_dir = match entry.file_type() {
                        Ok(kind) if !kind.is_symlink() => kind.is_dir(),
                        _ => entry.path().is_dir(),
                    };
                    (compared(&name), Entry { name, is_dir })
                })
                .collect()
        });
        let entries = Rc::new(entries);
        self.folders.insert(folder.to_owned(), Rc::clone(&entries));
        entries
    }

    /// The paths below `root` that exist, with the names of the disk, and
    /// whether each one is a folder.
    pub(super) fn matches(&mut self, root: &Path, parts: &[String]) -> Vec<(PathBuf, bool)> {
        let mut now = vec![(root.to_owned(), true)];
        for part in parts {
            let mut next = Vec::new();
            for (folder, is_dir) in &now {
                if !is_dir {
                    continue;
                }
                let entries = self.read(folder);
                let wanted = compared(part);
                if is_pattern(part) {
                    let mut found: Vec<&Entry> = entries
                        .iter()
                        .filter(|(name, _)| fits(name, &wanted))
                        .map(|(_, entry)| entry)
                        .collect();
                    found.sort_by(|a, b| a.name.cmp(&b.name));
                    next.extend(found.iter().map(|e| (folder.join(&e.name), e.is_dir)));
                } else if let Some(entry) = entries.get(&wanted) {
                    next.push((folder.join(&entry.name), entry.is_dir));
                }
                if next.len() >= MOST_MATCHES {
                    next.truncate(MOST_MATCHES);
                    break;
                }
            }
            now = next;
            if now.is_empty() {
                break;
            }
        }
        now
    }
}

/// `name` fits the pattern: `*` is any text, `?` any character.
fn fits(name: &str, pattern: &str) -> bool {
    let (name, pattern): (Vec<char>, Vec<char>) =
        (name.chars().collect(), pattern.chars().collect());
    let (mut n, mut p) = (0, 0);
    // Where the last `*` is, and what it covers up to now.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            n += 1;
            p += 1;
        } else if let Some((at, covered)) = star {
            star = Some((at, covered + 1));
            n = covered + 1;
            p = at + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// When the newest file of a folder (or this file) was written; `None` when
/// it has no files.
pub(super) fn newest_file(path: &Path) -> Option<SystemTime> {
    if path.is_file() {
        return Some(written(path));
    }
    let mut newest = None;
    let mut left = MOST_ENTRIES;
    let mut folders = vec![(path.to_owned(), 0)];
    while let Some((folder, level)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                return newest;
            }
            left -= 1;
            // Links are not followed.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && level < MOST_LEVELS => {
                    folders.push((entry.path(), level + 1));
                }
                Ok(kind) if kind.is_file() && entry.file_name() != "desktop.ini" => {
                    newest = newest.max(Some(written(&entry.path())));
                }
                _ => {}
            }
        }
    }
    newest
}

fn written(file: &Path) -> SystemTime {
    std::fs::metadata(file)
        .and_then(|data| data.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (name, pattern) in [
            ("save1.sav", "*.sav"),
            ("save1.sav", "save?.sav"),
            ("a.b.sav", "*.sav"),
            ("anything", "*"),
            ("abcabd", "*abd"),
        ] {
            assert!(fits(name, pattern), "{name} {pattern}");
        }
        for (name, pattern) in [
            ("save.txt", "*.sav"),
            ("save10.sav", "save?.sav"),
            ("", "?"),
        ] {
            assert!(!fits(name, pattern), "{name} {pattern}");
        }
    }
}
