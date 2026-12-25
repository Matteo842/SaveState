//! The part of Python 3.13 `configparser` the INI scan uses: a
//! `ConfigParser(interpolation=None, allow_no_value=True,
//! comment_prefixes=('#', ';'), inline_comment_prefixes=('#', ';'))` with
//! the default `strict=True`, `delimiters=('=', ':')`,
//! `empty_lines_in_values=True` and `default_section='DEFAULT'`, and the
//! calls 3.x makes on it: `read_string()`, `has_section()`, `has_option()`,
//! `get()`.
//!
//! Two differences from 3.x, on purpose (bugs a and f of `detect-notes.md`,
//! fixed by decision of Matteo, 2026-12-20):
//!
//! - there is no `clear()`: 3.x reused one parser for every INI file and
//!   `clear()` kept `[DEFAULT]`, so its values leaked into the next files.
//!   The INI scan now uses a new parser for each file;
//! - an indented line after an option without value is skipped. Python
//!   3.13 raises `MultilineContinuationError` there, and 3.x then ignored
//!   the whole file.

use crate::py;

/// The name of the default section.
pub const DEFAULTSECT: &str = "DEFAULT";

/// A stored value: a list of lines while a file is being read, then the
/// joined text; `None` for an option without value.
#[derive(Debug, Clone)]
enum Value {
    None,
    Lines(Vec<String>),
    Text(String),
}

/// An ordered dict of options (`optionxform` = `str.lower()` already done).
type Options = Vec<(String, Value)>;

fn find<'a>(options: &'a Options, name: &str) -> Option<&'a Value> {
    options.iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn find_mut<'a>(options: &'a mut Options, name: &str) -> Option<&'a mut Value> {
    options.iter_mut().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn set(options: &mut Options, name: &str, value: Value) {
    match find_mut(options, name) {
        Some(slot) => *slot = value,
        None => options.push((name.to_owned(), value)),
    }
}

/// The `configparser.Error` subclasses `read_string` can raise here (the
/// INI scan only needs to know that one was raised).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    MissingSectionHeader,
    DuplicateSection,
    DuplicateOption,
    Parsing,
}

#[derive(Debug, Default)]
pub struct ConfigParser {
    sections: Vec<(String, Options)>,
    defaults: Options,
}

/// Which dict the reader writes to (`st.cursect`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Defaults,
    Section(usize),
}

