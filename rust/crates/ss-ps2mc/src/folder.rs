//! What SaveState does with a card: list the save folders, take one save
//! folder out (backup), put one back in place of the old one (restore).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::card::{Dir, Kind, Loc, MemoryCard, ROOT};
use crate::entry::{DF_DIR, Entry};
use crate::error::{CardError, corrupt};
use crate::icon_sys::{ICON_SYS_LEN, ICON_SYS_NAME, IconTitle};
use crate::tod::Tod;

/// Folders inside a save folder deeper than this are a damaged card.
pub(crate) const MAX_DEPTH: usize = 32;
/// Names on a card: 32 bytes (the console uses at most 31 plus an end byte).
const MAX_NAME_LEN: usize = 32;

/// A save folder in the root of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFolder {
    /// Folder name, for example `BASLUS-21050SAVE`.
    pub name: String,
    /// The game title from its `icon.sys`, when it has a valid one.
    pub title: Option<IconTitle>,
}

impl SaveFolder {
    /// The name 3.x gives the profile it creates for this save: the two
    /// title lines joined by a space, or the folder name without a title;
    /// then full-width letters turned into normal ones (Unicode NFKC).
    pub fn display_name(&self) -> String {
        let name = self
            .title
            .as_ref()
            .map_or_else(|| self.name.trim_matches('/').to_owned(), IconTitle::joined);
        crate::icon_sys::nfkc(&name)
    }
}

/// One file of a save folder. `path` is relative to the save folder, with
/// `/` between folders: `icon.sys`, `SUB/DATA`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFile {
    pub path: String,
    pub data: Vec<u8>,
}

/// Names on a card are bytes; this crate shows each byte as the character
/// with the same number, so any name can be listed and found again.
fn name_text(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// A name that may be written to (or read from) a card as a file or
/// folder: printable ASCII, 1 to 32 characters, no `/` or `\`, not `.` or
/// `..`.
fn card_name(name: &str) -> Result<Vec<u8>, CardError> {
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| (0x20..0x7F).contains(&byte) && byte != b'/' && byte != b'\\');
    if valid {
        Ok(name.as_bytes().to_vec())
    } else {
        Err(CardError::InvalidName(name.to_owned()))
    }
}

/// The order in which Windows lists a folder (NTFS compares names in
/// upper case), which is the order 3.x writes files into a card: it
/// extracts the backup to a folder and walks it.
pub fn name_order(a: &str, b: &str) -> Ordering {
    let upper = |text: &str| text.to_ascii_uppercase().into_bytes();
    upper(a).cmp(&upper(b)).then_with(|| a.cmp(b))
}

/// Order of the files of a save folder as 3.x walks it: in each folder its
/// files first, then its sub-folders, each group in [`name_order`].
pub fn walk_order(a: &str, b: &str) -> Ordering {
    let left: Vec<&str> = a.split('/').collect();
    let right: Vec<&str> = b.split('/').collect();
    for (index, (x, y)) in left.iter().zip(&right).enumerate() {
        let x_is_file = index + 1 == left.len();
        let y_is_file = index + 1 == right.len();
        match (x_is_file, y_is_file) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ if x == y && !x_is_file => {}
            _ => return name_order(x, y),
        }
    }
    left.len().cmp(&right.len())
}

/// Clusters already read during one operation: a cluster used twice means
/// a damaged card (crossed or looping chains), and stopping there keeps the
/// work bounded by the size of the card.
struct Seen(Vec<u64>);

impl Seen {
    fn new(card: &MemoryCard) -> Self {
        let clusters = usize::try_from(card.layout.alloc_end).unwrap_or(0);
        Self(vec![0; clusters.div_ceil(64)])
    }

