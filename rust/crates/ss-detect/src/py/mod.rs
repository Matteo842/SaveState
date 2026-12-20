//! The Python rules the 3.x detection code depends on, written out so the
//! Rust port gives the same answers character for character.
//!
//! - `tables.rs` (generated from the 3.x Python by
//!   `rust/xtask/python/gen_detect_tables.py`): which characters are digits,
//!   letters, upper or lower case for Python's `str` methods, and Python's
//!   `str.lower()` / `str.upper()`;
//! - here: the `str` methods and the few `re` building blocks the finders
//!   use (`\w`, `\s`, `\b\w+\b`, case-insensitive ASCII literals);
//! - paths (`ntpath`, `posixpath`) and the environment come from
//!   `ss_sources::py`, the same port used by `ss-sources`.

pub(crate) mod tables;

pub use ss_sources::py::text::{is_space, split_whitespace, strip};
pub use ss_sources::py::{Environ, ntpath, posixpath};

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                std::cmp::Ordering::Less
            } else if lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Python `ch.isalnum()` for one character.
pub fn is_alnum(c: char) -> bool {
    in_ranges(tables::ISALNUM, c)
}

/// Python `ch.isalpha()` for one character.
pub fn is_alpha(c: char) -> bool {
    in_ranges(tables::ISALPHA, c)
}

/// Python `ch.isdigit()` for one character (includes superscripts such as `²`).
pub fn is_digit(c: char) -> bool {
    in_ranges(tables::ISDIGIT, c)
}

/// Python `ch.isdecimal()` for one character (`\d` of `re`).
pub fn is_decimal(c: char) -> bool {
    in_ranges(tables::ISDECIMAL, c)
}

/// Python `ch.isupper()` for one character.
pub fn is_upper(c: char) -> bool {
    in_ranges(tables::ISUPPER, c)
}

/// Python `ch.islower()` for one character.
pub fn is_lower(c: char) -> bool {
    in_ranges(tables::ISLOWER, c)
}

/// Python `s.isdigit()`: not empty and every character is a digit.
pub fn str_isdigit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_digit)
}

/// Python `s.isdecimal()`: not empty and every character is a decimal
/// digit, exactly the strings `int()` accepts (`isdigit()` also accepts
/// `²` or `❶`, which `int()` refuses).
pub fn str_isdecimal(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_decimal)
}

/// `\w` of Python's `re` for `str` patterns: `isalnum()` or `_`.
pub fn is_word(c: char) -> bool {
    c == '_' || is_alnum(c)
}

fn mapped(table: &'static [(u32, &'static str)], c: char) -> Option<&'static str> {
    table
        .binary_search_by_key(&(c as u32), |&(k, _)| k)
        .ok()
        .map(|i| table[i].1)
}

/// Python `str.lower()`.
///
/// The capital sigma, whose lowercase depends on the letters around it
/// (final sigma), follows Rust's `to_lowercase`, which applies the same
/// Unicode rule.
pub fn lower(s: &str) -> String {
    if s.contains('\u{3a3}') {
        return lower_with_sigma(s);
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match mapped(tables::LOWER, ch) {
            Some(m) => out.push_str(m),
            None => out.push(ch),
        }
    }
    out
}

/// `lower` for strings with a capital sigma: Python's per-character map for
/// every other character, Rust's final-sigma rule for the sigmas.
fn lower_with_sigma(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '\u{3a3}' {
            // The lowercase of the sigma alone in its context, as Rust sees it.
            let before: String = chars[..i].iter().collect();
            let after: String = chars[i + 1..].iter().collect();
            let whole = format!("{before}\u{3a3}{after}").to_lowercase();
            // Rust's lowercase changes byte lengths the same way for the
            // prefix alone and inside the whole string (ς and σ have the
            // same length), so the sigma is the next character there.
            let lower_before = before.to_lowercase();
            let sigma = whole
                .get(lower_before.len()..)
                .and_then(|rest| rest.chars().next())
                .unwrap_or('\u{3c3}');
            out.push(sigma);
        } else {
            match mapped(tables::LOWER, ch) {
                Some(m) => out.push_str(m),
                None => out.push(ch),
            }
        }
    }
    out
}

