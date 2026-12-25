//! Profile names made from what was dropped, with the 3.x rules.

use crate::py::{host, text};

/// Words removed by `sanitize_profile_name` when they stand alone
/// (`PROFILE_NAME_STRIP_LIST` in `common/shortcut_utils.py`), in the order
/// the 3.x regular expression tries them.
const STRIP_WORDS: &[&str] = &["play", "start", "launch", "launcher", "game"];

/// `sanitize_profile_name`: drops the words "play", "start", "launch",
/// "launcher", "game" (whole words, any case) and ".exe" (anywhere), with
/// the spaces around them; squeezes spaces; then applies the backup folder
/// name rules (`sanitize_foldername`). An empty name stays empty.
pub fn sanitize_profile_name(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let cleaned = remove_strip_words(name);
    let squeezed = text::split_whitespace(&cleaned).join(" ");
    ss_model::sanitize_folder_name(text::strip(&squeezed))
}

/// The `re.sub(..., ' ', name)` step of `sanitize_profile_name`: every match
/// of `\s*\b(play|start|launch|launcher|game)\b\s*|\s*\.exe\s*`
/// (ignoring case) becomes one space.
fn remove_strip_words(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len());
    let mut pos = 0;
    while pos < chars.len() {
        if let Some(end) = match_word(&chars, pos).or_else(|| match_exe(&chars, pos)) {
            out.push(' ');
            pos = end;
        } else {
            out.push(chars[pos]);
            pos += 1;
        }
    }
    out
}

fn skip_spaces(chars: &[char], mut pos: usize) -> usize {
    while chars.get(pos).is_some_and(|c| text::is_space(*c)) {
        pos += 1;
    }
    pos
}

fn is_word_at(chars: &[char], pos: usize) -> bool {
    chars.get(pos).is_some_and(|c| text::is_word_char(*c))
}

/// Python `\b` between `pos - 1` and `pos`.
fn is_boundary(chars: &[char], pos: usize) -> bool {
    let before = pos > 0 && is_word_at(chars, pos - 1);
    before != is_word_at(chars, pos)
}

/// One character of a pattern word compared like Python's `re.IGNORECASE`
/// on `str`: ASCII case, plus the long s (`ſ`) that Python folds to `s`.
fn same_letter(pattern: char, c: char) -> bool {
    c.eq_ignore_ascii_case(&pattern) || (pattern == 's' && c == '\u{17f}')
}

fn starts_with_at(chars: &[char], pos: usize, word: &str) -> Option<usize> {
    let mut at = pos;
    for pattern in word.chars() {
        if !chars.get(at).is_some_and(|c| same_letter(pattern, *c)) {
            return None;
        }
        at += 1;
    }
    Some(at)
}

/// `\s*\b(play|start|launch|launcher|game)\b\s*` at `pos`: the end of the
/// match. The spaces before the word must all be taken (a `\b` between two
/// spaces is impossible), so there is nothing to backtrack.
fn match_word(chars: &[char], pos: usize) -> Option<usize> {
    let start = skip_spaces(chars, pos);
    if !is_boundary(chars, start) {
        return None;
    }
    STRIP_WORDS.iter().find_map(|word| {
        let end = starts_with_at(chars, start, word)?;
        is_boundary(chars, end).then(|| skip_spaces(chars, end))
    })
}

/// `\s*\.exe\s*` at `pos`.
fn match_exe(chars: &[char], pos: usize) -> Option<usize> {
    let start = skip_spaces(chars, pos);
    let end = starts_with_at(chars, start, ".exe")?;
    Some(skip_spaces(chars, end))
}

/// Name of a profile made from a single dropped file (`dropEvent`): the
/// file name without its extension (or the `Name=` of a `.desktop` file),
/// without `™` and `®`, then [`sanitize_profile_name`].
pub fn single_drop_profile_name(dropped_file: &str, desktop_name: Option<&str>) -> String {
    let stem = host::splitext(host::basename(dropped_file)).0;
    let base = desktop_name.filter(|name| !name.is_empty()).unwrap_or(stem);
    let without_marks = base.replace(['™', '®'], "");
    sanitize_profile_name(text::strip(&without_marks))
}

/// Name shown for one file of a multi-file drop (`MultiProfileDialog`):
/// the file name without its extension and without a final ".exe" (for
/// "Game.exe.lnk"). Not sanitized: this is also the name given to the save
/// search.
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the name is lowercased first"
)]
pub fn multi_drop_item_name(file: &str) -> String {
    let stem = host::splitext(host::basename(file)).0;
    let lower = stem.to_lowercase();
    if lower.ends_with(".exe") && stem.is_char_boundary(stem.len() - 4) {
        stem[..stem.len() - 4].to_owned()
    } else {
        stem.to_owned()
    }
}

