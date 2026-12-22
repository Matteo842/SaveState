//! [`Scheduler`]: the rules of the automatic backup as a state machine.
//! [`Scheduler::step`] looks at the clock, the process list and the file
//! events, runs at most one job through the [`Host`], and says how long to
//! wait before the next step. It never sleeps itself, so tests drive it with
//! a fake clock; [`crate::run`] is the loop that waits between steps.
//!
//! The rules, per profile (`auto_backup` of 3.x):
//! - `interval_changed` and `interval_fixed`: every interval the saves are
//!   looked at; a backup is made only if they changed since the last one.
//!   For `interval_fixed` that was a deliberate 3.x choice (a copy of the
//!   same save would only push an older backup out of the rotation); both
//!   modes count the interval from the last look or backup.
//! - `process_close`: when one of the processes stops running, a backup is
//!   made if the saves changed during the session.
//! - Before any backup the saves must be quiet: unchanged for a few
//!   seconds, waiting at most 45 s. Saves that keep changing are not
//!   archived (a half-written save would be a corrupt backup); the backup
//!   is tried again a minute later, also after a game close.
//! - Saves that are not there are never "unchanged": no backup is tried
//!   until they are back, and the user is told once (see
//!   [`crate::missing`]).
//! - One backup at a time; cloud jobs only when no backup waits.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ss_model::AutoBackupMode;
use ss_platform::process::ProcessList;

use crate::clock::{Clock, Timeline};
use crate::cloud::CloudState;
use crate::events::{SchedulerEvent, SchedulerSink, Trigger};
use crate::files::{Fingerprint, Mark, changed, newest_backup};
use crate::host::{BackupOutcome, Host, Snapshot};
use crate::missing::{MissingWatch, any_missing};
use crate::profiles::{Watched, watched_profiles};
use crate::status::{CloudStatus, NextRun, ProfileStatus, StatusView};
use crate::tuning::Tuning;
use crate::watch::ChangeFeed;

#[derive(Debug, Clone, Copy)]
struct Pending {
    trigger: Trigger,
    not_before: Duration,
}

#[derive(Debug, Clone)]
struct Settling {
    trigger: Trigger,
    started: Duration,
    /// The last look at the files.
    print: Fingerprint,
    /// When to look again.
    look_at: Duration,
    /// Two looks in a row were the same: ready to back up.
    quiet: bool,
}

#[derive(Debug, Clone)]
struct ProfileState {
    watched: Watched,
    /// Last look or backup (interval modes).
    last_ref: Duration,
    last_backup: Option<Duration>,
    /// `process_close`: seen running at the last read (`None`: not known).
    running: Option<bool>,
    pending: Option<Pending>,
    settling: Option<Settling>,
    /// The files at the last backup made here, or at the start of the game.
    mark: Option<Mark>,
    /// Events are trusted for every path and none came since the last
    /// look: the files are as they were then.
    clean: bool,
    /// A watched root itself was removed or moved: not trusted until it is
    /// watched again.
    root_lost: bool,
    /// The result of the last look (for the status view).
    changed: Option<bool>,
}

impl ProfileState {
    fn new(watched: Watched, now: Duration) -> Self {
        Self {
            watched,
            last_ref: now,
            last_backup: None,
            running: None,
            pending: None,
            settling: None,
            mark: None,
            clean: false,
            root_lost: false,
            changed: None,
        }
    }

    fn trigger(&self) -> Trigger {
        match self.watched.mode {
            AutoBackupMode::IntervalChanged => Trigger::Interval,
            AutoBackupMode::IntervalFixed => Trigger::Schedule,
            AutoBackupMode::ProcessClose => Trigger::GameClosed,
        }
    }

    fn is_interval(&self) -> bool {
        self.watched.mode != AutoBackupMode::ProcessClose
    }

    fn touches(&self, path: &std::path::Path) -> bool {
        self.watched
            .paths
            .iter()
            .any(|root| path.starts_with(root) || root.starts_with(path))
    }

    fn name(&self) -> String {
        self.watched.name.clone()
    }
}

