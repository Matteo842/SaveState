//! Restore, first half: every check runs before any save is touched, as in
//! 3.x `_preflight_generic_restore`. Nothing here writes to disk. The plan
//! keeps the archive open, so the archive that passed the checks is the one
//! extracted.
//!
//! Which part of the backup goes to which destination:
//! 1. the same path as when the backup was made (same computer);
//! 2. otherwise the same folder or file name;
//! 3. otherwise the same position in the profile's list of paths, as 3.x
//!    does on another system.
//!
//! A backup can have fewer parts than the profile has paths (a second
//! memory card joined the profile after the backup): each part must still
//! go to one path, by path or by name and never by position, and the
//! others are left as they are.
//!
//! The backup's paths come from the manifest: `sources` in a 4.0 backup,
//! `paths` in a 3.x backup (with the 3.x names, see `layout_3x`). A zip
//! without manifest is matched by name only, like 3.x does.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use crate::error::RestoreError;
use crate::layout_3x::names_3x;
use crate::manifest::{
    Handler, MANIFEST_PATH, MAX_MANIFEST_BYTES, Manifest, SourceKind, parse_manifest,
};
use crate::paths::{is_inside, physical_path, same_name, same_path};

/// How the parts of the backup were matched with the destinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mapping {
    /// Same paths as when the backup was made.
    SamePaths,
    /// Same folder or file names.
    SameNames,
    /// Neither: the first path of the backup goes to the first destination,
    /// and so on. The GUI should show the user what goes where.
    SameOrder,
}

/// What the backup holds for one destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetContents {
    /// The folder is replaced by the entries below `root/`.
    Folder { root: String },
    /// The file is replaced by this entry.
    File { entry: String },
    /// The backup has nothing for this destination (it was an empty folder
    /// when the backup was made, or the path joined the profile later): the
    /// destination is left as it is.
    Nothing,
}

#[derive(Debug)]
pub struct RestoreTarget {
    /// As given by the caller.
    pub destination: PathBuf,
    pub contents: TargetContents,
    pub files: usize,
    pub bytes: u64,
    /// Where the data really is: links and junctions resolved. The link
    /// stays; what it points to is replaced (as in 3.x).
    pub(crate) physical: PathBuf,
    pub(crate) members: Vec<Member>,
}

/// One zip entry that goes to a target.
#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub index: usize,
    pub name: String,
    /// Path parts below the target folder; empty for a file target.
    pub relative: Vec<String>,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug)]
pub struct RestorePlan {
    pub(crate) archive_path: PathBuf,
    pub(crate) zip: ZipArchive<File>,
    pub manifest: Option<Manifest>,
    pub mapping: Mapping,
    /// One per destination, in the caller's order.
    pub targets: Vec<RestoreTarget>,
    /// SHA-256 of each file, from a 4.0 manifest.
    pub(crate) expected_sha256: HashMap<String, String>,
}

impl RestorePlan {
    pub fn archive_path(&self) -> &Path {
        &self.archive_path
    }

    /// Files that will be written.
    pub fn files(&self) -> usize {
        self.targets.iter().map(|target| target.files).sum()
    }

    /// Bytes that will be written.
    pub fn bytes(&self) -> u64 {
        self.targets.iter().map(|target| target.bytes).sum()
    }
}

/// One zip entry, name checked.
struct Entry {
    index: usize,
    /// Without the trailing `/` of a folder entry.
    name: String,
    is_dir: bool,
    size: u64,
}

/// One path of the profile that made the backup.
struct ArchiveSource {
    /// The path on the computer that made the backup.
    original: Option<String>,
    contents: TargetContents,
    /// Folder or file name, to compare with a destination's name.
    name: String,
}

