//! Linux `.desktop` files: the program and the folder of a game, read by the
//! freedesktop "Desktop Entry Specification".
//!
//! 3.x had two readers of `Exec=`, one for a file dropped alone and one for
//! the files of a multi-file drop, and they could disagree on the same file.
//! 4.0 has one, written to the specification (tests `differs_from_3x_*`):
//! - values are unescaped (`\s`, `\n`, `\t`, `\r`, `\\`);
//! - `Exec=` is split into arguments with the specification's quoting
//!   (`"..."` with `\"`, `` \` ``, `\$`, `\\` inside); `'...'` is accepted
//!   too, as GNOME does. 3.x, for a single file, took the text between the
//!   first two `"` or else the first word, so `'/opt/My Game/run.sh'` or
//!   `/opt/"My Game"/run.sh` was cut at the space;
//! - field codes (`%f`, `%U`, ...) are removed and `%%` is a `%`;
//! - the install folder is `Path=` when it is a folder, else the program's
//!   folder, for a single and for a multi-file drop (3.x used `Path=` only
//!   for a single file);
//! - a file that is not UTF-8 is read as Windows-1252 instead of losing its
//!   accented letters.
//!
//! Tolerances kept from 3.x: `~` and `$VARS` in the program and in `Path=`
//! are expanded, quotes around `Path=` are dropped, and a relative program
//! is first looked for in `Path=`, then in `PATH`.

use std::path::Path;

use crate::fsx;
use crate::py::{Environ, host, posixpath};

/// The `[Desktop Entry]` keys 4.0 uses, each with its first value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: Option<String>,
    pub exec: Option<String>,
    pub path: Option<String>,
    pub icon: Option<String>,
}

/// Reads a `.desktop` file. A file that cannot be read gives an empty entry.
pub fn parse_desktop_entry(path: &Path) -> DesktopEntry {
    match std::fs::read(path) {
        Ok(bytes) => parse_desktop_text(&crate::url_file::decode(&bytes)),
        Err(_) => DesktopEntry::default(),
    }
}

/// The text part of [`parse_desktop_entry`]: `key=value` lines of the
/// `[Desktop Entry]` group, `#` lines are comments. Translated keys
/// (`Name[it]=`) are not read: the profile name is the untranslated one.
pub fn parse_desktop_text(content: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_entry = false;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            if in_entry {
                break;
            }
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else {
            continue;
        };
        let slot = match key.trim_end() {
            "Name" => &mut entry.name,
            "Exec" => &mut entry.exec,
            "Path" => &mut entry.path,
            "Icon" => &mut entry.icon,
            _ => continue,
        };
        if slot.is_none() {
            *slot = Some(unescape(value.trim_start()));
        }
    }
    entry
}

/// The escapes of string values: `\s` space, `\n`, `\t`, `\r`, `\\`.
/// Other backslashes are kept for the `Exec=` quoting.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

/// The arguments of an `Exec=` value, without field codes. `None` when a
/// quote is not closed.
pub fn exec_arguments(exec: &str) -> Option<Vec<String>> {
    const FIELD_CODES: &str = "fFuUdDnNickvm";
    let mut args = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if in_word {
                    args.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            escaped @ ('"' | '`' | '$' | '\\') => word.push(escaped),
                            other => {
                                word.push('\\');
                                word.push(other);
                            }
                        },
                        other => word.push(other),
                    }
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                in_word = true;
                word.push(chars.next().unwrap_or('\\'));
            }
            '%' => match chars.next() {
                Some(code) if FIELD_CODES.contains(code) => {}
                Some('%') | None => {
                    in_word = true;
                    word.push('%');
                }
                Some(other) => {
                    in_word = true;
                    word.push('%');
                    word.push(other);
                }
            },
            other => {
                in_word = true;
                word.push(other);
            }
        }
    }
    if in_word {
        args.push(word);
    }
    Some(args)
}

/// `Path=` as a folder: quotes around it dropped, `~` and `$VARS`
/// expanded. `None` when it is empty or not an existing folder.
fn working_dir(entry: &DesktopEntry, environ: &Environ) -> Option<String> {
    let path = entry.path.as_deref()?.trim().trim_matches('"');
    let path = expand(path, environ);
    fsx::isdir(&path).then(|| host::normpath(&path))
}

fn expand(text: &str, environ: &Environ) -> String {
    posixpath::expandvars(&posixpath::expanduser(text, environ), environ)
}