/// Python `str.upper()`.
pub fn upper(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match mapped(tables::UPPER, ch) {
            Some(m) => out.push_str(m),
            None => out.push(ch),
        }
    }
    out
}

/// Number of characters (Python `len()` of a `str`).
pub fn len(s: &str) -> usize {
    s.chars().count()
}

/// Python `s[:n]` by characters.
pub fn prefix(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Python `s[n:]` by characters.
pub fn suffix_from(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[i..],
        None => "",
    }
}

/// Python `s[:-n]` by characters (`n` > 0).
pub fn drop_last(s: &str, n: usize) -> &str {
    let count = len(s);
    prefix(s, count.saturating_sub(n))
}

/// `re.findall(r'\b\w+\b', s)`: the runs of word characters.
pub fn word_runs(s: &str) -> Vec<&str> {
    s.split(|c: char| !is_word(c))
        .filter(|w| !w.is_empty())
        .collect()
}

/// `re.findall(r"[A-Za-z0-9]+", s)` and the like: runs of characters that
/// pass `keep`.
pub fn runs(s: &str, keep: impl Fn(char) -> bool) -> Vec<&str> {
    s.split(|c: char| !keep(c))
        .filter(|w| !w.is_empty())
        .collect()
}

/// `re.sub(r'\s+', ' ', s)`.
pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `re.sub(r'\s+', '', s)`.
pub fn remove_spaces(s: &str) -> String {
    s.chars().filter(|&c| !is_space(c)).collect()
}

/// `re.sub(r'[^a-zA-Z0-9]', '', s)`.
pub fn ascii_alnum_only(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// `re.sub(r'[^a-zA-Z0-9\s]', '', s)`.
pub fn ascii_alnum_space_only(s: &str) -> String {
    s.chars()
        .filter(|&c| c.is_ascii_alphanumeric() || is_space(c))
        .collect()
}

/// One character against an ASCII letter of a pattern compiled with
/// `re.IGNORECASE`: both ASCII cases, plus the non-ASCII characters
/// Python's `re` also accepts (`İ ı` for `i`, Kelvin sign for `k`, long
/// s for `s`).
pub fn ci_eq(c: char, pattern: char) -> bool {
    let p = pattern.to_ascii_lowercase();
    if c.to_ascii_lowercase() == p && c.is_ascii() {
        return true;
    }
    matches!(
        (p, c),
        ('i', '\u{130}' | '\u{131}') | ('k', '\u{212a}') | ('s', '\u{17f}')
    )
}

/// Case-insensitive (`re.IGNORECASE`) match of an ASCII literal at the start
/// of `s`; returns the rest of `s`.
pub fn ci_strip_prefix<'a>(s: &'a str, literal: &str) -> Option<&'a str> {
    let mut chars = s.char_indices();
    for p in literal.chars() {
        let (_, c) = chars.next()?;
        if p.is_ascii_alphabetic() {
            if !ci_eq(c, p) {
                return None;
            }
        } else if c != p {
            return None;
        }
    }
    Some(chars.next().map_or("", |(i, _)| &s[i..]))
}

/// Case-insensitive (`re.IGNORECASE`) match of an ASCII literal at the end of
/// `s`; returns `s` without it.
pub fn ci_strip_suffix<'a>(s: &'a str, literal: &str) -> Option<&'a str> {
    let n = literal.chars().count();
    let total = len(s);
    if total < n {
        return None;
    }
    let head = prefix(s, total - n);
    let tail = &s[head.len()..];
    ci_strip_prefix(tail, literal).filter(|rest| rest.is_empty())?;
    Some(head)
}

/// Python `str.casefold()`.
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match mapped(tables::CASEFOLD, ch) {
            Some(m) => out.push_str(m),
            None => out.push(ch),
        }
    }
    out
}

