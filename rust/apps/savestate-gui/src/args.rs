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
    fn config_dir_in_both_forms() {
        let parsed = parse_strs(&["--config-dir", "box/config", "--exit-when-ready"]);
        assert!(parsed.config_dir.expect("dir").ends_with("box/config"));
        assert!(parsed.exit_when_ready);
        let parsed = parse_strs(&["--config-dir=C:/box/config"]);
        assert!(parsed.config_dir.is_some());
        assert_eq!(parse_strs(&["--unknown"]), Args::default());
    }
}
