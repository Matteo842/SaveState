//! Steam's text format (VDF / `KeyValues`): `appmanifest_*.acf`,
//! `libraryfolders.vdf`, `loginusers.vdf`.
//!
//! Read the way Steam's own `KeyValues` reader does, not like the `vdf`
//! Python package that 3.x used (which worked line by line and dropped
//! whatever followed the first key of a line):
//! - tokens are quoted strings, bare words, `{` and `}`; spaces, tabs and
//!   line breaks only separate them, so several keys may share a line;
//! - `//` starts a comment that runs to the end of the line;
//! - in quoted strings `\\`, `\"`, `\n` and `\t` are escapes (Steam writes
//!   Windows paths with doubled backslashes); any other backslash stays;
//! - a key is followed by a string (its value) or by a `{ ... }` block;
//!   a `[$CONDITION]` after a value (used by Valve's game files) is skipped;
//! - a key may appear more than once; looking it up gives the first one and
//!   ignores ASCII case, like Steam's `FindKey`.
//!
//! A text that does not follow these rules (a `}` too many, a block never
//! closed, a key without value) is an error: the file is skipped.

use std::path::Path;

/// A value: text, or a block of keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VdfValue {
    Str(String),
    Map(VdfMap),
}

impl VdfValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            Self::Map(_) => None,
        }
    }

    pub fn as_map(&self) -> Option<&VdfMap> {
        match self {
            Self::Map(map) => Some(map),
            Self::Str(_) => None,
        }
    }
}

/// A block: its keys in file order, repeated keys included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VdfMap {
    entries: Vec<(String, VdfValue)>,
}

impl VdfMap {
    /// The first entry with this key, ignoring ASCII case.
    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        self.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Every entry in file order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &VdfValue)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
}

/// The text does not follow the VDF rules.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a valid Steam VDF text")]
pub struct VdfError;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Text(String),
    Open,
    Close,
    Condition,
}

struct Tokens<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Tokens<'_> {
    fn quoted(&mut self) -> Result<String, VdfError> {
        let mut out = String::new();
        loop {
            match self.chars.next().ok_or(VdfError)? {
                '"' => return Ok(out),
                '\\' => match self.chars.peek() {
                    Some('\\') => {
                        self.chars.next();
                        out.push('\\');
                    }
                    Some('"') => {
                        self.chars.next();
                        out.push('"');
                    }
                    Some('n') => {
                        self.chars.next();
                        out.push('\n');
                    }
                    Some('t') => {
                        self.chars.next();
                        out.push('\t');
                    }
                    _ => out.push('\\'),
                },
                c => out.push(c),
            }
        }
    }

    fn bare(&mut self, first: char) -> String {
        let mut out = String::from(first);
        while let Some(&c) = self.chars.peek() {
            if c.is_whitespace() || matches!(c, '"' | '{' | '}') {
                break;
            }
            self.chars.next();
            out.push(c);
        }
        out
    }

    fn skip_to_line_end(&mut self) {
        for c in self.chars.by_ref() {
            if c == '\n' {
                break;
            }
        }
    }
}

impl Iterator for Tokens<'_> {
    type Item = Result<Token, VdfError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let c = self.chars.next()?;
            return Some(Ok(match c {
                c if c.is_whitespace() || c == '\u{feff}' => continue,
                '/' if self.chars.peek() == Some(&'/') => {
                    self.skip_to_line_end();
                    continue;
                }
                '{' => Token::Open,
                '}' => Token::Close,
                '"' => match self.quoted() {
                    Ok(text) => Token::Text(text),
                    Err(error) => return Some(Err(error)),
                },
                '[' => {
                    // `[$WIN32]` and the like: a condition on the entry.
                    for c in self.chars.by_ref() {
                        if c == ']' {
                            break;
                        }
                    }
                    Token::Condition
                }
                c => Token::Text(self.bare(c)),
            }));
        }
    }
}

