//! Internet shortcut files (`.url`): the `URL=` value of the
//! `[InternetShortcut]` section.
//!
//! A `.url` file is a Windows INI file, and it is read the way Windows reads
//! INI files: section and key names ignore case, the first section and the
//! first key with a name win, a line that is not a `[section]` or a
//! `key=value` is skipped, and a value is the rest of its line. `;` and `#`
//! start comment lines; `key: value` is accepted too, as 3.x did.
//!
//! 3.x read these files with Python's `configparser`, whose rules are for
//! Python config files, not for Windows. 4.0 drops them (each one checked
//! against 3.x by the parity tests):
//! - `%` in a value was read as a variable, so every Epic link
//!   (`...apps/<id>%3A<id>%3A<name>?action=launch`) failed to read;
//! - a repeated section or key, a line before the first section or a line
//!   without `=` made the whole file unreadable;
//! - `[internetshortcut]` in lowercase was not found;
//! - an indented line was glued to the value above it;
//! - keys under `[DEFAULT]` counted for every section;
//! - the file was decoded with the Windows code page only: a UTF-8 file
//!   with a byte-order mark, or with characters whose UTF-8 bytes are not
//!   valid Windows-1252, could not be read. 4.0 reads UTF-8 (with or without
//!   the mark) and falls back to Windows-1252 for other files.
//!
//! Limit: when a link has characters outside the system code page, Windows
//! also writes an `[InternetShortcut.W]` section with the link in UTF-7.
//! 4.0, like 3.x, reads only `[InternetShortcut]`, where Windows puts the
//! same link with those characters replaced.

use std::path::Path;

/// Reads a `.url` file and returns its `URL=` value, or `None` when the
/// file cannot be opened, has no `[InternetShortcut]` section or no `URL`
/// key in it.
pub fn read_url_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    ini_value(&decode(&bytes), "InternetShortcut", "URL").map(str::to_owned)
}

/// The value of `key` in `[section]` of an INI text, by the Windows rules
/// in the module documentation.
pub fn ini_value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if in_section {
                // Windows uses the first section with the name.
                return None;
            }
            in_section = name.trim().eq_ignore_ascii_case(section);
            continue;
        }
        if !in_section || line.starts_with([';', '#']) {
            continue;
        }
        let Some(split) = line.find(['=', ':']) else {
            continue;
        };
        if line[..split].trim_end().eq_ignore_ascii_case(key) {
            return Some(line[split + 1..].trim_start());
        }
    }
    None
}

/// UTF-8 (a leading byte-order mark is dropped), else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|b| cp1252(*b)).collect(),
    }
}

/// One Windows-1252 byte. The five unassigned bytes map to the C1 control
/// with the same number, like Windows' own `MultiByteToWideChar` does.
pub(crate) fn cp1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Option<&str> {
        ini_value(text, "InternetShortcut", "URL")
    }

    #[test]
    fn steam_shortcut() {
        let text = "[{000214A0-0000-0000-C000-000000000046}]\r\nProp3=19,0\r\n\
                    [InternetShortcut]\r\nIDList=\r\nIconIndex=0\r\n\
                    URL=steam://rungameid/945360\r\nIconFile=C:\\Steam\\x.ico\r\n";
        assert_eq!(url(text), Some("steam://rungameid/945360"));
    }

    #[test]
    fn windows_rules() {
        assert_eq!(url("[InternetShortcut]\nurl = a \n"), Some("a"));
        assert_eq!(url("; c\n[InternetShortcut]\n# x\nURL: a\n"), Some("a"));
        assert_eq!(url("[InternetShortcut]\n;URL=a\n"), None);
        assert_eq!(url("[InternetShortcut]\nURL=\n"), Some(""));
        assert_eq!(url("[Other]\nURL=a\n"), None);
        assert_eq!(url("[InternetShortcut]\n[Other]\nURL=a\n"), None);
        assert_eq!(url("[InternetShortcut.W]\nURL=a\n"), None);
        assert_eq!(url(""), None);
    }

    #[test]
    fn differs_from_3x_percent_signs_are_kept() {
        let text =
            "[InternetShortcut]\nURL=com.epicgames.launcher://apps/a%3Ab%3AGame?action=launch\n";
        assert_eq!(
            url(text),
            Some("com.epicgames.launcher://apps/a%3Ab%3AGame?action=launch")
        );
    }

    /// `configparser` refused all of these files.
    #[test]
    fn differs_from_3x_odd_lines_do_not_spoil_the_file() {
        assert_eq!(url("URL=x\n[InternetShortcut]\nURL=a\n"), Some("a"));
        assert_eq!(url("[InternetShortcut]\nURL=a\nURL=b\n"), Some("a"));
        assert_eq!(
            url("[InternetShortcut]\nURL=a\n[InternetShortcut]\nURL=b\n"),
            Some("a")
        );
        assert_eq!(url("[InternetShortcut]\njunk\nURL=a\n"), Some("a"));
    }

    #[test]
    fn differs_from_3x_section_name_ignores_case() {
        assert_eq!(url("[internetshortcut]\nURL=a\n"), Some("a"));
    }

    #[test]
    fn differs_from_3x_no_python_only_rules() {
        // An indented line is not part of the value above it.
        assert_eq!(url("[InternetShortcut]\nURL=a\n  b\n"), Some("a"));
        // `[DEFAULT]` is a Python feature: its keys are not shared.
        assert_eq!(url("[DEFAULT]\nURL=d\n[InternetShortcut]\n"), None);
    }

    #[test]
    fn differs_from_3x_utf8_with_bom_is_read() {
        assert_eq!(decode(b"\xef\xbb\xbf[A]"), "[A]");
        assert_eq!(decode("Café".as_bytes()), "Café");
        assert_eq!(decode(b"Caf\xe9 \x99"), "Café ™");
    }
}
