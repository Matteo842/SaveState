//! File system events for the save folders. They are a shortcut, never the
//! only source of truth:
//! - while the scheduler waits for the saves to be quiet, an event ends
//!   the wait for the next look at once (no polling every few seconds);
//! - a profile whose folders had no event since the last look is not
//!   walked again at the next interval.
//!
//! Folders on network drives (and Linux FUSE, NFS, CIFS, WSL `drvfs`) do
//! not report every change, so they are never trusted: they are walked
//! each time, like every folder in 3.x. Every decision to back up is made
//! on a fresh look at the files ([`crate::files::Fingerprint`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// What happened since the last [`ChangeFeed::drain`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Paths that changed (files or folders).
    pub paths: Vec<PathBuf>,
    /// Watched roots that stopped being watched (deleted, moved): trusted
    /// again only after the next [`ChangeFeed::watch`].
    pub lost: Vec<PathBuf>,
    /// Events were dropped (a full buffer): nothing can be trusted until
    /// the next look.
    pub overflow: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.lost.is_empty() && !self.overflow
    }
}

/// A source of file events.
pub trait ChangeFeed: Send {
    /// Watches exactly `paths` from now on (and watches again the ones
    /// that were lost). Returns the paths whose events can be trusted.
    fn watch(&mut self, paths: &[PathBuf]) -> BTreeSet<PathBuf>;
    /// The changes seen since the last call.
    fn drain(&mut self) -> Changes;
}

/// No events: every folder is walked at every look (what 3.x did).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoFeed;

impl ChangeFeed for NoFeed {
    fn watch(&mut self, _paths: &[PathBuf]) -> BTreeSet<PathBuf> {
        BTreeSet::new()
    }

    fn drain(&mut self) -> Changes {
        Changes::default()
    }
}

/// Events pushed by hand, for tests. Clones share the same queue.
#[derive(Debug, Default, Clone)]
pub struct FakeFeed {
    inner: Arc<Mutex<FakeState>>,
}

#[derive(Debug, Default)]
struct FakeState {
    trusted: bool,
    pending: Changes,
    watched: Vec<PathBuf>,
}

impl FakeFeed {
    /// `trusted`: every watched path counts as reliable (a local disk).
    pub fn new(trusted: bool) -> Self {
        let feed = Self::default();
        feed.state().trusted = trusted;
        feed
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change(&self, path: impl Into<PathBuf>) {
        self.state().pending.paths.push(path.into());
    }

    pub fn lose(&self, path: impl Into<PathBuf>) {
        self.state().pending.lost.push(path.into());
    }

    pub fn overflow(&self) {
        self.state().pending.overflow = true;
    }

    /// The paths of the last [`ChangeFeed::watch`].
    pub fn watched(&self) -> Vec<PathBuf> {
        self.state().watched.clone()
    }
}

impl ChangeFeed for FakeFeed {
    fn watch(&mut self, paths: &[PathBuf]) -> BTreeSet<PathBuf> {
        let mut state = self.state();
        state.watched = paths.to_vec();
        if state.trusted {
            paths.iter().cloned().collect()
        } else {
            BTreeSet::new()
        }
    }

