//! Before 4.0 touches the files of 3.x: their copy (`ss-store`
//! `backup-v3/`), and whether 3.x is open at the same time.

use std::sync::atomic::Ordering;

use jiff::ZonedDateTime;
use ss_store::{ConfigStore, LocationKind, SafetyCopy};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;
use crate::startup::StartupQuestion;

/// In a sandbox the real computer is not looked at: with this file in its
/// root, 3.x counts as open.
pub const SANDBOX_OLD_SAVESTATE_FILE_NAME: &str = "savestate-3x-running.txt";

/// `false` also when it cannot be known.
pub(crate) fn old_savestate_runs() -> bool {
    ss_platform::old_savestate::is_running().unwrap_or_else(|error| {
        tracing::debug!("Whether SaveState 3 is open is not known: {error}");
        false
    })
}

impl AppService {
    /// Every change of a configuration file starts here: the folder must be
    /// inside the sandbox (when there is one), and the files of 3.x must
    /// have their copy. Without it nothing may be written.
    pub(crate) fn before_change(&self, store: &ConfigStore) -> Result<(), ServiceError> {
        check(self.sandbox(), &store.location().dir)?;
        store.safety_copy(&ZonedDateTime::now())?;
        Ok(())
    }

    /// Makes the copy of the 3.x files when it is not there. Returns the
    /// newest one, or the question that says why there is none.
    pub(crate) fn startup_copy(
        &self,
        store: &ConfigStore,
    ) -> Result<Option<SafetyCopy>, Box<StartupQuestion>> {
        let made = check(self.sandbox(), &store.location().dir)
            .and_then(|()| Ok(store.safety_copy(&ZonedDateTime::now())?));
        match made {
            Ok(copy) => {
                if let Some(copy) = copy.as_ref().filter(|copy| copy.made) {
                    tracing::info!("Safety copy of the 3.x files: {}", copy.folder.display());
                }
                Ok(store.last_safety_copy())
            }
            Err(error) => {
                tracing::error!("No safety copy of the 3.x files, nothing is changed: {error}");
                Err(Box::new(StartupQuestion::SafetyCopyFailed {
                    folder: store.location().dir.display().to_string(),
                    detail: error.to_string(),
                }))
            }
        }
    }

    /// What to say about 3.x: once where the copy is, and at every start
    /// that 3.x is open.
    pub(crate) fn question_from_3x(
        &self,
        copy: Option<&SafetyCopy>,
        kind: &LocationKind,
    ) -> Option<StartupQuestion> {
        if self.old_savestate_seen.load(Ordering::SeqCst) {
            return None;
        }
        let copy = copy
            .filter(|copy| !copy.is_told())
            .map(|copy| copy.folder.display().to_string());
        // 3.x never uses the folder of a `--config-dir`.
        let running = matches!(kind, LocationKind::AppData | LocationKind::Portable { .. })
            && self.old_savestate_runs();
        (copy.is_some() || running).then_some(StartupQuestion::From3x { copy, running })
    }

    fn old_savestate_runs(&self) -> bool {
        match self.sandbox() {
            Some(sandbox) => sandbox
                .root()
                .join(SANDBOX_OLD_SAVESTATE_FILE_NAME)
                .is_file(),
            None => (self.old_savestate)(),
        }
    }

    /// The user read [`StartupQuestion::From3x`]: the place of the copy is
    /// not told again, and this run goes on also with 3.x open.
    pub fn from_3x_seen(&self) {
        self.old_savestate_seen.store(true, Ordering::SeqCst);
        if let Some(copy) = self.store().last_safety_copy()
            && let Err(error) = copy.mark_told()
        {
            tracing::warn!("The place of the safety copy is told again next time: {error}");
        }
    }

    /// Uses another way to know whether 3.x is open (tests).
    #[must_use]
    pub fn with_old_savestate(
        mut self,
        is_running: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        self.old_savestate = Box::new(is_running);
        self
    }
}
