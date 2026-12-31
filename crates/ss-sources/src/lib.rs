//! From what the user drops (or picks) to an identified game.
//!
//! This crate reads shortcuts (`.lnk`, `.url`, `.desktop`), dropped
//! folders, and the game lists of Steam, Heroic and Playnite, and turns them
//! into "this game, installed here, with this name". It stops there: the
//! search for the save folder is `ss-detect`, the emulator rules are
//! `ss-emulators`.
//!
//! The product rules (which file is the game, the profile names, the
//! blacklists, the order the user sees) are those of 3.x. The file formats
//! are read the way their programs write them, not the way the 3.x Python
//! libraries read them. The parity tests in `tests/parity.rs` run both on
//! the same files: where 4.0 answers differently on purpose, the case is in
//! that file's `KNOWN_DIFFERENCES` list, or a module test called
//! `differs_from_3x_*`, with the reason written there.

pub mod anker;
pub mod desktop;
pub mod drop;
#[doc(hidden)]
pub mod fixture;
pub mod flatpak;
pub mod fsx;
pub mod heroic;
pub mod installed;
pub mod launcher_url;
pub mod launchers;
mod left_out;
pub mod litedb;
pub mod lnk;
pub mod minecraft;
pub mod names;
mod own_shortcut;
pub mod playnite;
pub mod py;
pub mod save_list;
pub mod steam;
pub mod steam_cloud;
pub mod stores;
pub mod url_file;
pub mod vdf;