    fn drain(&mut self) -> Changes {
        std::mem::take(&mut self.state().pending)
    }
}

/// Called from the event thread when something arrives (wakes the runner).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The real events of the system (`notify`).
pub struct NotifyFeed {
    watcher: Option<RecommendedWatcher>,
    pending: Arc<Mutex<Changes>>,
    /// What is watched: the path given, the path really watched (the
    /// folder around a file, so a save replaced by rename is still seen),
    /// and how.
    watched: BTreeMap<PathBuf, (PathBuf, RecursiveMode)>,
    /// Paths removed or renamed, and roots reported lost, since the last
    /// [`ChangeFeed::watch`]: a watched root among them is watched again.
    gone: Arc<Mutex<BTreeSet<PathBuf>>>,
    wake: Wake,
}

impl std::fmt::Debug for NotifyFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyFeed")
            .field("watched", &self.watched.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl NotifyFeed {
    pub fn new(wake: Wake) -> Self {
        Self {
            watcher: None,
            pending: Arc::new(Mutex::new(Changes::default())),
            watched: BTreeMap::new(),
            gone: Arc::new(Mutex::new(BTreeSet::new())),
            wake,
        }
    }

    fn watcher(&mut self) -> Option<&mut RecommendedWatcher> {
        if self.watcher.is_none() {
            let pending = Arc::clone(&self.pending);
            let gone = Arc::clone(&self.gone);
            let wake = Arc::clone(&self.wake);
            let handler = move |result: notify::Result<notify::Event>| {
                let mut changes = pending.lock().unwrap_or_else(PoisonError::into_inner);
                match result {
                    Ok(event) => {
                        if event.need_rescan() {
                            changes.overflow = true;
                        }
                        if matches!(
                            event.kind,
                            EventKind::Remove(_)
                                | EventKind::Modify(notify::event::ModifyKind::Name(_))
                        ) {
                            gone.lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .extend(event.paths.iter().cloned());
                        }
                        // Reads (ours included) are not changes.
                        if !matches!(event.kind, EventKind::Access(_)) {
                            changes.paths.extend(event.paths);
                        }
                    }
                    Err(error) => {
                        if error.paths.is_empty() {
                            changes.overflow = true;
                        } else {
                            gone.lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .extend(error.paths.iter().cloned());
                            changes.lost.extend(error.paths);
                        }
                    }
                }
                drop(changes);
                wake();
            };
            self.watcher = notify::recommended_watcher(handler).ok();
        }
        self.watcher.as_mut()
    }
}

impl ChangeFeed for NotifyFeed {
    fn watch(&mut self, paths: &[PathBuf]) -> BTreeSet<PathBuf> {
        let wanted: BTreeSet<&PathBuf> = paths.iter().collect();
        let gone = std::mem::take(&mut *self.gone.lock().unwrap_or_else(PoisonError::into_inner));
        // Stop what is no longer wanted, and what was lost (watched again
        // below if it still exists).
        let stale: Vec<PathBuf> = self
            .watched
            .iter()
            .filter(|(path, (target, _))| {
                !wanted.contains(path)
                    || gone.contains(*path)
                    || gone.contains(target)
                    || !target.exists()
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in stale {
            if let Some((target, _)) = self.watched.remove(&path)
                && let Some(watcher) = self.watcher.as_mut()
            {
                let _ = watcher.unwatch(&target);
            }
        }
        let mut trusted = BTreeSet::new();
        for path in paths {
            if !self.watched.contains_key(path) {
                let Some((target, mode)) = watch_target(path) else {
                    continue;
                };
                let Some(watcher) = self.watcher() else {
                    return trusted;
                };
                if watcher.watch(&target, mode).is_err() {
                    continue;
                }
                self.watched.insert(path.clone(), (target, mode));
            }
            if is_reliable(path) {
                trusted.insert(path.clone());
            }
        }
        trusted
    }

    fn drain(&mut self) -> Changes {
        std::mem::take(&mut *self.pending.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What to watch for a save path: a folder with everything inside it, or
/// the folder around a file (a save written to a temporary file and
/// renamed over the old one replaces the file itself).
fn watch_target(path: &Path) -> Option<(PathBuf, RecursiveMode)> {
    let meta = fs::metadata(path).ok()?;
    if meta.is_dir() {
        Some((path.to_path_buf(), RecursiveMode::Recursive))
    } else {
        let parent = path.parent()?;
        Some((parent.to_path_buf(), RecursiveMode::NonRecursive))
    }
}

/// Whether the events of `path` can be trusted: a local disk. Network
/// shares and file systems served by another program are not.
pub fn is_reliable(path: &Path) -> bool {
    let Ok(real) = fs::canonicalize(path) else {
        return false;
    };
    reliable_on_this_system(&real)
}

#[cfg(windows)]
fn reliable_on_this_system(real: &Path) -> bool {
    // A mapped network drive resolves to `\\?\UNC\server\share\...`.
    !real.to_string_lossy().starts_with(r"\\?\UNC\")
}

#[cfg(target_os = "linux")]
fn reliable_on_this_system(real: &Path) -> bool {
    fs::read_to_string("/proc/self/mountinfo")
        .ok()
        .and_then(|info| mount_fs_type(&info, real))
        .is_some_and(|fs_type| !is_remote_fs(&fs_type))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn reliable_on_this_system(_real: &Path) -> bool {
    false
}

/// The file system type of the mount holding `path`, from the text of
/// `/proc/self/mountinfo` (the mount with the longest matching point).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // used on Linux and in tests
pub(crate) fn mount_fs_type(mountinfo: &str, path: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in mountinfo.lines() {
        // id parent major:minor root mount-point options [optional...] - type source super
        let mut halves = line.splitn(2, " - ");
        let (Some(left), Some(right)) = (halves.next(), halves.next()) else {
            continue;
        };
        let Some(point) = left.split(' ').nth(4) else {
            continue;
        };
        let Some(fs_type) = right.split(' ').next() else {
            continue;
        };
        let point = PathBuf::from(unescape_mount(point));
        if path.starts_with(&point) {
            let depth = point.components().count();
            if best.as_ref().is_none_or(|(d, _)| depth >= *d) {
                best = Some((depth, fs_type.to_owned()));
            }
        }
    }
    best.map(|(_, fs_type)| fs_type)
}

/// `\040` (space) and friends in mount points.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // used on Linux and in tests
fn unescape_mount(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..=i + 3]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let value =
                (bytes[i + 1] - b'0') * 64 + (bytes[i + 2] - b'0') * 8 + (bytes[i + 3] - b'0');
            out.push(value);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// File systems whose change events are incomplete.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // used on Linux and in tests
pub(crate) fn is_remote_fs(fs_type: &str) -> bool {
    const REMOTE: [&str; 14] = [
        "nfs",
        "nfs4",
        "cifs",
        "smb3",
        "smbfs",
        "9p",
        "drvfs",
        "afs",
        "ceph",
        "glusterfs",
        "davfs",
        "fuse",
        "sshfs",
        "virtiofs",
    ];
    REMOTE.contains(&fs_type) || fs_type.starts_with("fuse.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
40 22 0:35 / /home rw,relatime shared:20 - btrfs /dev/sda3 rw
55 40 0:50 / /home/me/NAS\\040Share rw,relatime shared:30 - cifs //nas/share rw
60 22 0:51 / /run/user/1000/gvfs rw,nosuid - fuse.gvfsd-fuse gvfsd-fuse rw
70 22 0:52 / /mnt/c rw,noatime - 9p drvfs rw
";

    #[test]
    fn the_mount_of_a_path_is_the_longest_match() {
        let fs = |p: &str| mount_fs_type(MOUNTINFO, Path::new(p));
        assert_eq!(fs("/etc/passwd").as_deref(), Some("ext4"));
        assert_eq!(fs("/home/me/Games").as_deref(), Some("btrfs"));
        assert_eq!(fs("/home/me/NAS Share/saves").as_deref(), Some("cifs"));
        assert_eq!(
            fs("/run/user/1000/gvfs/smb-share").as_deref(),
            Some("fuse.gvfsd-fuse")
        );
        assert_eq!(fs("/mnt/c/Users").as_deref(), Some("9p"));
    }

    #[test]
    fn network_and_fuse_file_systems_are_not_trusted() {
        for remote in ["cifs", "nfs4", "fuse.gvfsd-fuse", "9p", "fuse.rclone"] {
            assert!(is_remote_fs(remote), "{remote}");
        }
        for local in ["ext4", "btrfs", "xfs", "ntfs3", "vfat", "exfat", "tmpfs"] {
            assert!(!is_remote_fs(local), "{local}");
        }
    }

    #[test]
    fn a_file_is_watched_through_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("save.sav");
        fs::write(&file, b"x").unwrap();
        assert_eq!(
            watch_target(&file),
            Some((dir.path().to_path_buf(), RecursiveMode::NonRecursive))
        );
        assert_eq!(
            watch_target(dir.path()),
            Some((dir.path().to_path_buf(), RecursiveMode::Recursive))
        );
        assert_eq!(watch_target(&dir.path().join("gone")), None);
    }

    #[test]
    fn a_local_temporary_folder_is_trusted() {
        let dir = tempfile::tempdir().unwrap();
        // Under WSL or a network home folder this could be false; on the
        // test machines the temporary folder is a local disk.
        if cfg!(any(windows, target_os = "linux")) && std::env::var_os("WSL_DISTRO_NAME").is_none()
        {
            assert!(is_reliable(dir.path()));
        }
        assert!(!is_reliable(&dir.path().join("gone")));
    }

    #[test]
    fn real_events_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save");
        fs::create_dir(&save).unwrap();
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        let sender = Mutex::new(sender);
        let wake: Wake = Arc::new(move || {
            let _ = sender.lock().unwrap().send(());
        });
        let mut feed = NotifyFeed::new(wake);
        feed.watch(std::slice::from_ref(&save));
        fs::write(save.join("slot1.sav"), b"data").unwrap();
        // Events come from another thread: wait for the first one.
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("an event");
        let mut seen = Vec::new();
        for _ in 0..50 {
            seen.extend(feed.drain().paths);
            if seen.iter().any(|p| p.ends_with("slot1.sav")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(seen.iter().any(|p| p.ends_with("slot1.sav")), "{seen:?}");
        // Nothing watched any more after an empty list.
        feed.watch(&[]);
        assert!(feed.watched.is_empty());
    }
}
