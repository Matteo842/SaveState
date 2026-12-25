//! Game controllers for the `SaveState` window (3.x
//! `managers/controller_manager.py`).
//!
//! - [`source`]: the hardware, behind the [`Source`] trait (`XInput` on
//!   Windows, evdev on Linux, a pretended one for tests).
//! - [`pad`]: what one controller means: presses, moves that repeat, LT
//!   held, LT with RT, the shortcuts of the user.
//! - [`reader`]: the thread, which ends when the support is turned off.
//!
//! Nothing here knows profiles or actions: the window decides what a press
//! does. `README.md` says why these libraries were chosen.

pub mod button;
#[cfg(target_os = "linux")]
mod linux;
pub mod pad;
pub mod reader;
pub mod source;
#[cfg(windows)]
mod windows;

pub use button::{Button, Buttons};
pub use pad::{Direction, Input, Listening, Pad, PadState, Shortcut};
pub use reader::{Event, Pace, Reader};
pub use source::{FakeSource, Source, system_source};
