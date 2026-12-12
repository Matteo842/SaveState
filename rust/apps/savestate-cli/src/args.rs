//! Reading the command line. Written by hand: five commands with a few
//! options do not need a parsing library.

use std::ffi::OsString;
use std::path::PathBuf;

use ss_archive::UnreadablePolicy;
use ss_engine::{BackupOptions, MissingPaths};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// `--config-dir`: use this configuration folder instead of looking for one.
    pub config_dir: Option<PathBuf>,
    pub command: Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    /// Without a profile: the profiles. With one: its backups.
    List {
        profile: Option<String>,
    },
    Backup {
        /// Empty with `--all`.
        profiles: Vec<String>,
        all: bool,
        options: BackupOptions,
    },
    Restore {
        profile: String,
        /// `None` = the newest backup (of each member, for a group).
        archive: Option<PathBuf>,
        /// Without `--yes` the restore is only shown, nothing changes.
        yes: bool,
    },
    ExportJson,
    Doctor,
}

/// Reads the arguments after the program name. Options may come anywhere;
/// after `--` every word is a profile name, even one starting with `-`.
///
/// # Errors
/// A message for the user: unknown argument, missing value, wrong number of
/// names.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut config_dir = None;
    let mut archive = None;
    let mut flags = Vec::new();
    let mut words = Vec::new();
    let mut only_words = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if only_words {
            words.push(text(arg)?);
            continue;
        }
        match arg.to_str() {
            Some("--") => only_words = true,
            Some("--config-dir") => config_dir = Some(path_value(&mut args, "--config-dir")?),
            Some("--archive") => archive = Some(path_value(&mut args, "--archive")?),
            Some(flag) if flag.starts_with('-') && flag.len() > 1 => flags.push(flag.to_owned()),
            _ => words.push(text(arg)?),
        }
    }

    if flags.iter().any(|flag| flag == "--help" || flag == "-h") {
        return Ok(Args {
            config_dir,
            command: Command::Help,
        });
    }
    if flags.iter().any(|flag| flag == "--version" || flag == "-V") {
        return Ok(Args {
            config_dir,
            command: Command::Version,
        });
    }

    let mut command = command(words, &flags, archive.is_some())?;
    if let Command::Restore { archive: slot, .. } = &mut command {
        *slot = archive;
    }
    Ok(Args {
        config_dir,
        command,
    })
}

/// The command named by the first word, with its names and options.
fn command(words: Vec<String>, flags: &[String], has_archive: bool) -> Result<Command, String> {
    let mut words = words.into_iter();
    let name = words.next();
    let rest: Vec<String> = words.collect();
    if has_archive && name.as_deref() != Some("restore") {
        return Err("--archive goes with restore only".to_owned());
    }
    match name.as_deref() {
        None => match flags.first() {
            Some(flag) => Err(format!("unknown argument: {flag}")),
            None => Ok(Command::Help),
        },
        Some("list") => {
            allow(flags, &[])?;
            if rest.len() > 1 {
                return Err("list takes at most one profile name".to_owned());
            }
            Ok(Command::List {
                profile: rest.into_iter().next(),
            })
        }
        Some("backup") => {
            allow(flags, &["--all", "--skip-missing", "--skip-unreadable"])?;
            let all = has(flags, "--all");
            // Names or --all: exactly one of the two.
            if all != rest.is_empty() {
                return Err("backup needs profile names or --all (not both)".to_owned());
            }
            Ok(Command::Backup {
                profiles: rest,
                all,
                options: BackupOptions {
                    missing_paths: if has(flags, "--skip-missing") {
                        MissingPaths::Skip
                    } else {
                        MissingPaths::Fail
                    },
                    unreadable_files: if has(flags, "--skip-unreadable") {
                        UnreadablePolicy::Skip
                    } else {
                        UnreadablePolicy::Fail
                    },
                },
            })
        }
        Some("restore") => {
            allow(flags, &["--yes"])?;
            let [profile] = <[String; 1]>::try_from(rest)
                .map_err(|_| "restore needs exactly one profile name".to_owned())?;
            // The archive itself is added by `parse`.
            Ok(Command::Restore {
                profile,
                archive: None,
                yes: has(flags, "--yes"),
            })
        }
        Some(simple @ ("export-json" | "doctor")) => {
            allow(flags, &[])?;
            if let Some(extra) = rest.first() {
                return Err(format!("unknown argument: {extra}"));
            }
            Ok(if simple == "doctor" {
                Command::Doctor
            } else {
                Command::ExportJson
            })
        }
        Some(other) => Err(format!("unknown command: {other}")),
    }
}

fn text(arg: OsString) -> Result<String, String> {
    arg.into_string()
        .map_err(|arg| format!("not valid text: {}", arg.to_string_lossy()))
}

fn path_value(args: &mut impl Iterator<Item = OsString>, option: &str) -> Result<PathBuf, String> {
    args.next()
        .map(PathBuf::from)
        .ok_or_else(|| format!("{option} needs a folder or file after it"))
}

fn has(flags: &[String], flag: &str) -> bool {
    flags.iter().any(|given| given == flag)
}

fn allow(flags: &[String], allowed: &[&str]) -> Result<(), String> {
    match flags.iter().find(|flag| !allowed.contains(&flag.as_str())) {
        Some(flag) => Err(format!("unknown argument: {flag}")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_words(words: &[&str]) -> Result<Args, String> {
        parse(words.iter().map(OsString::from))
    }

    fn command(words: &[&str]) -> Command {
        parse_words(words).unwrap().command
    }

    #[test]
    fn commands_and_their_options() {
        assert_eq!(command(&[]), Command::Help);
        assert_eq!(command(&["list"]), Command::List { profile: None });
        assert_eq!(
            command(&["list", "My Game"]),
            Command::List {
                profile: Some("My Game".to_owned())
            }
        );
        assert_eq!(
            command(&["backup", "--skip-missing", "A", "B"]),
            Command::Backup {
                profiles: vec!["A".to_owned(), "B".to_owned()],
                all: false,
                options: BackupOptions {
                    missing_paths: MissingPaths::Skip,
                    unreadable_files: UnreadablePolicy::Fail,
                },
            }
        );
        assert_eq!(
            command(&["restore", "A", "--archive", "x.zip", "--yes"]),
            Command::Restore {
                profile: "A".to_owned(),
                archive: Some(PathBuf::from("x.zip")),
                yes: true,
            }
        );
        assert_eq!(command(&["doctor"]), Command::Doctor);
        assert_eq!(command(&["export-json"]), Command::ExportJson);
    }

    #[test]
    fn config_dir_goes_anywhere_and_names_after_double_dash_stay_names() {
        let args = parse_words(&["backup", "--config-dir", "cfg", "--", "--all"]).unwrap();
        assert_eq!(args.config_dir, Some(PathBuf::from("cfg")));
        assert_eq!(
            args.command,
            Command::Backup {
                profiles: vec!["--all".to_owned()],
                all: false,
                options: BackupOptions::default(),
            }
        );
    }

    #[test]
    fn wrong_usage_is_refused() {
        for words in [
            &["backup"][..],
            &["backup", "--all", "A"],
            &["restore"],
            &["restore", "A", "B"],
            &["list", "A", "B"],
            &["list", "--yes"],
            &["doctor", "extra"],
            &["copy"],
            &["list", "--archive", "x.zip"],
            &["--config-dir"],
            &["--nope"],
        ] {
            assert!(parse_words(words).is_err(), "{words:?}");
        }
    }
}