impl ConfigParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// `parser.has_section(section)` (`[DEFAULT]` is not a section).
    pub fn has_section(&self, section: &str) -> bool {
        self.sections.iter().any(|(n, _)| n == section)
    }

    fn section(&self, section: &str) -> Option<&Options> {
        self.sections
            .iter()
            .find(|(n, _)| n == section)
            .map(|(_, o)| o)
    }

    /// `parser.has_option(section, option)`.
    pub fn has_option(&self, section: &str, option: &str) -> bool {
        let option = py::lower(option);
        if section.is_empty() || section == DEFAULTSECT {
            return find(&self.defaults, &option).is_some();
        }
        match self.section(section) {
            None => false,
            Some(options) => {
                find(options, &option).is_some() || find(&self.defaults, &option).is_some()
            }
        }
    }

    /// `parser.get(section, option, fallback=None)`: `None` for a missing
    /// section or option and for an option without value.
    pub fn get(&self, section: &str, option: &str) -> Option<String> {
        let sectiondict = match self.section(section) {
            Some(options) => Some(options),
            None if section == DEFAULTSECT => None,
            None => return None,
        };
        let option = py::lower(option);
        let value = sectiondict
            .and_then(|o| find(o, &option))
            .or_else(|| find(&self.defaults, &option))?;
        match value {
            Value::None => None,
            Value::Text(text) => Some(text.clone()),
            Value::Lines(lines) => Some(lines.join("\n")),
        }
    }

    fn cursor_options(&mut self, cursor: Cursor) -> &mut Options {
        match cursor {
            Cursor::Defaults => &mut self.defaults,
            Cursor::Section(i) => &mut self.sections[i].1,
        }
    }

    /// `parser.read_string(text)`.
    ///
    /// # Errors
    /// The `configparser.Error` 3.x would raise; what was read before the
    /// error stays in the parser, as in Python.
    pub fn read_string(&mut self, text: &str) -> Result<(), ParseError> {
        let result = self.read_inner(text);
        self.join_multiline_values();
        result
    }

    fn read_inner(&mut self, text: &str) -> Result<(), ParseError> {
        let mut elements_added: Vec<(String, Option<String>)> = Vec::new();
        let mut cursect: Option<Cursor> = None;
        let mut sectname: Option<String> = None;
        let mut optname: Option<String> = None;
        let mut indent_level: usize = 0;
        let mut errors = false;

        for line in split_lines_keepends(text) {
            let clean = clean_line(line);
            if clean.is_empty() {
                // empty_lines_in_values: an empty line (no comment) is part
                // of the current value.
                let has_comments = py::strip(line) != clean;
                if !has_comments
                    && let (Some(cursor), Some(name)) = (cursect, optname.as_deref())
                    && !name.is_empty()
                    && let Some(Value::Lines(lines)) = find_mut(self.cursor_options(cursor), name)
                {
                    lines.push(String::new());
                }
                continue;
            }

            let cur_indent_level = line.chars().position(|c| !py::is_space(c)).unwrap_or(0);

            // A continuation line?
            if let (Some(cursor), Some(name)) = (cursect, optname.as_deref())
                && !name.is_empty()
                && cur_indent_level > indent_level
            {
                // Differs from 3.x on purpose (bug f): after an option
                // without value Python 3.13 raises
                // `MultilineContinuationError` and the whole file is lost.
                // Here only this line is skipped; the option keeps no value
                // and the rest of the file is read.
                if let Some(Value::Lines(lines)) = find_mut(self.cursor_options(cursor), name) {
                    lines.push(clean.clone());
                }
                continue;
            }

            indent_level = cur_indent_level;
            if let Some(header) = section_header(&clean) {
                sectname = Some(header.clone());
                if let Some(i) = self.sections.iter().position(|(n, _)| *n == header) {
                    if elements_added.contains(&(header.clone(), None)) {
                        return Err(ParseError::DuplicateSection);
                    }
                    cursect = Some(Cursor::Section(i));
                    elements_added.push((header, None));
                } else if header == DEFAULTSECT {
                    cursect = Some(Cursor::Defaults);
                } else {
                    self.sections.push((header.clone(), Vec::new()));
                    cursect = Some(Cursor::Section(self.sections.len() - 1));
                    elements_added.push((header, None));
                }
                optname = None;
                continue;
            }
            let Some(cursor) = cursect else {
                return Err(ParseError::MissingSectionHeader);
            };

            // An option line (OPTCRE_NV always matches).
            let (option, value) = split_option(&clean);
            if option.is_empty() {
                errors = true;
            }
            let name = py::lower(option.trim_end_matches(py::is_space));
            let key = (sectname.clone().unwrap_or_default(), Some(name.clone()));
            if elements_added.contains(&key) {
                return Err(ParseError::DuplicateOption);
            }
            elements_added.push(key);
            let stored = match value {
                Some(value) => Value::Lines(vec![py::strip(value).to_owned()]),
                None => Value::None,
            };
            set(self.cursor_options(cursor), &name, stored);
            optname = Some(name);
        }
        if errors {
            return Err(ParseError::Parsing);
        }
        Ok(())
    }

    /// `_join_multiline_values`.
    fn join_multiline_values(&mut self) {
        let join = |options: &mut Options| {
            for (_, value) in options.iter_mut() {
                if let Value::Lines(lines) = value {
                    let joined = lines.join("\n");
                    *value = Value::Text(joined.trim_end_matches(py::is_space).to_owned());
                }
            }
        };
        join(&mut self.defaults);
        for (_, options) in &mut self.sections {
            join(options);
        }
    }
}