/// The automatic backup and cloud sync timing for one run of the program.
pub struct Scheduler {
    tuning: Tuning,
    clock: Arc<dyn Clock>,
    timeline: Timeline,
    time_zone: TimeZone,
    processes: Box<dyn ProcessList>,
    feed: Box<dyn ChangeFeed>,
    profiles: Vec<ProfileState>,
    /// Paths whose events are trusted (from the last watch).
    trusted: BTreeSet<PathBuf>,
    cloud: CloudState,
    /// The missing save folders (`None`: the records of the last run were
    /// not asked yet).
    missing: Option<MissingWatch>,
    next_missing: Duration,
    loaded: bool,
    next_reload: Duration,
    next_poll: Duration,
    hold_until: Duration,
    /// The last read of the process list worked (`None`: not read yet).
    process_list_ok: Option<bool>,
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("profiles", &self.profiles.len())
            .field("now", &self.timeline.now())
            .finish_non_exhaustive()
    }
}

impl Scheduler {
    /// A scheduler that has not read the configuration yet (the first
    /// [`Scheduler::step`] does).
    pub fn new(
        clock: Arc<dyn Clock>,
        processes: Box<dyn ProcessList>,
        feed: Box<dyn ChangeFeed>,
        tuning: Tuning,
    ) -> Self {
        let timeline = Timeline::new(clock.now());
        Self {
            tuning,
            clock,
            timeline,
            time_zone: TimeZone::system(),
            processes,
            feed,
            profiles: Vec::new(),
            trusted: BTreeSet::new(),
            cloud: CloudState::new(),
            missing: None,
            next_missing: Duration::ZERO,
            loaded: false,
            next_reload: Duration::ZERO,
            next_poll: Duration::ZERO,
            hold_until: Duration::ZERO,
            process_list_ok: None,
        }
    }

    /// The time zone of backup names (tests use UTC).
    #[must_use]
    pub fn with_time_zone(mut self, time_zone: TimeZone) -> Self {
        self.time_zone = time_zone;
        self
    }

    /// Read the configuration again at the next step (the GUI calls this
    /// after the user saved a profile or the cloud settings).
    pub fn request_reload(&mut self) {
        self.next_reload = self.timeline.now();
    }

    /// One step: read the clock, the configuration (every minute), the
    /// events and the process list; run at most one job. Returns how long
    /// to wait before the next step (zero: step again at once).
    pub fn step(&mut self, host: &dyn Host, sink: &dyn SchedulerSink) -> Duration {
        let advance = self
            .timeline
            .advance(self.clock.now(), self.tuning.resume_gap);
        let mut now = advance.now;
        if let Some(away) = advance.resumed_after
            && self.loaded
        {
            self.hold_until = now + self.tuning.resume_grace;
            self.next_poll = now;
            if let Some(missing) = &mut self.missing {
                missing.forget_seen();
            }
            sink.emit(SchedulerEvent::Resumed {
                away_seconds: away.as_secs(),
            });
        }
        if now >= self.next_reload {
            let snapshot = host.snapshot();
            now = self.timeline.catch_up(self.clock.now());
            self.apply(&snapshot, now, sink);
            self.next_reload = now + self.tuning.reload_every;
        }
        self.take_events(now);
        if now >= self.next_poll {
            self.poll_processes(now, sink);
            self.next_poll = now + self.tuning.tick;
        }
        if now >= self.hold_until {
            if now >= self.next_missing {
                self.look_for_missing(now, host, sink);
                self.next_missing = now + self.tuning.missing_every;
            }
            self.check_intervals(now, sink);
            self.start_settling(now, sink);
            self.advance_settling(now, sink);
            if self.run_one_backup(host, sink) {
                return Duration::ZERO;
            }
            let waiting = self
                .profiles
                .iter()
                .any(|p| p.settling.is_some() || p.pending.is_some_and(|p| p.not_before <= now));
            if !waiting && self.cloud.run_due(now, host, &self.tuning, sink) {
                self.timeline.catch_up(self.clock.now());
                return Duration::ZERO;
            }
        }
        self.wait_time()
    }