/// Checks everything and decides what goes where. Writes nothing.
///
/// # Errors
/// See [`RestoreError`]: any error means the restore must not start.
pub fn plan_restore(
    archive_path: &Path,
    destinations: &[PathBuf],
) -> Result<RestorePlan, RestoreError> {
    if destinations.is_empty() {
        return Err(RestoreError::NoDestinations);
    }
    let physical = check_destinations(archive_path, destinations)?;
    let file = File::open(archive_path).map_err(|source| RestoreError::Open {
        path: archive_path.to_path_buf(),
        source,
    })?;
    let mut zip = ZipArchive::new(file).map_err(|source| RestoreError::NotAZip {
        path: archive_path.to_path_buf(),
        source,
    })?;
    let entries = read_entries(&mut zip)?;
    if entries.iter().all(|entry| entry.is_dir) {
        return Err(RestoreError::NoFiles);
    }
    let manifest = read_manifest(&mut zip);
    if let Some(handler) = manifest.as_ref().and_then(|m| m.handler.as_deref())
        && handler != Handler::Generic.as_str()
    {
        return Err(RestoreError::UnsupportedHandler(handler.to_owned()));
    }

    let (mapping, contents) = match archive_sources(manifest.as_ref(), &entries)? {
        Some(sources) => map_sources(sources, destinations)?,
        None => (Mapping::SameNames, by_names(destinations, &entries)?),
    };
    for ((destination, physical), contents) in destinations.iter().zip(&physical).zip(&contents) {
        check_kind(destination, physical, contents)?;
    }
    let members = assign_entries(&entries, &contents)?;
    let expected_sha256 = expected_sha256(manifest.as_ref(), &entries)?;

    let targets = destinations
        .iter()
        .zip(physical)
        .zip(contents)
        .zip(members)
        .map(|(((destination, physical), contents), members)| {
            let files = members.iter().filter(|m| !m.is_dir);
            RestoreTarget {
                destination: destination.clone(),
                contents,
                files: files.clone().count(),
                bytes: files.map(|m| m.size).sum(),
                physical,
                members,
            }
        })
        .collect();
    Ok(RestorePlan {
        archive_path: archive_path.to_path_buf(),
        zip,
        manifest,
        mapping,
        targets,
        expected_sha256,
    })
}

/// Full paths, no disk root, no duplicates, none inside another, the
/// archive inside none of them. Returns the physical paths.
fn check_destinations(
    archive_path: &Path,
    destinations: &[PathBuf],
) -> Result<Vec<PathBuf>, RestoreError> {
    let mut physical = Vec::with_capacity(destinations.len());
    for destination in destinations {
        if !destination.is_absolute() {
            return Err(RestoreError::NotAbsolute(destination.clone()));
        }
        let real = physical_path(destination).map_err(|source| RestoreError::Io {
            path: destination.clone(),
            source,
        })?;
        if destination.parent().is_none() || real.parent().is_none() {
            return Err(RestoreError::DestinationIsRoot(destination.clone()));
        }
        physical.push(real);
    }
    let archive = fs::canonicalize(archive_path).map_err(|source| RestoreError::Open {
        path: archive_path.to_path_buf(),
        source,
    })?;
    for (index, real) in physical.iter().enumerate() {
        if is_inside(&archive, real) {
            return Err(RestoreError::ArchiveInsideDestination {
                archive: archive_path.to_path_buf(),
                destination: destinations[index].clone(),
            });
        }
        for (other_index, other) in physical.iter().enumerate().skip(index + 1) {
            if same_path(real, other) {
                return Err(RestoreError::DuplicateDestination(
                    destinations[other_index].clone(),
                ));
            }
            if is_inside(real, other) || is_inside(other, real) {
                return Err(RestoreError::OverlappingDestinations {
                    first: destinations[index].clone(),
                    second: destinations[other_index].clone(),
                });
            }
        }
    }
    Ok(physical)
}

/// Lists the entries and refuses unsafe or repeated names (3.x checks).
fn read_entries(zip: &mut ZipArchive<File>) -> Result<Vec<Entry>, RestoreError> {
    if zip.has_duplicate_names() {
        return Err(RestoreError::DuplicateNames);
    }
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for index in 0..zip.len() {
        let entry = zip
            .by_index_raw(index)
            .map_err(|error| RestoreError::Damaged {
                entry: format!("#{index}"),
                detail: error.to_string(),
            })?;
        let raw = entry
            .name()
            .map_err(|error| RestoreError::UnsafeEntry(error.to_string()))?
            .into_owned();
        check_entry_name(&raw)?;
        let name = raw.trim_end_matches('/').to_owned();
        let key = if cfg!(windows) {
            name.to_lowercase()
        } else {
            name.clone()
        };
        if !seen.insert(key) {
            return Err(RestoreError::DuplicateEntry(raw));
        }
        if name == MANIFEST_PATH {
            continue;
        }
        entries.push(Entry {
            index,
            is_dir: entry.is_dir(),
            size: entry.size(),
            name,
        });
    }
    Ok(entries)
}

