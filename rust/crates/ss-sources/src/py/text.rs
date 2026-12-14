//! String helpers with the exact rules of Python's `str` methods.
//!
//! Rust and Python disagree on a few characters (for example Python's
//! `str.isspace()` is true for U+001C..U+001F, Rust's `char::is_whitespace`
//! is not), so the 3.x rules are written out here.

/// Python `str.isspace()` for one character: the characters with
/// bidirectional class WS, B or S, or category Zs (Unicode 15.1, Python 3.13).
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | '\u{1c}'..='\u{20}'
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// Python `str.strip()` without arguments.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Python `str.split()` without arguments: runs of whitespace separate the
/// parts, empty parts are dropped.
pub fn split_whitespace(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|part| !part.is_empty()).collect()
}

/// Python `str.lower()`: full Unicode lowercase mapping, like Rust's.
pub fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// The characters that Python's `re` module counts as word characters (`\w`)
/// in a `str` pattern: letters, digits and numbers, plus `_`.
///
/// Known gap: Rust's `char::is_alphanumeric` also accepts the combining marks
/// that Unicode lists as `Other_Alphabetic` (vowel signs of Indic scripts);
/// Python does not. This only matters for names that mix such marks with the
/// words removed by `sanitize_profile_name`.
pub fn is_word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_whitespace_includes_information_separators() {
        assert_eq!(strip("\u{1c}\u{1f} x \u{3000}"), "x");
        assert!(
            !'\u{1c}'.is_whitespace(),
            "Rust disagrees, hence this module"
        );
        assert_eq!(split_whitespace("  a\u{a0}b\tc  "), vec!["a", "b", "c"]);
    }
}
