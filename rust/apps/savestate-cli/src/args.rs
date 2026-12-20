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
    /// `--sandbox`: refuse every write outside this folder (cloud commands).
    pub sandbox: Option<PathBuf>,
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
    Cloud(CloudCommand),
    AutoBackup(AutoBackupCommand),
}

/// `auto-backup <action>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoBackupCommand {
    /// Runs automatic backup and the cloud sync timing until Ctrl+C.
    Run,
    /// What would run when; `json`: as JSON.
    Status { json: bool },
}

/// `cloud <action>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudCommand {
    Status,
    /// Makes `provider` the active one and changes `cloud_settings.json`
    /// keys; the password is read from the terminal or stdin, never from
    /// the command line.
    Configure {
        provider: String,
        set: Vec<(String, String)>,
        password: PasswordSource,
    },
    /// `configure google-drive`: the browser sign-in, then `set`.
    GoogleLogin {
        set: Vec<(String, String)>,
        /// `--no-browser`: only print the address.
        no_browser: bool,
    },
    /// Forgets the Google Drive sign-in.
    GoogleLogout,
    List,
    /// `latest`: only the newest backup of each folder.
    Upload {
        folders: Vec<String>,
        latest: bool,
    },
    Download {
        folders: Vec<String>,
    },
    /// Upload the profiles "Sync all profiles" selects (periodic sync).
    Sync,
    Delete {
        folder: String,
        yes: bool,
    },
    Link {
        folder: String,
        /// `--profile <name>`: an existing profile.
        profile: Option<String>,
        /// `--new <name>`: a new profile.
        new: Option<String>,
        save_paths: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordSource {
    /// Keep the stored password.
    Keep,
    /// `--password`: ask for it without showing it.
    Prompt,
    /// `--password-stdin`: one line from stdin (scripts).
    Stdin,
    /// `--no-password`: remove the stored one.
    Remove,
}

/// Options that take a value, kept in order.
const VALUE_OPTIONS: [&str; 4] = ["--set", "--profile", "--new", "--save-path"];

/// Reads the arguments after the program name. Options may come anywhere;
/// after `--` every word is a profile name, even one starting with `-`.
///
/// # Errors
/// A message for the user: unknown argument, missing value, wrong number of
/// names.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut config_dir = None;
    let mut sandbox = None;
    let mut archive = None;
    let mut values: Vec<(String, String)> = Vec::new();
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
            Some("--sandbox") => sandbox = Some(path_value(&mut args, "--sandbox")?),
            Some(option) if VALUE_OPTIONS.contains(&option) => {
                let option = option.to_owned();
                let value = args
                    .next()
                    .ok_or_else(|| format!("{option} needs a value after it"))
                    .and_then(text)?;
                values.push((option, value));
            }
            Some(flag) if flag.starts_with('-') && flag.len() > 1 => flags.push(flag.to_owned()),
            _ => words.push(text(arg)?),
        }
    }

    if flags.iter().any(|flag| flag == "--help" || flag == "-h") {
        return Ok(Args {
            config_dir,
            sandbox,
            command: Command::Help,
        });
    }
    if flags.iter().any(|flag| flag == "--version" || flag == "-V") {
        return Ok(Args {
            config_dir,
            sandbox,
            command: Command::Version,
        });
    }

    let is_cloud = words.first().map(String::as_str) == Some("cloud");
    let is_auto = words.first().map(String::as_str) == Some("auto-backup");
    if !is_cloud && let Some((option, _)) = values.first() {
        return Err(format!("{option} goes with cloud only"));
    }
    if !is_cloud && !is_auto && sandbox.is_some() {
        return Err("--sandbox goes with cloud and auto-backup only".to_owned());
    }
    if (is_cloud || is_auto) && archive.is_some() {
        return Err("--archive goes with restore only".to_owned());
    }
    let mut command = if is_cloud {
        Command::Cloud(cloud(&words[1..], &flags, values)?)
    } else if is_auto {
        Command::AutoBackup(auto_backup(&words[1..], &flags)?)
    } else {
        command(words, &flags, archive.is_some())?
    };
    if let Command::Restore { archive: slot, .. } = &mut command {
        *slot = archive;
    }
    Ok(Args {
        config_dir,
        sandbox,
        command,
    })
}