/// The name used for a new profile when the user accepts a multi-file or
/// launcher drop: sanitized, then " (2)", " (3)", ... until it is free.
pub fn unique_profile_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let sanitized = sanitize_profile_name(name);
    let mut candidate = sanitized.clone();
    let mut counter = 2;
    while is_taken(&candidate) {
        candidate = format!("{sanitized} ({counter})");
        counter += 1;
    }
    candidate
}

/// Multi-file analysis of a game that is not from Steam: a name of at most
/// three capital letters (an acronym like "TW3") is replaced by the name of
/// the install folder when that is longer. "DOOM" stays.
pub fn acronym_to_folder_name(name: &str, install_dir: Option<&str>) -> String {
    let chars = name.chars().count();
    let is_acronym = chars <= 3 && is_upper(name) && name.chars().all(char::is_alphabetic);
    if !is_acronym || name.is_empty() {
        return name.to_owned();
    }
    let folder = install_dir.map_or("", host::basename);
    if !folder.is_empty() && folder.chars().count() > chars {
        folder.to_owned()
    } else {
        name.to_owned()
    }
}

/// Python `str.isupper()`: at least one cased character and no lowercase
/// or titlecase one.
fn is_upper(s: &str) -> bool {
    let mut has_cased = false;
    for c in s.chars() {
        if c.is_lowercase() || is_titlecase(c) {
            return false;
        }
        if c.is_uppercase() {
            has_cased = true;
        }
    }
    has_cased
}

/// The few titlecase letters (`ǅ`, `ǈ`, `ǋ`, `ǲ` and the Greek ones), which
/// Rust reports as neither upper nor lower case.
fn is_titlecase(c: char) -> bool {
    matches!(
        c,
        '\u{1c5}' | '\u{1c8}' | '\u{1cb}' | '\u{1f2}' | '\u{1f88}'..='\u{1f8f}'
            | '\u{1f98}'..='\u{1f9f}' | '\u{1fa8}'..='\u{1faf}' | '\u{1fbc}' | '\u{1fcc}'
            | '\u{1ffc}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_words() {
        assert_eq!(sanitize_profile_name("Hollow Knight"), "Hollow Knight");
        assert_eq!(sanitize_profile_name("Play Hollow Knight"), "Hollow Knight");
        assert_eq!(
            sanitize_profile_name("Game Launcher.exe"),
            ss_model::INVALID_NAME_FALLBACK
        );
        assert_eq!(sanitize_profile_name("Gameplay"), "Gameplay");
        assert_eq!(sanitize_profile_name("Hollow.exe"), "Hollow");
        assert_eq!(sanitize_profile_name("Star_Game"), "Star_Game");
        assert_eq!(sanitize_profile_name("Doom: Game-Start"), "Doom -");
        assert_eq!(sanitize_profile_name("ſtart X"), "X");
        assert_eq!(sanitize_profile_name(""), "");
    }

    #[test]
    fn dropped_names() {
        let file = if cfg!(windows) {
            "C:\\D\\Rocket League®.url"
        } else {
            "/d/Rocket League®.url"
        };
        assert_eq!(single_drop_profile_name(file, None), "Rocket League");
        assert_eq!(single_drop_profile_name(file, Some("")), "Rocket League");
        assert_eq!(single_drop_profile_name(file, Some("Other™")), "Other");
        assert_eq!(multi_drop_item_name("Game.EXE.lnk"), "Game");
        assert_eq!(multi_drop_item_name("Hollow Knight™.url"), "Hollow Knight™");
    }

    #[test]
    fn unique_names() {
        let taken = ["Hollow Knight", "Hollow Knight (2)"];
        let name = unique_profile_name("Hollow Knight", |n| taken.contains(&n));
        assert_eq!(name, "Hollow Knight (3)");
    }

    #[test]
    fn acronyms() {
        assert_eq!(
            acronym_to_folder_name("TW3", Some("C:\\G\\The Witcher 3")),
            "TW3"
        );
        assert_eq!(
            acronym_to_folder_name("TWW", Some("/g/The Witcher")),
            "The Witcher"
        );
        assert_eq!(
            acronym_to_folder_name("DOOM", Some("/g/Doom Eternal")),
            "DOOM"
        );
        assert_eq!(acronym_to_folder_name("AB", None), "AB");
        assert_eq!(acronym_to_folder_name("AB", Some("/g/AB")), "AB");
    }
}
