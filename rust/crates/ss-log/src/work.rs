//! A piece of work that may take long: what it is, where it is now.
//!
//! The code that starts one keeps a [`Work`]; the code below it, down to
//! the function that lists a folder, only says where it is
//! ([`looking_in`], [`step`]) and does not know who asked. When a work goes
//! on for more than [`FIRST`] a line says that it is still running and
//! where: a program that hangs then shows its place in the log.
//!
//! One work inside another (the search of one game in a search of many) is
//! a step of the first: one line tells of both.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::text::{count, took};

/// When the first "still running" line comes.
const FIRST: Duration = Duration::from_secs(10);
/// Then after 30 s, after a minute, and every minute.
const THEN: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(60)];
const EVERY: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Place {
    /// The work, then the works inside it.
    names: Vec<String>,
    /// What the innermost one is doing.
    step: String,
    folder: PathBuf,
}

struct State {
    start: Instant,
    looked: AtomicU64,
    ended: AtomicBool,
    place: Mutex<Place>,
}

impl State {
    fn place(&self) -> MutexGuard<'_, Place> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn still_running(&self) -> String {
        let place = self.place();
        let mut text = format!(
            "Still running after {}: {}",
            took(self.start.elapsed()),
            place.names.join(", ")
        );
        if !place.step.is_empty() {
            text.push_str(", ");
            text.push_str(&place.step);
        }
        let looked = self.looked.load(Ordering::Relaxed);
        if looked > 0 {
            let _ = write!(
                text,
                "; {} looked at, now {}",
                count(looked, "folder"),
                place.folder.display()
            );
        }
        text
    }
}