/// Zip Slip and names this system cannot store. 3.x refuses `\`, empty,
/// `.` and `..` parts, a leading `/` and a drive letter. On Windows this
/// also refuses what Windows would turn into something else: `:` (it would
/// write a hidden stream), device names like `CON`, `<>"|?*`, control
/// characters, and a name ending in a dot or a space.
fn check_entry_name(raw: &str) -> Result<(), RestoreError> {
    let name = raw.trim_end_matches('/');
    let bytes = name.as_bytes();
    let drive_letter = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let safe = !name.is_empty()
        && !name.contains(['\\', '\0'])
        && !drive_letter
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && (!cfg!(windows) || windows_safe(part))
        });
    if safe {
        Ok(())
    } else {
        Err(RestoreError::UnsafeEntry(raw.to_owned()))
    }
}

fn windows_safe(part: &str) -> bool {
    const DEVICES: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
        "COM5", "COM6", "COM7", "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
        "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    !part.contains(|c: char| c.is_control() || "<>:\"|?*".contains(c))
        && !part.ends_with(['.', ' '])
        && !DEVICES
            .iter()
            .any(|device| device.eq_ignore_ascii_case(stem))
}

/// The manifest, if there is one that can be read. A missing, damaged or
/// oversized manifest is not an error: the zip is then matched by name.
fn read_manifest(zip: &mut ZipArchive<File>) -> Option<Manifest> {
    let entry = zip.by_name(MANIFEST_PATH).ok()?;
    if entry.size() > MAX_MANIFEST_BYTES {
        return None;
    }
    let mut text = String::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    parse_manifest(&text).ok()
}

/// The paths of the profile that made the backup, with their place in the
/// zip. `None` when the manifest has no paths: then the zip is matched by
/// name, like 3.x.
fn archive_sources(
    manifest: Option<&Manifest>,
    entries: &[Entry],
) -> Result<Option<Vec<ArchiveSource>>, RestoreError> {
    let Some(manifest) = manifest.filter(|m| !m.paths.is_empty()) else {
        return Ok(None);
    };
    let has_folder = |root: &str| entries.iter().any(|e| !e.is_dir && is_below(&e.name, root));
    let has_file = |name: &str| entries.iter().any(|e| !e.is_dir && e.name == name);

    // 4.0 writes where each path went; the counts must agree.
    if manifest.schema >= 2 && manifest.sources.len() == manifest.paths.len() {
        let sources = manifest
            .sources
            .iter()
            .map(|source| {
                let (contents, name) = match source.kind {
                    SourceKind::Folder => (
                        has_folder(&source.archive_path).then(|| TargetContents::Folder {
                            root: source.archive_path.clone(),
                        }),
                        source.archive_path.clone(),
                    ),
                    SourceKind::File => (
                        has_file(&source.archive_path).then(|| TargetContents::File {
                            entry: source.archive_path.clone(),
                        }),
                        last_part(&source.archive_path).to_owned(),
                    ),
                };
                ArchiveSource {
                    original: Some(source.path.clone()),
                    contents: contents.unwrap_or(TargetContents::Nothing),
                    name,
                }
            })
            .collect();
        return Ok(Some(sources));
    }

    // 3.x: the place is computed from the path, as 3.x computed it.
    let mut sources = Vec::with_capacity(manifest.paths.len());
    for path in &manifest.paths {
        let windows = match manifest.platform.as_deref() {
            Some(platform) => platform == "Windows",
            None => looks_like_windows(path),
        };
        let names = names_3x(path, windows);
        let contents = match (has_folder(&names.folder), has_file(&names.file)) {
            (true, false) => TargetContents::Folder { root: names.folder },
            (false, true) => TargetContents::File { entry: names.file },
            (false, false) => TargetContents::Nothing,
            (true, true) => return Err(RestoreError::AmbiguousEntry(names.file)),
        };
        let name = match &contents {
            TargetContents::File { entry } => last_part(entry).to_owned(),
            _ => last_part(&path.replace('\\', "/")).to_owned(),
        };
        sources.push(ArchiveSource {
            original: Some(path.clone()),
            contents,
            name,
        });
    }
    Ok(Some(sources))
}

