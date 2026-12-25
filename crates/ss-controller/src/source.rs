//! Where the buttons come from: one small trait, so tests and the sandbox
//! use a pretended controller and the rest does not know the library.

use std::sync::{Arc, Mutex, PoisonError};

use crate::pad::PadState;

/// The controllers of the computer.
pub trait Source {
    /// The controllers connected now, each with a number that stays the
    /// same while it is connected. `look_for_new`: also search for one just
    /// connected (slower on Windows).
    ///
    /// # Errors
    /// The driver does not answer. It is asked again later.
    fn read(&mut self, look_for_new: bool) -> Result<Vec<(usize, PadState)>, String>;
}

/// The controllers of this computer.
///
/// # Errors
/// The system has no usable driver.
pub fn system_source() -> Result<Box<dyn Source>, String> {
    #[cfg(windows)]
    {
        crate::windows::XInput::open().map(|source| Box::new(source) as Box<dyn Source>)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::Evdev::open().map(|source| Box::new(source) as Box<dyn Source>)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err("controllers are not supported on this system".to_owned())
    }
}

/// A pretended controller: the caller keeps a copy and changes it.
#[derive(Debug, Clone, Default)]
pub struct FakeSource {
    now: Arc<Mutex<FakeState>>,
}

#[derive(Debug, Default)]
struct FakeState {
    pads: Vec<(usize, PadState)>,
    /// How many times the pads were read.
    reads: usize,
    fails: bool,
    panics: bool,
}

impl FakeSource {
    fn change(&self, change: impl FnOnce(&mut FakeState)) {
        change(&mut self.now.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// The controllers from now on (none = all unplugged).
    pub fn set(&self, pads: Vec<(usize, PadState)>) {
        self.change(|now| now.pads = pads);
    }

    /// From now on the driver gives errors.
    pub fn fail(&self, fails: bool) {
        self.change(|now| now.fails = fails);
    }

    /// The next reading panics, as a broken driver may do.
    pub fn panic_once(&self) {
        self.change(|now| now.panics = true);
    }

    pub fn reads(&self) -> usize {
        self.now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .reads
    }
}

impl Source for FakeSource {
    fn read(&mut self, _look_for_new: bool) -> Result<Vec<(usize, PadState)>, String> {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.reads += 1;
        if std::mem::take(&mut now.panics) {
            drop(now);
            panic!("the pretended driver is broken");
        }
        if now.fails {
            return Err("the pretended driver does not answer".to_owned());
        }
        Ok(now.pads.clone())
    }
}
