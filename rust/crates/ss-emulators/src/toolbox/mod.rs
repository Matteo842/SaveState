//! What every emulator needs, written once. An emulator file says only
//! what is special about it (folder names, file names, layout) and calls
//! these helpers for the rest.
//!
//! - [`places`]: where an emulator keeps its data (portable folder next to
//!   the executable, `%APPDATA%`, XDG folders, Flatpak, macOS);
//! - [`qt_ini`]: config files written by Qt's `QSettings` (yuzu family,
//!   Citra);
//! - [`bml`]: BML files as nall writes them (ares `settings.bml`);
//! - [`ini`]: plain INI files as Dolphin writes them (`Dolphin.ini`);
//! - [`xml`]: small XML files (Cemu `settings.xml`, Wii U `meta.xml`);
//! - [`win_registry`]: the Windows registry values emulators read (given
//!   through the context, never read by the search itself);
//! - [`saves`]: listing save folders (sorted, ids checked);
//! - [`titles`]: game names from the title databases shipped with the app;
//! - [`nacp`]: Switch `control.nacp` (game name of a Switch title);
//! - [`sfo`]: `PlayStation` `PARAM.SFO` (game title of PSP, PS3, Vita saves);
//! - [`yaml`]: YAML files written by yaml-cpp (RPCS3, `Vita3K` settings);
//! - [`toml`]: TOML files (shadPS4 `config.toml`, xemu `xemu.toml`);
//! - [`users`]: the same game saved by two users of a console (RPCS3,
//!   shadPS4);
//! - [`names`]: cleaning names before they are shown;
//! - [`notes`]: what a search looked at and left out, for the log;
//! - [`rom_saves`]: one save file per game named after the ROM (mGBA,
//!   `SameBoy`, Snes9x);
//! - [`rom_folder`]: a ROM folder the user chose, read within firm limits,
//!   and the saves each emulator writes next to its ROMs;
//! - [`consoles`]: which console a ROM folder is for (its name, its ROMs);
//! - [`vmu`]: Dreamcast VMU images (the files on them and their
//!   descriptions: Flycast).

pub mod bml;
pub mod consoles;
pub mod ini;
pub mod nacp;
pub mod names;
pub mod notes;
pub mod places;
pub mod qt_ini;
pub mod rom_folder;
pub mod rom_saves;
pub mod saves;
pub mod sfo;
pub mod titles;
pub mod toml;
pub mod users;
pub mod vmu;
pub mod win_registry;
pub mod xml;
pub mod yaml;
