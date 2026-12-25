//! A provider that keeps everything in memory: for tests of the sync, the
//! service and the GUI, never shipped as a choice for the user.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use ss_model::FolderName;

use crate::error::CloudError;
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};

/// Folder name, then file name, then content.
pub type MemoryTree = BTreeMap<String, BTreeMap<String, Vec<u8>>>;

/// Shared remote tree: clones see the same files.
#[derive(Debug, Clone, Default)]
pub struct MemoryProvider {
    tree: Arc<Mutex<MemoryTree>>,
    /// Uploads of these file names fail (tests of partial failures).
    failing_uploads: Arc<Mutex<Vec<String>>>,
    /// Messages passed to `finish`.
    finished: Arc<Mutex<Vec<String>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MemoryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tree(&self) -> MemoryTree {
        lock(&self.tree).clone()
    }

    /// Puts a file there directly.
    pub fn put(&self, folder: &str, name: &str, content: &[u8]) {
        lock(&self.tree)
            .entry(folder.to_owned())
            .or_default()
            .insert(name.to_owned(), content.to_vec());
    }

    pub fn fail_upload_of(&self, name: &str) {
        lock(&self.failing_uploads).push(name.to_owned());
    }

    pub fn finished(&self) -> Vec<String> {
        lock(&self.finished).clone()
    }

    fn folder_view(name: &str, files: &BTreeMap<String, Vec<u8>>) -> RemoteFolder {
        RemoteFolder {
            name: name.to_owned(),
            files: files
                .iter()
                .map(|(file, content)| RemoteFile {
                    name: file.clone(),
                    size: content.len() as u64,
                    modified: Some(Timestamp::UNIX_EPOCH),
                })
                .collect(),
        }
    }
}

impl StorageProvider for MemoryProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::WebDav
    }

    fn target(&self) -> String {
        "memory".to_owned()
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        Ok(lock(&self.tree)
            .iter()
            .map(|(name, files)| Self::folder_view(name, files))
            .collect())
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        Ok(lock(&self.tree)
            .get(folder.as_str())
            .map(|files| Self::folder_view(folder.as_str(), files)))
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        _size: u64,
    ) -> Result<(), CloudError> {
        let mut content = Vec::new();
        body.read_to_end(&mut content)
            .map_err(|e| CloudError::io(name, e))?;
        if lock(&self.failing_uploads).iter().any(|n| n == name) {
            return Err(CloudError::server(format!("upload {name}"), "507"));
        }
        self.put(folder.as_str(), name, &content);
        Ok(())
    }

    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        let content = lock(&self.tree)
            .get(folder.as_str())
            .and_then(|files| files.get(&file.name))
            .cloned()
            .ok_or_else(|| CloudError::NotFound(file.name.clone()))?;
        out.write_all(&content)
            .map_err(|e| CloudError::io(&file.name, e))
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        lock(&self.tree)
            .get_mut(folder.as_str())
            .and_then(|files| files.remove(name))
            .map(|_| ())
            .ok_or_else(|| CloudError::NotFound(name.to_owned()))
    }

    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        lock(&self.tree)
            .remove(folder.as_str())
            .map(|_| ())
            .ok_or_else(|| CloudError::NotFound(folder.as_str().to_owned()))
    }

    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        Ok(None)
    }

    fn finish(&mut self, message: &str) -> Result<(), CloudError> {
        lock(&self.finished).push(message.to_owned());
        Ok(())
    }
}
