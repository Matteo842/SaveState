//! Writing a backup. The entries go to `<name>.zip.tmp`; the finished archive
//! is read back and every file checked (CRC and SHA-256); only then it is
//! renamed to `<name>.zip`. A crash or an error leaves no `.zip` behind, so a
//! broken archive can never count in the rotation (bug 6 in the analysis).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use sha2::{Digest, Sha256};
use ss_model::{CompressionMode, FolderName};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{ArchiveError, UnreadableFile};
use crate::layout::{PlannedFile, plan_sources};
use crate::manifest::{
    FileEntry, Handler, MANIFEST_PATH, Manifest, current_platform, manifest_to_json,
};
use crate::name::{TEMPORARY_SUFFIX, backup_file_name};

/// Program name written in the manifest.
pub const APP_NAME: &str = concat!("SaveState ", env!("CARGO_PKG_VERSION"));

/// Files from this size on are written with ZIP64 headers (needed above
/// 4 GiB; the margin covers a file that grows while it is read).
const ZIP64_FROM: u64 = 3 * 1024 * 1024 * 1024;
const BUFFER_SIZE: usize = 1024 * 1024;

/// Lets the caller stop a backup and follow its progress.
pub trait Observer {
    fn is_cancelled(&self) -> bool {
        false
    }
    /// Bytes of source files read so far, out of `total`.
    fn progress(&mut self, _done: u64, _total: u64) {}
}

/// For callers that need neither cancel nor progress.
pub struct NoObserver;

impl Observer for NoObserver {}

/// What to do with a file that cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadablePolicy {
    /// Stop the backup (the default; 3.x skipped such files silently).
    Fail,
    /// The user chose to go on: the file is left out and listed in the
    /// manifest as `files_skipped`.
    Skip,
}

/// A backup of plain files and folders with the 3.x layout.
#[derive(Debug, Clone, Copy)]
pub struct BackupRequest<'a> {
    pub profile_name: &'a str,
    pub folder: &'a FolderName,
    /// `<backup folder>/<profile folder>`.
    pub profile_dir: &'a Path,
    pub sources: &'a [PathBuf],
    pub compression: CompressionMode,
    pub unreadable: UnreadablePolicy,
    pub now: &'a ZonedDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WrittenBackup {
    pub path: PathBuf,
    pub manifest: Manifest,
    /// Total size of the files stored, before compression.
    pub bytes: u64,
    /// Files left out with [`UnreadablePolicy::Skip`].
    pub skipped: Vec<UnreadableFile>,
    /// Files deleted by the game while the backup was running.
    pub vanished: Vec<PathBuf>,
    /// Links to folders inside a save folder (not followed, as in 3.x).
    pub links_not_followed: Vec<PathBuf>,
}