/// The program `Exec=` starts. A relative program is looked for in `Path=`
/// and then in `PATH` (an executable file wins); when neither has it, it
/// is returned as written. `None` when `Exec=` names no program or has an
/// unclosed quote.
pub fn exec_program(entry: &DesktopEntry, environ: &Environ) -> Option<String> {
    let args = exec_arguments(entry.exec.as_deref()?)?;
    let program = expand(args.first()?, environ);
    if host::isabs(&program) {
        return Some(host::normpath(&program));
    }
    let runnable = |full: &str| fsx::isfile(full) && fsx::is_executable(full);
    if let Some(dir) = working_dir(entry, environ) {
        let full = host::join2(&dir, &program);
        if runnable(&full) {
            return Some(host::normpath(&full));
        }
    }
    if !program.contains('/') {
        let found = environ
            .get("PATH")
            .unwrap_or("")
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(|dir| host::join2(dir, &program))
            .find(|full| runnable(full));
        if let Some(full) = found {
            return Some(host::normpath(&full));
        }
    }
    Some(program)
}

/// The install folder of a `.desktop` game: `Path=` when it is a folder,
/// else the folder of the program when that is a file.
pub fn install_dir(entry: &DesktopEntry, program: &str, environ: &Environ) -> Option<String> {
    working_dir(entry, environ).or_else(|| {
        (host::isabs(program) && fsx::isfile(program))
            .then(|| host::normpath(&host::dirname(program)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(exec: &str) -> Option<Vec<String>> {
        exec_arguments(exec)
    }

    #[test]
    fn entry_keys() {
        let text = "# comment\n[Other]\nName=Wrong\n[Desktop Entry]\nName = Hollow Knight \n\
                    Name=Second\nName[it]=Tradotto\nExec=\"/opt/hk/run.sh\" %U\n\
                    Path=\"/opt/hk\"\nIcon=hk\n[Desktop Action new]\nExec=other\n";
        let entry = parse_desktop_text(text);
        assert_eq!(entry.name.as_deref(), Some("Hollow Knight"));
        assert_eq!(entry.exec.as_deref(), Some("\"/opt/hk/run.sh\" %U"));
        assert_eq!(entry.path.as_deref(), Some("\"/opt/hk\""));
        assert_eq!(entry.icon.as_deref(), Some("hk"));
    }

    #[test]
    fn exec_quoting() {
        assert_eq!(
            args("\"/opt/My Game/run.sh\" --x %U").unwrap(),
            ["/opt/My Game/run.sh", "--x"]
        );
        assert_eq!(
            args(r#""a \"b\" \$HOME \\ \`c\` \z""#).unwrap(),
            [r#"a "b" $HOME \ `c` \z"#]
        );
        assert_eq!(args("'/opt/a b/run' -f").unwrap(), ["/opt/a b/run", "-f"]);
        assert_eq!(args("run 100%% %z %").unwrap(), ["run", "100%", "%z", "%"]);
        assert_eq!(args("  ").unwrap(), Vec::<String>::new());
        assert_eq!(args("\"unclosed"), None);
    }

    /// For a single dropped file 3.x took the text between the first two
    /// `"`, or else the first word: these programs were cut at the space.
    #[test]
    fn differs_from_3x_quoted_program_with_spaces() {
        for exec in [
            "'/opt/My Game/run.sh' %f",
            "/opt/\"My Game\"/run.sh",
            "/opt/My\\ Game/run.sh",
        ] {
            assert_eq!(
                exec_arguments(exec).unwrap(),
                ["/opt/My Game/run.sh"],
                "{exec}"
            );
        }
        // `\s` is a space before the quoting rules, so it splits.
        let entry = parse_desktop_text("[Desktop Entry]\nExec=/opt/My\\sGame/run.sh\n");
        let exec = entry.exec.as_deref().unwrap_or_default();
        assert_eq!(exec_arguments(exec).unwrap(), ["/opt/My", "Game/run.sh"]);
    }

    #[test]
    fn differs_from_3x_latin1_file_keeps_its_letters() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("cafe.desktop");
        std::fs::write(&file, b"[Desktop Entry]\nName=Caf\xe9\n").expect("write");
        assert_eq!(parse_desktop_entry(&file).name.as_deref(), Some("Café"));
    }

    #[cfg(unix)]
    #[test]
    fn program_from_path_field_then_path_variable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let game_dir = dir.path().join("game");
        std::fs::create_dir(&bin).unwrap();
        std::fs::create_dir(&game_dir).unwrap();
        for program in [bin.join("mygame"), game_dir.join("start.sh")] {
            std::fs::write(&program, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let environ = Environ::from_pairs([("PATH", bin.to_str().unwrap())]);
        let entry = parse_desktop_text("[Desktop Entry]\nExec=mygame --fullscreen\n");
        let program = exec_program(&entry, &environ).unwrap();
        assert_eq!(program, bin.join("mygame").to_str().unwrap());
        assert_eq!(
            install_dir(&entry, &program, &environ).as_deref(),
            bin.to_str()
        );
        let entry = parse_desktop_text(&format!(
            "[Desktop Entry]\nExec=./start.sh\nPath={}\n",
            game_dir.display()
        ));
        let program = exec_program(&entry, &environ).unwrap();
        assert_eq!(program, game_dir.join("start.sh").to_str().unwrap());
        assert_eq!(
            install_dir(&entry, &program, &environ).as_deref(),
            game_dir.to_str()
        );
    }
}