    /// Takes a new configuration. Profiles that keep the same trigger keep
    /// their timers and process state (as 3.x did on a reload).
    fn apply(&mut self, snapshot: &Snapshot, now: Duration, sink: &dyn SchedulerSink) {
        let watched = watched_profiles(&snapshot.profiles, &snapshot.backup_root);
        let mut old = std::mem::take(&mut self.profiles);
        let mut changed_set = !self.loaded;
        for profile in watched {
            let kept = old
                .iter()
                .position(|state| state.watched.id == profile.id)
                .map(|at| old.swap_remove(at))
                .filter(|state| state.watched.same_trigger(&profile));
            if let Some(mut state) = kept {
                state.watched = profile;
                self.profiles.push(state);
            } else {
                self.profiles.push(ProfileState::new(profile, now));
                changed_set = true;
            }
        }
        changed_set |= !old.is_empty();
        self.cloud.apply(snapshot.cloud, now);
        let paths: Vec<PathBuf> = self
            .profiles
            .iter()
            .flat_map(|p| p.watched.paths.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.trusted = self.feed.watch(&paths);
        for profile in &mut self.profiles {
            profile.root_lost = false;
        }
        self.loaded = true;
        if changed_set {
            sink.emit(SchedulerEvent::Watching {
                profiles: self.profiles.iter().map(ProfileState::name).collect(),
            });
        }
    }

    fn is_trusted(&self, profile: &ProfileState) -> bool {
        !profile.root_lost
            && !profile.watched.paths.is_empty()
            && profile
                .watched
                .paths
                .iter()
                .all(|p| self.trusted.contains(p))
    }

    fn take_events(&mut self, now: Duration) {
        let changes = self.feed.drain();
        if changes.is_empty() {
            return;
        }
        for profile in &mut self.profiles {
            let hit = changes.overflow || changes.paths.iter().any(|p| profile.touches(p));
            let lost = changes.lost.iter().any(|p| profile.touches(p))
                || changes
                    .paths
                    .iter()
                    .any(|p| profile.watched.paths.iter().any(|root| root.starts_with(p)));
            if hit || lost {
                profile.clean = false;
                if let Some(settling) = profile.settling.as_mut().filter(|s| !s.quiet) {
                    // Still being written: wait a full settle time again
                    // instead of looking at the files now.
                    settling.look_at = settling.look_at.max(now + self.tuning.settle);
                }
            }
            if lost {
                profile.root_lost = true;
            }
        }
    }

    /// Looks whether the save folders are still there and tells what is
    /// new. The records are kept before the user is told: better one
    /// notification lost than the same one at every start.
    fn look_for_missing(&mut self, now: Duration, host: &dyn Host, sink: &dyn SchedulerSink) {
        let missing = self
            .missing
            .get_or_insert_with(|| MissingWatch::new(host.missing()));
        let found = missing.look(
            self.profiles.iter().map(|p| &p.watched),
            now,
            self.clock.now().wall,
            &self.tuning,
        );
        if found.changed {
            host.keep_missing(missing.records());
        }
        for (kind, profiles) in found.news {
            sink.emit(SchedulerEvent::SavesMissing { kind, profiles });
        }
    }

    fn poll_processes(&mut self, now: Duration, sink: &dyn SchedulerSink) {
        let watching = self.profiles.iter().any(|p| {
            p.watched.mode == AutoBackupMode::ProcessClose && !p.watched.process_names.is_empty()
        });
        if !watching {
            return;
        }
        let names = match self.processes.running_names() {
            Ok(names) => {
                self.process_list_ok = Some(true);
                names
            }
            Err(error) => {
                // Unknown is not "closed": nothing changes until a read
                // works (3.x read an error as an empty list, so every game
                // looked closed).
                if self.process_list_ok != Some(false) {
                    sink.emit(SchedulerEvent::ProcessListFailed {
                        message: error.to_string(),
                    });
                }
                self.process_list_ok = Some(false);
                return;
            }
        };
        for index in 0..self.profiles.len() {
            let profile = &self.profiles[index];
            if profile.watched.mode != AutoBackupMode::ProcessClose
                || profile.watched.process_names.is_empty()
            {
                continue;
            }
            let running = profile
                .watched
                .process_names
                .iter()
                .any(|n| names.contains(n));
            match (profile.running, running) {
                (Some(true), false) => {
                    let profile = &mut self.profiles[index];
                    sink.emit(SchedulerEvent::GameClosed {
                        profile: profile.name(),
                    });
                    if profile.pending.is_none() {
                        profile.pending = Some(Pending {
                            trigger: Trigger::GameClosed,
                            not_before: now,
                        });
                    }
                }
                (before, true) if before != Some(true) => {
                    // The files as the session starts: what the game writes
                    // from now on counts as a change, whatever its time.
                    let mark = self.mark_now(index);
                    let profile = &mut self.profiles[index];
                    profile.mark = Some(mark);
                    if before == Some(false) {
                        sink.emit(SchedulerEvent::GameStarted {
                            profile: profile.name(),
                        });
                    }
                }
                _ => {}
            }
            self.profiles[index].running = Some(running);
        }
    }

    fn mark_now(&self, index: usize) -> Mark {
        let watched = &self.profiles[index].watched;
        Mark {
            print: Fingerprint::read(&watched.paths),
            newest_backup: newest_backup(&watched.profile_dir, &self.time_zone)
                .ok()
                .flatten(),
        }
    }

    /// Whether the saves of profile `index` changed since its last backup.
    fn has_changed(&mut self, index: usize, print: Option<&Fingerprint>) -> bool {
        let profile = &self.profiles[index];
        let newest = newest_backup(&profile.watched.profile_dir, &self.time_zone)
            .ok()
            .flatten();
        let changed = if newest.is_none() {
            true
        } else if let Some(print) = print {
            changed(
                print,
                newest,
                profile.mark.as_ref(),
                profile.watched.shared_folder,
            )
            .is_some()
        } else if profile.clean && self.is_trusted(profile) {
            // No event since the last look, which found nothing new.
            false
        } else {
            let print = Fingerprint::read(&profile.watched.paths);
            changed(
                &print,
                newest,
                profile.mark.as_ref(),
                profile.watched.shared_folder,
            )
            .is_some()
        };
        let trusted = self.is_trusted(&self.profiles[index]);
        let profile = &mut self.profiles[index];
        profile.changed = Some(changed);
        // Clean only after a look that found nothing to back up: a change
        // that was not backed up (the backup failed) must be found again.
        profile.clean = trusted && !changed;
        changed
    }

    fn check_intervals(&mut self, now: Duration, sink: &dyn SchedulerSink) {
        for index in 0..self.profiles.len() {
            let profile = &self.profiles[index];
            if !profile.is_interval()
                || profile.pending.is_some()
                || profile.settling.is_some()
                || now < profile.last_ref + profile.watched.interval
            {
                continue;
            }
            if any_missing(&profile.watched.paths) {
                // Neither changed nor unchanged: look again later.
                let profile = &mut self.profiles[index];
                profile.last_ref = now;
                profile.changed = None;
                profile.clean = false;
                continue;
            }
            if self.has_changed(index, None) {
                let cooldown = self.tuning.cooldown;
                let profile = &mut self.profiles[index];
                let after_cooldown = profile.last_backup.map_or(now, |last| last + cooldown);
                profile.pending = Some(Pending {
                    trigger: profile.trigger(),
                    not_before: now.max(after_cooldown),
                });
            } else {
                let profile = &mut self.profiles[index];
                profile.last_ref = now;
                sink.emit(SchedulerEvent::Unchanged {
                    profile: profile.name(),
                    trigger: profile.trigger(),
                });
            }
        }
    }

    fn start_settling(&mut self, now: Duration, sink: &dyn SchedulerSink) {
        for index in 0..self.profiles.len() {
            let profile = &self.profiles[index];
            let Some(pending) = profile.pending else {
                continue;
            };
            if profile.settling.is_some() || pending.not_before > now {
                continue;
            }
            if any_missing(&profile.watched.paths) {
                // The engine backs up all the paths or none, and a backup
                // without some of the saves would push a complete one out
                // of the rotation. The session is not forgotten: if the
                // saves come back they are looked at.
                let retry = self.tuning.failed_retry;
                if let Some(pending) = self.profiles[index].pending.as_mut() {
                    pending.not_before = now + retry;
                }
                continue;
            }
            let print = Fingerprint::read(&profile.watched.paths);
            if pending.trigger == Trigger::GameClosed && !self.has_changed(index, Some(&print)) {
                // The game did not save: a copy of the same save would only
                // push an older backup out of the rotation.
                let profile = &mut self.profiles[index];
                profile.pending = None;
                sink.emit(SchedulerEvent::Unchanged {
                    profile: profile.name(),
                    trigger: Trigger::GameClosed,
                });
                continue;
            }
            self.profiles[index].settling = Some(Settling {
                trigger: pending.trigger,
                started: now,
                print,
                look_at: now + self.tuning.settle,
                quiet: false,
            });
        }
    }

    fn advance_settling(&mut self, now: Duration, sink: &dyn SchedulerSink) {
        let tuning = self.tuning.clone();
        for profile in &mut self.profiles {
            let Some(settling) = profile.settling.as_mut() else {
                continue;
            };
            if settling.quiet || now < settling.look_at {
                continue;
            }
            let print = Fingerprint::read(&profile.watched.paths);
            if print == settling.print && print.is_complete() {
                settling.quiet = true;
                settling.print = print;
            } else if now.saturating_sub(settling.started) >= tuning.quiet_max_wait {
                profile.settling = None;
                if let Some(pending) = profile.pending.as_mut() {
                    pending.not_before = now + tuning.in_use_retry;
                }
                sink.emit(SchedulerEvent::InUse {
                    profile: profile.name(),
                    retry_in_seconds: tuning.in_use_retry.as_secs(),
                });
            } else {
                settling.print = print;
                settling.look_at = now + tuning.settle;
            }
        }
    }

    /// Runs the backup of the profile that has been quiet the longest.
    fn run_one_backup(&mut self, host: &dyn Host, sink: &dyn SchedulerSink) -> bool {
        let Some(index) = self
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| p.settling.as_ref().is_some_and(|s| s.quiet))
            .min_by_key(|(_, p)| p.settling.as_ref().map(|s| s.started))
            .map(|(index, _)| index)
        else {
            return false;
        };
        let id = self.profiles[index].watched.id;
        let outcome = host.backup(id);
        let now = self.timeline.catch_up(self.clock.now());
        let tuning = self.tuning.clone();
        let newest = newest_backup(&self.profiles[index].watched.profile_dir, &self.time_zone)
            .ok()
            .flatten();
        let trusted = self.is_trusted(&self.profiles[index]);
        let profile = &mut self.profiles[index];
        let Some(settling) = profile.settling.take() else {
            return false;
        };
        match outcome {
            BackupOutcome::Done { archive } => {
                profile.pending = None;
                profile.last_backup = Some(now);
                profile.last_ref = now;
                profile.changed = Some(false);
                profile.clean = trusted;
                profile.mark = Some(Mark {
                    print: settling.print,
                    newest_backup: newest,
                });
                sink.emit(SchedulerEvent::BackupDone {
                    profile: profile.name(),
                    trigger: settling.trigger,
                    archive: archive.display().to_string(),
                });
                if profile.watched.sync_online {
                    let folder = profile.watched.folder.clone();
                    self.cloud.want_upload(&folder, now, &tuning, sink);
                }
            }
            BackupOutcome::Busy => {
                if let Some(pending) = profile.pending.as_mut() {
                    pending.not_before = now + tuning.busy_retry;
                }
            }
            BackupOutcome::NotDone {
                code,
                message,
                retry,
            } => {
                let retry_in = if retry {
                    if let Some(pending) = profile.pending.as_mut() {
                        pending.not_before = now + tuning.failed_retry;
                    }
                    Some(tuning.failed_retry.as_secs())
                } else {
                    profile.pending = None;
                    profile.last_ref = now;
                    None
                };
                sink.emit(SchedulerEvent::BackupNotDone {
                    profile: profile.name(),
                    code,
                    message,
                    retry_in_seconds: retry_in,
                });
            }
        }
        true
    }

