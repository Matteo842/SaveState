//! Python 3.13 `ntpath` (Windows `os.path`) on strings: same results,
//! character for character, as the functions the 3.x code calls.
//!
//! Only the pure string functions live here; checks on the disk use
//! `std::fs`.

const SEP: char = '\\';

fn is_sep(c: char) -> bool {
    c == '\\' || c == '/'
}

/// `ntpath.splitroot`: (drive, root, tail).
pub fn splitroot(p: &str) -> (&str, &str, &str) {
    let normp: String = p.replace('/', "\\");
    let chars: Vec<char> = normp.chars().collect();
    // Byte offset in `p` of the character at `index` (both strings have the
    // same characters, '/' and '\' have the same length).
    let at = |index: usize| -> usize { p.char_indices().nth(index).map_or(p.len(), |(i, _)| i) };
    if chars.first() == Some(&SEP) {
        if chars.get(1) == Some(&SEP) {
            // UNC drives (\\server\share, \\?\UNC\server\share) and device
            // drives (\\.\device, \\?\device).
            let prefix: String = chars.iter().take(8).collect::<String>().to_uppercase();
            let start = if prefix == "\\\\?\\UNC\\" { 8 } else { 2 };
            let Some(index) = find_char(&chars, SEP, start) else {
                return (p, "", "");
            };
            let Some(index2) = find_char(&chars, SEP, index + 1) else {
                return (p, "", "");
            };
            let (a, b) = (at(index2), at(index2 + 1));
            return (&p[..a], &p[a..b], &p[b..]);
        }
        // Relative path with a root, for example \Windows.
        let one = at(1);
        return ("", &p[..one], &p[one..]);
    }
    if chars.get(1) == Some(&':') {
        let two = at(2);
        if chars.get(2) == Some(&SEP) {
            let three = at(3);
            return (&p[..two], &p[two..three], &p[three..]);
        }
        return (&p[..two], "", &p[two..]);
    }
    ("", "", p)
}

fn find_char(chars: &[char], wanted: char, start: usize) -> Option<usize> {
    chars
        .iter()
        .enumerate()
        .skip(start)
        .find(|(_, c)| **c == wanted)
        .map(|(i, _)| i)
}

/// `ntpath.split`: (head, tail).
pub fn split(p: &str) -> (String, &str) {
    let (drive, root, rest) = splitroot(p);
    let cut = rest.rfind(is_sep).map_or(0, |i| i + 1);
    let (head, tail) = rest.split_at(cut);
    (
        format!("{drive}{root}{}", head.trim_end_matches(is_sep)),
        tail,
    )
}

/// `ntpath.basename`.
pub fn basename(p: &str) -> &str {
    split(p).1
}

/// `ntpath.dirname`.
pub fn dirname(p: &str) -> String {
    split(p).0
}

/// `ntpath.splitext`: (root, extension with its dot).
pub fn splitext(p: &str) -> (&str, &str) {
    super::splitext_generic(p, is_sep)
}

/// `ntpath.isabs` (3.13: a drive with a root, or two leading separators).
pub fn isabs(s: &str) -> bool {
    let head: String = s
        .chars()
        .take(3)
        .map(|c| if c == '/' { SEP } else { c })
        .collect();
    head.get(1..).is_some_and(|rest| rest.starts_with(":\\")) || head.starts_with("\\\\")
}

/// `ntpath.join(path, *paths)`.
pub fn join(path: &str, paths: &[&str]) -> String {
    let (d, r, p) = splitroot(path);
    let (mut drive, mut root, mut result) = (d.to_owned(), r.to_owned(), p.to_owned());
    for next in paths {
        let (p_drive, p_root, p_path) = splitroot(next);
        if !p_root.is_empty() {
            if !p_drive.is_empty() || drive.is_empty() {
                p_drive.clone_into(&mut drive);
            }
            p_root.clone_into(&mut root);
            p_path.clone_into(&mut result);
            continue;
        } else if !p_drive.is_empty() && p_drive != drive {
            if p_drive.to_lowercase() != drive.to_lowercase() {
                p_drive.clone_into(&mut drive);
                p_root.clone_into(&mut root);
                p_path.clone_into(&mut result);
                continue;
            }
            p_drive.clone_into(&mut drive);
        }
        if result.chars().last().is_some_and(|c| !is_sep(c)) {
            result.push(SEP);
        }
        result.push_str(p_path);
    }
    if !result.is_empty()
        && root.is_empty()
        && drive
            .chars()
            .last()
            .is_some_and(|c| !matches!(c, ':' | '\\' | '/'))
    {
        return format!("{drive}{SEP}{result}");
    }
    format!("{drive}{root}{result}")
}

/// `ntpath.normpath`: '/' becomes '\', repeated separators and '.' parts go
/// away, '..' removes the part before it (never above a root).
pub fn normpath(path: &str) -> String {
    let path = path.replace('/', "\\");
    let (drive, root, rest) = splitroot(&path);
    let prefix = format!("{drive}{root}");
    let mut comps: Vec<&str> = Vec::new();
    for comp in rest.split(SEP) {
        match comp {
            "" | "." => {}
            ".." => {
                if comps.last().is_some_and(|last| *last != "..") {
                    comps.pop();
                } else if comps.is_empty() && !root.is_empty() {
                    // ".." right after a root has nowhere to go.
                } else {
                    comps.push(comp);
                }
            }
            _ => comps.push(comp),
        }
    }
    if prefix.is_empty() && comps.is_empty() {
        return ".".to_owned();
    }
    format!("{prefix}{}", comps.join("\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        assert_eq!(splitroot("C:\\Games\\x"), ("C:", "\\", "Games\\x"));
        assert_eq!(
            splitroot("\\\\srv\\share\\a"),
            ("\\\\srv\\share", "\\", "a")
        );
        assert_eq!(splitroot("\\\\srv"), ("\\\\srv", "", ""));
        assert_eq!(dirname("C:\\Games\\x.exe"), "C:\\Games");
        assert_eq!(dirname("C:\\x.exe"), "C:\\");
        assert_eq!(basename("C:/Games/x.exe"), "x.exe");
        assert_eq!(splitext("Game.exe.lnk"), ("Game.exe", ".lnk"));
        assert_eq!(splitext(".lnk"), (".lnk", ""));
        assert_eq!(normpath("C:/Games//x/../y/."), "C:\\Games\\y");
        assert_eq!(normpath(""), ".");
        assert_eq!(normpath("..\\a"), "..\\a");
        assert_eq!(normpath("C:\\.."), "C:\\");
        assert!(isabs("C:\\x"));
        assert!(!isabs("\\x"));
        assert!(isabs("//srv/share"));
        assert_eq!(join("C:\\a", &["b", "c.exe"]), "C:\\a\\b\\c.exe");
        assert_eq!(join("C:\\a", &["D:\\b"]), "D:\\b");
        assert_eq!(join("C:\\a", &["\\b"]), "C:\\b");
    }
}
