//! Where each file of a profile goes inside the zip, with the 3.x layout:
//! a folder `.../Saves` becomes `Saves/...`, a file `.../Game/save.dat`
//! becomes `Game/save.dat` (its folder and its name).
//!
//! 3.x computes these names by cutting the full path at the length of the
//! parent folder plus one separator. For a folder right below a drive root
//! (`D:\Saves`) that cuts one letter too many: the zip gets `aves/...` and
//! 3.x itself cannot restore it. 4.0 uses the path components instead.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::{ArchiveError, UnreadableFile};
use crate::manifest::{SourceEntry, SourceKind};

/// Everything that will go into the archive, found before anything is written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourcePlan {
    pub sources: Vec<SourceEntry>,
    pub files: Vec<PlannedFile>,
    /// Links inside a save folder that point to another folder: not followed
    /// (as 3.x), so a link cannot pull a whole drive into the backup.
    pub links_not_followed: Vec<PathBuf>,
    /// Files or folders that could not be read while looking.
    pub unreadable: Vec<UnreadableFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub source: PathBuf,
    /// Entry name inside the zip, with `/` separators.
    pub archive_path: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Looks at every source path and lists the files to store.
///
/// # Errors
/// A source path does not exist ([`ArchiveError::SourceMissing`]) or cannot
/// be opened, or two sources would end up under the same name in the zip
/// ([`ArchiveError::ConflictingPaths`]), which 3.x and 4.0 could not restore.
pub fn plan_sources(paths: &[PathBuf]) -> Result<SourcePlan, ArchiveError> {
    let mut plan = SourcePlan::default();
    for path in paths {
        // The source itself may be a link (a save folder moved to another
        // drive): it is followed, as in 3.x.
        let metadata = fs::metadata(path).map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => ArchiveError::SourceMissing(path.clone()),
            _ => ArchiveError::SourceUnreadable {
                path: path.clone(),
                source,
            },
        })?;
        let display = path.to_string_lossy().into_owned();
        if metadata.is_dir() {
            let root = component_text(path.file_name(), path)?;
            plan.sources.push(SourceEntry {
                path: display,
                kind: SourceKind::Folder,
                archive_path: root.clone(),
            });
            walk_folder(path, &root, &mut plan);
        } else {
            let archive_path = file_archive_path(path)?;
            plan.sources.push(SourceEntry {
                path: display,
                kind: SourceKind::File,
                archive_path: archive_path.clone(),
            });
            plan.files.push(PlannedFile {
                source: path.clone(),
                archive_path,
                size: metadata.len(),
                modified: metadata.modified().ok(),
            });
        }
    }
    check_conflicts(&plan)?;
    Ok(plan)
}

/// `<parent folder>/<file name>`, or just the name for a file right below a
/// drive root.
fn file_archive_path(path: &Path) -> Result<String, ArchiveError> {
    let name = component_text(path.file_name(), path)?;
    match path.parent().and_then(Path::file_name) {
        Some(parent) => Ok(format!("{}/{name}", component_text(Some(parent), path)?)),
        None => Ok(name),
    }
}

/// A path component as zip text. A name that is not valid Unicode (possible
/// on Linux) cannot be stored faithfully, so it stops the backup.
fn component_text(
    component: Option<&std::ffi::OsStr>,
    path: &Path,
) -> Result<String, ArchiveError> {
    component
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_owned)
        .ok_or_else(|| ArchiveError::UnsupportedName(path.to_path_buf()))
}

/// Files of a folder, sorted by name at every level so the archive is the
/// same on every run. Empty folders are not stored (as 3.x).
fn walk_folder(folder: &Path, archive_folder: &str, plan: &mut SourcePlan) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            plan.unreadable.push(UnreadableFile::new(folder, &error));
            return;
        }
    };
    let mut entries: Vec<_> = entries.collect();
    entries.sort_by_key(|entry| entry.as_ref().map(fs::DirEntry::file_name).ok());
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                plan.unreadable.push(UnreadableFile::new(folder, &error));
                continue;
            }
        };
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            plan.unreadable.push(UnreadableFile {
                path: path.clone(),
                error: "the name is not valid Unicode".to_owned(),
            });
            continue;
        };
        let archive_path = format!("{archive_folder}/{name}");
        match entry.file_type() {
            // Links and junctions to folders: not followed.
            Ok(kind) if kind.is_symlink() => match fs::metadata(&path) {
                Ok(target) if target.is_file() => push_file(plan, path, archive_path, &target),
                _ => plan.links_not_followed.push(path),
            },
            Ok(kind) if kind.is_dir() => walk_folder(&path, &archive_path, plan),
            Ok(_) => match fs::metadata(&path) {
                Ok(metadata) => push_file(plan, path, archive_path, &metadata),
                Err(error) => plan.unreadable.push(UnreadableFile::new(&path, &error)),
            },
            Err(error) => plan.unreadable.push(UnreadableFile::new(&path, &error)),
        }
    }
}

fn push_file(
    plan: &mut SourcePlan,
    source: PathBuf,
    archive_path: String,
    metadata: &fs::Metadata,
) {
    plan.files.push(PlannedFile {
        source,
        archive_path,
        size: metadata.len(),
        modified: metadata.modified().ok(),
    });
}

/// Two sources must not share a top folder in the zip, ignoring case
/// (Windows sees `Saves` and `saves` as the same folder): several files of
/// one folder are fine (`Game/a.sav`, `Game/b.sav`), a folder source must be
/// alone under its name. No two entries may be equal either.
fn check_conflicts(plan: &SourcePlan) -> Result<(), ArchiveError> {
    let mut by_root: BTreeMap<String, Vec<&SourceEntry>> = BTreeMap::new();
    for source in &plan.sources {
        let root = source.archive_path.split('/').next().unwrap_or_default();
        by_root.entry(root.to_lowercase()).or_default().push(source);
    }
    for group in by_root.values() {
        let has_folder = group.iter().any(|source| source.kind == SourceKind::Folder);
        if has_folder && group.len() > 1 {
            return Err(ArchiveError::ConflictingPaths {
                first: group[0].path.clone(),
                second: group[1].path.clone(),
            });
        }
    }
    let mut entries: HashMap<String, &str> = HashMap::new();
    for file in &plan.files {
        if let Some(previous) = entries.insert(file.archive_path.to_lowercase(), &file.archive_path)
        {
            return Err(ArchiveError::ConflictingPaths {
                first: previous.to_owned(),
                second: file.archive_path.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_from_3x_names_below_a_drive_root_keep_every_letter() {
        // 3.x cuts `D:\Game\save.dat` to `ame/save.dat` and `D:\save.dat` to `ave.dat`.
        let file = if cfg!(windows) {
            r"D:\Game\save.dat"
        } else {
            "/Game/save.dat"
        };
        assert_eq!(
            file_archive_path(Path::new(file)).expect("name"),
            "Game/save.dat"
        );
        let at_root = if cfg!(windows) {
            r"D:\save.dat"
        } else {
            "/save.dat"
        };
        assert_eq!(
            file_archive_path(Path::new(at_root)).expect("name"),
            "save.dat"
        );
    }
}
