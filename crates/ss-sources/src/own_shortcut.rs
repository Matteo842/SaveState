//! `SaveState`'s own backup shortcuts, made by 3.x or 4.0: they start
//! `SaveState --backup "<profile>"` and are not games.
//!
//! What they start is no help to recognise them: 3.x run from the sources
//! starts `pythonw.exe "...\main.py" --backup "<profile>"`, and the program
//! may have another name or folder. The arguments are always the same.

use std::path::Path;

use crate::desktop::parse_desktop_entry;
use crate::lnk::ShellLink;
use crate::py::text;

/// The option that backs up one profile (`ss-platform` `BACKUP_ARG`, 3.x
/// `create_backup_shortcut`).
const BACKUP_ARG: &str = "--backup";

/// Whether a command line has `--backup` followed by a profile name. The
/// same text inside quotes is a name or a path, not the option.
fn backs_up_a_profile(command: &str) -> bool {
    let mut words = vec![String::new()];
    let mut quoted = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                push(&mut words, '"');
            }
            '"' => {
                quoted = !quoted;
                // Not the option any more, and an empty name is a word too.
                push(&mut words, '"');
            }
            c if c.is_whitespace() && !quoted => words.push(String::new()),
            c => push(&mut words, c),
        }
    }
    words.retain(|word| !word.is_empty());
    words.iter().enumerate().any(|(at, word)| {
        word.strip_prefix(BACKUP_ARG).is_some_and(|rest| {
            rest.starts_with('=') || (rest.is_empty() && words.get(at + 1).is_some())
        })
    })
}

fn push(words: &mut [String], c: char) {
    if let Some(word) = words.last_mut() {
        word.push(c);
    }
}

/// Whether `path` is a shortcut (`.lnk`, `.desktop`) made by `SaveState` to
/// back up a profile.
pub(crate) fn is_own_shortcut(path: &str) -> bool {
    let name = text::lower(path);
    let path = Path::new(path);
    match name.rsplit_once('.') {
        Some((_, "lnk")) => {
            ShellLink::read(path).is_ok_and(|link| backs_up_a_profile(&link.arguments))
        }
        Some((_, "desktop")) => parse_desktop_entry(path)
            .exec
            .is_some_and(|exec| backs_up_a_profile(&exec)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_lines_of_both_versions() {
        for command in [
            // 4.0 and the 3.x program.
            r#"--backup "Hollow Knight""#,
            "--backup Celeste",
            "--backup=Celeste",
            // 3.x from the sources, with python or pythonw as the program.
            r#""D:\My Tools\SaveState\main.py" --backup "Hollow Knight""#,
            // .desktop of 3.x (nothing quoted) and of 4.0.
            "/opt/Save State/SaveState --backup Hollow Knight",
            r#""/opt/Save State/SaveState" --backup "Say \"hi\"""#,
        ] {
            assert!(backs_up_a_profile(command), "{command}");
        }
    }

    #[test]
    fn other_command_lines_are_not_ours() {
        for command in [
            "",
            "--windowed",
            "--backup",
            "--backups all",
            "--no-backup x",
            r#""--backup" x"#,
            r#"-name "my --backup x""#,
            r#"game.exe "C:\saves --backup\x""#,
        ] {
            assert!(!backs_up_a_profile(command), "{command}");
        }
    }
}