    fn mark(&mut self, clusters: &[u32]) -> Result<(), CardError> {
        for &cluster in clusters {
            let index = usize::try_from(cluster).unwrap_or(usize::MAX);
            let word = self
                .0
                .get_mut(index / 64)
                .ok_or_else(|| corrupt("cluster outside the data area"))?;
            let bit = 1u64 << (index % 64);
            if *word & bit != 0 {
                return Err(corrupt(format!("cluster {cluster} is used twice")));
            }
            *word |= bit;
        }
        Ok(())
    }
}

impl MemoryCard {
    fn find(&self, dir: Dir, name: &[u8]) -> Result<Option<(Loc, Entry)>, CardError> {
        let entries = self.read_dir(dir)?;
        Ok(entries
            .into_iter()
            .enumerate()
            .find(|(_, entry)| entry.exists() && entry.name == name)
            .map(|(index, entry)| {
                (
                    Loc {
                        cluster: dir.first,
                        index: u32::try_from(index).unwrap_or(u32::MAX),
                    },
                    entry,
                )
            }))
    }

    fn read_marked_dir(&self, dir: Dir, seen: &mut Seen) -> Result<Vec<Entry>, CardError> {
        let (entries, clusters) = self.read_dir_clusters(dir)?;
        seen.mark(&clusters)?;
        Ok(entries)
    }

    /// The first `length` bytes of the file that starts at `first`.
    fn read_data(&self, first: u32, length: u32, seen: &mut Seen) -> Result<Vec<u8>, CardError> {
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        let wanted = length.div_ceil(self.layout.cluster_size);
        let chain = self.chain(first, wanted)?;
        if chain.len() < wanted {
            return Err(corrupt("file shorter than its length"));
        }
        seen.mark(&chain)?;
        let mut data = Vec::with_capacity(length);
        for &cluster in &chain {
            data.extend_from_slice(&self.read_cluster(cluster)?);
        }
        data.truncate(length);
        Ok(data)
    }

    /// The save folders in the root of the card, in the order of the root
    /// folder (what 3.x shows when a PCSX2 card is dropped).
    ///
    /// # Errors
    /// The root folder is damaged. A damaged save folder or `icon.sys`
    /// only leaves that save without a title (exporting it then fails).
    pub fn save_folders(&self) -> Result<Vec<SaveFolder>, CardError> {
        let mut seen = Seen::new(self);
        let root = self.read_marked_dir(ROOT, &mut seen)?;
        let mut folders = Vec::new();
        for (index, entry) in root.iter().enumerate() {
            if !entry.exists()
                || entry.mode & DF_DIR == 0
                || entry.name == b"."
                || entry.name == b".."
            {
                continue;
            }
            let dir = Dir {
                loc: Loc {
                    cluster: 0,
                    index: u32::try_from(index).unwrap_or(u32::MAX),
                },
                first: entry.cluster,
            };
            folders.push(SaveFolder {
                name: name_text(&entry.name),
                title: self.icon_title(dir).ok().flatten(),
            });
        }
        Ok(folders)
    }

    fn icon_title(&self, dir: Dir) -> Result<Option<IconTitle>, CardError> {
        let mut seen = Seen::new(self);
        let entries = self.read_marked_dir(dir, &mut seen)?;
        let Some(icon) = entries
            .iter()
            .find(|entry| entry.exists() && entry.name == ICON_SYS_NAME)
        else {
            return Ok(None);
        };
        if !icon.is_file() {
            return Ok(None);
        }
        // 3.x reads the first 964 bytes; a shorter file, or a chain that
        // ends early, gives no title.
        let wanted = icon.length.min(ICON_SYS_LEN);
        let data = self.read_data(icon.cluster, wanted, &mut seen)?;
        Ok(IconTitle::parse(&data))
    }

