//! The `os.path` functions the finders need beyond those of
//! `ss_sources::py` (`splitdrive`, `relpath`, `expanduser`, `expandvars`),
//! for Windows (`nt`) and Linux (`posix`), Python 3.13 rules.

/// Windows `ntpath`.
pub mod nt {
    use crate::py::Environ;
    pub use crate::py::ntpath::{basename, dirname, isabs, join, normpath, split, splitext};

    /// `os.sep`.
    pub const SEP: char = '\\';

    /// `ntpath.join(a, b)`.
    pub fn join2(a: &str, b: &str) -> String {
        join(a, &[b])
    }

    /// `ntpath.splitdrive`: (drive, root and tail).
    pub fn splitdrive(p: &str) -> (&str, &str) {
        let (drive, _, _) = crate::py::ntpath::splitroot(p);
        p.split_at(drive.len())
    }

    /// `ntpath.split` with owned parts (for `glob`).
    pub fn split_owned(p: &str) -> (String, String) {
        let (head, tail) = split(p);
        (head, tail.to_owned())
    }

    /// `ntpath.abspath` for the paths the finders give it (absolute ones):
    /// `normpath`. Known gap: Windows' `GetFullPathNameW`, which Python
    /// calls, also drops trailing dots and spaces of each part; see
    /// `detect-notes.md`.
    pub fn abspath(p: &str) -> String {
        if isabs(p) {
            normpath(p)
        } else {
            let cwd = std::env::current_dir()
                .map_or_else(|_| String::new(), |c| c.to_string_lossy().into_owned());
            normpath(&join2(&cwd, p))
        }
    }

    /// `ntpath.relpath(path, start)`; `None` where Python raises
    /// `ValueError` (different drives).
    pub fn relpath(path: &str, start: &str) -> Option<String> {
        let start_abs = abspath(&normpath(start));
        let path_abs = abspath(&normpath(path));
        let (start_drive, _, start_rest) = crate::py::ntpath::splitroot(&start_abs);
        let (path_drive, _, path_rest) = crate::py::ntpath::splitroot(&path_abs);
        if crate::fsx::normcase_nt(start_drive) != crate::fsx::normcase_nt(path_drive) {
            return None;
        }
        let start_list: Vec<&str> = if start_rest.is_empty() {
            Vec::new()
        } else {
            start_rest.split(SEP).collect()
        };
        let path_list: Vec<&str> = if path_rest.is_empty() {
            Vec::new()
        } else {
            path_rest.split(SEP).collect()
        };
        let mut i = 0;
        for (a, b) in start_list.iter().zip(&path_list) {
            if crate::fsx::normcase_nt(a) != crate::fsx::normcase_nt(b) {
                break;
            }
            i += 1;
        }
        let mut rel: Vec<&str> = vec![".."; start_list.len() - i];
        rel.extend_from_slice(&path_list[i..]);
        if rel.is_empty() {
            return Some(".".to_owned());
        }
        Some(join(rel[0], &rel[1..]))
    }

    /// `ntpath.expanduser`.
    pub fn expanduser(path: &str, environ: &Environ) -> String {
        if !path.starts_with('~') {
            return path.to_owned();
        }
        let chars: Vec<char> = path.chars().collect();
        let mut i = 1;
        while i < chars.len() && !matches!(chars[i], '\\' | '/') {
            i += 1;
        }
        let mut userhome = if let Some(profile) = environ.get("USERPROFILE") {
            profile.to_owned()
        } else if let Some(homepath) = environ.get("HOMEPATH") {
            let drive = environ.get("HOMEDRIVE").unwrap_or("");
            join2(drive, homepath)
        } else {
            return path.to_owned();
        };
        if i != 1 {
            let target_user: String = chars[1..i].iter().collect();
            let current_user = environ.get("USERNAME");
            if current_user != Some(target_user.as_str()) {
                if current_user.is_none_or(|u| u != basename(&userhome)) {
                    return path.to_owned();
                }
                userhome = join2(&dirname(&userhome), &target_user);
            }
        }
        let rest: String = chars[i..].iter().collect();
        format!("{userhome}{rest}")
    }

