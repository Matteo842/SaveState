//! Command line of the window program. Unknown arguments are ignored:
//! `tauri dev` and Windows may add their own.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// `--config-dir <folder>`: the configuration to use (a sandbox).
    pub config_dir: Option<PathBuf>,
    /// `--exit-when-ready`: quit once the window is shown (start-up timing).
    pub exit_when_ready: bool,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Args {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--config-dir") => parsed.config_dir = args.next().map(absolute),
            Some("--exit-when-ready") => parsed.exit_when_ready = true,
            _ => {
                if let Some(value) = arg
                    .to_str()
                    .and_then(|text| text.strip_prefix("--config-dir="))
                {
                    parsed.config_dir = Some(absolute(value.into()));
                }
            }
        }
    }
    parsed
}

/// The arguments for starting this program again, seen by the user: without
/// `--minimized` (the window must appear), `--backup` and the timing option.
pub fn for_restart(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut kept = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--minimized" | "--exit-when-ready") => {}
            Some("--backup") => {
                args.next();
            }
            Some(text) if text.starts_with("--backup=") => {}
            Some("--config-dir") => {
                kept.push(arg);
                kept.extend(args.next().map(|dir| absolute(dir).into_os_string()));
            }
            _ => kept.push(arg),
        }
    }
    kept
}

/// Relative folders are taken from the current folder, once, at start.
fn absolute(path: OsString) -> PathBuf {
    let path = PathBuf::from(path);
    std::path::absolute(&path).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Args {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn a_restart_keeps_the_configuration_and_shows_the_window() {
        let args = |list: &[&str]| for_restart(list.iter().map(OsString::from));
        let kept = args(&["--minimized", "--config-dir", "box/config", "--other"]);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0], "--config-dir");
        assert!(PathBuf::from(&kept[1]).is_absolute());
        assert_eq!(kept[2], "--other");
        let none = args(&["--backup", "Game", "--backup=Game", "--exit-when-ready"]);
        assert_eq!(none, Vec::<OsString>::new());
    }

    #[test]
    fn config_dir_in_both_forms() {
        let parsed = parse_strs(&["--config-dir", "box/config", "--exit-when-ready"]);
        assert!(parsed.config_dir.expect("dir").ends_with("box/config"));
        assert!(parsed.exit_when_ready);
        let parsed = parse_strs(&["--config-dir=C:/box/config"]);
        assert!(parsed.config_dir.is_some());
        assert_eq!(parse_strs(&["--unknown"]), Args::default());
    }
}
