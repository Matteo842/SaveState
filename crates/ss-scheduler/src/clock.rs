//! Time for the scheduler. Every rule reads the time through [`Clock`], so
//! tests use a [`FakeClock`] and never sleep.
//!
//! Two clocks are read together:
//! - the monotonic clock, which never jumps when the user (or the network)
//!   changes the time of day;
//! - the wall clock, which keeps counting while the computer sleeps.
//!
//! [`Timeline`] turns them into "scheduler time": time asleep counts toward
//! an interval (on Linux the monotonic clock stops during a suspend, so
//! 3.x checked an hourly profile one hour after waking up, not right away),
//! and a change of the time of day moves nothing.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;

/// One reading of both clocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// Monotonic time since the clock was made.
    pub monotonic: Duration,
    /// The time of day (UTC).
    pub wall: Timestamp,
}

/// Gives the time. Must be cheap: read several times per step.
pub trait Clock: Send + Sync {
    fn now(&self) -> Moment;
}

/// The computer's clocks.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Moment {
        Moment {
            monotonic: self.start.elapsed(),
            wall: Timestamp::now(),
        }
    }
}

/// A clock moved by hand, for tests.
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<Moment>,
}

impl FakeClock {
    /// Starts at `wall`, monotonic zero.
    pub fn starting_at(wall: Timestamp) -> Self {
        Self {
            now: Mutex::new(Moment {
                monotonic: Duration::ZERO,
                wall,
            }),
        }
    }

    fn change(&self, f: impl FnOnce(&mut Moment)) {
        f(&mut self.now.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// Time passes normally (both clocks). Also what a Windows sleep looks
    /// like: the monotonic clock keeps counting there.
    pub fn advance(&self, by: Duration) {
        self.change(|now| {
            now.monotonic += by;
            now.wall = now.wall.saturating_add(by).unwrap_or(now.wall);
        });
    }

    /// A Linux suspend: the wall clock moves, the monotonic clock stops.
    pub fn suspend(&self, by: Duration) {
        self.change(|now| now.wall = now.wall.saturating_add(by).unwrap_or(now.wall));
    }

    /// The time of day is changed (by the user, or by a time server).
    pub fn set_wall(&self, wall: Timestamp) {
        self.change(|now| now.wall = wall);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Moment {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What one reading of the clocks meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Advance {
    /// Scheduler time now.
    pub now: Duration,
    /// The scheduler was not running for this long (sleep, suspend, a
    /// frozen process): set when the gap is much longer than a step.
    pub resumed_after: Option<Duration>,
}

/// Scheduler time: starts at zero and only moves forward.
#[derive(Debug, Clone)]
pub(crate) struct Timeline {
    last: Moment,
    now: Duration,
}

/// A wall clock that moved this much more than the monotonic clock means
/// a suspend, not a small correction by a time server.
const SUSPEND_SLACK: Duration = Duration::from_mins(1);

impl Timeline {
    pub(crate) fn new(start: Moment) -> Self {
        Self {
            last: start,
            now: Duration::ZERO,
        }
    }

    pub(crate) fn now(&self) -> Duration {
        self.now
    }

    /// Moves to `moment`. `resume_gap`: a gap longer than this is a
    /// resume.
    pub(crate) fn advance(&mut self, moment: Moment, resume_gap: Duration) -> Advance {
        let monotonic = moment.monotonic.saturating_sub(self.last.monotonic);
        let wall = moment.wall.duration_since(self.last.wall);
        // The wall clock moved ahead of the monotonic clock by much more
        // than a correction: the monotonic clock stopped (Linux suspend).
        // A wall clock set back, or set ahead while running, moves nothing
        // more than the monotonic time.
        let elapsed = match Duration::try_from(wall) {
            Ok(wall) if wall > monotonic.saturating_add(SUSPEND_SLACK) => {
                // A wall clock set forward by the user also lands here; it
                // costs at most one early look, never a duplicate backup.
                wall
            }
            _ => monotonic,
        };
        self.last = moment;
        self.now = self.now.saturating_add(elapsed);
        Advance {
            now: self.now,
            resumed_after: (elapsed > resume_gap).then_some(elapsed),
        }
    }

    /// Moves to `moment` after work the scheduler did itself (a backup can
    /// take minutes): never a resume.
    pub(crate) fn catch_up(&mut self, moment: Moment) -> Duration {
        let advance = self.advance(moment, Duration::MAX);
        advance.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Timestamp {
        "2026-12-20T10:00:00Z".parse().unwrap()
    }

    const GAP: Duration = Duration::from_mins(2);

    #[test]
    fn normal_time_moves_the_timeline() {
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.advance(Duration::from_secs(15));
        let advance = timeline.advance(clock.now(), GAP);
        assert_eq!(advance.now, Duration::from_secs(15));
        assert_eq!(advance.resumed_after, None);
    }

    #[test]
    fn a_windows_sleep_is_a_resume() {
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.advance(Duration::from_hours(8));
        let advance = timeline.advance(clock.now(), GAP);
        assert_eq!(advance.now, Duration::from_hours(8));
        assert_eq!(advance.resumed_after, Some(Duration::from_hours(8)));
    }

    #[test]
    fn differs_from_3x_time_suspended_on_linux_counts() {
        // 3.x used time.monotonic(), which stops during a Linux suspend:
        // an hourly check came one hour after waking up.
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.suspend(Duration::from_hours(8));
        clock.advance(Duration::from_secs(15));
        let advance = timeline.advance(clock.now(), GAP);
        assert_eq!(
            advance.now,
            Duration::from_hours(8) + Duration::from_secs(15)
        );
        assert!(advance.resumed_after.is_some());
    }

    #[test]
    fn a_clock_set_back_moves_nothing_back() {
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.advance(Duration::from_mins(1));
        timeline.advance(clock.now(), GAP);
        clock.set_wall("2026-12-20T07:00:00Z".parse().unwrap());
        clock.advance(Duration::from_secs(15));
        let advance = timeline.advance(clock.now(), GAP);
        assert_eq!(advance.now, Duration::from_secs(75));
        assert_eq!(advance.resumed_after, None);
    }

    #[test]
    fn a_small_time_server_correction_moves_nothing() {
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.set_wall("2026-12-20T10:00:30Z".parse().unwrap());
        clock.advance(Duration::from_secs(15));
        let advance = timeline.advance(clock.now(), GAP);
        assert_eq!(advance.now, Duration::from_secs(15));
    }

    #[test]
    fn work_done_by_the_scheduler_is_not_a_resume() {
        let clock = FakeClock::starting_at(start());
        let mut timeline = Timeline::new(clock.now());
        clock.advance(Duration::from_mins(10));
        assert_eq!(timeline.catch_up(clock.now()), Duration::from_mins(10));
    }
}
