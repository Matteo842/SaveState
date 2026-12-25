//! BML files (`settings.bml` of ares, and of higan and bsnes before it),
//! read as nall reads them (`nall/string/markup/bml.hpp`, "BML v1.0
//! parser"; ares reads its settings with `BML::unserialize(text, " ")`).
//!
//! One node a line: indentation (spaces or tabs) makes a node a child of
//! the line above with less indentation; the name (letters, digits, `+`,
//! `,`, `-`, `.` and any non-ASCII character) is followed by its value:
//! `: text` (the rest of the line, one space after `:` dropped), `=word`
//! or `="text"`; then optional attributes (` name=value`, children of the
//! node) and an optional `//` comment. A child line that starts with `:`
//! adds one more line to the value. Empty lines and lines starting with
//! `//` are skipped. Any error makes the whole file unreadable (nall then
//! returns no document, and ares keeps its default settings).

/// One node: its name, its value (lines joined by `\n`) and its children.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub value: String,
    pub children: Vec<Node>,
}

impl Node {
    /// The first child called `name`.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The node at `path` (`Paths/Saves`), from this node down.
    pub fn get(&self, path: &str) -> Option<&Node> {
        path.split('/')
            .try_fold(self, |node, name| node.child(name))
    }
}

/// `+`, `,`, `-`, `.` (nall: `c - '+' < 4`), letters and digits, and any
/// non-ASCII character (a `str` is valid UTF-8 already).
fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | ',' | '-' | '.') || !c.is_ascii()
}

/// The length in bytes of the name at the start of `text`.
fn name_len(text: &str) -> usize {
    text.find(|c: char| !name_char(c)).unwrap_or(text.len())
}