thread_local! {
    /// The work this thread is doing.
    static CURRENT: RefCell<Option<Arc<State>>> = const { RefCell::new(None) };
    /// Put before each line of this thread (see [`Work::one_of_many`]).
    static MARK: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The mark of the lines of this thread; empty without one.
pub(crate) fn mark() -> String {
    MARK.with_borrow(Clone::clone)
}

/// Ends when dropped.
pub struct Work {
    state: Arc<State>,
    start: Instant,
    looked_before: u64,
    /// Not inside another one.
    outermost: bool,
    marked: bool,
}

impl Work {
    /// [`Work::start`] for one of the works that go on together, each on its
    /// own thread: until it ends, each line of this thread starts with
    /// `[mark]`, so the log tells them apart.
    pub fn one_of_many(what: impl Into<String>, mark: &str) -> Self {
        MARK.set(format!("[{mark}] "));
        let mut work = Self::start(what);
        work.marked = true;
        work
    }

    /// `what` as it reads after "Still running after 10 s: ", for example
    /// `backup of 'Hades'`.
    pub fn start(what: impl Into<String>) -> Self {
        let start = Instant::now();
        let (state, outermost) = CURRENT.with_borrow_mut(|current| {
            if let Some(state) = current {
                return (Arc::clone(state), false);
            }
            let state = Arc::new(State {
                start,
                looked: AtomicU64::new(0),
                ended: AtomicBool::new(false),
                place: Mutex::default(),
            });
            *current = Some(Arc::clone(&state));
            (state, true)
        });
        {
            let mut place = state.place();
            place.names.push(what.into());
            place.step.clear();
        }
        if outermost {
            watch(&state);
        }
        Self {
            looked_before: state.looked.load(Ordering::Relaxed),
            state,
            start,
            outermost,
            marked: false,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// The time so far, as in the log.
    pub fn took(&self) -> String {
        took(self.elapsed())
    }

    /// Folders looked at since the start of this work.
    pub fn looked(&self) -> u64 {
        self.state.looked.load(Ordering::Relaxed) - self.looked_before
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if self.marked {
            MARK.take();
        }
        let mut place = self.state.place();
        place.names.pop();
        place.step.clear();
        drop(place);
        if self.outermost {
            self.state.ended.store(true, Ordering::Relaxed);
            // A `Work` moved to another thread leaves the one of that
            // thread alone.
            CURRENT.with_borrow_mut(|current| {
                if current
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &self.state))
                {
                    *current = None;
                }
            });
        }
    }
}

/// The work of this thread is about to read this folder. Cheap: called for
/// every folder of a search.
pub fn looking_in(folder: &Path) {
    CURRENT.with_borrow(|current| {
        if let Some(state) = current {
            state.looked.fetch_add(1, Ordering::Relaxed);
            let place = &mut state.place().folder;
            // The buffer is used again.
            place.as_mut_os_string().clear();
            place.as_mut_os_string().push(folder);
        }
    });
}

/// Folders looked at by the work of this thread so far; 0 without one.
pub fn looked() -> u64 {
    CURRENT.with_borrow(|current| {
        current
            .as_ref()
            .map_or(0, |state| state.looked.load(Ordering::Relaxed))
    })
}

/// What the work of this thread is doing now: `file 12 of 300`. The text is
/// made only when there is a work.
pub fn step(text: impl FnOnce() -> String) {
    CURRENT.with_borrow(|current| {
        if let Some(state) = current {
            state.place().step = text();
        }
    });
}

struct Watched {
    state: Arc<State>,
    /// Lines written so far.
    told: usize,
}

impl Watched {
    /// The age at which the next line is due.
    fn next(&self) -> Duration {
        match self.told {
            0 => FIRST,
            n if n <= THEN.len() => THEN[n - 1],
            n => THEN[THEN.len() - 1] + EVERY * u32::try_from(n - THEN.len()).unwrap_or(u32::MAX),
        }
    }
}

#[derive(Default)]
struct Watch {
    works: Mutex<(Vec<Watched>, bool)>,
    more: Condvar,
}

static WATCH: Watch = Watch {
    works: Mutex::new((Vec::new(), false)),
    more: Condvar::new(),
};

fn watch(state: &Arc<State>) {
    // Without a log (a test, a tool) there is nobody to tell.
    if crate::LOG.get().is_none() {
        return;
    }
    let mut works = WATCH.works.lock().unwrap_or_else(PoisonError::into_inner);
    works.0.push(Watched {
        state: Arc::clone(state),
        told: 0,
    });
    if !works.1 {
        // Without the thread only these lines are missing.
        works.1 = std::thread::Builder::new()
            .name("still-running".to_owned())
            .spawn(tell_forever)
            .is_ok();
    }
    drop(works);
    WATCH.more.notify_one();
}

fn tell_forever() {
    let mut works = WATCH.works.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        let (lines, wait) = due(&mut works.0);
        if !lines.is_empty() {
            drop(works);
            for line in lines {
                tracing::info!("{line}");
            }
            works = WATCH.works.lock().unwrap_or_else(PoisonError::into_inner);
        }
        works = match wait {
            None => WATCH
                .more
                .wait(works)
                .unwrap_or_else(PoisonError::into_inner),
            Some(time) => {
                WATCH
                    .more
                    .wait_timeout(works, time)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
    }
}

/// The lines due now, and how long until the next one. The works that ended
/// are forgotten.
fn due(works: &mut Vec<Watched>) -> (Vec<String>, Option<Duration>) {
    works.retain(|w| !w.state.ended.load(Ordering::Relaxed));
    let mut lines = Vec::new();
    for work in works.iter_mut() {
        let age = work.state.start.elapsed();
        if age >= work.next() {
            lines.push(work.state.still_running());
            // After the computer slept: one line, not one for each minute.
            while age >= work.next() {
                work.told += 1;
            }
        }
    }
    let wait = works
        .iter()
        .map(|w| w.next().saturating_sub(w.state.start.elapsed()))
        .min();
    (lines, wait)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aged(seconds: u64, told: usize) -> Watched {
        let place = Place {
            names: vec!["search of 84 games".into(), "'Hades' (3 of 84)".into()],
            step: String::new(),
            folder: PathBuf::from("D:/Games/Hades"),
        };
        Watched {
            state: Arc::new(State {
                start: Instant::now()
                    .checked_sub(Duration::from_secs(seconds))
                    .expect("the computer is on for longer"),
                looked: AtomicU64::new(1240),
                ended: AtomicBool::new(false),
                place: Mutex::new(place),
            }),
            told,
        }
    }

    #[test]
    fn a_long_work_says_where_it_is_now_and_then() {
        let mut works = vec![aged(5, 0), aged(12, 0), aged(12, 1), aged(200, 1)];
        let (lines, wait) = due(&mut works);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(
            lines[0],
            "Still running after 12.0 s: search of 84 games, 'Hades' (3 of 84); \
             1,240 folders looked at, now D:/Games/Hades"
        );
        assert!(wait.is_some_and(|w| w <= Duration::from_secs(5)));
        // Said: silent until the next time.
        assert_eq!(due(&mut works).0, Vec::<String>::new());
        for work in &works {
            work.state.ended.store(true, Ordering::Relaxed);
        }
        assert_eq!(due(&mut works), (Vec::new(), None));
        assert!(works.is_empty());
    }

    #[test]
    fn works_that_go_on_together_mark_their_lines() {
        assert_eq!(mark(), "");
        let one = Work::one_of_many("'Hades'", "3 of 57");
        assert_eq!(mark(), "[3 of 57] ");
        std::thread::spawn(|| assert_eq!(mark(), ""))
            .join()
            .expect("another thread");
        drop(one);
        assert_eq!(mark(), "");
        CURRENT.with_borrow(|current| assert!(current.is_none()));
    }

    #[test]
    fn a_work_inside_another_is_a_step_of_it() {
        // No work: nothing happens.
        looking_in(Path::new("C:/none"));
        let all = Work::start("search of 2 games");
        looking_in(Path::new("C:/a"));
        {
            let one = Work::start("'Hades'");
            step(|| "reading".to_owned());
            looking_in(Path::new("C:/a/much/longer"));
            looking_in(Path::new("C:/b"));
            assert_eq!(one.looked(), 2);
            let text = all.state.still_running();
            assert!(
                text.ends_with(
                    "search of 2 games, 'Hades', reading; 3 folders looked at, now C:/b"
                ),
                "{text}"
            );
        }
        assert_eq!(all.looked(), 3);
        assert!(all.state.still_running().contains("search of 2 games; 3"));
        drop(all);
        CURRENT.with_borrow(|current| assert!(current.is_none()));
    }
}
