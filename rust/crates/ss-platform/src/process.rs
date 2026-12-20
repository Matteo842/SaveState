//! The names of the running programs, for the automatic backup "when the
//! game closes". Only names are read: SaveState never opens, signals or
//! stops another process.
//!
//! - Windows: the system process list (through `sysinfo`), executable
//!   names such as `game.exe`.
//! - Linux: `/proc/<pid>/comm` and the program of `/proc/<pid>/cmdline`,
//!   so both the short name and the full executable name match. Wine and
//!   Proton games show up with Windows paths (`Z:\Games\Game.exe`).
//! - Other systems: [`ProcessError::Unsupported`].
//!
//! Every name is normalized with [`normalize_process_name`].

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Why the list could not be read. The caller must treat it as "unknown",
/// never as "nothing is running" (3.x returned an empty set on errors, so a
/// failed read looked like every game had just closed).
#[derive(Debug)]
pub enum ProcessError {
    /// This system has no process list SaveState can read.
    Unsupported,
    /// The list was read but came back empty: impossible on a running
    /// system (SaveState itself runs), so the read failed.
    Empty,
    Io(io::Error),
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("the process list is not available on this system"),
            Self::Empty => f.write_str("the process list came back empty"),
            Self::Io(error) => write!(f, "the process list cannot be read: {error}"),
        }
    }
}

impl std::error::Error for ProcessError {}

/// Gives the names of the running programs. Tests use a fake list.
pub trait ProcessList: Send + Sync {
    /// The normalized names of every running program.
    ///
    /// # Errors
    /// The list cannot be read (see [`ProcessError`]).
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError>;
}

/// The name as SaveState compares it: the last part of a path (both `/`
/// and `\` separate parts, so a Wine path written on Linux works), without
/// spaces around it, in lower case. 3.x used the path rules of the system
/// it ran on, so on Linux `C:\Games\Game.exe` never matched `game.exe`.
pub fn normalize_process_name(name: &str) -> String {
    let name = name.trim();
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.trim().to_lowercase()
}

/// Whether [`SystemProcesses`] can read the list on this system.
pub const fn is_supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// The real process list of this computer.
pub struct SystemProcesses {
    /// Made on first use and kept, so each read only refreshes it.
    #[cfg(windows)]
    system: std::sync::Mutex<Option<sysinfo::System>>,
}

impl SystemProcesses {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            system: std::sync::Mutex::new(None),
        }
    }
}

impl Default for SystemProcesses {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SystemProcesses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemProcesses").finish_non_exhaustive()
    }
}

impl ProcessList for SystemProcesses {
    #[cfg(windows)]
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
        let mut slot = self
            .system
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            let system = sysinfo::System::new()
                .map_err(|error| ProcessError::Io(io::Error::other(error.to_string())))?;
            *slot = Some(system);
        }
        let Some(system) = slot.as_mut() else {
            return Err(ProcessError::Unsupported);
        };
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let names: BTreeSet<String> = system
            .processes()
            .values()
            .map(|process| normalize_process_name(&process.name().to_string_lossy()))
            .filter(|name| !name.is_empty())
            .collect();
        non_empty(names)
    }

    #[cfg(target_os = "linux")]
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
        ProcFs::system().running_names()
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
        Err(ProcessError::Unsupported)
    }
}

/// Reads a `/proc` folder (Linux). Built on every system so the reading is
/// tested everywhere, on a fake `/proc` in a temporary folder.
#[derive(Debug, Clone)]
pub struct ProcFs {
    root: PathBuf,
}

impl ProcFs {
    /// The `/proc` of this system.
    pub fn system() -> Self {
        Self::at("/proc")
    }

    /// A `/proc`-like folder somewhere else (tests).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn names_of(dir: &Path, names: &mut BTreeSet<String>) {
        // The short name; Linux cuts it at 15 bytes.
        if let Ok(comm) = fs::read_to_string(dir.join("comm")) {
            let name = normalize_process_name(&comm);
            if !name.is_empty() {
                names.insert(name);
            }
        }
        // The program of the command line: the full name. A process can
        // end between the two reads; that is not an error.
        if let Ok(raw) = fs::read(dir.join("cmdline")) {
            let first = raw.split(|byte| *byte == 0).next().unwrap_or_default();
            let name = normalize_process_name(&String::from_utf8_lossy(first));
            if !name.is_empty() {
                names.insert(name);
            }
        }
    }
}