/// The lines of `io.StringIO(text)`: split after each `\n`, ends kept.
fn split_lines_keepends(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(i) = rest.find('\n') {
            out.push(&rest[..=i]);
            rest = &rest[i + 1..];
        } else {
            out.push(rest);
            rest = "";
        }
    }
    out
}

/// `_Line.clean`: `''` for a full-line comment, else the line up to the
/// first inline comment (a `#` or `;` at the start or after whitespace),
/// stripped.
fn clean_line(line: &str) -> String {
    let stripped = py::strip(line);
    if stripped.starts_with('#') || stripped.starts_with(';') {
        return String::new();
    }
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut cut = line.len();
    for (k, &(pos, c)) in chars.iter().enumerate() {
        if k == 0 && matches!(c, '#' | ';') {
            cut = pos;
            break;
        }
        if py::is_space(c)
            && chars
                .get(k + 1)
                .is_some_and(|&(_, n)| matches!(n, '#' | ';'))
        {
            cut = pos;
            break;
        }
    }
    py::strip(&line[..cut]).to_owned()
}

/// `SECTCRE.match(clean)`: `\[(?P<header>.+)\]`, the header running to the
/// last `]`.
fn section_header(clean: &str) -> Option<String> {
    let rest = clean.strip_prefix('[')?;
    let close = rest.rfind(']')?;
    (close > 0).then(|| rest[..close].to_owned())
}

/// `OPTCRE_NV.match(clean)`: the option before the first `=` or `:` and
/// the value after it, or the whole line and no value.
fn split_option(clean: &str) -> (&str, Option<&str>) {
    match clean.find(['=', ':']) {
        Some(d) => (
            clean[..d].trim_end_matches(py::is_space),
            Some(clean[d + 1..].trim_start_matches(py::is_space)),
        ),
        None => (clean, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_python() {
        let mut p = ConfigParser::new();
        assert_eq!(
            p.read_string("[DEFAULT]\nSavePath = d\n[Settings]\nSavePath = \"x\" ; c\nOther\n"),
            Ok(())
        );
        assert_eq!(p.get("Settings", "savepath").as_deref(), Some("\"x\""));
        assert!(p.has_option("Settings", "SAVEPATH"));
        assert_eq!(p.get("Settings", "other"), None);
        assert_eq!(p.get(DEFAULTSECT, "savepath").as_deref(), Some("d"));
        assert!(!p.has_section(DEFAULTSECT));
        // Python raises here too, after keeping what it read.
        let mut p = ConfigParser::new();
        assert_eq!(
            p.read_string("[A]\nk=1\nj = a\n  b\nk=2\n"),
            Err(ParseError::DuplicateOption)
        );
        assert_eq!(p.get("A", "j").as_deref(), Some("a\nb"));
        assert_eq!(
            ConfigParser::new().read_string("k=1\n"),
            Err(ParseError::MissingSectionHeader)
        );
        assert_eq!(
            ConfigParser::new().read_string("[A]\n=1\n"),
            Err(ParseError::Parsing)
        );
    }

    /// Bug f of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20.
    /// Python 3.13 raises `MultilineContinuationError` on the indented line
    /// after `Other` (an option without value), and 3.x then skipped the
    /// whole file, `SavePath` included. 4.0 skips only that line.
    #[test]
    fn differs_from_3x_continuation_after_option_without_value() {
        let mut p = ConfigParser::new();
        assert_eq!(
            p.read_string("[Settings]\nOther\n  more\n  and more\nSavePath = saves\n  next\n"),
            Ok(())
        );
        assert!(p.has_option("Settings", "other"));
        assert_eq!(p.get("Settings", "other"), None);
        assert_eq!(
            p.get("Settings", "savepath").as_deref(),
            Some("saves\nnext")
        );
        assert!(!p.has_option("Settings", "more"));
    }
}