/// `cloud <action> ...`.
fn cloud(
    words: &[String],
    flags: &[String],
    values: Vec<(String, String)>,
) -> Result<CloudCommand, String> {
    let (action, rest) = match words.split_first() {
        Some((action, rest)) => (action.as_str(), rest.to_vec()),
        None => return Err(
            "cloud needs an action: status, configure, logout, list, upload, download, sync, delete, link"
                .to_owned(),
        ),
    };
    let only = |allowed_values: &[&str]| -> Result<(), String> {
        match values
            .iter()
            .find(|(o, _)| !allowed_values.contains(&o.as_str()))
        {
            Some((option, _)) => Err(format!("{option} does not go with cloud {action}")),
            None => Ok(()),
        }
    };
    let no_words = |rest: &[String]| match rest.first() {
        Some(extra) => Err(format!("unknown argument: {extra}")),
        None => Ok(()),
    };
    match action {
        "status" | "list" | "sync" | "logout" => {
            allow(flags, &[])?;
            only(&[])?;
            no_words(&rest)?;
            Ok(match action {
                "status" => CloudCommand::Status,
                "list" => CloudCommand::List,
                "logout" => CloudCommand::GoogleLogout,
                _ => CloudCommand::Sync,
            })
        }
        "configure" if rest.len() == 1 && is_google_drive(&rest[0]) => {
            allow(flags, &["--no-browser"])?;
            only(&["--set"])?;
            Ok(CloudCommand::GoogleLogin {
                set: set_pairs(values)?,
                no_browser: has(flags, "--no-browser"),
            })
        }
        "configure" => {
            allow(flags, &["--password", "--password-stdin", "--no-password"])?;
            only(&["--set"])?;
            configure(rest, flags, values)
        }
        "upload" => {
            allow(flags, &["--latest"])?;
            only(&[])?;
            Ok(CloudCommand::Upload {
                folders: rest,
                latest: has(flags, "--latest"),
            })
        }
        "download" => {
            allow(flags, &[])?;
            only(&[])?;
            Ok(CloudCommand::Download { folders: rest })
        }
        "delete" => {
            allow(flags, &["--yes"])?;
            only(&[])?;
            let [folder] = <[String; 1]>::try_from(rest)
                .map_err(|_| "cloud delete needs exactly one folder name".to_owned())?;
            Ok(CloudCommand::Delete {
                folder,
                yes: has(flags, "--yes"),
            })
        }
        "link" => {
            allow(flags, &[])?;
            only(&["--profile", "--new", "--save-path"])?;
            let [folder] = <[String; 1]>::try_from(rest)
                .map_err(|_| "cloud link needs exactly one folder name".to_owned())?;
            let value = |name: &str| -> Vec<String> {
                values
                    .iter()
                    .filter(|(o, _)| o == name)
                    .map(|(_, v)| v.clone())
                    .collect()
            };
            let profile = value("--profile").into_iter().next();
            let new = value("--new").into_iter().next();
            if profile.is_some() == new.is_some() {
                return Err(
                    "cloud link needs --profile <name> or --new <name> (one of them)".to_owned(),
                );
            }
            Ok(CloudCommand::Link {
                folder,
                profile,
                new,
                save_paths: value("--save-path")
                    .into_iter()
                    .map(PathBuf::from)
                    .collect(),
            })
        }
        other => Err(format!("unknown cloud action: {other}")),
    }
}

/// `auto-backup run` or `auto-backup status [--json]`.
fn auto_backup(words: &[String], flags: &[String]) -> Result<AutoBackupCommand, String> {
    let (action, rest) = match words.split_first() {
        Some((action, rest)) => (action.as_str(), rest),
        None => return Err("auto-backup needs an action: run, status".to_owned()),
    };
    if let Some(extra) = rest.first() {
        return Err(format!("unknown argument: {extra}"));
    }
    match action {
        "run" => {
            allow(flags, &[])?;
            Ok(AutoBackupCommand::Run)
        }
        "status" => {
            allow(flags, &["--json"])?;
            Ok(AutoBackupCommand::Status {
                json: has(flags, "--json"),
            })
        }
        other => Err(format!("unknown auto-backup action: {other}")),
    }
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

/// `google-drive` or `google_drive` (any case).
fn is_google_drive(provider: &str) -> bool {
    provider
        .trim()
        .replace('-', "_")
        .eq_ignore_ascii_case("google_drive")
}

/// The `--set key=value` pairs; a password is refused.
fn set_pairs(values: Vec<(String, String)>) -> Result<Vec<(String, String)>, String> {
    let mut set = Vec::new();
    for (_, pair) in values {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| format!("--set needs key=value, not {pair:?}"))?;
        if key.trim().ends_with("_password") {
            return Err(
                "passwords are never given on the command line: use --password or --password-stdin"
                    .to_owned(),
            );
        }
        set.push((key.trim().to_owned(), value.to_owned()));
    }
    Ok(set)
}