/// Parses a VDF text.
///
/// # Errors
/// [`VdfError`] when the text does not follow the rules above.
pub fn loads(input: &str) -> Result<VdfMap, VdfError> {
    let mut tokens = Tokens {
        chars: input.chars().peekable(),
    }
    .filter(|token| token != &Ok(Token::Condition));
    let mut stack: Vec<(String, VdfMap)> = Vec::new();
    let mut current = VdfMap::default();
    while let Some(token) = tokens.next() {
        match token? {
            Token::Text(key) => match tokens.next().ok_or(VdfError)?? {
                Token::Text(value) => current.entries.push((key, VdfValue::Str(value))),
                Token::Open => stack.push((key, std::mem::take(&mut current))),
                Token::Close | Token::Condition => return Err(VdfError),
            },
            Token::Close => {
                let (key, mut parent) = stack.pop().ok_or(VdfError)?;
                parent.entries.push((key, VdfValue::Map(current)));
                current = parent;
            }
            Token::Open | Token::Condition => return Err(VdfError),
        }
    }
    if stack.is_empty() {
        Ok(current)
    } else {
        Err(VdfError)
    }
}

/// Reads a VDF file (UTF-8, as Steam writes it; a byte that is not valid
/// UTF-8 becomes `�`). `None` for a missing or unreadable file or a text
/// that is not valid VDF.
pub fn read_vdf_file(path: &Path) -> Option<VdfMap> {
    let bytes = std::fs::read(path).ok()?;
    loads(&String::from_utf8_lossy(&bytes)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_at<'a>(map: &'a VdfMap, path: &[&str]) -> Option<&'a str> {
        let (last, parents) = path.split_last()?;
        let mut current = map;
        for key in parents {
            current = current.get(key)?.as_map()?;
        }
        current.get(last)?.as_str()
    }

    #[test]
    fn nested_blocks_and_values() {
        let map = loads("\"AppState\"\n{\n\t\"appid\"\t\t\"70\"\n\t\"name\"\t\"Half-Life\"\n}\n")
            .expect("valid");
        assert_eq!(text_at(&map, &["AppState", "appid"]), Some("70"));
        assert_eq!(text_at(&map, &["AppState", "name"]), Some("Half-Life"));
    }

    #[test]
    fn layout_does_not_matter() {
        let map = loads("root { a \"1\" b bare\n c { } d { e 1 } }").expect("valid");
        assert_eq!(text_at(&map, &["root", "a"]), Some("1"));
        assert_eq!(text_at(&map, &["root", "b"]), Some("bare"));
        assert_eq!(text_at(&map, &["root", "d", "e"]), Some("1"));
        let root = map.get("root").and_then(VdfValue::as_map).expect("block");
        let keys: Vec<&str> = root.iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["a", "b", "c", "d"]);
    }

    #[test]
    fn comments_bom_and_conditions() {
        let map =
            loads("\u{feff}// header\n\"a\" \"1\" // note\n\"b\" \"2\" [$WIN32]\n\"c\" \"x//y\"")
                .expect("valid");
        assert_eq!(text_at(&map, &["a"]), Some("1"));
        assert_eq!(text_at(&map, &["b"]), Some("2"));
        assert_eq!(text_at(&map, &["c"]), Some("x//y"));
    }

    #[test]
    fn escapes() {
        let map = loads(r#""p" "C:\\Games\\Steam\x" "q" "say \"hi\"\n""#).expect("valid");
        assert_eq!(text_at(&map, &["p"]), Some(r"C:\Games\Steam\x"));
        assert_eq!(text_at(&map, &["q"]), Some("say \"hi\"\n"));
    }

    #[test]
    fn repeated_keys_and_case() {
        let map = loads("\"LibraryFolders\" { \"1\" \"a\" \"1\" \"b\" }").expect("valid");
        let folders = map
            .get("libraryfolders")
            .and_then(VdfValue::as_map)
            .expect("block");
        assert_eq!(folders.get("1").and_then(VdfValue::as_str), Some("a"));
        assert_eq!(folders.len(), 2);
    }

    #[test]
    fn errors() {
        assert_eq!(loads("}"), Err(VdfError));
        assert_eq!(loads("a"), Err(VdfError));
        assert_eq!(loads("a {"), Err(VdfError));
        assert_eq!(loads("\"k\" \"never closed"), Err(VdfError));
        assert_eq!(loads("{ }"), Err(VdfError));
        assert_eq!(loads(""), Ok(VdfMap::default()));
    }
}