    /// The time of the next thing to do, as a wait from now.
    fn wait_time(&self) -> Duration {
        let now = self.timeline.now();
        let mut next = now + self.tuning.tick;
        let mut due = |at: Duration| next = next.min(at.max(self.hold_until));
        due(self.next_reload);
        due(self.next_missing);
        for profile in &self.profiles {
            if let Some(settling) = &profile.settling {
                due(settling.look_at);
            } else if let Some(pending) = profile.pending {
                due(pending.not_before);
            } else if profile.is_interval() {
                due(profile.last_ref + profile.watched.interval);
            }
        }
        if let Some(at) = self.cloud.next_due(&self.tuning) {
            due(at);
        }
        next.saturating_sub(now)
    }

    /// Looks at everything once without running anything: the process
    /// list and, for every profile, whether its saves changed. For a
    /// "what would run when" view.
    pub fn preview(&mut self, host: &dyn Host, sink: &dyn SchedulerSink) -> StatusView {
        let now = self.timeline.advance(self.clock.now(), Duration::MAX).now;
        let snapshot = host.snapshot();
        self.apply(&snapshot, now, sink);
        self.next_reload = now + self.tuning.reload_every;
        self.poll_processes(now, sink);
        for index in 0..self.profiles.len() {
            let print = Fingerprint::read(&self.profiles[index].watched.paths);
            self.has_changed(index, Some(&print));
        }
        self.status()
    }

