//! What every emulator needs, written once. An emulator file says only
//! what is special about it (folder names, file names, layout) and calls
//! these helpers for the rest.
//!
//! - [`places`]: where an emulator keeps its data (portable folder next to
//!   the executable, `%APPDATA%`, XDG folders, Flatpak, macOS);
//! - [`qt_ini`]: config files written by Qt's `QSettings` (yuzu family,
//!   Citra, Dolphin-style INI files);
//! - [`saves`]: listing save folders (sorted, ids checked);
//! - [`titles`]: game names from the title databases shipped with the app;
//! - [`nacp`]: Switch `control.nacp` (game name of a Switch title);
//! - [`names`]: cleaning names before they are shown.

pub mod nacp;
pub mod names;
pub mod places;
pub mod qt_ini;
pub mod saves;
pub mod titles;
