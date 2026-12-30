//! The games of a `RomM` library: which words to search for a profile, and
//! the order of what comes back.
//!
//! The search of `RomM` changed: 4.8 finds the text as it is written inside
//! the name or the file name, 5.x every word of it. Both take alternatives
//! divided by `|`.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use serde::Deserialize;

/// A game, with what tells it from another of the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RommGame {
    pub id: u64,
    pub name: String,
    pub platform: String,
    /// The name of its file: it has the region and the version.
    pub file: String,
}

/// The result of a search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RommGames {
    pub games: Vec<RommGame>,
    /// How many there are, also the ones that were not sent.
    pub total: usize,
}

/// A game as `RomM` lists it (the fields used here).
#[derive(Debug, Deserialize)]
pub(super) struct Rom {
    id: u64,
    /// `None`: not recognized, it has only its file.
    #[serde(default)]
    name: Option<String>,
    fs_name: String,
    #[serde(default)]
    platform_display_name: String,
}

impl From<Rom> for RommGame {
    fn from(rom: Rom) -> Self {
        Self {
            id: rom.id,
            name: rom
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| rom.fs_name.clone()),
            platform: rom.platform_display_name,
            file: rom.fs_name,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Page {
    items: Vec<Rom>,
    #[serde(default)]
    total: Option<usize>,
}

impl Page {
    /// The games, the ones most like `text` first.
    pub(super) fn into_games(self, text: &str) -> RommGames {
        let mut games: Vec<RommGame> = self.items.into_iter().map(RommGame::from).collect();
        let wanted = words(text);
        if !wanted.is_empty() {
            games.sort_by_cached_key(|game| {
                Reverse(alike(&wanted, &game.name).max(alike(&wanted, &game.file)))
            });
        }
        RommGames {
            total: self.total.unwrap_or_default().max(games.len()),
            games,
        }
    }
}

/// The words of `text` in lower case, each once.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// How many words `name` shares with `wanted`, out of 1000.
fn alike(wanted: &BTreeSet<String>, name: &str) -> usize {
    let name = words(&without_brackets(name));
    let shared = name.intersection(wanted).count();
    2000 * shared / (name.len() + wanted.len()).max(1)
}

/// `Name (USA) [v1.1]` -> `Name`.
fn without_brackets(text: &str) -> String {
    let mut depth = 0u32;
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// `text` with one space in place of every other sign.
fn only_words(text: &str) -> String {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// What to ask the server for `text`, one question after the other until
/// one finds something: the name, then its parts (`Zelda - The Minish Cap`),
/// then its long words. A profile rarely has the exact name of the game.
pub(super) fn searches(text: &str) -> Vec<String> {
    let plain = text.replace('|', " ").trim().to_owned();
    if plain.is_empty() {
        return vec![String::new()];
    }
    let name = without_brackets(&plain);
    let whole = vec![
        plain.clone(),
        only_words(&plain),
        name.clone(),
        only_words(&name),
    ];
    let parts = name
        .split([':', '\u{2013}', '\u{2014}'])
        .flat_map(|part| part.split(" - "))
        .map(|part| part.trim().to_owned())
        .filter(|part| part.chars().count() >= 3)
        .collect();
    let long = words(&name)
        .into_iter()
        .filter(|word| word.chars().count() >= 4)
        .collect();
    let mut asked = BTreeSet::new();
    [whole, parts, long]
        .into_iter()
        .filter_map(|some: Vec<String>| {
            let new: Vec<String> = some
                .into_iter()
                .filter(|one| !one.is_empty() && asked.insert(one.to_lowercase()))
                .collect();
            (!new.is_empty()).then(|| new.join("|"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_searched_whole_then_in_pieces() {
        assert_eq!(searches("  "), [""]);
        assert_eq!(searches("Celeste"), ["Celeste"]);
        assert_eq!(
            searches("Zelda - The Minish Cap (Europe)"),
            [
                "Zelda - The Minish Cap (Europe)|Zelda The Minish Cap Europe\
                 |Zelda - The Minish Cap|Zelda The Minish Cap",
                "Zelda|The Minish Cap",
                "minish",
            ]
        );
        // The sign that divides the alternatives is not one of the name.
        assert_eq!(searches("A|B"), ["A B"]);
        assert_eq!(searches("(Europe)"), ["(Europe)|Europe"]);
        assert_eq!(searches("ポケモン"), ["ポケモン"]);
    }

    #[test]
    fn the_most_alike_game_is_first() {
        let rom = |id, name: Option<&str>, file: &str| Rom {
            id,
            name: name.map(str::to_owned),
            fs_name: file.to_owned(),
            platform_display_name: "GBA".to_owned(),
        };
        let page = Page {
            items: vec![
                rom(1, Some("Metroid Fusion"), "a.gba"),
                rom(2, None, "Metroid - Zero Mission (USA).gba"),
                rom(3, Some("Metroid"), "Metroid (USA).nes"),
            ],
            total: None,
        };
        let found = page.into_games("metroid zero mission");
        let ids: Vec<u64> = found.games.iter().map(|game| game.id).collect();
        assert_eq!(ids[0], 2);
        assert_eq!(found.games[0].name, "Metroid - Zero Mission (USA).gba");
        assert_eq!(found.total, 3);
    }
}
