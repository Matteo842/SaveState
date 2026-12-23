//! Where are the saves of this game? A 1:1 port of the 3.x detection:
//!
//! - [`windows`]: `save_path_finder.py` (the Windows engine);
//! - [`linux`]: `save_path_finder_linux.py` (the Linux engine);
//! - [`ini_scan`]: the INI scan of `DetectionWorkerThread.run()`
//!   (`gui/gui_utils.py`), which runs before the engine and merges its
//!   results.
//!
//! This is the only part of the 4.0 rewrite that copies 3.x exactly
//! (decision of Matteo, 2026-12-13, `docs/rust-rewrite/03-piano-migrazione.md`
//! §1): every rule, list, threshold, score and order is the one of 3.x,
//! years of tuning on real games. A difference from 3.x is a porting bug.
//! What a search reads from the disk is kept only for that search ([`Reads`]):
//! it changes how fast the answers come, never the answers.
//!
//! The only exceptions: five 3.x bugs found while porting are fixed here
//! (bugs a, b, d, e and f of `detect-notes.md` section 1, decision of
//! Matteo, 2026-12-20). Each one is marked "Differs from 3.x on purpose"
//! in the code and has a `differs_from_3x_*` test.
//!
//! The two engines stay two, as in 3.x. The crate reads the disk but never
//! writes to it.

pub mod config;
mod configparser;
#[doc(hidden)]
pub mod fixture;
pub mod fsx;
pub mod fuzz;
pub mod ini_scan;
pub mod linux;
pub mod paths;
pub mod py;
mod reads;
pub mod windows;

use std::time::Instant;

use py::Environ;
pub use reads::{Reads, Sharing};

/// One part of a search, for the log (`DEBUG`): how long it took and how
/// much it read. Changes nothing in the search.
pub(crate) struct Phase<'a> {
    name: &'a str,
    start: Instant,
    looked: u64,
}

impl<'a> Phase<'a> {
    pub(crate) fn start(name: &'a str) -> Self {
        ss_log::step(|| name.to_owned());
        Self {
            name,
            start: Instant::now(),
            looked: ss_log::looked(),
        }
    }

    /// `kept`: the folders kept so far by the whole search.
    pub(crate) fn end(self, kept: usize) {
        tracing::debug!(
            "Searched {}: {}, {}, {} so far",
            self.name,
            ss_log::took(self.start.elapsed()),
            ss_log::count(ss_log::looked() - self.looked, "folder read"),
            ss_log::count(kept, "possible save folder"),
        );
    }
}

/// What the finders read from the outside world, passed in by the caller
/// (3.x read them from `os.environ` and the registry).
#[derive(Debug, Clone)]
pub struct DetectEnv {
    /// The environment variables (`USERPROFILE`, `APPDATA`, `LOCALAPPDATA`,
    /// `PUBLIC`, `ProgramData`, `HOME`, `XDG_*`, ...).
    pub environ: Environ,
    /// What 3.x `common.steam_utils.get_steam_install_path()` returns (the
    /// registry on Windows), `None` when Steam is not found.
    pub steam_install_path: Option<String>,
}

/// One installed Steam game, as in 3.x `installed_steam_games_dict`
/// (`{appid: {"name": ...}}`, in the dict's order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamGame {
    pub appid: String,
    pub name: String,
}

/// A save folder candidate: 3.x `(path, score, has_saves)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: String,
    pub score: i64,
    pub has_saves: bool,
}

/// 3.x `cancellation_manager.check_cancelled()`.
pub trait Cancel {
    fn check_cancelled(&self) -> bool;
}

impl Cancel for std::sync::atomic::AtomicBool {
    fn check_cancelled(&self) -> bool {
        self.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// An exception that 3.x would raise out of the finder (the caller shows
/// it as "Error during heuristic search: ..."). Only file-system calls that
/// 3.x does not guard can raise.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Raised(pub String);

/// `self._is_cancelled()`: a missing manager is never cancelled.
pub(crate) fn is_cancelled(cancel: Option<&dyn Cancel>) -> bool {
    cancel.is_some_and(Cancel::check_cancelled)
}