/// `cloud configure <provider> [--set key=value]... [password option]`.
fn configure(
    rest: Vec<String>,
    flags: &[String],
    values: Vec<(String, String)>,
) -> Result<CloudCommand, String> {
    let [provider] = <[String; 1]>::try_from(rest).map_err(|_| {
        "cloud configure needs one provider: smb, ftp, webdav, git or google-drive".to_owned()
    })?;
    if flags.len() > 1 {
        return Err("choose one of --password, --password-stdin, --no-password".to_owned());
    }
    let password = match flags.first().map(String::as_str) {
        Some("--password") => PasswordSource::Prompt,
        Some("--password-stdin") => PasswordSource::Stdin,
        Some("--no-password") => PasswordSource::Remove,
        _ => PasswordSource::Keep,
    };
    let set = set_pairs(values)?;
    Ok(CloudCommand::Configure {
        provider,
        set,
        password,
    })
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
    fn cloud_actions() {
        assert_eq!(
            command(&["cloud", "status"]),
            Command::Cloud(CloudCommand::Status)
        );
        assert_eq!(
            command(&[
                "cloud",
                "configure",
                "webdav",
                "--set",
                "webdav_url=https://nas/dav",
                "--set",
                "webdav_username=bob",
                "--password-stdin"
            ]),
            Command::Cloud(CloudCommand::Configure {
                provider: "webdav".to_owned(),
                set: vec![
                    ("webdav_url".to_owned(), "https://nas/dav".to_owned()),
                    ("webdav_username".to_owned(), "bob".to_owned()),
                ],
                password: PasswordSource::Stdin,
            })
        );
        assert_eq!(
            command(&["cloud", "upload", "A", "--latest"]),
            Command::Cloud(CloudCommand::Upload {
                folders: vec!["A".to_owned()],
                latest: true,
            })
        );
        assert_eq!(
            command(&[
                "cloud",
                "link",
                "Delta",
                "--new",
                "Delta",
                "--save-path",
                "s"
            ]),
            Command::Cloud(CloudCommand::Link {
                folder: "Delta".to_owned(),
                profile: None,
                new: Some("Delta".to_owned()),
                save_paths: vec![PathBuf::from("s")],
            })
        );
        assert_eq!(
            command(&["cloud", "configure", "google-drive", "--no-browser"]),
            Command::Cloud(CloudCommand::GoogleLogin {
                set: Vec::new(),
                no_browser: true,
            })
        );
        assert_eq!(
            command(&["cloud", "configure", "Google_Drive"]),
            Command::Cloud(CloudCommand::GoogleLogin {
                set: Vec::new(),
                no_browser: false,
            })
        );
        assert!(parse_words(&["cloud", "configure", "google-drive", "--password"]).is_err());
        assert!(parse_words(&["cloud", "configure", "ftp", "--no-browser"]).is_err());
        assert_eq!(
            command(&["cloud", "logout"]),
            Command::Cloud(CloudCommand::GoogleLogout)
        );
        let args = parse_words(&["cloud", "list", "--sandbox", "box"]).unwrap();
        assert_eq!(args.sandbox, Some(PathBuf::from("box")));
    }

    #[test]
    fn passwords_never_come_from_the_command_line() {
        let error =
            parse_words(&["cloud", "configure", "ftp", "--set", "ftp_password=x"]).unwrap_err();
        assert!(error.contains("never"), "{error}");
        assert!(parse_words(&["cloud", "configure", "ftp", "--password", "x"]).is_err());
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
            &["cloud"],
            &["cloud", "delete"],
            &["cloud", "link", "A"],
            &["cloud", "link", "A", "--profile", "P", "--new", "N"],
            &["list", "--set", "a=b"],
            &["list", "--sandbox", "box"],
            &["cloud", "configure", "ftp", "--set", "novalue"],
            &["auto-backup"],
            &["auto-backup", "start"],
            &["auto-backup", "run", "--json"],
            &["auto-backup", "status", "extra"],
            &["auto-backup", "run", "--set", "a=b"],
            &["auto-backup", "run", "--archive", "x.zip"],
        ] {
            assert!(parse_words(words).is_err(), "{words:?}");
        }
    }

    #[test]
    fn auto_backup_actions() {
        assert_eq!(
            command(&["auto-backup", "run"]),
            Command::AutoBackup(AutoBackupCommand::Run)
        );
        assert_eq!(
            command(&["auto-backup", "status", "--json"]),
            Command::AutoBackup(AutoBackupCommand::Status { json: true })
        );
        let args = parse_words(&["--sandbox", "box", "auto-backup", "status"]).unwrap();
        assert_eq!(args.sandbox, Some(PathBuf::from("box")));
    }
}