    /// The files of the save folder `name`, in [`walk_order`].
    ///
    /// Sub-folders are read too (3.x loses their content, see the tests).
    /// Empty sub-folders have no file and are not listed.
    ///
    /// # Errors
    /// No such folder, a file with that name, a name that cannot be a path
    /// in a backup, or a damaged card (a file shorter than its length, a
    /// cluster used twice).
    pub fn export_folder(&self, name: &str) -> Result<Vec<SaveFile>, CardError> {
        let bytes = card_name(name)?;
        let (loc, entry) = self
            .find(ROOT, &bytes)?
            .ok_or_else(|| CardError::FolderNotFound(name.to_owned()))?;
        if entry.mode & DF_DIR == 0 {
            return Err(CardError::NotAFolder(name.to_owned()));
        }
        let mut seen = Seen::new(self);
        let mut files = Vec::new();
        let dir = Dir {
            loc,
            first: entry.cluster,
        };
        self.export_dir(dir, "", 0, &mut seen, &mut files)?;
        files.sort_by(|a, b| walk_order(&a.path, &b.path));
        Ok(files)
    }

    fn export_dir(
        &self,
        dir: Dir,
        prefix: &str,
        depth: usize,
        seen: &mut Seen,
        files: &mut Vec<SaveFile>,
    ) -> Result<(), CardError> {
        if depth > MAX_DEPTH {
            return Err(corrupt("folders nested too deep"));
        }
        let entries = self.read_marked_dir(dir, seen)?;
        for (index, entry) in entries.iter().enumerate().skip(2) {
            if !entry.exists() {
                continue;
            }
            let name = name_text(&entry.name);
            card_name(&name).map_err(|_| corrupt(format!("bad name on the card: {name:?}")))?;
            let path = format!("{prefix}{name}");
            if entry.mode & DF_DIR != 0 {
                let child = Dir {
                    loc: Loc {
                        cluster: dir.first,
                        index: u32::try_from(index).unwrap_or(u32::MAX),
                    },
                    first: entry.cluster,
                };
                self.export_dir(child, &format!("{path}/"), depth + 1, seen, files)?;
            } else {
                let data = self.read_data(entry.cluster, entry.length, seen)?;
                files.push(SaveFile { path, data });
            }
        }
        Ok(())
    }

    /// Replaces the save folder `name` with `files`: the old folder (if
    /// any) is deleted with everything in it, a new one is created, then
    /// the files are written as 3.x writes them (see [`walk_order`] and
    /// the comments in the code). `now` dates every entry written.
    ///
    /// On error the card in memory is left exactly as before the call.
    ///
    /// # Errors
    /// A name that cannot be written to a card, two files with the same
    /// path, a file where the folder should be, a damaged card, or not
    /// enough free space.
    pub fn replace_folder(
        &mut self,
        name: &str,
        files: &[SaveFile],
        now: Tod,
    ) -> Result<(), CardError> {
        let bytes = card_name(name)?;
        let tree = Tree::build(files)?;
        let mut work = self.clone();
        match work.find(ROOT, &bytes)? {
            Some((loc, entry)) if entry.mode & DF_DIR != 0 => {
                work.remove_folder(loc, entry.cluster, 0, now)?;
            }
            Some(_) => return Err(CardError::NotAFolder(name.to_owned())),
            None => {}
        }
        let (loc, entry) = work.create(ROOT, &bytes, Kind::Folder, now)?;
        let dir = Dir {
            loc,
            first: entry.cluster,
        };
        work.write_tree(dir, &tree, now)?;
        *self = work;
        Ok(())
    }

    /// 3.x walks the extracted folder top-down: in each folder it creates
    /// all sub-folders, then writes all files, then goes into the
    /// sub-folders one by one.
    fn write_tree(&mut self, dir: Dir, tree: &Tree<'_>, now: Tod) -> Result<(), CardError> {
        let mut children = Vec::with_capacity(tree.folders.len());
        for (name, subtree) in &tree.folders {
            let (loc, entry) = self.create(dir, name.as_bytes(), Kind::Folder, now)?;
            let child = Dir {
                loc,
                first: entry.cluster,
            };
            children.push((child, subtree));
        }
        for (name, data) in &tree.files {
            let (loc, _) = self.create(dir, name.as_bytes(), Kind::File, now)?;
            self.write_file(loc, data, now)?;
        }
        for (child, subtree) in children {
            self.write_tree(child, subtree, now)?;
        }
        Ok(())
    }
}

