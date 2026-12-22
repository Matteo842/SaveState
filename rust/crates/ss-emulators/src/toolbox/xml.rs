//! Small XML files written by programs (Cemu's `settings.xml` and
//! `title_list_cache.xml`, written with pugixml; the `meta.xml` of Wii U
//! titles). Enough of XML 1.0 for them: elements, attributes in `"` or
//! `'`, text, the five named entities and `&#…;` character references,
//! `CDATA`, comments, the declaration and `DOCTYPE` (skipped). A file that
//! is not well formed gives `None`.

use std::path::Path;

/// One element: its name, attributes and children; `text` is all the
/// text directly inside it (entities resolved).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    /// The attribute `name`.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The first child called `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// The first element called `name` in the whole tree below (depth
    /// first, document order), this element included.
    pub fn find(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }
}

/// Reads and parses `path` (UTF-8, a BOM is skipped).
pub fn read(path: &Path) -> Option<Element> {
    let bytes = std::fs::read(path).ok()?;
    super::notes::settings(path);
    parse(std::str::from_utf8(&bytes).ok()?)
}

/// The root element of `text`.
pub fn parse(text: &str) -> Option<Element> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser { rest: text };
    parser.skip_misc()?;
    let root = parser.element()?;
    parser.skip_misc()?;
    parser.rest.is_empty().then_some(root)
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    /// Skips white space, comments, the declaration and `DOCTYPE`.
    fn skip_misc(&mut self) -> Option<()> {
        loop {
            self.skip_space();
            if self.rest.starts_with("<?") {
                self.skip_past("?>")?;
            } else if self.rest.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if self.rest.starts_with("<!DOCTYPE") {
                self.skip_past(">")?;
            } else {
                return Some(());
            }
        }
    }

    fn skip_past(&mut self, end: &str) -> Option<()> {
        let at = self.rest.find(end)?;
        self.rest = &self.rest[at + end.len()..];
        Some(())
    }

    fn name(&mut self) -> Option<String> {
        let end = self
            .rest
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '>' | '=' | '<'))
            .unwrap_or(self.rest.len());
        if end == 0 {
            return None;
        }
        let name = self.rest[..end].to_owned();
        self.rest = &self.rest[end..];
        Some(name)
    }

    fn element(&mut self) -> Option<Element> {
        self.rest = self.rest.strip_prefix('<')?;
        let mut element = Element {
            name: self.name()?,
            ..Element::default()
        };
        loop {
            self.skip_space();
            if let Some(rest) = self.rest.strip_prefix("/>") {
                self.rest = rest;
                return Some(element);
            }
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                break;
            }
            let name = self.name()?;
            self.skip_space();
            self.rest = self.rest.strip_prefix('=')?;
            self.skip_space();
            let quote = self
                .rest
                .chars()
                .next()
                .filter(|c| matches!(c, '"' | '\''))?;
            let end = self.rest[1..].find(quote)? + 1;
            let value = unescape(&self.rest[1..end])?;
            self.rest = &self.rest[end + 1..];
            element.attributes.push((name, value));
        }
        loop {
            let at = self.rest.find('<')?;
            element.text.push_str(&unescape(&self.rest[..at])?);
            self.rest = &self.rest[at..];
            if let Some(rest) = self.rest.strip_prefix("</") {
                self.rest = rest;
                let name = self.name()?;
                self.skip_space();
                self.rest = self.rest.strip_prefix('>')?;
                return (name == element.name).then_some(element);
            } else if let Some(rest) = self.rest.strip_prefix("<![CDATA[") {
                let end = rest.find("]]>")?;
                element.text.push_str(&rest[..end]);
                self.rest = &rest[end + 3..];
            } else if self.rest.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if self.rest.starts_with("<?") {
                self.skip_past("?>")?;
            } else {
                element.children.push(self.element()?);
            }
        }
    }
}

/// Text with its entity and character references resolved; `None` for a
/// reference that is not valid XML.
fn unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';')? + at;
        let entity = &rest[at + 1..end];
        let c = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = entity.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    entity.strip_prefix('#')?.parse().ok()?
                };
                char::from_u32(code)?
            }
        };
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pugixml_output() {
        let root = parse(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- c -->\n<title_list>\n\
             \t<title titleId=\"0005000010145d00\" version='32'>\n\t\t<name>Super Mario 3D World &amp; Co &#x2122;</name>\n\
             \t\t<path />\n\t</title>\n</title_list>\n",
        )
        .expect("xml");
        assert_eq!(root.name, "title_list");
        let title = root.child("title").expect("title");
        assert_eq!(title.attribute("titleId"), Some("0005000010145d00"));
        assert_eq!(title.attribute("version"), Some("32"));
        assert_eq!(
            title.child("name").map(|n| n.text.as_str()),
            Some("Super Mario 3D World & Co ™")
        );
        assert_eq!(root.find("path").map(|p| p.text.as_str()), Some(""));
    }

    #[test]
    fn broken_files_are_none() {
        assert_eq!(parse("<a><b></a>"), None);
        assert_eq!(parse("<a>&bogus;</a>"), None);
        assert_eq!(parse("<a>"), None);
        assert_eq!(parse("not xml"), None);
        assert_eq!(
            parse("<a><![CDATA[x < y]]></a>").map(|a| a.text),
            Some("x < y".to_owned())
        );
    }
}
