//! Config files written by Qt's `QSettings` in INI format (yuzu and its
//! forks, Citra, many Qt emulators).
//!
//! Read as Qt writes them (`qsettings.cpp`), not as a generic INI file:
//! - section and key names are percent-encoded (`[Data%20Storage]`) and a
//!   `/` inside a key is written as `\` (`nand_directory\default`);
//! - a value may be quoted (`"D:/Games, Switch/"`), uses C escapes (`\\`,
//!   `\"`, `\n`, `\t`, ...) and `\xHHHH` for characters Qt 5 does not write
//!   as text (`C:/Users/Matt\xe8o`); Qt 6 writes UTF-8 text;
//! - an unquoted `,` separates the items of a list;
//! - `@Invalid()` is an empty value, a value that starts with `@` is
//!   written as `@@...`, other types as `@Type(...)`.
//!
//! Lines starting with `;` or `#` are comments.

use std::collections::HashMap;
use std::path::Path;

/// One parsed file: `(section, key)` → raw value text. Names are stored
/// decoded and in lower case (lookups ignore case, as 3.x did).
#[derive(Debug, Default, Clone)]
pub struct QtIni {
    values: HashMap<(String, String), String>,
}

impl QtIni {
    /// Reads `path`; `None` when the file cannot be read. Bytes that are not
    /// UTF-8 are replaced (Qt writes UTF-8 or plain ASCII with escapes).
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        super::notes::settings(path);
        Some(Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut values = HashMap::new();
        let mut section = String::from("general");
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = unescape_key(name).to_lowercase();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = unescape_key(key.trim()).to_lowercase();
            values.insert((section.clone(), key), value.trim().to_owned());
        }
        Self { values }
    }

    /// The value of `key` in `section` as one string. `section` and `key`
    /// are given decoded (`"Data Storage"`, `"nand_directory/default"`).
    /// `None` when missing, `@Invalid()`, another type, or a list of more
    /// than one item.
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        let raw = self
            .values
            .get(&(section.to_lowercase(), key.to_lowercase()))?;
        let mut items = unescape_value(raw);
        if items.len() != 1 {
            return None;
        }
        let item = items.pop()?;
        if let Some(rest) = item.strip_prefix("@@") {
            return Some(format!("@{rest}"));
        }
        if let Some(inner) = item
            .strip_prefix("@String(")
            .and_then(|s| s.strip_suffix(')'))
        {
            return Some(inner.to_owned());
        }
        if item.starts_with('@') && item.ends_with(')') && item.contains('(') {
            return None;
        }
        Some(item)
    }

    /// The value of `key` in `section` as a string list (`QStringList`):
    /// every item, unquoted and unescaped. Empty when missing or
    /// `@Invalid()` (Qt's empty list). A single item is a one-item list,
    /// as Qt reads it back.
    pub fn get_list(&self, section: &str, key: &str) -> Vec<String> {
        let Some(raw) = self
            .values
            .get(&(section.to_lowercase(), key.to_lowercase()))
        else {
            return Vec::new();
        };
        let items = unescape_value(raw);
        if items.len() == 1 && items[0] == "@Invalid()" {
            return Vec::new();
        }
        items
            .into_iter()
            .map(|item| match item.strip_prefix("@@") {
                Some(rest) => format!("@{rest}"),
                None => item,
            })
            .collect()
    }

    /// A boolean the way Qt reads one (`true`/`false`, any case; `1`/`0`).
    pub fn get_bool(&self, section: &str, key: &str) -> Option<bool> {
        let value = self.get(section, key)?;
        match value.trim().to_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }
}

/// Qt `iniUnescapedKey`: `%XX` and `%UXXXX` decoded, `\` turned into `/`.
fn unescape_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let mut out = String::new();
    let mut bytes = Vec::new();
    let mut i = 0;
    let flush = |bytes: &mut Vec<u8>, out: &mut String| {
        if !bytes.is_empty() {
            out.push_str(&String::from_utf8_lossy(bytes));
            bytes.clear();
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '%' {
            if chars.get(i + 1) == Some(&'U') {
                let hex: String = chars.iter().skip(i + 2).take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    flush(&mut bytes, &mut out);
                    out.push(ch);
                    i += 6;
                    continue;
                }
            } else {
                let hex: String = chars.iter().skip(i + 1).take(2).collect();
                if hex.len() == 2
                    && let Ok(byte) = u8::from_str_radix(&hex, 16)
                {
                    bytes.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        flush(&mut bytes, &mut out);
        out.push(if c == '\\' { '/' } else { c });
        i += 1;
    }
    flush(&mut bytes, &mut out);
    out
}

/// Qt `iniUnescapedStringList`: the items of a value, unquoted and
/// unescaped. Unquoted spaces at the ends of an item are dropped.
fn unescape_value(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut items = Vec::new();
    let mut current = String::new();
    // Length of `current` that must be kept (quoted or escaped text).
    let mut kept = 0;
    let mut in_quotes = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                in_quotes = !in_quotes;
                kept = current.len();
                i += 1;
            }
            ',' if !in_quotes => {
                items.push(finish(&current, kept));
                current.clear();
                kept = 0;
                i += 1;
            }
            '\\' if i + 1 < chars.len() => {
                let (ch, used) = escape(&chars[i + 1..]);
                current.extend(ch);
                kept = current.len();
                i += 1 + used;
            }
            _ => {
                if c.is_whitespace() && current.is_empty() && !in_quotes {
                    // leading unquoted space
                } else {
                    current.push(c);
                    if in_quotes || !c.is_whitespace() {
                        kept = current.len();
                    }
                }
                i += 1;
            }
        }
    }
    items.push(finish(&current, kept));
    items
}