/// Leading spaces and tabs.
fn depth(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// `text` without one leading space (nall `trimLeft(" ", 1)`).
fn drop_one_space(text: &str) -> &str {
    text.strip_prefix(' ').unwrap_or(text)
}

/// Reads the value after a name (nall `parseData`); returns it and the
/// rest of the line. No value: empty.
fn parse_data(rest: &str) -> Option<(String, &str)> {
    if let Some(quoted) = rest.strip_prefix("=\"") {
        let end = quoted.find('"')?;
        Some((quoted[..end].to_owned(), &quoted[end + 1..]))
    } else if let Some(word) = rest.strip_prefix('=') {
        let end = word.find([' ', '"']).unwrap_or(word.len());
        if word[end..].starts_with('"') {
            return None;
        }
        Some((word[..end].to_owned(), &word[end..]))
    } else if let Some(text) = rest.strip_prefix(':') {
        Some((drop_one_space(text).to_owned(), ""))
    } else {
        Some((String::new(), rest))
    }
}

/// Reads the attributes after a node's value (nall `parseAttributes`).
fn parse_attributes(mut rest: &str, node: &mut Node) -> Option<()> {
    while !rest.is_empty() {
        if !rest.starts_with(' ') {
            return None;
        }
        rest = rest.trim_start_matches(' ');
        if rest.starts_with("//") {
            break;
        }
        let len = name_len(rest);
        if len == 0 {
            return None;
        }
        let name = rest[..len].to_owned();
        let (value, after) = parse_data(&rest[len..])?;
        node.children.push(Node {
            name,
            value,
            children: Vec::new(),
        });
        rest = after;
    }
    Some(())
}

/// Reads the node of `lines[*y]` and its children (nall `parseNode`).
fn parse_node(lines: &[&str], y: &mut usize) -> Option<(usize, Node)> {
    let line = lines[*y];
    *y += 1;
    let own_depth = depth(line);
    let text = &line[own_depth..];
    let len = name_len(text);
    if len == 0 {
        return None;
    }
    let mut node = Node {
        name: text[..len].to_owned(),
        ..Node::default()
    };
    let (value, rest) = parse_data(&text[len..])?;
    let mut value_lines = vec![value];
    let had_value = text[len..].starts_with([':', '=']);
    parse_attributes(rest, &mut node)?;
    if !had_value {
        value_lines.clear();
    }
    while *y < lines.len() {
        let next = lines[*y];
        let next_depth = depth(next);
        if next_depth <= own_depth {
            break;
        }
        if let Some(more) = next[next_depth..].strip_prefix(':') {
            value_lines.push(drop_one_space(more).to_owned());
            *y += 1;
            continue;
        }
        let (_, child) = parse_node(lines, y)?;
        node.children.push(child);
    }
    node.value = value_lines.join("\n");
    Some((own_depth, node))
}

/// The document in `text`: a root node (no name, no value) whose children
/// are the top lines. `None` when nall would refuse the file.
pub fn parse(text: &str) -> Option<Node> {
    // nall turns `\r` into a line break and skips empty and comment lines.
    let lines: Vec<&str> = text
        .split(['\r', '\n'])
        .filter(|line| {
            let body = line.trim_start_matches([' ', '\t']);
            !body.is_empty() && !body.starts_with("//")
        })
        .collect();
    let mut root = Node::default();
    let mut y = 0;
    while y < lines.len() {
        let (node_depth, node) = parse_node(&lines, &mut y)?;
        if node_depth > 0 {
            return None;
        }
        root.children.push(node);
    }
    Some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a real ares `settings.bml` (as `BML::serialize`
    /// writes it: two spaces a level, `Name: value`).
    const ARES: &str = "Video\n  Driver: Direct3D 11\n  Monitor: Default\nPaths\n  Home\n  Firmware\n  Saves: C:/Users/Matteo/Saves/\n  Screenshots\n  SuperFamicom\n    GameBoy\n    BSMemory\n";

    #[test]
    fn reads_ares_settings() {
        let doc = parse(ARES).expect("valid");
        assert_eq!(
            doc.get("Paths/Saves").map(|n| n.value.as_str()),
            Some("C:/Users/Matteo/Saves/")
        );
        assert_eq!(doc.get("Paths/Home").map(|n| n.value.as_str()), Some(""));
        assert_eq!(
            doc.get("Video/Driver").map(|n| n.value.as_str()),
            Some("Direct3D 11")
        );
        assert!(doc.get("Paths/SuperFamicom/GameBoy").is_some());
        assert!(doc.get("Paths/Missing").is_none());
        // `Saves` only as a child of `Paths`.
        assert!(doc.get("Saves").is_none());
    }

    #[test]
    fn values_as_nall_reads_them() {
        let text = "// comment\r\n\r\nA:  two spaces\r\nB=word rest=\"x y\" // end\nC\n  :line one\n  : line two\nD=\"quoted: value\"\n\tE: tab\n";
        let doc = parse(text).expect("valid");
        // One space after `:` dropped, not two.
        assert_eq!(doc.get("A").map(|n| n.value.as_str()), Some(" two spaces"));
        let b = doc.get("B").expect("B");
        assert_eq!(b.value, "word");
        assert_eq!(b.child("rest").map(|n| n.value.as_str()), Some("x y"));
        assert_eq!(
            doc.get("C").map(|n| n.value.as_str()),
            Some("line one\nline two")
        );
        assert_eq!(
            doc.get("D").map(|n| n.value.as_str()),
            Some("quoted: value")
        );
        assert_eq!(doc.get("D/E").map(|n| n.value.as_str()), Some("tab"));
    }

    #[test]
    fn errors_refuse_the_whole_file() {
        assert!(parse("  Indented root\n").is_none());
        assert!(parse("A=\"open\n").is_none());
        assert!(parse("A=x\"y\n").is_none());
        assert!(parse("Paths\n  Saves: x\n  !bad\n").is_none());
        assert!(parse("A?\n").is_none());
        assert_eq!(parse("").expect("empty").children, []);
    }
}