fn looks_like_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.contains('\\') || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

fn is_below(name: &str, root: &str) -> bool {
    name.strip_prefix(root)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn last_part(name: &str) -> &str {
    name.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(name)
}

/// Same paths, else same names, else same order (only with equal counts).
/// With fewer sources than destinations: same paths or same names, and the
/// destinations without a source get nothing.
fn map_sources(
    sources: Vec<ArchiveSource>,
    destinations: &[PathBuf],
) -> Result<(Mapping, Vec<TargetContents>), RestoreError> {
    let order = if let Some(order) = match_one_to_one(&sources, destinations, |source, d| {
        source
            .original
            .as_deref()
            .is_some_and(|original| same_path(Path::new(original), d))
    }) {
        Some((Mapping::SamePaths, order))
    } else {
        match_one_to_one(&sources, destinations, |source, d| {
            d.file_name()
                .is_some_and(|name| same_name(name, OsStr::new(&source.name)))
        })
        .map(|order| (Mapping::SameNames, order))
    };
    let (mapping, order) = match order {
        Some(found) => found,
        None if sources.len() == destinations.len() => {
            (Mapping::SameOrder, (0..sources.len()).map(Some).collect())
        }
        None => {
            return Err(RestoreError::NoMapping {
                sources: sources.len(),
                destinations: destinations.len(),
            });
        }
    };
    let mut sources: Vec<Option<ArchiveSource>> = sources.into_iter().map(Some).collect();
    let contents = order
        .into_iter()
        .map(|index| {
            index
                .and_then(|index| sources[index].take())
                .map_or(TargetContents::Nothing, |source| source.contents)
        })
        .collect();
    Ok((mapping, contents))
}

/// For each destination, the index of the only source that fits. `None`
/// unless every source is used exactly once and, with as many destinations,
/// every destination has one.
fn match_one_to_one(
    sources: &[ArchiveSource],
    destinations: &[PathBuf],
    fits: impl Fn(&ArchiveSource, &Path) -> bool,
) -> Option<Vec<Option<usize>>> {
    if sources.len() > destinations.len() {
        return None;
    }
    let mut used = vec![false; sources.len()];
    let mut order = Vec::with_capacity(destinations.len());
    for destination in destinations {
        let mut found = sources
            .iter()
            .enumerate()
            .filter(|(_, source)| fits(source, destination));
        let Some((index, _)) = found.next() else {
            order.push(None);
            continue;
        };
        if found.next().is_some() || used[index] {
            return None;
        }
        used[index] = true;
        order.push(Some(index));
    }
    used.iter().all(|used| *used).then_some(order)
}

/// A zip without manifest, as 3.x does: a folder named like the
/// destination, else the only file with the destination's file name. A
/// destination without either is left as it is, when another one has
/// something (every file of the zip must still have its place).
fn by_names(
    destinations: &[PathBuf],
    entries: &[Entry],
) -> Result<Vec<TargetContents>, RestoreError> {
    let contents: Vec<TargetContents> = destinations
        .iter()
        .map(|destination| {
            let Some(name) = destination.file_name().and_then(OsStr::to_str) else {
                return TargetContents::Nothing;
            };
            if entries.iter().any(|e| !e.is_dir && is_below(&e.name, name)) {
                return TargetContents::Folder {
                    root: name.to_owned(),
                };
            }
            let mut files = entries
                .iter()
                .filter(|e| !e.is_dir && last_part(&e.name) == name);
            match (files.next(), files.next()) {
                (Some(file), None) => TargetContents::File {
                    entry: file.name.clone(),
                },
                _ => TargetContents::Nothing,
            }
        })
        .collect();
    if contents.iter().all(|c| *c == TargetContents::Nothing) {
        return Err(RestoreError::NothingFor(destinations[0].clone()));
    }
    Ok(contents)
}

/// A folder never replaces a file, nor a file a folder.
fn check_kind(
    destination: &Path,
    physical: &Path,
    contents: &TargetContents,
) -> Result<(), RestoreError> {
    let Ok(metadata) = fs::metadata(physical) else {
        return Ok(());
    };
    match contents {
        TargetContents::Folder { .. } if !metadata.is_dir() => {
            Err(RestoreError::FolderOverFile(destination.to_path_buf()))
        }
        TargetContents::File { .. } if metadata.is_dir() => {
            Err(RestoreError::FileOverFolder(destination.to_path_buf()))
        }
        _ => Ok(()),
    }
}

/// Gives every entry to its target. Every file must have exactly one.
fn assign_entries(
    entries: &[Entry],
    contents: &[TargetContents],
) -> Result<Vec<Vec<Member>>, RestoreError> {
    let mut members = vec![Vec::new(); contents.len()];
    let mut unmapped = Vec::new();
    for entry in entries {
        let mut fitting = contents.iter().enumerate().filter_map(|(index, target)| {
            let relative = match target {
                TargetContents::Folder { root } => entry
                    .name
                    .strip_prefix(root.as_str())
                    .and_then(|rest| rest.strip_prefix('/'))
                    .map(|rest| rest.split('/').map(str::to_owned).collect()),
                TargetContents::File { entry: file } => {
                    (!entry.is_dir && entry.name == *file).then(Vec::new)
                }
                TargetContents::Nothing => None,
            };
            relative.map(|relative| (index, relative))
        });
        match (fitting.next(), fitting.next()) {
            (Some((index, relative)), None) => members[index].push(Member {
                index: entry.index,
                name: entry.name.clone(),
                relative,
                is_dir: entry.is_dir,
                size: entry.size,
            }),
            (Some(_), Some(_)) => return Err(RestoreError::AmbiguousEntry(entry.name.clone())),
            // A folder entry of no target (like `Game/` above a file) is
            // only a name; a file must have a place.
            (None, _) if !entry.is_dir => unmapped.push(entry.name.clone()),
            (None, _) => {}
        }
    }
    if unmapped.is_empty() {
        Ok(members)
    } else {
        Err(RestoreError::UnmappedEntries(unmapped))
    }
}

/// SHA-256 written by 4.0 for each file. A listed file missing from the
/// zip means the zip is damaged.
fn expected_sha256(
    manifest: Option<&Manifest>,
    entries: &[Entry],
) -> Result<HashMap<String, String>, RestoreError> {
    let Some(manifest) = manifest.filter(|m| m.schema >= 2) else {
        return Ok(HashMap::new());
    };
    for file in &manifest.files {
        if !entries.iter().any(|e| !e.is_dir && e.name == file.path) {
            return Err(RestoreError::Damaged {
                entry: file.path.clone(),
                detail: "listed in the manifest but missing from the zip".into(),
            });
        }
    }
    Ok(manifest
        .files
        .iter()
        .map(|file| (file.path.clone(), file.sha256.clone()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_slip_names_are_refused() {
        for name in [
            "../evil.txt",
            "Game/../../evil.txt",
            "/etc/evil",
            "C:/evil.txt",
            "c:evil.txt",
            "Game\\..\\evil.txt",
            "Game//save.dat",
            "Game/./save.dat",
            "",
            "/",
            "Game/a\0b",
        ] {
            assert!(check_entry_name(name).is_err(), "{name:?}");
        }
        for name in ["Game/save.dat", "Game/sub/", "Città ☃/slot 1.sav", "a..b/c"] {
            assert!(check_entry_name(name).is_ok(), "{name:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn differs_from_3x_names_windows_would_change_are_refused_on_windows() {
        // 3.x writes `save:stream` as a hidden stream of `save` and `CON` to the console.
        for name in [
            "Game/save:stream",
            "Game/CON",
            "Game/nul.txt",
            "Game/COM1",
            "Game/what?",
            "Game/dot.",
            "Game/space ",
            "Game/tab\t",
        ] {
            assert!(check_entry_name(name).is_err(), "{name:?}");
        }
        assert!(check_entry_name("Game/CONSOLE.sav").is_ok());
    }
}
