//! A root folder on a file system: the network folder (UNC path, mapped
//! drive, GVFS mount) and the working tree of the Git provider.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use ss_archive::TEMPORARY_SUFFIX;
use ss_model::FolderName;

use crate::error::CloudError;
use crate::provider::{RemoteFile, RemoteFolder};

pub(crate) struct FolderStore {
    /// `<base>/<root folder name>`.
    pub root: PathBuf,
    /// Leave out folders whose name starts with a dot (3.x Git provider).
    pub skip_hidden: bool,
}

impl FolderStore {
    pub fn ensure_root(&self) -> Result<(), CloudError> {
        fs::create_dir_all(&self.root).map_err(|e| CloudError::io(&self.root, e))
    }

    fn folder_dir(&self, folder: &FolderName) -> PathBuf {
        self.root.join(folder.as_str())
    }

    pub fn list(&self) -> Result<Vec<RemoteFolder>, CloudError> {
        let entries = fs::read_dir(&self.root).map_err(|e| CloudError::io(&self.root, e))?;
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| CloudError::io(&self.root, e))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if self.skip_hidden && name.starts_with('.') {
                continue;
            }
            out.push(RemoteFolder {
                files: read_files(&entry.path())?,
                name,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn list_folder(&self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        let dir = self.folder_dir(folder);
        if !dir.is_dir() {
            return Ok(None);
        }
        Ok(Some(RemoteFolder {
            name: folder.as_str().to_owned(),
            files: read_files(&dir)?,
        }))
    }

    /// Writes `<name>.tmp`, then renames it (3.x `shutil.copy2` wrote the
    /// final name directly).
    pub fn upload(
        &self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
    ) -> Result<PathBuf, CloudError> {
        let dir = self.folder_dir(folder);
        fs::create_dir_all(&dir).map_err(|e| CloudError::io(&dir, e))?;
        let dest = dir.join(name);
        let temp = dir.join(format!("{name}{TEMPORARY_SUFFIX}"));
        let result = (|| -> io::Result<()> {
            let mut out = File::create(&temp)?;
            io::copy(body, &mut out)?;
            out.flush()?;
            out.sync_all()?;
            drop(out);
            fs::rename(&temp, &dest)
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(&temp);
            return Err(CloudError::io(&dest, error));
        }
        Ok(dest)
    }

    pub fn download(
        &self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        let path = self.folder_dir(folder).join(&file.name);
        let mut source = File::open(&path).map_err(|e| CloudError::io(&path, e))?;
        io::copy(&mut source, out).map_err(|e| CloudError::io(&path, e))?;
        Ok(())
    }

    pub fn delete_file(&self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        let path = self.folder_dir(folder).join(name);
        fs::remove_file(&path).map_err(|e| CloudError::io(&path, e))
    }

    pub fn delete_folder(&self, folder: &FolderName) -> Result<(), CloudError> {
        let dir = self.folder_dir(folder);
        if !dir.is_dir() {
            return Err(CloudError::NotFound(folder.as_str().to_owned()));
        }
        fs::remove_dir_all(&dir).map_err(|e| CloudError::io(&dir, e))
    }

    /// Total size of every file under the root (3.x `_get_folder_size`).
    pub fn usage(&self) -> u64 {
        fn walk(dir: &Path) -> u64 {
            let Ok(entries) = fs::read_dir(dir) else {
                return 0;
            };
            entries
                .filter_map(Result::ok)
                .map(|entry| match entry.file_type() {
                    Ok(t) if t.is_dir() => walk(&entry.path()),
                    Ok(t) if t.is_file() => entry.metadata().map_or(0, |m| m.len()),
                    _ => 0,
                })
                .sum()
        }
        walk(&self.root)
    }
}

/// The plain files of a folder (not links to elsewhere, not sub-folders).
fn read_files(dir: &Path) -> Result<Vec<RemoteFile>, CloudError> {
    let entries = fs::read_dir(dir).map_err(|e| CloudError::io(dir, e))?;
    let mut files = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        files.push(RemoteFile {
            name,
            size: metadata.len(),
            modified: metadata
                .modified()
                .ok()
                .and_then(|t| Timestamp::try_from(t).ok()),
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}