/// Backs up `request.sources`: plan, write to `.zip.tmp`, verify, rename.
///
/// # Errors
/// See [`ArchiveError`]. On any error no `.zip` is created and the
/// temporary file is removed.
pub fn write_backup(
    request: &BackupRequest<'_>,
    observer: &mut dyn Observer,
) -> Result<WrittenBackup, ArchiveError> {
    let plan = plan_sources(request.sources)?;
    let mut skipped = Vec::new();
    if !plan.unreadable.is_empty() {
        match request.unreadable {
            UnreadablePolicy::Fail => {
                let mut all = plan.unreadable;
                all.extend(probe(&plan.files));
                return Err(ArchiveError::Unreadable(all));
            }
            UnreadablePolicy::Skip => skipped.extend(plan.unreadable.iter().cloned()),
        }
    }
    if plan.files.is_empty() {
        return Err(ArchiveError::NoFiles);
    }

    let total = plan.files.iter().map(|file| file.size).sum();
    let mut progress = Progress { done: 0, total };
    let mut writer = ArchiveWriter::create(
        request.profile_dir,
        request.folder,
        request.now,
        request.compression,
    )?;
    let mut vanished = Vec::new();
    for (index, file) in plan.files.iter().enumerate() {
        if observer.is_cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        match writer.add_file(file, observer, &mut progress) {
            Ok(()) => {}
            Err(AddError::Vanished) => vanished.push(file.source.clone()),
            Err(AddError::Unreadable(problem)) => match request.unreadable {
                UnreadablePolicy::Skip => skipped.push(problem),
                UnreadablePolicy::Fail => {
                    // Stop compressing, but name every file that would fail.
                    let mut all = vec![problem];
                    all.extend(probe(&plan.files[index + 1..]));
                    return Err(ArchiveError::Unreadable(all));
                }
            },
            Err(AddError::Archive(error)) => return Err(error),
        }
    }
    if writer.entries.is_empty() {
        return Err(ArchiveError::NoFiles);
    }

    let manifest = Manifest {
        schema: crate::manifest::MANIFEST_SCHEMA,
        app: Some(APP_NAME.to_owned()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        created_at: Some(request.now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        profile_name: Some(request.profile_name.to_owned()),
        paths: plan
            .sources
            .iter()
            .map(|source| source.path.clone())
            .collect(),
        // Every 3.x caller passes a list of paths.
        multiple_paths: Some(true),
        platform: Some(current_platform().to_owned()),
        handler: Some(Handler::Generic.as_str().to_owned()),
        sources: plan.sources,
        files: writer.entries.clone(),
        files_skipped: skipped
            .iter()
            .map(|file| file.path.to_string_lossy().into_owned())
            .collect(),
        extra: serde_json::Map::new(),
    };
    let path = writer.finish(&manifest)?;
    Ok(WrittenBackup {
        path,
        bytes: progress.done,
        manifest,
        skipped,
        vanished,
        links_not_followed: plan.links_not_followed,
    })
}

/// Files of `files` that cannot be opened, for the error list.
fn probe(files: &[PlannedFile]) -> Vec<UnreadableFile> {
    files
        .iter()
        .filter_map(|file| match File::open(&file.source) {
            Ok(_) => None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => Some(UnreadableFile::new(&file.source, &error)),
        })
        .collect()
}

struct Progress {
    done: u64,
    total: u64,
}

enum AddError {
    /// The file was deleted after the folder was listed.
    Vanished,
    Unreadable(UnreadableFile),
    Archive(ArchiveError),
}

/// An archive being written. Dropping it without [`ArchiveWriter::finish`]
/// removes the temporary file.
pub struct ArchiveWriter {
    // Field order matters: the zip (and its file) is dropped before the
    // guard removes the file, because Windows cannot delete an open file.
    zip: ZipWriter<File>,
    temporary: TemporaryFile,
    target: PathBuf,
    options: SimpleFileOptions,
    time_zone: TimeZone,
    now: zip::DateTime,
    entries: Vec<FileEntry>,
}

/// Removes the temporary archive when dropped, unless it was renamed.
struct TemporaryFile {
    path: PathBuf,
    renamed: bool,
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if !self.renamed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl ArchiveWriter {
    /// Starts `<profile_dir>/Backup_<folder>_<time>.zip.tmp`.
    ///
    /// # Errors
    /// The folder cannot be created, or a backup with the same name (same
    /// second) exists or is being written.
    pub fn create(
        profile_dir: &Path,
        folder: &FolderName,
        now: &ZonedDateTime,
        compression: CompressionMode,
    ) -> Result<Self, ArchiveError> {
        let io_error = |path: &Path| {
            let path = path.to_path_buf();
            move |source| ArchiveError::Io { path, source }
        };
        fs::create_dir_all(profile_dir).map_err(io_error(profile_dir))?;
        let target = profile_dir.join(backup_file_name(folder, now));
        if target.exists() {
            return Err(ArchiveError::AlreadyExists(target));
        }
        let mut temporary_name = target.file_name().unwrap_or_default().to_os_string();
        temporary_name.push(TEMPORARY_SUFFIX);
        let temporary = target.with_file_name(temporary_name);
        let file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(ArchiveError::AlreadyExists(temporary));
            }
            Err(error) => return Err(io_error(&temporary)(error)),
        };

        let options = match compression.deflate_level() {
            Some(level) => SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(i64::from(level))),
            None => SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        };
        Ok(Self {
            zip: ZipWriter::new(file),
            temporary: TemporaryFile {
                path: temporary,
                renamed: false,
            },
            target,
            options,
            time_zone: now.time_zone().clone(),
            now: zip_time(now),
            entries: Vec::new(),
        })
    }

    fn zip_error(&self, source: zip::result::ZipError) -> ArchiveError {
        ArchiveError::Zip {
            path: self.temporary.path.clone(),
            source,
        }
    }

    fn write_error(&self, source: io::Error) -> ArchiveError {
        ArchiveError::Io {
            path: self.temporary.path.clone(),
            source,
        }
    }

    fn add_file(
        &mut self,
        file: &PlannedFile,
        observer: &mut dyn Observer,
        progress: &mut Progress,
    ) -> Result<(), AddError> {
        let mut source = match File::open(&file.source) {
            Ok(source) => source,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(AddError::Vanished);
            }
            Err(error) => {
                return Err(AddError::Unreadable(UnreadableFile::new(
                    &file.source,
                    &error,
                )));
            }
        };
        let modified = file.modified.map_or(self.now, |time| {
            file_time(time, &self.time_zone).unwrap_or(self.now)
        });
        let options = self
            .options
            .last_modified_time(modified)
            .large_file(file.size >= ZIP64_FROM);
        if let Err(error) = self.zip.start_file(file.archive_path.as_str(), options) {
            return Err(AddError::Archive(self.zip_error(error)));
        }

        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut buffer = vec![0u8; BUFFER_SIZE];
        loop {
            if observer.is_cancelled() {
                let _ = self.zip.abort_file();
                return Err(AddError::Archive(ArchiveError::Cancelled));
            }
            let read = match source.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    // Remove the half-written entry: with Skip the archive goes on.
                    let _ = self.zip.abort_file();
                    return Err(AddError::Unreadable(UnreadableFile::new(
                        &file.source,
                        &error,
                    )));
                }
            };
            hasher.update(&buffer[..read]);
            if let Err(error) = self.zip.write_all(&buffer[..read]) {
                return Err(AddError::Archive(self.write_error(error)));
            }
            size += read as u64;
            progress.done += read as u64;
            observer.progress(progress.done, progress.total);
        }
        self.entries.push(FileEntry {
            path: file.archive_path.clone(),
            size,
            sha256: hex(&hasher.finalize()),
        });
        Ok(())
    }

    /// Writes the manifest, closes the zip, verifies it and renames it to
    /// its final name. Returns the final path.
    ///
    /// # Errors
    /// Writing, verification or the rename failed; the temporary file is
    /// then removed.
    pub fn finish(mut self, manifest: &Manifest) -> Result<PathBuf, ArchiveError> {
        let text = manifest_to_json(manifest);
        let options = self.options.last_modified_time(self.now);
        if let Err(error) = self.zip.start_file(MANIFEST_PATH, options) {
            return Err(self.zip_error(error));
        }
        if let Err(error) = self.zip.write_all(text.as_bytes()) {
            return Err(self.write_error(error));
        }
        let Self {
            zip,
            mut temporary,
            target,
            entries,
            ..
        } = self;
        let io_error = |source| ArchiveError::Io {
            path: temporary.path.clone(),
            source,
        };
        let file = zip.finish().map_err(|source| ArchiveError::Zip {
            path: temporary.path.clone(),
            source,
        })?;
        file.sync_all().map_err(io_error)?;
        drop(file);

        verify(&temporary.path, &entries, text.len())?;
        if target.exists() {
            return Err(ArchiveError::AlreadyExists(target));
        }
        fs::rename(&temporary.path, &target).map_err(io_error)?;
        temporary.renamed = true;
        sync_parent_dir(&target);
        Ok(target)
    }

    /// Adds a file held in memory: a save read out of an emulator image
    /// (a PS2 memory card), not from a file on disk. `archive_path` uses
    /// `/` between folders; it is dated with the time of the backup.
    ///
    /// # Errors
    /// The zip cannot be written, or the name is already in it.
    pub fn add_bytes(&mut self, archive_path: &str, data: &[u8]) -> Result<(), ArchiveError> {
        let options = self
            .options
            .last_modified_time(self.now)
            .large_file(data.len() as u64 >= ZIP64_FROM);
        if let Err(error) = self.zip.start_file(archive_path, options) {
            return Err(self.zip_error(error));
        }
        if let Err(error) = self.zip.write_all(data) {
            return Err(self.write_error(error));
        }
        self.entries.push(FileEntry {
            path: archive_path.to_owned(),
            size: data.len() as u64,
            sha256: hex(&Sha256::digest(data)),
        });
        Ok(())
    }

    /// The files added so far, for the manifest.
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }
}