    /// What will run when.
    pub fn status(&self) -> StatusView {
        let now = self.timeline.now();
        let wall = self.clock.now().wall;
        let at = |t: Duration| -> String {
            let ahead = t.saturating_sub(now);
            wall.saturating_add(ahead).unwrap_or(wall).to_string()
        };
        let profiles = self
            .profiles
            .iter()
            .map(|p| {
                let next = if p.settling.is_some() {
                    NextRun::WaitingForQuiet
                } else if let Some(pending) = p.pending {
                    if pending.not_before <= now {
                        NextRun::WaitingForQuiet
                    } else {
                        NextRun::RetryAt {
                            at: at(pending.not_before.max(self.hold_until)),
                        }
                    }
                } else if p.is_interval() {
                    NextRun::CheckAt {
                        at: at((p.last_ref + p.watched.interval).max(self.hold_until)),
                    }
                } else if p.watched.process_names.is_empty() {
                    NextRun::NoProcessNames
                } else {
                    NextRun::OnGameClose { running: p.running }
                };
                ProfileStatus {
                    id: p.watched.id.to_string(),
                    name: p.watched.name.clone(),
                    mode: p.watched.mode.as_str(),
                    interval_minutes: p.watched.interval.as_secs() / 60,
                    process_names: p.watched.process_names.clone(),
                    sync_online: p.watched.sync_online,
                    next,
                    changed: p.changed,
                }
            })
            .collect();
        let timing = self.cloud.timing();
        StatusView {
            profiles,
            cloud: CloudStatus {
                startup_sync: timing.startup_sync,
                periodic_hours: timing
                    .periodic_interval()
                    .map(|every| every.as_secs_f64() / 3600.0),
                next_sync: self
                    .cloud
                    .next_sync()
                    .map(|(t, _)| at(t.max(self.hold_until))),
                pending_uploads: self
                    .cloud
                    .pending_uploads(&self.tuning)
                    .into_iter()
                    .map(|(folder, t)| (folder.as_str().to_owned(), at(t.max(self.hold_until))))
                    .collect(),
            },
            process_list: self.process_list_ok,
            held_until: (self.hold_until > now).then(|| at(self.hold_until)),
        }
    }

    /// The wall time `wait` from now (for messages).
    pub fn wall_after(&self, wait: Duration) -> Timestamp {
        let wall = self.clock.now().wall;
        wall.saturating_add(wait).unwrap_or(wall)
    }
}
