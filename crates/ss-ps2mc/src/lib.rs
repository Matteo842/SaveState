//! PS2 memory cards (`.ps2` files of PCSX2), written from the card format.
//! Only what SaveState needs:
//!
//! - [`MemoryCard::save_folders`]: the save folders on a card, with the
//!   game title from `icon.sys`;
//! - [`MemoryCard::export_folder`]: the files of one save folder (backup);
//! - [`MemoryCard::replace_folder`]: put one save folder back, replacing
//!   the old one (restore).
//!
//! The crate works on the whole image in memory and does no file I/O: the
//! caller reads the `.ps2` file, and writes [`MemoryCard::into_image`] back
//! (in one step, so a failed restore never leaves a half-written card).
//!
//! A card written by [`MemoryCard::replace_folder`] is byte-identical to
//! the one SaveState 3.x writes for the same restore (same clusters, same
//! entries, same dates and error correcting codes): `tests/parity_3x.rs`
//! checks it against the 3.x code, run as an oracle on synthetic cards.
//! Every intended difference from 3.x is named in a test.

mod card;
mod ecc;
mod entry;
mod error;
mod folder;
mod icon_sys;
mod shift_jis;
mod superblock;
mod tod;

pub use card::MemoryCard;
pub use error::CardError;
pub use folder::{SaveFile, SaveFolder, name_order, walk_order};
pub use icon_sys::IconTitle;
pub use tod::Tod;

/// Decodes Shift-JIS text as 3.x does (Python's `shift_jis` codec with
/// `errors="replace"`). Public for the parity test of the whole table.
#[doc(hidden)]
pub fn decode_shift_jis(bytes: &[u8]) -> String {
    shift_jis::decode(bytes)
}