impl ProcessList for ProcFs {
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
        let entries = fs::read_dir(&self.root).map_err(ProcessError::Io)?;
        let mut names = BTreeSet::new();
        for entry in entries.flatten() {
            let is_pid = entry
                .file_name()
                .to_str()
                .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()));
            if is_pid {
                Self::names_of(&entry.path(), &mut names);
            }
        }
        non_empty(names)
    }
}

fn non_empty(names: BTreeSet<String>) -> Result<BTreeSet<String>, ProcessError> {
    if names.is_empty() {
        Err(ProcessError::Empty)
    } else {
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_compared_without_path_spaces_or_case() {
        assert_eq!(normalize_process_name("  Game.EXE "), "game.exe");
        assert_eq!(normalize_process_name("/usr/bin/RetroArch"), "retroarch");
        assert_eq!(normalize_process_name(""), "");
    }

    #[test]
    fn differs_from_3x_a_windows_path_is_cut_on_every_system() {
        // 3.x on Linux: os.path.basename kept the whole Wine path, so a
        // Proton game never matched the name typed in the profile.
        assert_eq!(
            normalize_process_name(r"Z:\Games\Hades\Hades.exe"),
            "hades.exe"
        );
        assert_eq!(normalize_process_name(r"C:/Games/Game.exe"), "game.exe");
    }

    /// `(pid, comm, cmdline)` of each fake process.
    type FakeEntry<'a> = (&'a str, Option<&'a str>, Option<&'a [u8]>);

    fn fake_proc(entries: &[FakeEntry<'_>]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (pid, comm, cmdline) in entries {
            let dir = root.path().join(pid);
            fs::create_dir(&dir).unwrap();
            if let Some(comm) = comm {
                fs::write(dir.join("comm"), format!("{comm}\n")).unwrap();
            }
            if let Some(cmdline) = cmdline {
                fs::write(dir.join("cmdline"), cmdline).unwrap();
            }
        }
        root
    }

    #[test]
    fn proc_gives_the_short_and_the_full_name() {
        let root = fake_proc(&[
            ("1", Some("systemd"), Some(b"/sbin/init\0splash\0")),
            // comm is cut at 15 bytes; the command line has the full name.
            (
                "42",
                Some("MyVeryLongGame."),
                Some(b"/games/MyVeryLongGame.x86_64\0--fullscreen\0"),
            ),
            // A Proton game.
            (
                "77",
                Some("Hades.exe"),
                Some(b"Z:\\Games\\Hades\\Hades.exe\0"),
            ),
            // Kernel threads have no command line.
            ("2", Some("kthreadd"), Some(b"")),
            // Not a process folder.
            ("self", Some("ignored"), None),
        ]);
        let names = ProcFs::at(root.path()).running_names().unwrap();
        for expected in [
            "systemd",
            "init",
            "myverylonggame.",
            "myverylonggame.x86_64",
            "hades.exe",
            "kthreadd",
        ] {
            assert!(names.contains(expected), "{expected} in {names:?}");
        }
        assert!(!names.contains("ignored"));
    }

    #[test]
    fn a_process_that_ended_while_reading_is_skipped() {
        let root = fake_proc(&[("10", Some("game"), None), ("11", None, None)]);
        let names = ProcFs::at(root.path()).running_names().unwrap();
        assert_eq!(names, BTreeSet::from(["game".to_owned()]));
    }

    #[test]
    fn differs_from_3x_an_unreadable_list_is_an_error_not_an_empty_list() {
        // 3.x returned an empty set, which read as "every game just closed".
        let missing = tempfile::tempdir().unwrap().path().join("nothing");
        assert!(matches!(
            ProcFs::at(&missing).running_names(),
            Err(ProcessError::Io(_))
        ));
        let empty = fake_proc(&[]);
        assert!(matches!(
            ProcFs::at(empty.path()).running_names(),
            Err(ProcessError::Empty)
        ));
    }

    #[test]
    fn this_system_lists_at_least_one_process() {
        if !is_supported() {
            return;
        }
        // Read-only: only names are read.
        let names = SystemProcesses::new().running_names().unwrap();
        assert!(!names.is_empty());
    }
}
