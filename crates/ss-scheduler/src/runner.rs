//! The loop around [`Scheduler::step`]: wait, step, wait. The wait ends
//! early when a file event arrives or when [`Signal::stop`] is called (the
//! command line on Ctrl+C, the GUI when it quits).

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::events::SchedulerSink;
use crate::host::Host;
use crate::scheduler::Scheduler;
use crate::watch::Wake;

#[derive(Debug, Default)]
struct Flags {
    stop: bool,
    woken: bool,
    reload: bool,
}

/// Wakes or stops a running [`run`]. Clones share the same signal.
#[derive(Debug, Default, Clone)]
pub struct Signal {
    inner: Arc<(Mutex<Flags>, Condvar)>,
}

impl Signal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ends [`run`] after the current step (a running backup finishes; the
    /// host's own cancel stops it sooner).
    pub fn stop(&self) {
        let (flags, condvar) = &*self.inner;
        flags.lock().unwrap_or_else(PoisonError::into_inner).stop = true;
        condvar.notify_all();
    }

    pub fn is_stopped(&self) -> bool {
        self.inner
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop
    }

    /// Ends the current wait (something to look at arrived).
    pub fn wake(&self) {
        let (flags, condvar) = &*self.inner;
        flags.lock().unwrap_or_else(PoisonError::into_inner).woken = true;
        condvar.notify_all();
    }

    /// Ends the current wait and reads the configuration again at once: the
    /// user saved a profile or the settings. Without it a change is noticed
    /// within a minute.
    pub fn reload(&self) {
        let (flags, condvar) = &*self.inner;
        let mut flags = flags.lock().unwrap_or_else(PoisonError::into_inner);
        flags.reload = true;
        flags.woken = true;
        condvar.notify_all();
    }

    fn take_reload(&self) -> bool {
        let mut flags = self.inner.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut flags.reload)
    }

    /// The same as [`Signal::wake`], for a [`crate::NotifyFeed`].
    pub fn waker(&self) -> Wake {
        let signal = self.clone();
        Arc::new(move || signal.wake())
    }

    /// Waits up to `timeout`, less when woken or stopped. Returns false
    /// when stopped.
    pub fn wait(&self, timeout: Duration) -> bool {
        let (flags, condvar) = &*self.inner;
        let guard = flags.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut guard, _) = condvar
            .wait_timeout_while(guard, timeout, |f| !f.stop && !f.woken)
            .unwrap_or_else(PoisonError::into_inner);
        guard.woken = false;
        !guard.stop
    }
}

/// Runs the scheduler until `signal` is stopped.
pub fn run(scheduler: &mut Scheduler, host: &dyn Host, sink: &dyn SchedulerSink, signal: &Signal) {
    while !signal.is_stopped() {
        if signal.take_reload() {
            scheduler.request_reload();
        }
        let wait = scheduler.step(host, sink);
        if !signal.wait(wait) {
            break;
        }
    }
}
