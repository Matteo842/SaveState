//! Cleaning game names before they are shown and used as profile names.

/// Every run of white space (spaces, tabs, line breaks) becomes one space,
/// and the ends are trimmed. Some title databases hold names on two lines
/// (`Creature in the Well \n◎謎の古代遺跡◎`); 3.x showed them with the
/// line break.
pub fn clean_title(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name shown when no database and no game file gives one: the 3.x
/// text `Game (<id>)`.
pub fn fallback_name(id: &str) -> String {
    format!("Game ({id})")
}

/// Words of a save title that name no game (`GAME DATA`, `Slot 1`).
const SAVE_WORDS: [&str; 12] = [
    "auto", "autosave", "data", "file", "game", "option", "options", "save", "savedata", "slot",
    "system", "user",
];

/// The game in the title a game gave to its save, without the "save" part
/// (`GoW_SoS_Save_Data_999` → `GoW SoS`, `Ember Trials SaveData` → `Ember
/// Trials`): `_` as space, then a trailing "save data", "save" or "slot"
/// word with its number removed (3.x `clean_save_title`). `None` when no
/// game is named (`GAME DATA`).
pub fn game_of_save_title(title: &str) -> Option<String> {
    let cleaned = clean_title(&title.replace('_', " "));
    let is_sep = |c: char| c.is_whitespace() || matches!(c, '-' | ':' | '#');
    let rest = cleaned
        .trim_end_matches(|c: char| c.is_numeric())
        .trim_end_matches(is_sep);
    let lower = rest.to_lowercase();
    let keyword = ["save data", "savedata", "save", "slot"]
        .into_iter()
        .find(|word| lower.ends_with(word));
    // The word must start a word (3.x regex `\b`).
    let head = keyword
        .and_then(|word| rest.get(..rest.len() - word.len()))
        .filter(|head| {
            !head
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        });
    let result = head.map_or(cleaned.as_str(), |head| head.trim_end_matches(is_sep));
    let names_a_game = result
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .any(|word| {
            !word.chars().all(char::is_numeric)
                && !SAVE_WORDS.contains(&word.to_lowercase().as_str())
        });
    names_a_game.then(|| result.trim().to_owned())
}

/// The 3.x `sanitize_profile_display_name` (`common/utils.py`), kept
/// identical (what the user sees as the game name of a save file named
/// after its ROM): cut at the first bracket (`Game (Europe) (Rev A)`),
/// drop a trailing hash after a dot (`.980e42e38c995`), `_` and `·` become
/// spaces, white space collapsed, separators trimmed at the ends; the
/// original (trimmed) when nothing is left.
pub fn sanitize_display_name(name: &str) -> String {
    let cut = name.find(['(', '[', '{']).unwrap_or(name.len());
    let mut cleaned = &name[..cut];
    if let Some(dot) = cleaned.rfind('.') {
        let tail = &cleaned[dot + 1..];
        if tail.len() >= 6 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            cleaned = &cleaned[..dot];
        }
    }
    let spaced = cleaned.replace(['_', '·'], " ");
    let mut collapsed = String::new();
    let mut in_space = false;
    for c in spaced.chars() {
        if c.is_whitespace() {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    let trimmed = collapsed.trim_matches(|c| " .-_/\\—–:;".contains(c));
    if trimmed.is_empty() {
        name.trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The 3.x `SameBoy` name rule, kept identical: a trailing list of language
/// codes (`Pokemon - Yellow Version (En,Fr,De)`) and the spaces before it
/// are removed (3.x regex `\s*\([A-Za-z]{2}(?:,[A-Za-z]{2})+\)$`), the rest
/// trimmed; the name as it is when nothing would be left.
pub fn strip_language_list(name: &str) -> String {
    let mut kept = name;
    if let Some(inner) = name.strip_suffix(')')
        && let Some(open) = inner.rfind('(')
    {
        let codes: Vec<&str> = inner[open + 1..].split(',').collect();
        if codes.len() >= 2
            && codes
                .iter()
                .all(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            kept = name[..open].trim_end();
        }
    }
    let kept = kept.trim();
    if kept.is_empty() {
        name.to_owned()
    } else {
        kept.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_titles_that_name_a_game() {
        for (title, game) in [
            ("Ember Trials SaveData", Some("Ember Trials")),
            ("Ember Trials - Save Data 03", Some("Ember Trials")),
            ("Ember Trials 2", Some("Ember Trials 2")),
            ("GAME DATA", None),
            ("SLOT DATA", None),
            ("Autosave 1", None),
            ("Save", None),
            ("", None),
        ] {
            assert_eq!(game_of_save_title(title).as_deref(), game, "{title}");
        }
    }

    #[test]
    fn white_space_is_collapsed() {
        assert_eq!(clean_title("  Zelda\n\tBreath  "), "Zelda Breath");
        assert_eq!(clean_title("Super Mario Odyssey™"), "Super Mario Odyssey™");
        assert_eq!(clean_title(""), "");
    }

    #[test]
    fn differs_from_3x_multi_line_names_become_one_line() {
        // 3.x kept the line break of the title database inside the profile
        // name, which then reached folder names and the profile list.
        assert_eq!(
            clean_title("Creature in the Well \n◎謎の古代遺跡◎"),
            "Creature in the Well ◎謎の古代遺跡◎"
        );
    }

    #[test]
    fn display_names_like_3x() {
        // Expected values computed with 3.x `sanitize_profile_display_name`.
        let cases = [
            (
                "Pokemon - Emerald Version (USA, Europe)",
                "Pokemon - Emerald Version",
            ),
            ("Super_Metroid [!]", "Super Metroid"),
            ("Zelda.980e42e38c995", "Zelda"),
            ("Final Fantasy III (USA) (Rev 1)", "Final Fantasy III"),
            ("  Mario·Kart  ", "Mario Kart"),
            ("(USA)", "(USA)"),
            ("Game.v1", "Game.v1"),
            ("Chrono  Trigger -", "Chrono Trigger"),
        ];
        for (raw, shown) in cases {
            assert_eq!(sanitize_display_name(raw), shown, "{raw}");
        }
    }

    #[test]
    fn sameboy_names_like_3x() {
        let cases = [
            (
                "Pokemon - Yellow Version (En,Fr,De)",
                "Pokemon - Yellow Version",
            ),
            ("Tetris (World) (Rev A)", "Tetris (World) (Rev A)"),
            ("Kirby (En)", "Kirby (En)"),
            ("  Wario Land  ", "Wario Land"),
            ("(En,Fr)", "(En,Fr)"),
        ];
        for (raw, shown) in cases {
            assert_eq!(strip_language_list(raw), shown, "{raw}");
        }
    }
}