    /// `ntpath.expandvars`: `%NAME%`, `$NAME`, `${NAME}`, `'...'` left
    /// alone, `%%` and `$$` for the characters themselves.
    pub fn expandvars(path: &str, environ: &Environ) -> String {
        if !path.contains('$') && !path.contains('%') {
            return path.to_owned();
        }
        let is_varchar = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        let mut p: Vec<char> = path.chars().collect();
        let mut res = String::new();
        let mut index = 0usize;
        let mut pathlen = p.len();
        while index < pathlen {
            let c = p[index];
            match c {
                '\'' => {
                    p = p[index + 1..].to_vec();
                    pathlen = p.len();
                    if let Some(pos) = p.iter().position(|&x| x == '\'') {
                        res.push('\'');
                        res.extend(&p[..=pos]);
                        index = pos;
                    } else {
                        res.push('\'');
                        res.extend(&p);
                        index = pathlen.wrapping_sub(1);
                    }
                }
                '%' => {
                    if p.get(index + 1) == Some(&'%') {
                        res.push('%');
                        index += 1;
                    } else {
                        p = p[index + 1..].to_vec();
                        pathlen = p.len();
                        if let Some(pos) = p.iter().position(|&x| x == '%') {
                            let var: String = p[..pos].iter().collect();
                            if let Some(v) = environ.get(&var) {
                                res.push_str(v);
                            } else {
                                res.push('%');
                                res.push_str(&var);
                                res.push('%');
                            }
                            index = pos;
                        } else {
                            res.push('%');
                            res.extend(&p);
                            index = pathlen.wrapping_sub(1);
                        }
                    }
                }
                '$' => {
                    if p.get(index + 1) == Some(&'$') {
                        res.push('$');
                        index += 1;
                    } else if p.get(index + 1) == Some(&'{') {
                        p = p[index + 2..].to_vec();
                        pathlen = p.len();
                        if let Some(pos) = p.iter().position(|&x| x == '}') {
                            let var: String = p[..pos].iter().collect();
                            if let Some(v) = environ.get(&var) {
                                res.push_str(v);
                            } else {
                                res.push_str("${");
                                res.push_str(&var);
                                res.push('}');
                            }
                            index = pos;
                        } else {
                            res.push_str("${");
                            res.extend(&p);
                            index = pathlen.wrapping_sub(1);
                        }
                    } else {
                        let mut var = String::new();
                        index += 1;
                        let mut next = p.get(index).copied();
                        while let Some(ch) = next.filter(|&ch| is_varchar(ch)) {
                            var.push(ch);
                            index += 1;
                            next = p.get(index).copied();
                        }
                        if let Some(v) = environ.get(&var).filter(|_| !var.is_empty()) {
                            res.push_str(v);
                        } else {
                            res.push('$');
                            res.push_str(&var);
                        }
                        if next.is_some() {
                            index -= 1;
                        }
                    }
                }
                other => res.push(other),
            }
            index = index.wrapping_add(1);
        }
        res
    }
}

/// Linux `posixpath`.
pub mod posix {
    pub use crate::py::posixpath::{
        basename, dirname, expanduser, expandvars, isabs, join, normpath, split, splitext,
    };

    /// `os.sep`.
    pub const SEP: char = '/';

    /// `posixpath.join(a, b)`.
    pub fn join2(a: &str, b: &str) -> String {
        join(a, &[b])
    }

    /// `posixpath.split` with owned parts (for `glob`).
    pub fn split_owned(p: &str) -> (String, String) {
        let (head, tail) = split(p);
        (head.to_owned(), tail.to_owned())
    }

    /// `posixpath.abspath`.
    pub fn abspath(p: &str) -> String {
        if isabs(p) {
            normpath(p)
        } else {
            let cwd = std::env::current_dir()
                .map_or_else(|_| String::new(), |c| c.to_string_lossy().into_owned());
            normpath(&join2(&cwd, p))
        }
    }

    /// `posixpath.relpath(path, start)`.
    pub fn relpath(path: &str, start: &str) -> String {
        let start = abspath(start);
        let path = abspath(path);
        let start_list: Vec<&str> = start.split('/').filter(|x| !x.is_empty()).collect();
        let path_list: Vec<&str> = path.split('/').filter(|x| !x.is_empty()).collect();
        let i = start_list
            .iter()
            .zip(&path_list)
            .take_while(|(a, b)| a == b)
            .count();
        let mut rel: Vec<&str> = vec![".."; start_list.len() - i];
        rel.extend_from_slice(&path_list[i..]);
        if rel.is_empty() {
            return ".".to_owned();
        }
        join(rel[0], &rel[1..])
    }