/// `unicodedata.normalize('NFKC', s)` with the Unicode version of the 3.x
/// Python.
///
/// The normalization itself comes from the unicode-normalization crate,
/// whose Unicode version is newer. Unicode never changes the normalization
/// of characters once they are assigned, so the two agree on every
/// character Python knows. Characters that Python's version does not know
/// are left untouched by Python: here the text is cut at them, they are kept
/// as they are, and only the pieces between them are normalized (such a
/// character is a starter that nothing composes with, so the cut changes
/// nothing else).
pub fn nfkc(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut piece = String::new();
    for ch in s.chars() {
        if in_ranges(tables::ASSIGNED, ch) {
            piece.push(ch);
        } else {
            out.extend(piece.nfkc());
            piece.clear();
            out.push(ch);
        }
    }
    out.extend(piece.nfkc());
    out
}

/// Python `int(s)` for a string of digits (`str.isdigit()` already true):
/// the value written with ASCII digits and no leading zeros.
///
/// # Errors
///
/// The `ValueError` text of Python when a digit is not a decimal digit
/// (`int('²')`).
pub fn int_of_digits(s: &str) -> Result<String, String> {
    let mut digits = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = ch as u32;
        let run = tables::DECIMAL_RUNS
            .binary_search_by(|&(lo, hi, _)| {
                if hi < c {
                    std::cmp::Ordering::Less
                } else if lo > c {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()
            .map(|i| tables::DECIMAL_RUNS[i]);
        match run {
            Some((lo, _, first)) => {
                let value = first + (c - lo);
                digits.push(char::from_digit(value, 10).unwrap_or('0'));
            }
            None => {
                return Err(format!("invalid literal for int() with base 10: '{s}'"));
            }
        }
    }
    if digits.is_empty() {
        return Err("invalid literal for int() with base 10: ''".to_owned());
    }
    Ok(int_text(&digits))
}

/// Python `str.isdigit()` on an ASCII-only run is the usual check; this is
/// `int(s)` for such a run, as text without leading zeros.
pub fn int_text(s: &str) -> String {
    let trimmed = s.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Python `str.strip(chars)`.
pub fn strip_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_matches(|c: char| chars.contains(c))
}

/// Python `str.rstrip(chars)`.
pub fn rstrip_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_end_matches(|c: char| chars.contains(c))
}

/// Python `str.splitlines()` (without the line ends).
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < bytes.len() {
        let (pos, c) = bytes[i];
        let is_break = matches!(
            c,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if is_break {
            lines.push(&s[start..pos]);
            let mut next = pos + c.len_utf8();
            if c == '\r' && bytes.get(i + 1).is_some_and(|&(_, n)| n == '\n') {
                next += 1;
                i += 1;
            }
            start = next;
        }
        i += 1;
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_case_rules() {
        assert_eq!(lower("ÀB İ"), "àb i\u{307}");
        assert_eq!(upper("straße"), "STRASSE");
        assert_eq!(lower("ΟΔΟΣ ΣΑ"), "οδος σα");
        assert!(is_digit('²') && !is_decimal('²'));
        assert!(str_isdigit("12") && !str_isdigit(""));
        assert!(str_isdecimal("12") && !str_isdecimal("") && !str_isdecimal("\u{2776}"));
        assert!(!is_word('-') && is_word('_') && is_word('é'));
        assert_eq!(casefold("Straße ΣΑ"), "strasse σα");
        assert_eq!(nfkc("Ｄｏｏｍ™ ²"), "DoomTM 2");
        assert_eq!(int_of_digits("0042").as_deref(), Ok("42"));
        assert_eq!(int_of_digits("\u{663}\u{660}").as_deref(), Ok("30"));
        assert!(int_of_digits("\u{2776}").is_err());
    }

    #[test]
    fn ignorecase_literals() {
        assert_eq!(ci_strip_prefix("PLAY Doom", "Play "), Some("Doom"));
        assert_eq!(ci_strip_prefix("Pla", "Play "), None);
        assert!(ci_eq('\u{212a}', 'k'));
        assert_eq!(ci_strip_suffix("GameLAUNCHER", "launcher"), Some("Game"));
    }

    #[test]
    fn python_splitlines() {
        assert_eq!(splitlines("a\r\nb\rc\n\nd"), vec!["a", "b", "c", "", "d"]);
        assert_eq!(splitlines("a\n"), vec!["a"]);
        assert_eq!(splitlines(""), Vec::<&str>::new());
    }
}
