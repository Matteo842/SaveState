//! `ss-platform`: what SaveState asks of the operating system.
//!
//! - [`process`]: the names of the running programs (automatic backup
//!   "when the game closes").
//! - [`exe`]: which program shortcuts and scripts launch (`SaveState.exe`,
//!   the `.AppImage`), and the `--backup` / `--minimized` arguments.
//! - [`shortcut`]: the desktop shortcut `--backup "<profile>"` (`.lnk`,
//!   `.desktop`); [`icon`]: its icon.
//! - [`game_icon`]: the icon of a game, from its program, shortcut or a
//!   picture.
//! - [`scripts`]: the Playnite and Heroic "after the game exits" scripts.
//! - [`autostart`]: start with the system, hidden in the tray.
//! - [`open`]: show a folder in the file manager.
//! - [`notify`]: native notifications, only for Wayland.
//! - [`instance`]: one SaveState per user and configuration, with a
//!   message channel to it.
//! - [`old_savestate`]: whether SaveState 3.x is open.
//! - [`quote`]: the quoting rules of the formats above.
//! - [`steam`]: where Steam is installed, from the registry (read only).
//! - [`tray`]: whether the desktop shows tray icons.
//!
//! Tests never write to the real desktop, autostart folder or registry:
//! every function takes the folder (or a [`autostart::RegistryValues`])
//! to work on.

pub mod autostart;
pub mod exe;
mod fsx;
pub mod game_icon;
pub mod icon;
pub mod instance;
pub mod launchers;
#[cfg(windows)]
mod lnk_windows;
pub mod notify;
pub mod old_savestate;
pub mod open;
pub mod process;
pub mod quote;
pub mod scripts;
pub mod shortcut;
pub mod steam;
mod system;
pub mod tray;

pub use fsx::write_hidden;
pub use system::system_name;
