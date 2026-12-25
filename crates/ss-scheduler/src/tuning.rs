//! The times the scheduler works with. The 3.x values are kept where they
//! were a choice; the retry times are new (3.x either retried every tick or
//! never).

use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tuning {
    /// Longest wait between two steps, and how often the process list is
    /// read (3.x `CHECK_INTERVAL_MS`, 15 s).
    pub tick: Duration,
    /// The saves must stay unchanged this long to count as quiet (3.x
    /// `DEFAULT_SETTLE_SECONDS`, 3 s).
    pub settle: Duration,
    /// Longest wait for quiet saves; then the backup is skipped (3.x
    /// `DEFAULT_MAX_WAIT_SECONDS`, 45 s).
    pub quiet_max_wait: Duration,
    /// After saves that never got quiet: try again this much later.
    pub in_use_retry: Duration,
    /// After "another job runs": try again this much later.
    pub busy_retry: Duration,
    /// After a failure that can go away by itself (backup drive missing).
    pub failed_retry: Duration,
    /// No two automatic backups of one profile closer than this, except
    /// on game close (3.x `MIN_BACKUP_COOLDOWN_SEC`, 60 s).
    pub cooldown: Duration,
    /// No two uploads of one folder after automatic backups closer than
    /// this; then only the newest backup goes (3.x
    /// `AUTO_UPLOAD_COOLDOWN_SEC`, 15 min, to spare the cloud's API).
    pub upload_cooldown: Duration,
    /// First wait after a failed cloud job; doubles up to
    /// [`Tuning::cloud_retry_max`].
    pub cloud_retry_first: Duration,
    pub cloud_retry_max: Duration,
    /// A gap between two steps longer than this means the computer slept.
    pub resume_gap: Duration,
    /// After waking up, wait this long before backing up or syncing (disks
    /// and network come back first).
    pub resume_grace: Duration,
    /// How often the profiles and settings are read again.
    pub reload_every: Duration,
    /// How often the save folders are looked for.
    pub missing_every: Duration,
    /// A save folder must stay missing this long to be told.
    pub missing_confirm: Duration,
    /// Saves on a drive that is not there are told only after this long:
    /// a USB drive that is unplugged is not a problem.
    pub drive_away_told_after: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(15),
            settle: Duration::from_secs(3),
            quiet_max_wait: Duration::from_secs(45),
            in_use_retry: Duration::from_mins(1),
            busy_retry: Duration::from_secs(30),
            failed_retry: Duration::from_mins(5),
            cooldown: Duration::from_mins(1),
            upload_cooldown: Duration::from_mins(15),
            cloud_retry_first: Duration::from_mins(1),
            cloud_retry_max: Duration::from_mins(30),
            resume_gap: Duration::from_mins(2),
            resume_grace: Duration::from_mins(1),
            reload_every: Duration::from_mins(1),
            missing_every: Duration::from_mins(1),
            missing_confirm: Duration::from_mins(2),
            drive_away_told_after: Duration::from_hours(7 * 24),
        }
    }
}

impl Tuning {
    /// The wait before cloud retry number `attempt` (1 = first retry).
    pub(crate) fn cloud_retry(&self, attempt: u32) -> Duration {
        let factor = 1_u32 << attempt.saturating_sub(1).min(16);
        self.cloud_retry_first
            .saturating_mul(factor)
            .min(self.cloud_retry_max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_retries_double_up_to_the_cap() {
        let tuning = Tuning::default();
        let waits: Vec<u64> = (1..=7)
            .map(|a| tuning.cloud_retry(a).as_secs() / 60)
            .collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
    }
}
