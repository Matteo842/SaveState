//! Everything a backup or a restore reads: settings, profiles, locked
//! backups, the clock and the free space on disk. Tests build one with a
//! temporary backup folder, a fixed clock and a fake disk.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::ZonedDateTime;
use ss_model::{FolderName, ProfileSet, Settings};
use ss_store::{ConfigStore, LockedBackups, read_locked_backups};

/// Gives the local time used in backup names.
pub trait Clock {
    fn now(&self) -> ZonedDateTime;
}

/// The computer's clock and time zone.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> ZonedDateTime {
        ZonedDateTime::now()
    }
}

/// Tells how much space is free on the disk that holds a folder.
pub trait Disk {
    /// Bytes this user can still write on the disk of `path`.
    ///
    /// # Errors
    /// The system cannot tell (the path does not exist, the disk is gone).
    fn available_space(&self, path: &Path) -> io::Result<u64>;
}

/// The real disks.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemDisk;

impl Disk for SystemDisk {
    fn available_space(&self, path: &Path) -> io::Result<u64> {
        fs4::available_space(path)
    }
}

/// Tells whether a program is running.
pub trait Programs: fmt::Debug + Send + Sync {
    /// Whether one of `names` (lower case, with and without `.exe`) runs.
    /// `false` also when the running programs cannot be listed.
    fn any_running(&self, names: &[&str]) -> bool;
}

/// For callers that do not look at the running programs.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnknownPrograms;

impl Programs for UnknownPrograms {
    fn any_running(&self, _names: &[&str]) -> bool {
        false
    }
}

/// The state a backup or a restore works on. It holds copies: a change to
/// the profiles made while a backup runs does not change that backup.
pub struct AppContext {
    pub settings: Settings,
    pub profiles: ProfileSet,
    pub locked: LockedBackups,
    pub clock: Box<dyn Clock + Send + Sync>,
    pub disk: Box<dyn Disk + Send + Sync>,
    pub programs: Arc<dyn Programs>,
}

impl AppContext {
    /// A context with the computer's clock and disks.
    pub fn new(settings: Settings, profiles: ProfileSet, locked: LockedBackups) -> Self {
        Self {
            settings,
            profiles,
            locked,
            clock: Box::new(SystemClock),
            disk: Box::new(SystemDisk),
            programs: Arc::new(UnknownPrograms),
        }
    }

    /// Settings and profiles from `store`, locked backups from
    /// `locked_backups.json` in the same folder.
    pub fn from_store(store: &ConfigStore) -> Self {
        Self::new(
            store.settings().clone(),
            store.profiles().clone(),
            read_locked_backups(&store.location().dir),
        )
    }

    #[must_use]
    pub fn with_clock(mut self, clock: impl Clock + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    #[must_use]
    pub fn with_disk(mut self, disk: impl Disk + Send + Sync + 'static) -> Self {
        self.disk = Box::new(disk);
        self
    }

    #[must_use]
    pub fn with_programs(mut self, programs: Arc<dyn Programs>) -> Self {
        self.programs = programs;
        self
    }

    /// `<backup folder>/<profile folder>`: where the backups of a profile go.
    pub fn profile_dir(&self, folder: &FolderName) -> PathBuf {
        self.settings.backup_base_dir.join(folder.as_str())
    }
}

impl fmt::Debug for AppContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppContext")
            .field("settings", &self.settings)
            .field("profiles", &self.profiles.profiles.len())
            .field("locked", &self.locked)
            .finish_non_exhaustive()
    }
}
