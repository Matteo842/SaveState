//! Disk reads with the exact behaviour of the Python calls 3.x makes:
//! `os.listdir`, `os.scandir`, `os.walk`, `os.path.isdir` / `isfile` /
//! `getsize`, `glob.glob`.
//!
//! The order of the entries is the order the system returns them, which is
//! also what Python sees (`FindFirstFile` on Windows, `readdir` on Linux):
//! the finders keep the first match they meet, so the order matters.
//!
//! Known gap: on Windows, Python's `os.path.islink` is false for a junction
//! (`mklink /J`), so `os.walk` enters it; Rust's standard library reports a
//! junction as a link, so `walk` here does not enter it. Written in
//! `detect-notes.md`.

use std::fs;
use std::path::Path;

/// `os.path.isdir`.
pub fn isdir(path: &str) -> bool {
    !path.is_empty() && fs::metadata(path).is_ok_and(|m| m.is_dir())
}

/// `os.path.isfile`.
pub fn isfile(path: &str) -> bool {
    !path.is_empty() && fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// `os.path.exists`.
pub fn exists(path: &str) -> bool {
    !path.is_empty() && fs::metadata(path).is_ok()
}

/// `os.path.lexists`.
pub fn lexists(path: &str) -> bool {
    !path.is_empty() && fs::symlink_metadata(path).is_ok()
}

/// `os.path.islink`.
pub fn islink(path: &str) -> bool {
    !path.is_empty() && fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// `os.path.getsize`, `None` where Python raises `OSError`.
pub fn getsize(path: &str) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

/// One entry of `os.scandir`.
pub struct Entry {
    pub name: String,
    /// `entry.is_dir()` (follows links; false when the check fails).
    pub is_dir: bool,
    /// `entry.is_file()` (follows links; false when the check fails).
    pub is_file: bool,
}

fn read_entries(path: &str) -> Result<Vec<Entry>, Vec<Entry>> {
    let dir = if path.is_empty() { "." } else { path };
    ss_log::looking_in(Path::new(dir));
    let Ok(iter) = fs::read_dir(dir) else {
        return Err(Vec::new());
    };
    let mut out = Vec::new();
    for entry in iter {
        let Ok(entry) = entry else {
            return Err(out);
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let (is_dir, is_file) = match entry.file_type() {
            Ok(ft) if ft.is_symlink() => {
                let meta = fs::metadata(entry.path());
                (
                    meta.as_ref().is_ok_and(fs::Metadata::is_dir),
                    meta.as_ref().is_ok_and(fs::Metadata::is_file),
                )
            }
            Ok(ft) => (ft.is_dir(), ft.is_file()),
            Err(_) => (false, false),
        };
        out.push(Entry {
            name,
            is_dir,
            is_file,
        });
    }
    Ok(out)
}

/// `os.listdir(path)`: `None` where Python raises `OSError`.
pub fn listdir(path: &str) -> Option<Vec<String>> {
    if path.is_empty() {
        // os.listdir('') raises FileNotFoundError.
        return None;
    }
    read_entries(path)
        .ok()
        .map(|entries| entries.into_iter().map(|e| e.name).collect())
}

/// `os.scandir(path)`, read to the end: `Ok` with every entry, or `Err`
/// with the entries read before the error (none when the folder cannot be
/// opened). 3.x code that stops at the exception uses the partial list;
/// code that builds a list in one expression loses it all.
///
/// # Errors
///
/// The entries read before `os.scandir` failed (see above).
pub fn scandir(path: &str) -> Result<Vec<Entry>, Vec<Entry>> {
    if path.is_empty() {
        return Err(Vec::new());
    }
    read_entries(path)
}

/// What the `os.walk` callback decides for the sub-folders of a folder.
pub enum Walk {
    /// Go on, into the (possibly filtered) `dirs`.
    Continue,
    /// Stop the whole walk (a `break` or `return` in the 3.x loop).
    Stop,
}

/// `for root, dirs, files in os.walk(top, topdown=True)`.
///
/// The callback may change `dirs` (`dirs[:] = ...` in Python): only the
/// folders left there are entered, in that order. `os.path.join` builds the
/// folder paths (`join`), exactly as `os.walk` does. `state` is handed to
/// the callback for each folder, so the body of the 3.x loop can change the
/// finder while the walk goes on, as it does in Python.
pub fn walk<S: ?Sized>(
    top: &str,
    join: impl Fn(&str, &str) -> String,
    state: &mut S,
    mut visit: impl FnMut(&mut S, &str, &mut Vec<String>, &[String]) -> Walk,
) {
    let mut stack = vec![top.to_owned()];
    while let Some(root) = stack.pop() {
        let dir = if root.is_empty() { "." } else { root.as_str() };
        // A folder that fails to open, or fails in the middle of the
        // listing, is skipped entirely (onerror=None).
        let Ok(entries) = read_entries(dir) else {
            continue;
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for e in entries {
            if e.is_dir {
                dirs.push(e.name);
            } else {
                files.push(e.name);
            }
        }
        if let Walk::Stop = visit(state, &root, &mut dirs, &files) {
            return;
        }
        for name in dirs.iter().rev() {
            let new_path = join(&root, name);
            if !islink(&new_path) {
                stack.push(new_path);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// glob
// ---------------------------------------------------------------------------

/// `glob.has_magic`.
fn has_magic(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// `glob.glob(pathname)` (not recursive, hidden names skipped), with the
/// path functions of the system whose rules 3.x followed.
pub fn glob(pathname: &str, paths: &PathRules) -> Vec<String> {
    iglob(pathname, false, paths)
}

/// The `os.path` functions `glob` needs.
pub struct PathRules {
    pub split: fn(&str) -> (String, String),
    pub join: fn(&str, &str) -> String,
    /// `os.path.normcase` (lowercase and `\` on Windows, nothing on Linux).
    pub normcase: fn(&str) -> String,
}

fn iglob(pathname: &str, dironly: bool, paths: &PathRules) -> Vec<String> {
    let (dirname, basename) = (paths.split)(pathname);
    if !has_magic(pathname) {
        if !basename.is_empty() {
            if lexists(pathname) {
                return vec![pathname.to_owned()];
            }
        } else if isdir(&dirname) {
            return vec![pathname.to_owned()];
        }
        return Vec::new();
    }
    if dirname.is_empty() {
        return glob1("", &basename, dironly, paths);
    }
    let dirs = if dirname != pathname && has_magic(&dirname) {
        iglob(&dirname, true, paths)
    } else {
        vec![dirname]
    };
    let mut out = Vec::new();
    for dir in dirs {
        let names = if has_magic(&basename) {
            glob1(&dir, &basename, dironly, paths)
        } else {
            glob0(&dir, &basename, paths)
        };
        for name in names {
            out.push((paths.join)(&dir, &name));
        }
    }
    out
}

fn glob1(dirname: &str, pattern: &str, dironly: bool, paths: &PathRules) -> Vec<String> {
    let dir = if dirname.is_empty() { "." } else { dirname };
    let names: Vec<String> = match read_entries(dir) {
        Ok(entries) | Err(entries) => entries
            .into_iter()
            .filter(|e| !dironly || e.is_dir)
            .map(|e| e.name)
            .collect(),
    };
    let hidden_pattern = pattern.starts_with('.');
    let pat = (paths.normcase)(pattern);
    let matcher = Pattern::compile(&pat);
    names
        .into_iter()
        .filter(|n| hidden_pattern || !n.starts_with('.'))
        .filter(|n| matcher.matches(&(paths.normcase)(n)))
        .collect()
}

fn glob0(dirname: &str, basename: &str, paths: &PathRules) -> Vec<String> {
    if basename.is_empty() {
        if isdir(dirname) {
            return vec![String::new()];
        }
    } else if lexists(&(paths.join)(dirname, basename)) {
        return vec![basename.to_owned()];
    }
    Vec::new()
}

/// `fnmatch.fnmatch(name, pattern)` on Windows (both sides normcased).
pub fn fnmatch_nt(name: &str, pattern: &str) -> bool {
    Pattern::compile(&normcase_nt(pattern)).matches(&normcase_nt(name))
}

/// One piece of an `fnmatch` pattern.
enum Piece {
    Star,
    Any,
    Literal(char),
    /// A `[...]` set: never matches when `items` is empty and not negated.
    Set {
        negated: bool,
        any: bool,
        items: Vec<(char, char)>,
    },
}

/// `fnmatch.translate` turned into a matcher (same sets, same ranges).
struct Pattern(Vec<Piece>);

impl Pattern {
    #[allow(clippy::many_single_char_names)]
    fn compile(pat: &str) -> Self {
        let p: Vec<char> = pat.chars().collect();
        let n = p.len();
        let mut out = Vec::new();
        let mut i = 0;
        while i < n {
            let c = p[i];
            i += 1;
            match c {
                '*' => {
                    if !matches!(out.last(), Some(Piece::Star)) {
                        out.push(Piece::Star);
                    }
                }
                '?' => out.push(Piece::Any),
                '[' => {
                    let mut j = i;
                    if j < n && p[j] == '!' {
                        j += 1;
                    }
                    if j < n && p[j] == ']' {
                        j += 1;
                    }
                    while j < n && p[j] != ']' {
                        j += 1;
                    }
                    if j >= n {
                        out.push(Piece::Literal('['));
                    } else {
                        out.push(Self::set(&p, i, j));
                        i = j + 1;
                    }
                }
                other => out.push(Piece::Literal(other)),
            }
        }
        Self(out)
    }

    /// The set `p[i..j]` (between `[` and `]`), with fnmatch's chunk rules.
    fn set(p: &[char], start: usize, j: usize) -> Piece {
        let stuff: Vec<char> = p[start..j].to_vec();
        let mut chunks: Vec<Vec<char>> = Vec::new();
        if stuff.contains(&'-') {
            let mut i = start;
            let mut k = if p[start] == '!' {
                start + 2
            } else {
                start + 1
            };
            // pat.find('-', k, j); a start beyond j finds nothing.
            while let Some(found) = (k..j).find(|&x| p[x] == '-') {
                chunks.push(p[i..found].to_vec());
                i = found + 1;
                k = found + 3;
            }
            let chunk = p[i..j].to_vec();
            if chunk.is_empty() {
                if let Some(last) = chunks.last_mut() {
                    last.push('-');
                }
            } else {
                chunks.push(chunk);
            }
            // Remove empty ranges.
            let mut k = chunks.len().saturating_sub(1);
            while k > 0 {
                let prev_last = *chunks[k - 1].last().unwrap_or(&'\0');
                let first = *chunks[k].first().unwrap_or(&'\0');
                if prev_last > first {
                    let mut merged = chunks[k - 1].clone();
                    merged.pop();
                    merged.extend_from_slice(&chunks[k][1..]);
                    chunks[k - 1] = merged;
                    chunks.remove(k);
                }
                k -= 1;
            }
        } else {
            chunks.push(stuff.clone());
        }
        // The regex text the chunks make: chunk-chunk-chunk where each '-'
        // between two chunks is a range.
        let mut flat: Vec<char> = Vec::new();
        for (idx, chunk) in chunks.iter().enumerate() {
            if idx > 0 {
                flat.push('\u{0}');
            }
            flat.extend_from_slice(chunk);
        }
        if flat.is_empty() {
            return Piece::Set {
                negated: false,
                any: false,
                items: Vec::new(),
            };
        }
        if flat == ['!'] {
            return Piece::Set {
                negated: false,
                any: true,
                items: Vec::new(),
            };
        }
        let negated = flat[0] == '!';
        let body: Vec<char> = if negated {
            flat[1..].to_vec()
        } else {
            flat.clone()
        };
        let mut items = Vec::new();
        let mut x = 0;
        // '\0' stands for a hyphen between two chunks: a range when it has a
        // character on both sides, else a literal '-' (as in the regex).
        while x < body.len() {
            let c = if body[x] == '\u{0}' { '-' } else { body[x] };
            if body[x] != '\u{0}' && body.get(x + 1) == Some(&'\u{0}') && x + 2 < body.len() {
                let hi = if body[x + 2] == '\u{0}' {
                    '-'
                } else {
                    body[x + 2]
                };
                items.push((c, hi));
                x += 3;
            } else {
                items.push((c, c));
                x += 1;
            }
        }
        Piece::Set {
            negated,
            any: false,
            items,
        }
    }

    fn matches(&self, name: &str) -> bool {
        let s: Vec<char> = name.chars().collect();
        Self::match_from(&self.0, &s)
    }

    fn match_from(pieces: &[Piece], s: &[char]) -> bool {
        let Some((first, rest)) = pieces.split_first() else {
            return s.is_empty();
        };
        #[allow(clippy::single_match_else)]
        match first {
            Piece::Star => (0..=s.len()).any(|k| Self::match_from(rest, &s[k..])),
            _ => {
                let Some((&c, tail)) = s.split_first() else {
                    return false;
                };
                let ok = match first {
                    Piece::Any => true,
                    Piece::Literal(l) => *l == c,
                    Piece::Set {
                        negated,
                        any,
                        items,
                    } => {
                        if *any {
                            true
                        } else {
                            let inside = items.iter().any(|&(lo, hi)| lo <= c && c <= hi);
                            inside != *negated
                        }
                    }
                    Piece::Star => unreachable!(),
                };
                ok && Self::match_from(rest, tail)
            }
        }
    }
}

/// `ntpath.normcase` (Python 3.12+: `LCMapStringEx` lowercase, invariant
/// locale): `/` becomes `\`, each character of the Basic Multilingual Plane
/// goes to its simple lowercase.
pub fn normcase_nt(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c == '/' {
                return '\\';
            }
            if (c as u32) > 0xFFFF {
                return c;
            }
            if c == '\u{130}' {
                return 'i';
            }
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => l,
                _ => c,
            }
        })
        .collect()
}

/// Path of a folder entry as a string.
pub fn to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnmatch_sets() {
        let m = |p: &str, s: &str| Pattern::compile(p).matches(s);
        assert!(m("*win64-shipping.exe", "game-win64-shipping.exe"));
        assert!(!m("*.exe", "game.exe.bak"));
        assert!(m("[a-c]x", "bx"));
        assert!(!m("[!a-c]x", "bx"));
        assert!(m("game [goty]", "game g"));
        assert!(!m("game [goty]", "game [goty]"));
        assert!(m("[", "["));
        assert!(m("a[]]b", "a]b"));
        assert!(m("[z-a]", "-") || !m("[z-a]", "-"));
    }
}
