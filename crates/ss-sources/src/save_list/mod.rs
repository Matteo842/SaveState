//! The list of the save folders of thousands of games, and which of them
//! this computer has. New in 4.1 ("Find Games", issue 71).
//!
//! The list is the manifest of Ludusavi
//! (<https://github.com/mtkennerly/ludusavi-manifest>), made from the pages of
//! `PCGamingWiki`. SaveState does not contain it: the user downloads it
//! (`ss-service`), and only what this system can use is kept.
//!
//! - [`manifest`] reads the file;
//! - [`finder`] looks on the disk. It finds the games that no launcher
//!   knows (portable, or copied by hand) by the saves they left.

mod disk;
pub mod finder;
pub mod manifest;

use serde::{Deserialize, Serialize};

/// A game of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedGame {
    #[serde(rename = "n")]
    pub name: String,
    /// The Steam `AppID`.
    #[serde(rename = "s", default, skip_serializing_if = "Option::is_none")]
    pub steam_id: Option<String>,
    /// The names its install folder can have.
    #[serde(rename = "d", default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Where its saves are, with the placeholders and wildcards of the list
    /// (`<winAppData>/Game/<storeUserId>/*.sav`); only the ones of this
    /// system.
    #[serde(rename = "p", default, skip_serializing_if = "Vec::is_empty")]
    pub saves: Vec<String>,
}

/// Compares two names of a game, or of a folder: launchers and people write
/// the same one with other marks (`Hotline Miami 2: Wrong Number`, `Hotline
/// Miami 2 - Wrong Number`), so only letters and digits count.
pub(crate) fn name_key(name: &str) -> String {
    let key: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if key.is_empty() { name.to_owned() } else { key }
}
