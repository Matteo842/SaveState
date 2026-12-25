//! Python 3.13 `posixpath` (Linux `os.path`) on strings.

use super::Environ;

/// `posixpath.split`: (head, tail).
pub fn split(p: &str) -> (&str, &str) {
    let cut = p.rfind('/').map_or(0, |i| i + 1);
    let (head, tail) = p.split_at(cut);
    if !head.is_empty() && !head.chars().all(|c| c == '/') {
        (head.trim_end_matches('/'), tail)
    } else {
        (head, tail)
    }
}

/// `posixpath.basename`.
pub fn basename(p: &str) -> &str {
    split(p).1
}

/// `posixpath.dirname`.
pub fn dirname(p: &str) -> &str {
    split(p).0
}

/// `posixpath.splitext`.
pub fn splitext(p: &str) -> (&str, &str) {
    super::splitext_generic(p, |c| c == '/')
}

/// `posixpath.isabs`.
pub fn isabs(p: &str) -> bool {
    p.starts_with('/')
}

/// `posixpath.join(a, *p)`.
pub fn join(a: &str, paths: &[&str]) -> String {
    let mut path = a.to_owned();
    for &b in paths {
        if b.starts_with('/') {
            b.clone_into(&mut path);
        } else if path.is_empty() || path.ends_with('/') {
            path.push_str(b);
        } else {
            path.push('/');
            path.push_str(b);
        }
    }
    path
}

/// `posixpath.normpath`. Two leading slashes are kept (POSIX allows them a
/// special meaning), three or more become one.
pub fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let initial = if path.starts_with('/') {
        if path.starts_with("//") && !path.starts_with("///") {
            "//"
        } else {
            "/"
        }
    } else {
        ""
    };
    let mut comps: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                if (initial.is_empty() && comps.is_empty())
                    || comps.last().is_some_and(|last| *last == "..")
                {
                    comps.push(comp);
                } else if !comps.is_empty() {
                    comps.pop();
                }
            }
            _ => comps.push(comp),
        }
    }
    let joined = format!("{initial}{}", comps.join("/"));
    if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// `posixpath.expanduser` for `~` and `~/...` (the value of `HOME`).
/// `~user` stays as it is: 4.0 does not read the password database.
pub fn expanduser(path: &str, environ: &Environ) -> String {
    if !path.starts_with('~') {
        return path.to_owned();
    }
    let end = path[1..].find('/').map_or(path.len(), |i| i + 1);
    if end != 1 {
        return path.to_owned();
    }
    let Some(home) = environ.get("HOME") else {
        return path.to_owned();
    };
    let home = home.trim_end_matches('/');
    let result = format!("{home}{}", &path[end..]);
    if result.is_empty() {
        "/".to_owned()
    } else {
        result
    }
}

/// `posixpath.expandvars`: `$NAME` and `${NAME}` (NAME made of ASCII
/// letters, digits and `_`) are replaced when the variable exists.
pub fn expandvars(path: &str, environ: &Environ) -> String {
    if !path.contains('$') {
        return path.to_owned();
    }
    let mut out = String::new();
    let mut rest = path;
    while let Some(dollar) = rest.find('$') {
        out.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        let (name, consumed) = if let Some(braced) = after.strip_prefix('{') {
            match braced.find('}') {
                Some(close) => (&braced[..close], close + 2),
                None => ("", 0),
            }
        } else {
            let len = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            (&after[..len], len)
        };
        if consumed == 0 {
            // No variable name after '$': keep the '$'.
            out.push('$');
            rest = after;
            continue;
        }
        let whole = &rest[dollar..=dollar + consumed];
        match environ.get(name) {
            Some(value) => out.push_str(value),
            None => out.push_str(whole),
        }
        rest = &rest[dollar + 1 + consumed..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        assert_eq!(split("/usr/bin/game"), ("/usr/bin", "game"));
        assert_eq!(split("/game"), ("/", "game"));
        assert_eq!(split("//game"), ("//", "game"));
        assert_eq!(dirname("game"), "");
        assert_eq!(normpath("/a//b/../c/."), "/a/c");
        assert_eq!(normpath("//a"), "//a");
        assert_eq!(normpath("///a"), "/a");
        assert_eq!(normpath("../a/.."), "..");
        assert_eq!(normpath("/.."), "/");
        assert_eq!(join("/opt", &["game", "run.sh"]), "/opt/game/run.sh");
        assert_eq!(join("/opt", &["/usr"]), "/usr");
    }

    #[test]
    fn expansion() {
        let env = Environ::from_pairs([("HOME", "/home/m/"), ("GAMES", "/g")]);
        assert_eq!(expanduser("~/x", &env), "/home/m/x");
        assert_eq!(expanduser("~", &env), "/home/m");
        assert_eq!(expanduser("~other/x", &env), "~other/x");
        assert_eq!(
            expandvars("$GAMES/a/${GAMES}/$NOPE/$", &env),
            "/g/a//g/$NOPE/$"
        );
        assert_eq!(expandvars("${GAMES", &env), "${GAMES");
    }
}
