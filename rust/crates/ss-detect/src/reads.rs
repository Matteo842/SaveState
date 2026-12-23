//! What one search has read from the disk, kept only as long as that
//! search.
//!
//! The rules of the search are those of 3.x and stay as they are: they ask
//! the disk the same things again and again, above all "is there a folder
//! with this name?" for hundreds of names in the same few places. Each
//! question costs a trip to the system; the answer is already in the list of
//! the folder it would be in. [`Reads`] keeps those lists, and [`crate::fsx`]
//! answers from them.
//!
//! An answer comes from a list only when the disk would say the same.
//! Whatever is not certain (links, names Windows reads in its own way, names
//! that differ only in capital letters) is asked to the disk as before: see
//! [`Listing::find`].
//!
//! Who searches makes a [`Reads`] and holds [`Reads::share`] while it works,
//! on each of its threads. Without it every question goes to the disk.
//! Nothing is kept after the search: the next one sees the disk as it is.
//!
//! Several games can be searched together: a folder two of them want is read
//! once, and on each drive only one game at a time reads its own folder
//! ([`game_folder`]). A mechanical disk that serves two games jumps from one
//! to the other and is slower than with one after the other.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

/// Entries kept by one search (some tens of MB). Later folders are read
/// each time, as without [`Reads`].
const MAX_ENTRIES: usize = 400_000;
/// Questions about the entries of a folder after which its list is read:
/// one or two are cheaper to ask than a list that may be long.
const ASKED_BEFORE_LISTING: u32 = 3;

#[cfg(windows)]
const SEP: char = '\\';
#[cfg(not(windows))]
const SEP: char = '/';

/// One entry of a folder, as `os.scandir` sees it.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    /// `entry.is_dir()` (follows links; false when the check fails).
    pub is_dir: bool,
    /// `entry.is_file()` (follows links; false when the check fails).
    pub is_file: bool,
    /// An ordinary file or folder: not a link or another special entry
    /// (on Windows any reparse point), and its name could be read exactly.
    pub(crate) plain: bool,
}

/// What is known of a path without asking the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    Folder,
    File,
    /// There, but neither.
    Other,
    Missing,
}

/// The entries of a folder, in the order of the system.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    pub(crate) entries: Vec<Entry>,
    /// False when the folder could not be opened or read to the end.
    pub(crate) complete: bool,
    /// Name to position in `entries`.
    exact: HashMap<String, usize>,
    /// The ASCII names, without capital letters.
    folded: HashSet<String>,
    /// How many characters the other names have.
    not_ascii: HashSet<usize>,
}

impl Listing {
    pub(crate) fn new(entries: Vec<Entry>, complete: bool) -> Self {
        let mut listing = Self {
            complete,
            ..Self::default()
        };
        for (at, entry) in entries.iter().enumerate() {
            listing.exact.insert(entry.name.clone(), at);
            if entry.name.is_ascii() {
                listing.folded.insert(entry.name.to_ascii_lowercase());
            } else {
                listing.not_ascii.insert(entry.name.chars().count());
            }
        }
        listing.entries = entries;
        listing
    }

    /// What the disk would say of `name` in this folder; `None` when only
    /// the disk knows.
    fn find(&self, name: &str) -> Option<Known> {
        if !self.complete || !is_ordinary(name) {
            return None;
        }
        if let Some(entry) = self.exact.get(name).map(|at| &self.entries[*at]) {
            return entry.plain.then_some(if entry.is_dir {
                Known::Folder
            } else if entry.is_file {
                Known::File
            } else {
                Known::Other
            });
        }
        // The same name with other capital letters: Windows usually finds
        // it, but a folder can be told not to. Beyond ASCII only the file
        // system knows which letters are the same.
        let certain = name.is_ascii()
            && !name.contains('~') // a short name (`PROGRA~1`) is in no list
            && !self.folded.contains(&name.to_ascii_lowercase())
            && !self.not_ascii.contains(&name.len());
        certain.then_some(Known::Missing)
    }
}

/// A name the system takes as it is. Windows drops the dots and spaces at
/// the end, and reads some characters and names (`NUL`, `COM1`) in its own
/// way.
fn is_ordinary(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
        return false;
    }
    if !cfg!(windows) {
        return true;
    }
    if name.ends_with(['.', ' ']) || name.contains(|c: char| c < ' ' || r#"\:*?"<>|"#.contains(c)) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["con", "prn", "aux", "nul", "conin$", "conout$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || stem
            .get(..3)
            .is_some_and(|start| ["com", "lpt"].iter().any(|d| start.eq_ignore_ascii_case(d)))
            && stem.chars().count() == 4;
    !device
}

