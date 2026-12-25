//! Development safety net. Our own trials run on a copy of the
//! configuration (a "sandbox" folder). With a [`Sandbox`] every place
//! the service writes to must be inside that folder: the configuration, the
//! backup folder, the saves a restore replaces, the backups it deletes or
//! locks. Anything outside is refused before a single byte is written, so a
//! sandbox made wrong (a save path still pointing at the real game) cannot
//! touch real saves.

use std::path::{Path, PathBuf};

use ss_archive::{is_inside, physical_path};

use crate::error::ServiceError;

/// Name of the file that marks a folder as a SaveState sandbox. The GUI
/// accepts `--config-dir` only inside a folder that has it.
pub const SANDBOX_MARKER_FILE_NAME: &str = "SAVESTATE-SANDBOX.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sandbox {
    /// Physical path (links resolved), so `..` or a junction cannot escape.
    root: PathBuf,
}

impl Sandbox {
    /// # Errors
    /// The folder does not exist or cannot be resolved.
    pub fn new(root: &Path) -> Result<Self, ServiceError> {
        let root = std::fs::canonicalize(root).map_err(|source| ServiceError::Io {
            path: root.to_path_buf(),
            source,
        })?;
        Ok(Self { root })
    }

    /// The sandbox folder that contains `config_dir`: the nearest folder,
    /// `config_dir` itself or one of its parents, with the marker file. The
    /// configuration folder may not exist yet: a release build would take it
    /// for the real one otherwise.
    pub fn find_for(config_dir: &Path) -> Option<PathBuf> {
        let start = physical_path(&std::path::absolute(config_dir).ok()?).ok()?;
        start
            .ancestors()
            .find(|folder| folder.join(SANDBOX_MARKER_FILE_NAME).is_file())
            .map(Path::to_path_buf)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// # Errors
    /// [`ServiceError::OutsideSandbox`] when `path` (also a path that does
    /// not exist yet) is not inside the sandbox folder.
    pub fn check(&self, path: &Path) -> Result<(), ServiceError> {
        let outside = || ServiceError::OutsideSandbox {
            path: path.to_path_buf(),
            root: self.root.clone(),
        };
        if !path.is_absolute() {
            return Err(outside());
        }
        let physical = physical_path(path).map_err(|_| outside())?;
        if is_inside(&physical, &self.root) {
            Ok(())
        } else {
            Err(outside())
        }
    }
}

/// Checks `path` when there is a sandbox; without one everything passes.
pub(crate) fn check(sandbox: Option<&Sandbox>, path: &Path) -> Result<(), ServiceError> {
    sandbox.map_or(Ok(()), |sandbox| sandbox.check(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_inside_pass_and_outside_fail() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        std::fs::create_dir_all(root.join("saves")).expect("mkdir");
        let sandbox = Sandbox::new(&root).expect("sandbox");

        assert!(sandbox.check(&root.join("saves")).is_ok());
        // Not created yet: still checked by its parent.
        assert!(sandbox.check(&root.join("backups/Game/x.zip")).is_ok());
        // Text prefix is not enough: `sandbox2` is a sibling, not a child.
        assert!(sandbox.check(&dir.path().join("sandbox2")).is_err());
        assert!(sandbox.check(dir.path()).is_err());
        assert!(sandbox.check(&root.join("../escape")).is_err());
        assert!(sandbox.check(Path::new("relative")).is_err());
    }

    #[test]
    fn the_marker_file_finds_the_sandbox_from_the_config_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join("box/config");
        std::fs::create_dir_all(&config).expect("mkdir");
        assert_eq!(Sandbox::find_for(&config), None);
        std::fs::write(dir.path().join("box").join(SANDBOX_MARKER_FILE_NAME), "x").expect("write");
        let found = Sandbox::find_for(&config).expect("found");
        assert!(found.ends_with("box"));
        let not_made_yet = Sandbox::find_for(&dir.path().join("box/new/config"));
        assert_eq!(not_made_yet, Some(found));
    }
}
