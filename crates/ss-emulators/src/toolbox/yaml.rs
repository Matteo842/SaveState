//! Top-level text values of YAML files written by `yaml-cpp` (RPCS3
//! `vfs.yml`, `Vita3K` `config.yml`).
//!
//! Only what those emulators write is read: `key: value` lines at the start
//! of a line, the key plain or quoted, the value plain (`C:/Games/`),
//! single-quoted (`'it''s'`) or double-quoted with escapes (`"C:\\Games"`).
//! Nested blocks, lists and multi-line values are not needed and ignored.

/// The text value of the top-level `key`, or `None` when the key is
/// missing or has no text value.
pub fn top_level_string(text: &str, key: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter(|line| !line.starts_with([' ', '\t', '#', '-']))
        .find_map(|line| {
            let (name, rest) = split_key(line)?;
            (name == key).then(|| scalar(rest.trim())).flatten()
        })
}

/// `key: rest` of one line; the key may be quoted.
fn split_key(line: &str) -> Option<(String, &str)> {
    if line.starts_with(['"', '\'']) {
        let (name, len) = quoted(line)?;
        let rest = line[len..].trim_start().strip_prefix(':')?;
        return Some((name, rest));
    }
    // A plain key ends at the first ": " (or ':' at the end of the line).
    let at = line
        .match_indices(':')
        .map(|(i, _)| i)
        .find(|&i| line[i + 1..].is_empty() || line[i + 1..].starts_with([' ', '\t']))?;
    Some((line[..at].trim().to_owned(), &line[at + 1..]))
}

/// A scalar value; `None` for an empty value (the start of a block).
fn scalar(value: &str) -> Option<String> {
    if value.starts_with(['"', '\'']) {
        return quoted(value).map(|(text, _)| text);
    }
    if value.is_empty() || value.starts_with(['#', '{', '[', '|', '>']) {
        return None;
    }
    // A plain scalar ends at " #" (a comment).
    let end = value.find(" #").unwrap_or(value.len());
    let plain = value[..end].trim_end();
    (plain != "~" && plain != "null").then(|| plain.to_owned())
}

/// A quoted scalar at the start of `text`: its value and the number of
/// bytes it takes.
fn quoted(text: &str) -> Option<(String, usize)> {
    let quote = text.chars().next()?;
    let mut out = String::new();
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        match (quote, c) {
            ('\'', '\'') => {
                if chars.peek().is_some_and(|&(_, next)| next == '\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    return Some((out, i + 1));
                }
            }
            ('"', '"') => return Some((out, i + 1)),
            ('"', '\\') => {
                let (_, escaped) = chars.next()?;
                match escaped {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '0' => out.push('\0'),
                    'x' | 'u' | 'U' => {
                        let digits = match escaped {
                            'x' => 2,
                            'u' => 4,
                            _ => 8,
                        };
                        let hex: String = chars.by_ref().take(digits).map(|(_, c)| c).collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    other => out.push(other),
                }
            }
            _ => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_as_yaml_cpp_writes_them() {
        let text = "\u{feff}$(EmulatorDir): \"\"\n/dev_hdd0/: $(EmulatorDir)dev_hdd0/\n\
                    /dev_usb000/: D:/My USB/ # usb\nCore:\n  pref-path: nested\n\
                    pref-path: 'C:\\Users\\it''s'\n\"quoted key\": \"C:\\\\Matt\\xe8o\\u00e8\"\n";
        assert_eq!(
            top_level_string(text, "$(EmulatorDir)").as_deref(),
            Some("")
        );
        assert_eq!(
            top_level_string(text, "/dev_hdd0/").as_deref(),
            Some("$(EmulatorDir)dev_hdd0/")
        );
        assert_eq!(
            top_level_string(text, "/dev_usb000/").as_deref(),
            Some("D:/My USB/")
        );
        assert_eq!(
            top_level_string(text, "pref-path").as_deref(),
            Some("C:\\Users\\it's")
        );
        assert_eq!(
            top_level_string(text, "quoted key").as_deref(),
            Some("C:\\Mattèoè")
        );
        assert_eq!(top_level_string(text, "Core"), None);
        assert_eq!(top_level_string(text, "missing"), None);
        assert_eq!(top_level_string("a: ~\n", "a"), None);
    }
}