fn finish(current: &str, kept: usize) -> String {
    current[..kept.min(current.len())].to_owned()
}

/// One escape after `\`: the character(s) it stands for and how many input
/// characters it used.
fn escape(rest: &[char]) -> (Option<char>, usize) {
    let simple = match rest[0] {
        'a' => Some('\u{7}'),
        'b' => Some('\u{8}'),
        'f' => Some('\u{c}'),
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'v' => Some('\u{b}'),
        '"' | '\'' | '\\' | '?' => Some(rest[0]),
        _ => None,
    };
    if simple.is_some() {
        return (simple, 1);
    }
    if rest[0] == 'x' {
        let hex: String = rest[1..]
            .iter()
            .take_while(|c| c.is_ascii_hexdigit())
            .take(4)
            .collect();
        if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
            return (Some(ch), 1 + hex.len());
        }
        return (None, 1);
    }
    if rest[0].is_digit(8) {
        let oct: String = rest.iter().take_while(|c| c.is_digit(8)).take(3).collect();
        if let Some(ch) = u32::from_str_radix(&oct, 8).ok().and_then(char::from_u32) {
            return (Some(ch), oct.len());
        }
    }
    // Unknown escape: Qt keeps the character.
    (Some(rest[0]), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YUZU: &str = "[Data%20Storage]\n\
        use_virtual_sd=true\n\
        use_virtual_sd\\default=true\n\
        nand_directory=D:/Switch/nand/\n\
        nand_directory\\default=false\n\
        [UI]\n\
        theme=default\n";

    #[test]
    fn reads_yuzu_data_storage() {
        let ini = QtIni::parse(YUZU);
        assert_eq!(
            ini.get("Data Storage", "nand_directory").as_deref(),
            Some("D:/Switch/nand/")
        );
        assert_eq!(
            ini.get_bool("Data Storage", "nand_directory/default"),
            Some(false)
        );
        assert_eq!(ini.get_bool("data storage", "USE_VIRTUAL_SD"), Some(true));
        assert_eq!(ini.get("UI", "nand_directory"), None);
    }

    #[test]
    fn quoted_values_keep_commas_and_spaces() {
        let ini = QtIni::parse("[S]\na=\"D:/Games, Switch/nand/ \"\nb=one, two\nc=  x  \n");
        assert_eq!(
            ini.get("S", "a").as_deref(),
            Some("D:/Games, Switch/nand/ ")
        );
        assert_eq!(ini.get("S", "b"), None, "a list is not one string");
        assert_eq!(ini.get("S", "c").as_deref(), Some("x"));
    }

    #[test]
    fn escapes_are_decoded() {
        let ini = QtIni::parse(
            "[S]\nqt5=C:/Users/Matt\\xe8o/nand/\nslash=C:\\\\x\\\\y\nq=say \\\"hi\\\"\nqt6=C:/Users/Mattèo/\n",
        );
        assert_eq!(
            ini.get("S", "qt5").as_deref(),
            Some("C:/Users/Mattèo/nand/")
        );
        assert_eq!(ini.get("S", "slash").as_deref(), Some("C:\\x\\y"));
        assert_eq!(ini.get("S", "q").as_deref(), Some("say \"hi\""));
        assert_eq!(ini.get("S", "qt6").as_deref(), Some("C:/Users/Mattèo/"));
    }

    #[test]
    fn variant_markers() {
        let ini = QtIni::parse("[S]\na=@Invalid()\nb=@@home\nc=@String(x)\nd=@ByteArray(x)\n");
        assert_eq!(ini.get("S", "a"), None);
        assert_eq!(ini.get("S", "b").as_deref(), Some("@home"));
        assert_eq!(ini.get("S", "c").as_deref(), Some("x"));
        assert_eq!(ini.get("S", "d"), None);
    }

    #[test]
    fn string_lists() {
        let ini = QtIni::parse(
            "[Launcher]\ngame_dirs=C:/Games/PS5, \"D:/My, Games\", E:/Matt\\xe8o\none=C:/Games\nnone=@Invalid()\nat=@@x, y\n",
        );
        assert_eq!(
            ini.get_list("Launcher", "game_dirs"),
            ["C:/Games/PS5", "D:/My, Games", "E:/Mattèo"]
        );
        assert_eq!(ini.get_list("Launcher", "one"), ["C:/Games"]);
        assert_eq!(ini.get_list("Launcher", "none"), Vec::<String>::new());
        assert_eq!(ini.get_list("Launcher", "missing"), Vec::<String>::new());
        assert_eq!(ini.get_list("Launcher", "at"), ["@x", "y"]);
    }

    #[test]
    fn keys_are_percent_decoded() {
        assert_eq!(unescape_key("Data%20Storage"), "Data Storage");
        assert_eq!(unescape_key("a\\b"), "a/b");
        assert_eq!(unescape_key("%U00e8x"), "èx");
        assert_eq!(unescape_key("%C3%A8"), "è");
    }
}
