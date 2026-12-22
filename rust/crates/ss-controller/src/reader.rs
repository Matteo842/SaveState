//! The thread that reads the controllers. It exists only while the support
//! is on, looks 30 times per second only while a controller is connected
//! and somebody listens, and otherwise wakes up every two seconds to see
//! whether one was connected.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::pad::{Input, Listening, Pad};
use crate::source::Source;

/// 3.x `POLL_INTERVAL_MS`.
pub const POLL: Duration = Duration::from_millis(33);
/// How often a new controller is looked for.
pub const LOOK: Duration = Duration::from_secs(2);
/// After an error or a panic of the driver.
const AFTER_ERROR: Duration = Duration::from_secs(10);

/// What the thread tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// How many controllers are connected now.
    Connected(usize),
    Input(Input),
}

#[derive(Default)]
struct Wanted {
    listening: Listening,
    /// The buttons down now were pressed for someone else.
    start_over: bool,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    wanted: Mutex<Wanted>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The waiting times, shorter in the tests.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub poll: Duration,
    pub look: Duration,
    pub after_error: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            poll: POLL,
            look: LOOK,
            after_error: AFTER_ERROR,
        }
    }
}

/// Reads until it is dropped.
pub struct Reader {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    /// `open` runs in the new thread, again after a driver that failed.
    ///
    /// # Errors
    /// The system gives no thread.
    pub fn start(
        open: impl Fn() -> Result<Box<dyn Source>, String> + Send + 'static,
        listening: Listening,
        pace: Pace,
        tell: impl Fn(Event) + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared::default());
        shared.lock().listening = listening;
        let thread = std::thread::Builder::new()
            .name("controller".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || run(&shared, &open, pace, &tell)
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// What counts from now on. When the window comes to the front or goes
    /// away the buttons that are down must be released first.
    pub fn listen(&self, listening: Listening) {
        let mut wanted = self.shared.lock();
        if wanted.listening == listening {
            return;
        }
        wanted.start_over |= wanted.listening.in_front != listening.in_front;
        wanted.listening = listening;
        drop(wanted);
        self.shared.changed.notify_all();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take()
            // Dropped by the thread itself: it cannot wait for its own end.
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

fn run(
    shared: &Shared,
    open: &dyn Fn() -> Result<Box<dyn Source>, String>,
    pace: Pace,
    tell: &dyn Fn(Event),
) {
    let mut told = None;
    loop {
        let ended = catch_unwind(AssertUnwindSafe(|| {
            read_until_stopped(shared, open()?.as_mut(), pace, tell)
        }));
        let problem = match ended {
            Ok(Ok(())) => return,
            Ok(Err(problem)) => problem,
            Err(_) => "the driver stopped unexpectedly".to_owned(),
        };
        tell(Event::Connected(0));
        // The same problem is written once, not every ten seconds.
        if told.as_ref() != Some(&problem) {
            tracing::warn!("Controllers are not available: {problem}");
            told = Some(problem);
        }
        if wait(shared, pace.after_error, true) {
            return;
        }
    }
}

/// Waits; `true`: the reader was stopped. A change of what is listened to
/// ends the wait, unless `only_stop`.
fn wait(shared: &Shared, time: Duration, only_stop: bool) -> bool {
    let until = Instant::now() + time;
    let mut wanted = shared.lock();
    let before = wanted.listening.clone();
    loop {
        if wanted.stop {
            return true;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || (!only_stop && wanted.listening != before) {
            return false;
        }
        wanted = shared
            .changed
            .wait_timeout(wanted, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

fn read_until_stopped(
    shared: &Shared,
    source: &mut dyn Source,
    pace: Pace,
    tell: &dyn Fn(Event),
) -> Result<(), String> {
    let begin = Instant::now();
    let mut pads: BTreeMap<usize, Pad> = BTreeMap::new();
    let mut looked: Option<Instant> = None;
    let mut connected = None;
    loop {
        let (listening, start_over) = {
            let mut wanted = shared.lock();
            if wanted.stop {
                return Ok(());
            }
            (
                wanted.listening.clone(),
                std::mem::take(&mut wanted.start_over),
            )
        };
        if start_over {
            pads.values_mut().for_each(Pad::start_over);
        }
        let look = looked.is_none_or(|at| at.elapsed() >= pace.look);
        if look {
            looked = Some(Instant::now());
        }
        let found = source.read(look)?;
        pads.retain(|id, _| found.iter().any(|(other, _)| other == id));
        for (id, _) in &found {
            pads.entry(*id).or_default();
        }
        if connected != Some(found.len()) {
            connected = Some(found.len());
            tell(Event::Connected(found.len()));
        }
        let deaf = listening.is_deaf();
        for (id, state) in &found {
            let Some(pad) = pads.get_mut(id) else {
                continue;
            };
            if deaf {
                pad.start_over();
                continue;
            }
            for input in pad.read(*state, begin.elapsed(), &listening) {
                tell(Event::Input(input));
            }
        }
        let pause = if deaf || found.is_empty() {
            pace.look
        } else {
            pace.poll
        };
        if wait(shared, pause, false) {
            return Ok(());
        }
    }
}
