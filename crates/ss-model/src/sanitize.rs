//! Folder names for backups, ported from `sanitize_foldername` in
//! `core/core_logic.py`. The result decides where backups are stored, so it must
//! stay identical to the 3.x output.

/// Name used by 3.x when nothing usable is left after cleaning.
pub const INVALID_NAME_FALLBACK: &str = "_invalid_profile_name_";

/// Characters that are not allowed in file or folder names on Windows.
const FORBIDDEN_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Turns a profile name into a backup folder name, step by step like 3.x:
/// control characters become spaces, forbidden characters are removed, runs of
/// whitespace become one space, then spaces and dots are trimmed from both ends.
pub fn sanitize_folder_name(name: &str) -> String {
    // 1. Control characters (U+0000-U+001F, U+007F) become a space.
    // 2. Characters forbidden on Windows are removed.
    let cleaned: String = name
        .chars()
        .filter(|c| !FORBIDDEN_CHARS.contains(c))
        .map(|c| if is_control(c) { ' ' } else { c })
        .collect();
    // 3. Any run of whitespace becomes a single space.
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // 4-6. Trim spaces, then dots, then the spaces the dots were hiding.
    let trimmed = collapsed.trim().trim_matches('.').trim();
    // 7. Nothing left: fixed fallback name.
    if trimmed.is_empty() {
        INVALID_NAME_FALLBACK.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// True if `stored` can be used as one folder inside the backup folder: not
/// empty, no forbidden or control characters, not only dots and spaces (".."
/// would point outside). Older 3.x versions may have stored names that are not
/// in today's sanitized form (for example two spaces in a row); those stay valid
/// so their existing backups are still found.
pub fn is_safe_folder_name(stored: &str) -> bool {
    !stored.is_empty()
        && !stored
            .chars()
            .any(|c| FORBIDDEN_CHARS.contains(&c) || is_control(c))
        && !stored.chars().all(|c| c == '.' || c.is_whitespace())
}

fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_matches_3x_examples() {
        let cases = [
            ("Hollow Knight", "Hollow Knight"),
            ("  ..Dots and  Spaces..  ", "Dots and Spaces"),
            ("Odd<Chars>|Name?", "OddCharsName"),
            ("Star Courier: Remastered", "Star Courier Remastered"),
            ("Line\nBreak\tTab", "Line Break Tab"),
            ("..name..", "name"),
            (". name .", "name"),
            ("v1.2 Beta.", "v1.2 Beta"),
            ("Ninja Garden ゲーム", "Ninja Garden ゲーム"),
            ("***", INVALID_NAME_FALLBACK),
            ("", INVALID_NAME_FALLBACK),
            // ". ." loses its outer dots, the middle space is trimmed: nothing left.
            (" . . ", INVALID_NAME_FALLBACK),
        ];
        for (input, expected) in cases {
            assert_eq!(sanitize_folder_name(input), expected, "input {input:?}");
        }
    }

    #[test]
    fn unicode_whitespace_is_collapsed_like_python() {
        // U+3000 ideographic space and U+00A0 no-break space are whitespace in
        // Python's `\s` and in Rust's `char::is_whitespace`.
        assert_eq!(sanitize_folder_name("A\u{3000}\u{a0} B"), "A B");
    }

    #[test]
    fn safe_folder_names() {
        assert!(is_safe_folder_name("Hollow Knight"));
        assert!(is_safe_folder_name("Two  Spaces"));
        assert!(is_safe_folder_name("v1.2"));
        assert!(!is_safe_folder_name(""));
        assert!(!is_safe_folder_name(".."));
        assert!(!is_safe_folder_name(" . "));
        assert!(!is_safe_folder_name("..\\..\\Windows"));
        assert!(!is_safe_folder_name("a/b"));
        assert!(!is_safe_folder_name("C:"));
        assert!(!is_safe_folder_name("bad\u{1}name"));
    }
}
