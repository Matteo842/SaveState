//! Game names from the title databases shipped with the app.
//!
//! 3.x kept them as pickled Python dictionaries with XOR-hidden names
//! (`emulator_utils/*.pkl`). `cargo xtask convert-title-maps` turns each one
//! into a sorted text file in `data/titles/` (one `ID<TAB>name` per line,
//! `\\`, `\t`, `\n`, `\r` escaped), readable and easy to compare in a diff.
//! The file is built into the program and read the first time a name is
//! asked for.

use std::borrow::Cow;
use std::sync::OnceLock;

/// One database: ids (upper case) sorted, with their names.
pub struct TitleDb {
    entries: Vec<(&'static str, Cow<'static, str>)>,
}

impl TitleDb {
    /// Parses a database file. Lines starting with `#` are comments; lines
    /// without a tab are skipped.
    pub fn parse(text: &'static str) -> Self {
        let mut entries: Vec<(&'static str, Cow<'static, str>)> = text
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let (id, name) = line.split_once('\t')?;
                Some((id, unescape(name)))
            })
            .collect();
        // The converter writes the file sorted; sorting again keeps lookups
        // right even if the file was edited by hand.
        entries.sort_by(|a, b| a.0.cmp(b.0));
        Self { entries }
    }

    /// The name of `id` (any case), exactly as the database has it.
    pub fn get(&self, id: &str) -> Option<&str> {
        let id = id.to_ascii_uppercase();
        let index = self
            .entries
            .binary_search_by(|(key, _)| (*key).cmp(id.as_str()))
            .inspect_err(|_| super::notes::no_title(&id))
            .ok()?;
        Some(&self.entries[index].1)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every `(id, name)`, sorted by id.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(id, name)| (*id, name.as_ref()))
    }
}

fn unescape(name: &'static str) -> Cow<'static, str> {
    if !name.contains('\\') {
        return Cow::Borrowed(name);
    }
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    Cow::Owned(out)
}

/// Escapes a name for a database file (the inverse of the reader).
pub fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

/// Switch titles (3.x `switch_game_map.pkl`): yuzu and its forks, Ryujinx.
pub fn switch() -> &'static TitleDb {
    static DB: OnceLock<TitleDb> = OnceLock::new();
    DB.get_or_init(|| TitleDb::parse(include_str!("../../data/titles/switch.tsv")))
}

/// PS4 titles (3.x `ps4_game_map.pkl`): shadPS4.
pub fn ps4() -> &'static TitleDb {
    static DB: OnceLock<TitleDb> = OnceLock::new();
    DB.get_or_init(|| TitleDb::parse(include_str!("../../data/titles/ps4.tsv")))
}

/// 3DS titles (3.x `citra_titles_map.pkl`): Citra and Azahar. Ids are the
/// full 16-digit title ids (`0004000000030100`).
pub fn n3ds() -> &'static TitleDb {
    static DB: OnceLock<TitleDb> = OnceLock::new();
    DB.get_or_init(|| TitleDb::parse(include_str!("../../data/titles/3ds.tsv")))
}

/// Xbox 360 titles (3.x `xenia_title_map.pkl`): Xenia. Ids are the 8-digit
/// title ids (`4D5307E6`).
pub fn xbox360() -> &'static TitleDb {
    static DB: OnceLock<TitleDb> = OnceLock::new();
    DB.get_or_init(|| TitleDb::parse(include_str!("../../data/titles/xbox360.tsv")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_ignores_case_and_unescapes() {
        let db = TitleDb::parse(
            "# comment\n0100000000010000\tMario\n0100ABC000000000\tA\\nB\\\\C\nbad line\n",
        );
        assert_eq!(db.len(), 2);
        assert_eq!(db.get("0100000000010000"), Some("Mario"));
        assert_eq!(db.get("0100abc000000000"), Some("A\nB\\C"));
        assert_eq!(db.get("0100000000020000"), None);
    }

    #[test]
    fn escape_round_trips() {
        for name in ["plain", "tab\there", "two\nlines", "back\\slash", "cr\r"] {
            let line: &'static str = Box::leak(format!("01\t{}", escape(name)).into_boxed_str());
            assert_eq!(TitleDb::parse(line).get("01"), Some(name));
        }
    }

    #[test]
    fn ps4_database_is_built_in() {
        let db = ps4();
        assert_eq!(db.len(), 2_915);
        assert_eq!(db.get("CUSA00001"), Some("THE PLAYROOM"));
        assert!(
            db.iter()
                .all(|(id, _)| crate::toolbox::saves::is_sony_title_id(id))
        );
    }

    #[test]
    fn switch_database_is_built_in() {
        let db = switch();
        assert_eq!(db.len(), 24_742);
        assert_eq!(db.get("0100000000010000"), Some("Super Mario Odyssey™"));
        assert!(db.iter().all(|(id, _)| {
            id.len() == 16
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())
        }));
    }

    #[test]
    fn n3ds_database_is_built_in() {
        let db = n3ds();
        assert_eq!(db.len(), 3_512);
        assert_eq!(db.get("0004000000030100"), Some("Kid Icarus™: Uprising"));
        assert!(db.iter().all(|(id, _)| {
            id.len() == 16 && id.starts_with("00040000") && crate::toolbox::saves::is_hex_id(id, 16)
        }));
    }

    #[test]
    fn xbox360_database_is_built_in() {
        let db = xbox360();
        assert_eq!(db.len(), 2_722);
        assert_eq!(db.get("4D5307E6"), Some("Halo 3"));
        assert_eq!(db.get("FFFE07D1"), Some("Xbox 360 Dashboard"));
        assert!(db.iter().all(|(id, _)| {
            crate::toolbox::saves::is_hex_id(id, 8) && !id.bytes().any(|b| b.is_ascii_lowercase())
        }));
    }
}