/// The files to write, as a tree, each level in [`name_order`].
#[derive(Default)]
struct Tree<'a> {
    files: Vec<(String, &'a [u8])>,
    folders: Vec<(String, Tree<'a>)>,
}

impl<'a> Tree<'a> {
    fn build(files: &'a [SaveFile]) -> Result<Self, CardError> {
        let mut root = Node::default();
        for file in files {
            let parts: Vec<&str> = file.path.split('/').collect();
            for part in &parts {
                card_name(part)?;
            }
            let (last, folders) = parts.split_last().unwrap_or((&"", &[]));
            let mut node = &mut root;
            for folder in folders {
                if node.files.contains_key(*folder) {
                    return Err(CardError::PathConflict(file.path.clone()));
                }
                node = node.folders.entry((*folder).to_owned()).or_default();
            }
            if node.folders.contains_key(*last)
                || node.files.insert((*last).to_owned(), &file.data).is_some()
            {
                return Err(CardError::PathConflict(file.path.clone()));
            }
        }
        Ok(root.into_tree())
    }
}

/// [`Tree::build`]'s working form: names in plain order, checked for clashes.
#[derive(Default)]
struct Node<'a> {
    files: BTreeMap<String, &'a [u8]>,
    folders: BTreeMap<String, Node<'a>>,
}

impl<'a> Node<'a> {
    fn into_tree(self) -> Tree<'a> {
        let mut files: Vec<_> = self.files.into_iter().collect();
        files.sort_by(|a, b| name_order(&a.0, &b.0));
        let mut folders: Vec<_> = self
            .folders
            .into_iter()
            .map(|(name, child)| (name, child.into_tree()))
            .collect();
        folders.sort_by(|a, b| name_order(&a.0, &b.0));
        Tree { files, folders }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_ordered_like_a_windows_folder() {
        let mut names = vec![
            "_under",
            "Zeta",
            "a_b",
            "AB",
            "alpha",
            "icon.sys",
            "BASLUS-20001SAVE",
        ];
        names.sort_by(|a, b| name_order(a, b));
        assert_eq!(
            names,
            [
                "AB",
                "alpha",
                "a_b",
                "BASLUS-20001SAVE",
                "icon.sys",
                "Zeta",
                "_under"
            ]
        );
    }

    #[test]
    fn files_come_before_sub_folders() {
        let mut paths = vec!["SUB/DEEP/LEAF", "TOP", "SUB/INNER", "icon.sys", "A/X"];
        paths.sort_by(|a, b| walk_order(a, b));
        assert_eq!(
            paths,
            ["icon.sys", "TOP", "A/X", "SUB/INNER", "SUB/DEEP/LEAF"]
        );
    }

    #[test]
    fn card_names() {
        assert!(card_name("BASLUS-20001SAVE").is_ok());
        assert!(card_name(&"A".repeat(32)).is_ok());
        for bad in ["", ".", "..", "a/b", "a\\b", "é", "tab\t", &"A".repeat(33)] {
            assert_eq!(
                card_name(bad),
                Err(CardError::InvalidName(bad.to_owned())),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_path_used_as_file_and_folder_is_refused() {
        let files = [
            SaveFile {
                path: "A".into(),
                data: vec![],
            },
            SaveFile {
                path: "A/B".into(),
                data: vec![],
            },
        ];
        assert!(matches!(
            Tree::build(&files),
            Err(CardError::PathConflict(_))
        ));
        let twice = [files[0].clone(), files[0].clone()];
        assert!(matches!(
            Tree::build(&twice),
            Err(CardError::PathConflict(_))
        ));
    }
}
