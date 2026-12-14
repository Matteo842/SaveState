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

#[cfg(test)]
mod tests {
    use super::*;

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
}