/// Reads the archive back: the expected entries and nothing else, each with
/// the size and SHA-256 written. Reading every entry to the end also checks
/// its CRC.
fn verify(path: &Path, expected: &[FileEntry], manifest_len: usize) -> Result<(), ArchiveError> {
    let fail = |detail: String| ArchiveError::Verify {
        path: path.to_path_buf(),
        detail,
    };
    let file = File::open(path).map_err(|error| fail(error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| fail(error.to_string()))?;
    if archive.len() != expected.len() + 1 {
        return Err(fail(format!(
            "{} entries instead of {}",
            archive.len(),
            expected.len() + 1
        )));
    }
    for entry in expected {
        let mut zipped = archive
            .by_name(&entry.path)
            .map_err(|error| fail(format!("{}: {error}", entry.path)))?;
        let (size, sha256) =
            sha256_of(&mut zipped).map_err(|error| fail(format!("{}: {error}", entry.path)))?;
        if size != entry.size || sha256 != entry.sha256 {
            return Err(fail(format!(
                "{}: content differs from what was written",
                entry.path
            )));
        }
    }
    let mut manifest = archive
        .by_name(MANIFEST_PATH)
        .map_err(|error| fail(format!("{MANIFEST_PATH}: {error}")))?;
    let (size, _) =
        sha256_of(&mut manifest).map_err(|error| fail(format!("{MANIFEST_PATH}: {error}")))?;
    if size != manifest_len as u64 {
        return Err(fail(format!("{MANIFEST_PATH}: wrong size")));
    }
    Ok(())
}

fn sha256_of(reader: &mut dyn Read) -> io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut size = 0u64;
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok((size, hex(&hasher.finalize()))),
            Ok(read) => {
                hasher.update(&buffer[..read]);
                size += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Entry time: the file's last change in local time, as 3.x. Zip times go
/// from 1980 to 2107; times outside are moved to the nearest end (3.x fails
/// on a file older than 1980).
fn file_time(modified: SystemTime, time_zone: &TimeZone) -> Option<zip::DateTime> {
    let timestamp = jiff::Timestamp::try_from(modified).ok()?;
    Some(zip_time(&timestamp.to_zoned_datetime(time_zone.clone())))
}

fn zip_time(time: &ZonedDateTime) -> zip::DateTime {
    let clamp = |value: i8| u8::try_from(value).unwrap_or(0);
    match time.year() {
        ..1980 => zip::DateTime::default(),
        2108.. => zip::DateTime::from_date_and_time(2107, 12, 31, 23, 59, 58).unwrap_or_default(),
        year => zip::DateTime::from_date_and_time(
            u16::try_from(year).unwrap_or(1980),
            clamp(time.month()),
            clamp(time.day()),
            clamp(time.hour()),
            clamp(time.minute()),
            clamp(time.second()),
        )
        .unwrap_or_default(),
    }
}

fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored (uncompressed) zip with one entry and a manifest.
    fn small_zip(path: &Path, content: &[u8]) -> Vec<FileEntry> {
        let mut zip = ZipWriter::new(File::create(path).expect("create"));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("Game/save.dat", options).expect("entry");
        zip.write_all(content).expect("write");
        zip.start_file(MANIFEST_PATH, options).expect("manifest");
        zip.write_all(b"{}").expect("write");
        zip.finish().expect("finish");
        let mut hasher = Sha256::new();
        hasher.update(content);
        vec![FileEntry {
            path: "Game/save.dat".into(),
            size: content.len() as u64,
            sha256: hex(&hasher.finalize()),
        }]
    }

    #[test]
    fn verification_accepts_a_good_archive() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("good.zip");
        let entries = small_zip(&path, b"precious save data");
        verify(&path, &entries, 2).expect("good archive");
    }

    #[test]
    fn verification_finds_a_damaged_byte() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("damaged.zip");
        let entries = small_zip(&path, b"precious save data");
        let mut bytes = fs::read(&path).expect("read");
        let at = bytes
            .windows(8)
            .position(|window| window == b"precious")
            .expect("data in the zip");
        bytes[at] = b'P';
        fs::write(&path, bytes).expect("write");

        let error = verify(&path, &entries, 2).expect_err("damaged");

        assert!(matches!(error, ArchiveError::Verify { .. }), "{error}");
    }

    #[test]
    fn verification_finds_a_missing_entry() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("short.zip");
        let mut entries = small_zip(&path, b"data");
        entries.push(FileEntry {
            path: "Game/other.dat".into(),
            size: 1,
            sha256: String::new(),
        });

        let error = verify(&path, &entries, 2).expect_err("missing entry");

        assert!(matches!(error, ArchiveError::Verify { .. }), "{error}");
    }

    #[test]
    fn differs_from_3x_times_outside_the_zip_range_are_moved_to_its_ends() {
        // 3.x skips a file older than 1980 inside a folder without saying it,
        // and fails when such a file is a source by itself.
        let old: ZonedDateTime = "1970-01-01T00:00:00+00:00[+00:00]".parse().expect("time");
        assert_eq!(zip_time(&old), zip::DateTime::default());
        let far: ZonedDateTime = "2200-01-01T00:00:00+00:00[+00:00]".parse().expect("time");
        assert_eq!(zip_time(&far).year(), 2107);
    }
}