/// The folder a path is in and its name there. `None` for the paths that
/// are not a plain `folder\name`.
fn split(path: &str) -> Option<(&str, &str)> {
    if cfg!(windows) && path.contains('/') {
        return None;
    }
    let at = path.rfind(SEP)?;
    let (folder, name) = (&path[..at], &path[at + 1..]);
    if name.is_empty() {
        return None;
    }
    // The root keeps its separator: `C:` alone is another folder.
    if folder.is_empty() || folder.ends_with(':') {
        return Some((&path[..=at], name));
    }
    Some((folder, name))
}

#[derive(Default)]
struct Folder {
    listing: OnceLock<Arc<Listing>>,
    /// Questions about its entries so far.
    asked: AtomicU32,
}

/// What a search has read so far. See the top of the file.
#[derive(Default)]
pub struct Reads {
    folders: Mutex<HashMap<String, Arc<Folder>>>,
    kept: AtomicUsize,
    /// The drives where a game's folder is being read.
    busy_drives: Mutex<HashSet<String>>,
    drive_is_free: Condvar,
}

/// The turn of a game to read its own folder: ends when dropped.
pub(crate) struct Turn {
    reads: Arc<Reads>,
    drive: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.reads.busy_drives().remove(&self.drive);
        self.reads.drive_is_free.notify_all();
    }
}

/// Waits until no other game of this search reads its folder on the drive of
/// `path`. The other one stops soon after a Cancel, so the wait does too.
/// Never ask for a second turn while holding one.
pub(crate) fn game_folder(path: &str) -> Option<Turn> {
    let reads = Reads::current()?;
    // Elsewhere a path does not say its drive: one game at a time.
    let drive = if cfg!(windows) {
        crate::paths::nt::splitdrive(path).0.to_ascii_lowercase()
    } else {
        String::new()
    };
    let mut busy = reads.busy_drives();
    while busy.contains(&drive) {
        busy = reads
            .drive_is_free
            .wait(busy)
            .unwrap_or_else(PoisonError::into_inner);
    }
    busy.insert(drive.clone());
    drop(busy);
    Some(Turn { reads, drive })
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Reads>>> = const { RefCell::new(None) };
}

/// While it lives, this thread answers from the [`Reads`] it was made from.
pub struct Sharing {
    before: Option<Arc<Reads>>,
}

impl Drop for Sharing {
    fn drop(&mut self) {
        CURRENT.set(self.before.take());
    }
}

impl Reads {
    /// The disk reads of this thread go through `self` until the result is
    /// dropped.
    #[must_use = "sharing ends when this is dropped"]
    pub fn share(self: &Arc<Self>) -> Sharing {
        Sharing {
            before: CURRENT.replace(Some(Arc::clone(self))),
        }
    }

    pub(crate) fn current() -> Option<Arc<Self>> {
        CURRENT.with_borrow(Clone::clone)
    }

    fn busy_drives(&self) -> MutexGuard<'_, HashSet<String>> {
        self.busy_drives
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn folder(&self, path: &str) -> Arc<Folder> {
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(folder) = folders.get(path) {
            return Arc::clone(folder);
        }
        let folder = Arc::<Folder>::default();
        folders.insert(path.to_owned(), Arc::clone(&folder));
        folder
    }

    /// The list of `path` if it was read already.
    fn listed(&self, path: &str) -> Option<Arc<Listing>> {
        let folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        folders.get(path)?.listing.get().cloned()
    }

    /// The list of `path`, from the disk (`read`) only the first time. Two
    /// threads that want the same folder read it once.
    pub(crate) fn listing(&self, path: &str, read: impl Fn(&str) -> Listing) -> Arc<Listing> {
        if let Some(listing) = self.listed(path) {
            return listing;
        }
        if self.kept.load(Ordering::Relaxed) >= MAX_ENTRIES {
            return Arc::new(read(path));
        }
        let folder = self.folder(path);
        let listing = folder.listing.get_or_init(|| {
            let listing = read(path);
            self.kept
                .fetch_add(listing.entries.len() + 1, Ordering::Relaxed);
            Arc::new(listing)
        });
        Arc::clone(listing)
    }

    /// The list of `path` if it was read already, else read now and not
    /// kept: for the depths of a game's folder, which only one game reads.
    pub(crate) fn listing_once(&self, path: &str, read: impl Fn(&str) -> Listing) -> Arc<Listing> {
        self.listed(path).unwrap_or_else(|| Arc::new(read(path)))
    }

