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

    /// The same as [`Signal::wake`], for a [`crate::NotifyFeed`].
    pub fn waker(&self) -> Wake {
        let signal = self.clone();
        Arc::new(move || signal.wake())
    }

    /// Waits up to `timeout`, less when woken or stopped. Returns false
    /// when stopped.
    fn wait(&self, timeout: Duration) -> bool {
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
        let wait = scheduler.step(host, sink);
        if !signal.wait(wait) {
            break;
        }
    }
}