    /// `posixpath.realpath(path)` (Python 3.13, `strict=False`): the path
    /// with every symbolic link resolved, read from the disk part by part.
    /// Parts that do not exist, or cannot be read, are kept as written.
    pub fn realpath(filename: &str) -> String {
        use std::collections::HashMap;

        // None marks "the symlink above has been resolved" (as in Python).
        let mut rest: Vec<Option<String>> = filename
            .split('/')
            .rev()
            .map(|p| Some(p.to_owned()))
            .collect();
        let mut part_count = rest.len();
        let mut path = if filename.starts_with('/') {
            "/".to_owned()
        } else {
            std::env::current_dir()
                .map_or_else(|_| String::new(), |c| c.to_string_lossy().into_owned())
        };
        let mut seen: HashMap<String, Option<String>> = HashMap::new();

        while part_count > 0 {
            let Some(item) = rest.pop() else { break };
            let Some(name) = item else {
                // A resolved symlink target: remember it.
                if let Some(Some(link)) = rest.pop() {
                    seen.insert(link, Some(path.clone()));
                }
                continue;
            };
            part_count -= 1;
            if name.is_empty() || name == "." {
                continue;
            }
            if name == ".." {
                let cut = path.rfind('/').unwrap_or(0);
                path.truncate(cut);
                if path.is_empty() {
                    path.push('/');
                }
                continue;
            }
            let newpath = if path == "/" {
                format!("/{name}")
            } else {
                format!("{path}/{name}")
            };
            let Ok(meta) = std::fs::symlink_metadata(&newpath) else {
                path = newpath;
                continue;
            };
            if !meta.file_type().is_symlink() {
                path = newpath;
                continue;
            }
            if let Some(known) = seen.get(&newpath) {
                // Already met: its target, or a loop (kept as written).
                path = known.clone().unwrap_or_else(|| newpath.clone());
                continue;
            }
            let Ok(target) = std::fs::read_link(&newpath) else {
                path = newpath;
                continue;
            };
            let target = target.to_string_lossy().into_owned();
            seen.insert(newpath.clone(), None);
            if target.starts_with('/') {
                "/".clone_into(&mut path);
            }
            rest.push(Some(newpath));
            rest.push(None);
            let parts: Vec<&str> = target.split('/').collect();
            part_count += parts.len();
            rest.extend(parts.into_iter().rev().map(|p| Some(p.to_owned())));
        }
        path
    }

    /// `posixpath.commonpath([a, b])` for two absolute paths.
    pub fn commonpath2(a: &str, b: &str) -> String {
        let split = |p: &str| -> Vec<String> {
            p.split('/')
                .filter(|c| !c.is_empty() && *c != ".")
                .map(str::to_owned)
                .collect()
        };
        let (pa, pb) = (split(a), split(b));
        let (s1, s2) = if pa <= pb { (pa, pb) } else { (pb, pa) };
        let mut common = s1.len();
        for (i, c) in s1.iter().enumerate() {
            if *c != s2[i] {
                common = i;
                break;
            }
        }
        let prefix = if a.starts_with('/') { "/" } else { "" };
        format!("{prefix}{}", s1[..common].join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::py::Environ;

    #[test]
    fn nt_helpers() {
        assert_eq!(nt::splitdrive("C:\\x"), ("C:", "\\x"));
        assert_eq!(nt::relpath("C:\\a\\b\\c", "C:\\a").as_deref(), Some("b\\c"));
        assert_eq!(nt::relpath("C:\\a", "C:\\a").as_deref(), Some("."));
        assert_eq!(nt::relpath("D:\\a", "C:\\a"), None);
        let env = Environ::from_pairs([("USERPROFILE", "C:\\Users\\m"), ("GAMES", "D:\\G")]);
        assert_eq!(nt::expanduser("~", &env), "C:\\Users\\m");
        assert_eq!(
            nt::expandvars("%GAMES%\\x\\$GAMES\\${GAMES}\\%NOPE%\\'%GAMES%'\\%%", &env),
            "D:\\G\\x\\D:\\G\\D:\\G\\%NOPE%\\'%GAMES%'\\%"
        );
        assert_eq!(nt::expandvars("50%", &env), "50%");
        assert_eq!(nt::expandvars("a$", &env), "a$");
    }

    #[test]
    fn posix_relpath() {
        assert_eq!(posix::relpath("/a/b/c", "/a"), "b/c");
        assert_eq!(posix::relpath("/a", "/a/b"), "..");
    }
}