    /// What `path` is; `None` when the disk has to be asked.
    pub(crate) fn known(&self, path: &str, read: impl Fn(&str) -> Listing) -> Option<Known> {
        let (parent, name) = split(path)?;
        if let Some(listing) = self.listed(parent) {
            return listing.find(name);
        }
        if self.is_no_folder(parent) {
            return Some(Known::Missing);
        }
        if self.kept.load(Ordering::Relaxed) >= MAX_ENTRIES
            || self.folder(parent).asked.fetch_add(1, Ordering::Relaxed) + 1 < ASKED_BEFORE_LISTING
        {
            return None;
        }
        self.listing(parent, read).find(name)
    }

    /// The lists read so far say that `path` is not a folder: nothing can be
    /// in it.
    fn is_no_folder(&self, path: &str) -> bool {
        let Some((parent, name)) = split(path) else {
            return false;
        };
        match self.listed(parent) {
            Some(listing) => matches!(
                listing.find(name),
                Some(Known::Missing | Known::File | Known::Other)
            ),
            // Windows takes `Gone\..` away before it looks: what follows can
            // be there.
            None => name != ".." && self.is_no_folder(parent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool, plain: bool) -> Entry {
        Entry {
            name: name.to_owned(),
            is_dir,
            is_file: !is_dir,
            plain,
        }
    }

    #[test]
    fn a_list_answers_only_what_is_certain() {
        let listing = Listing::new(
            vec![
                entry("Saves", true, true),
                entry("a.sav", false, true),
                entry("Link", true, false),
                entry("Été", true, true),
            ],
            true,
        );
        assert_eq!(listing.find("Saves"), Some(Known::Folder));
        assert_eq!(listing.find("a.sav"), Some(Known::File));
        assert_eq!(listing.find("Été"), Some(Known::Folder));
        assert_eq!(listing.find("Nothing"), Some(Known::Missing));
        // Links, other capital letters, letters beyond ASCII, short names.
        for name in [
            "Link", "saves", "été", "Ünd", "Abc", "SAVES~1", "", ".", "..",
        ] {
            assert_eq!(listing.find(name), None, "{name}");
        }
        if cfg!(windows) {
            for name in ["Saves.", "Saves ", "NUL", "aux.txt", "com1", "a:b", "x*"] {
                assert_eq!(listing.find(name), None, "{name}");
            }
        }
        // A folder read only in part answers nothing.
        let part = Listing::new(vec![entry("Saves", true, true)], false);
        assert_eq!(part.find("Saves"), None);
        assert_eq!(part.find("Nothing"), None);
    }

    #[test]
    fn nothing_is_in_a_folder_that_is_not_there() {
        let base = if cfg!(windows) { r"C:\base" } else { "/base" };
        let at = |parts: &[&str]| {
            let mut path = base.to_owned();
            for part in parts {
                path.push(SEP);
                path.push_str(part);
            }
            path
        };
        let reads = Reads::default();
        let read = |path: &str| {
            assert_eq!(path, base, "only this folder is read");
            Listing::new(vec![entry("Here", true, true)], true)
        };
        reads.listing(base, read);
        assert_eq!(
            reads.known(&at(&["Gone", "Game"]), read),
            Some(Known::Missing)
        );
        assert_eq!(
            reads.known(&at(&["Gone", "Game", "Saves"]), read),
            Some(Known::Missing)
        );
        // `Gone\..` can be `base` again: only the disk knows.
        assert_eq!(
            reads.known(&at(&["Gone", "..", "Here", "Game"]), read),
            None
        );
        // `Here` was not read: the first questions go to the disk.
        assert_eq!(reads.known(&at(&["Here", "Game"]), read), None);
    }

    #[test]
    fn one_game_at_a_time_reads_its_folder_on_a_drive() {
        let reads = Arc::<Reads>::default();
        let _sharing = reads.share();
        let inside = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let (reads, inside) = (&reads, &inside);
                scope.spawn(move || {
                    let _sharing = reads.share();
                    for _ in 0..50 {
                        let _turn = game_folder(r"E:\Games\One");
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        if cfg!(windows) {
            // Another drive does not wait.
            let _one = game_folder(r"E:\Games\One");
            let _two = game_folder(r"F:\Games\Two");
        }
    }

    #[test]
    fn a_folder_asked_about_often_is_listed_once() {
        let base = if cfg!(windows) { r"C:\base" } else { "/base" };
        let reads = Reads::default();
        let times = AtomicUsize::new(0);
        let read = |_: &str| {
            times.fetch_add(1, Ordering::Relaxed);
            Listing::new(Vec::new(), true)
        };
        let asked = |name: &str| reads.known(&format!("{base}{SEP}{name}"), read);
        assert_eq!((asked("a"), asked("b")), (None, None));
        assert_eq!(asked("c"), Some(Known::Missing));
        assert_eq!(asked("d"), Some(Known::Missing));
        assert_eq!(times.load(Ordering::Relaxed), 1);
    }
}
