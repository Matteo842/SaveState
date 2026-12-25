//! The users of a console emulator (RPCS3, shadPS4): the same game saved by
//! two of them is two saves with the same name. Those saves, and only
//! those, get the user in the name: `Demon's Souls (Matteo)`, or
//! `Demon's Souls (user 2)` when the emulator has no readable name for the
//! user or two users have the same one.
//!
//! A game saved by one user keeps its name as it was, so the profiles of
//! who has one user never change.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::EmulatorGame;

/// Longest user name shown (the consoles allow 16 characters).
const MAX_NAME: usize = 16;
/// Longest user name file read.
const MAX_NAME_FILE: u64 = 1024;

/// The number of a folder that is not a user (a copy made by hand next to
/// the users): never counted as one, its games keep their name.
pub const NOT_A_USER: u32 = 0;
/// A game and the number of the user who saved it.
pub type UserGame = (u32, EmulatorGame);

/// The label of a user without a name; the page translates it.
pub fn numbered(user: u32) -> String {
    format!("user {user}")
}

/// A user name as it is stored, made fit for a profile name: one line, no
/// control characters. `None` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let one_line = name.lines().next().unwrap_or_default();
    let shown: String = one_line
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect();
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.to_owned())
}

/// The name in a file that holds only it (RPCS3 `localusername`).
pub fn name_in_file(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_NAME_FILE)
        .read_to_end(&mut bytes)
        .ok()?;
    clean_name(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}'))
}

/// The games, with the user in the name of those saved by more than one
/// user. `names`: the known names, by user number.
pub fn tell_apart(found: Vec<UserGame>, names: &BTreeMap<u32, String>) -> Vec<EmulatorGame> {
    let mut users: HashMap<String, HashSet<u32>> = HashMap::new();
    for (user, game) in found.iter().filter(|(user, _)| *user != NOT_A_USER) {
        users
            .entry(game.title_id.clone())
            .or_default()
            .insert(*user);
    }
    let label = |user: u32| {
        let Some(name) = names.get(&user) else {
            return numbered(user);
        };
        let same = |other: &String| other.to_lowercase() == name.to_lowercase();
        if names.values().filter(|other| same(other)).count() > 1 {
            numbered(user)
        } else {
            name.clone()
        }
    };
    found
        .into_iter()
        .map(|(user, mut game)| {
            if user != NOT_A_USER && users[&game.title_id].len() > 1 {
                game.folder_label = label(user);
                game.label_in_name = true;
            }
            game
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn game(title_id: &str) -> EmulatorGame {
        EmulatorGame {
            emulator: "rpcs3",
            title_id: title_id.to_owned(),
            game_name: format!("Game {title_id}"),
            folder_label: String::new(),
            label_in_name: false,
            save_folder: PathBuf::new(),
            extra_folders: Vec::new(),
        }
    }

    fn shown(found: &[(u32, &str)], names: &[(u32, &str)]) -> Vec<String> {
        let found = found.iter().map(|(user, id)| (*user, game(id))).collect();
        let names = names.iter().map(|(u, n)| (*u, (*n).to_owned())).collect();
        tell_apart(found, &names)
            .iter()
            .map(EmulatorGame::display_name)
            .collect()
    }

    #[test]
    fn only_a_game_with_two_users_names_them() {
        assert_eq!(
            shown(&[(1, "A"), (1, "B"), (2, "B"), (2, "C")], &[(1, "Matteo")]),
            ["Game A", "Game B (Matteo)", "Game B (user 2)", "Game C"]
        );
        // A copy of the folder of the only user is not a second user.
        assert_eq!(
            shown(&[(1, "A"), (NOT_A_USER, "A")], &[]),
            ["Game A", "Game A"]
        );
        // The same user twice (two layouts, two installs): no label.
        assert_eq!(
            shown(&[(1, "A"), (1, "A")], &[(1, "Matteo")]),
            ["Game A", "Game A"]
        );
    }

    #[test]
    fn two_users_with_the_same_name_are_numbered() {
        assert_eq!(
            shown(
                &[(1, "A"), (2, "A"), (3, "A")],
                &[(1, "User"), (2, "user"), (3, "Anna")]
            ),
            ["Game A (user 1)", "Game A (user 2)", "Game A (Anna)"]
        );
    }

    #[test]
    fn names_are_one_short_line() {
        assert_eq!(clean_name(" Matteo \r\nx").as_deref(), Some("Matteo"));
        assert_eq!(clean_name("\u{1}\t \n"), None);
        assert_eq!(clean_name("").as_deref(), None);
        assert_eq!(
            clean_name("12345678901234567890").as_deref(),
            Some("1234567890123456")
        );
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("localusername");
        assert_eq!(name_in_file(&file), None);
        std::fs::write(&file, "\u{feff}Zoè").expect("write");
        assert_eq!(name_in_file(&file).as_deref(), Some("Zoè"));
    }
}
