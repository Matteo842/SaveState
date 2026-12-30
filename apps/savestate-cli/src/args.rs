//! Reading the command line. Written by hand: the commands take a few
//! options each and do not need a parsing library.

use std::ffi::OsString;
use std::path::PathBuf;

use ss_archive::UnreadablePolicy;
use ss_engine::{BackupOptions, MissingPaths};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// `--config-dir`: use this configuration folder instead of looking for one.
    pub config_dir: Option<PathBuf>,
    /// `--sandbox`: refuse every write outside this folder (every command).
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
        /// `None` with `--archive`: the zip goes back to the paths of its
        /// own manifest (no profile).
        profile: Option<String>,
        /// `None` = the newest backup (of each member, for a group).
        archive: Option<PathBuf>,
        /// Without `--yes` the restore is only shown, nothing changes.
        yes: bool,
    },
    ExportJson,
    Doctor,
    Cloud(CloudCommand),
    AutoBackup(AutoBackupCommand),
    /// `--backup <profile>`: what desktop shortcuts and launcher scripts
    /// run (the same as `SaveState.exe --backup`).
    ShortcutBackup {
        profile: String,
    },
    Platform(PlatformCommand),
    Update(UpdateCommand),
    Manage(ManageCommand),
    Profiles(ProfileCommand),
}

/// Profiles, groups, the configuration as a whole, Steam and Minecraft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileCommand {
    /// `detect <target>`: what the GUI does with a drop of `target`;
    /// `add`: also create the profile(s) the window would offer first.
    Detect {
        target: PathBuf,
        steam_dir: Option<PathBuf>,
        add: bool,
    },
    /// `new-profile <name> <save folder>`.
    NewProfile { name: String, path: PathBuf },
    /// `delete-profile <profile>`, also a group; without `yes` only shows.
    DeleteProfile { profile: String, yes: bool },
    /// `group create <name> <member>... [--set key=value]...`.
    GroupCreate {
        name: String,
        members: Vec<String>,
        settings: Vec<(String, String)>,
    },
    /// `group rename <group> <new name>`.
    GroupRename { group: String, name: String },
    /// `group members <group> <member>...`: the whole new list.
    GroupMembers { group: String, members: Vec<String> },
    /// `group settings <group> --set key=value... | --off`.
    GroupSettings {
        group: String,
        settings: Vec<(String, String)>,
        off: bool,
    },
    /// `import-config`: the configuration from the `.savestate` mirror.
    ImportConfig { yes: bool },
    /// `portable on|off`; `exe`: the program the pointer goes next to.
    Portable {
        on: bool,
        yes: bool,
        exe: Option<PathBuf>,
    },
    /// `games [--saves]`: the installed games of every launcher.
    Games {
        /// Also search the saves of the games without a profile.
        saves: bool,
        steam_dir: Option<PathBuf>,
    },
    /// `steam-games [--cloud] [--refresh]`.
    SteamGames {
        cloud: bool,
        refresh: bool,
        steam_dir: Option<PathBuf>,
    },
    /// `steam-cloud <app id>... [--refresh]`.
    SteamCloud { app_ids: Vec<String>, refresh: bool },
    /// `minecraft`: the worlds of the official launcher and of Prism.
    Minecraft,
}

/// First words of the [`ProfileCommand`]s.
const PROFILE_COMMANDS: [&str; 10] = [
    "detect",
    "new-profile",
    "delete-profile",
    "group",
    "import-config",
    "portable",
    "games",
    "steam-games",
    "steam-cloud",
    "minecraft",
];

/// The Manage Backups actions: lock, unlock, delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManageCommand {
    /// `lock <profile> <zip>`: the rotation never deletes this backup.
    Lock { profile: String, archive: PathBuf },
    /// `unlock <profile>`: the profile has no locked backup any more.
    Unlock { profile: String },
    /// `delete-backup <profile> <zip>...`; without `yes` only shows what
    /// would be deleted.
    Delete {
        profile: String,
        archives: Vec<PathBuf>,
        yes: bool,
    },
}

/// `update check|install`: SaveState updates itself from GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCommand {
    /// Is a newer stable release out? `json`: as JSON.
    Check { json: bool, exe: Option<PathBuf> },
    /// Download, verify and put it in place of the program (`exe`, default
    /// this SaveState); without `yes` only shows what would happen.
    Install { yes: bool, exe: Option<PathBuf> },
}

/// The commands that talk to the operating system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformCommand {
    /// `shortcut <profile>`: the backup shortcut, on the desktop or in `--folder`.
    Shortcut {
        profile: String,
        folder: Option<PathBuf>,
        exe: Option<PathBuf>,
    },
    /// `playnite-script <profile>`: print the Playnite line.
    PlayniteScript {
        profile: String,
        exe: Option<PathBuf>,
    },
    /// `heroic-script <profile>`: write the Heroic script.
    HeroicScript {
        profile: String,
        exe: Option<PathBuf>,
    },
    /// `autostart status|on|off`.
    Autostart {
        action: AutostartAction,
        exe: Option<PathBuf>,
    },
    /// `open-folder [<profile>]`: the backup folder (`--saves`: the save
    /// folder); `--print` only prints it.
    OpenFolder {
        profile: Option<String>,
        saves: bool,
        print: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartAction {
    Status,
    On,
    Off,
}

const FOLDER_EXE_ONLY: &str =
    "--folder and --exe go with shortcut, the script, autostart, update and portable commands only";

/// First words of the [`PlatformCommand`]s.
const PLATFORM_COMMANDS: [&str; 5] = [
    "shortcut",
    "playnite-script",
    "heroic-script",
    "autostart",
    "open-folder",
];

/// First words of the [`ManageCommand`]s.
const MANAGE_COMMANDS: [&str; 3] = ["lock", "unlock", "delete-backup"];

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
    /// `romm-games [<text>...]`: searches the `RomM` library.
    RommGames {
        text: String,
    },
    /// `romm-link <folder> <game id>`, `romm-unlink <folder>`.
    RommLink {
        folder: String,
        game: Option<u64>,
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
// One flat pass over the arguments, then one check per command family:
// splitting it would only move the same checks apart.
#[allow(clippy::too_many_lines)]
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut config_dir = None;
    let mut sandbox = None;
    let mut archive = None;
    let mut folder = None;
    let mut exe = None;
    let mut steam_dir = None;
    let mut backup = None;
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
            Some("--folder") => folder = Some(path_value(&mut args, "--folder")?),
            Some("--exe") => exe = Some(path_value(&mut args, "--exe")?),
            Some("--steam-dir") => steam_dir = Some(path_value(&mut args, "--steam-dir")?),
            Some("--backup") => {
                let name = args
                    .next()
                    .ok_or_else(|| "--backup needs a profile name after it".to_owned())?;
                backup = Some(text(name)?);
            }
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

    if let Some(profile) = backup {
        let others = archive.is_some()
            || folder.is_some()
            || exe.is_some()
            || steam_dir.is_some()
            || !values.is_empty();
        backup_alone(&words, &flags, others)?;
        return Ok(Args {
            config_dir,
            sandbox,
            command: Command::ShortcutBackup { profile },
        });
    }
    let first = words.first().map(String::as_str);
    let is_cloud = first == Some("cloud");
    let is_auto = first == Some("auto-backup");
    let is_platform = first.is_some_and(|word| PLATFORM_COMMANDS.contains(&word));
    let is_update = first == Some("update");
    let is_manage = first.is_some_and(|word| MANAGE_COMMANDS.contains(&word));
    let is_profile = first.is_some_and(|word| PROFILE_COMMANDS.contains(&word));
    let is_portable = first == Some("portable");
    if !is_cloud
        && !is_profile
        && let Some((option, _)) = values.first()
    {
        return Err(format!("{option} goes with cloud and group only"));
    }
    if first != Some("restore") && archive.is_some() {
        return Err("--archive goes with restore only".to_owned());
    }
    if !is_platform && (folder.is_some() || (exe.is_some() && !is_update && !is_portable)) {
        return Err(FOLDER_EXE_ONLY.to_owned());
    }
    if steam_dir.is_some() && !matches!(first, Some("detect" | "games" | "steam-games")) {
        return Err("--steam-dir goes with detect, games and steam-games only".to_owned());
    }
    let mut command = if is_cloud {
        Command::Cloud(cloud(&words[1..], &flags, values)?)
    } else if is_auto {
        Command::AutoBackup(auto_backup(&words[1..], &flags)?)
    } else if is_platform {
        Command::Platform(platform(&words, &flags, folder, exe)?)
    } else if is_update {
        Command::Update(update(&words[1..], &flags, exe)?)
    } else if is_manage {
        Command::Manage(manage(&words, &flags)?)
    } else if is_profile {
        Command::Profiles(profile_command(&words, &flags, &values, steam_dir, exe)?)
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
            "cloud needs an action: status, configure, logout, list, upload, download, sync, delete, link, romm-games, romm-link, romm-unlink"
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
            link(rest, &values)
        }
        "romm-games" | "romm-link" | "romm-unlink" => {
            allow(flags, &[])?;
            only(&[])?;
            romm(action, &rest)
        }
        other => Err(format!("unknown cloud action: {other}")),
    }
}

fn link(rest: Vec<String>, values: &[(String, String)]) -> Result<CloudCommand, String> {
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
        return Err("cloud link needs --profile <name> or --new <name> (one of them)".to_owned());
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

fn romm(action: &str, rest: &[String]) -> Result<CloudCommand, String> {
    match (action, rest) {
        ("romm-games", words) => Ok(CloudCommand::RommGames {
            text: words.join(" "),
        }),
        ("romm-link", [folder, game]) => Ok(CloudCommand::RommLink {
            folder: folder.clone(),
            game: Some(
                game.parse()
                    .map_err(|_| format!("not the ID of a RomM game: {game}"))?,
            ),
        }),
        ("romm-link", _) => Err("cloud romm-link needs a folder name and a game ID".to_owned()),
        (_, [folder]) => Ok(CloudCommand::RommLink {
            folder: folder.clone(),
            game: None,
        }),
        _ => Err("cloud romm-unlink needs exactly one folder name".to_owned()),
    }
}

/// `auto-backup run` or `auto-backup status [--json]`.
/// `--backup <profile>` is the whole command line (besides the folders).
fn backup_alone(words: &[String], flags: &[String], other_options: bool) -> Result<(), String> {
    if let Some(word) = words.first() {
        return Err(format!("--backup takes no command: {word}"));
    }
    allow(flags, &[])?;
    if other_options {
        return Err("--backup takes only --config-dir and --sandbox".to_owned());
    }
    Ok(())
}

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

/// `update check [--json]` or `update install [--yes]`.
fn update(
    words: &[String],
    flags: &[String],
    exe: Option<PathBuf>,
) -> Result<UpdateCommand, String> {
    match words {
        [action] if action == "check" => {
            allow(flags, &["--json"])?;
            Ok(UpdateCommand::Check {
                json: has(flags, "--json"),
                exe,
            })
        }
        [action] if action == "install" => {
            allow(flags, &["--yes"])?;
            Ok(UpdateCommand::Install {
                yes: has(flags, "--yes"),
                exe,
            })
        }
        [] => Err("update needs an action: check, install".to_owned()),
        [action] => Err(format!("unknown update action: {action}")),
        [_, extra, ..] => Err(format!("unknown argument: {extra}")),
    }
}

/// `lock <profile> <zip>`, `unlock <profile>`,
/// `delete-backup <profile> <zip>... [--yes]`.
fn manage(words: &[String], flags: &[String]) -> Result<ManageCommand, String> {
    match words {
        [name, profile, archive] if name == "lock" => {
            allow(flags, &[])?;
            Ok(ManageCommand::Lock {
                profile: profile.clone(),
                archive: PathBuf::from(archive),
            })
        }
        [name, ..] if name == "lock" => {
            Err("lock needs a profile name and one of its backups (a .zip)".to_owned())
        }
        [name, profile] if name == "unlock" => {
            allow(flags, &[])?;
            Ok(ManageCommand::Unlock {
                profile: profile.clone(),
            })
        }
        [name, ..] if name == "unlock" => Err("unlock needs exactly one profile name".to_owned()),
        [_, profile, archives @ ..] if !archives.is_empty() => {
            allow(flags, &["--yes"])?;
            Ok(ManageCommand::Delete {
                profile: profile.clone(),
                archives: archives.iter().map(PathBuf::from).collect(),
                yes: has(flags, "--yes"),
            })
        }
        _ => Err("delete-backup needs a profile name and one or more of its backups".to_owned()),
    }
}

/// `shortcut`, `playnite-script`, `heroic-script`, `autostart`, `open-folder`.
fn platform(
    words: &[String],
    flags: &[String],
    folder: Option<PathBuf>,
    exe: Option<PathBuf>,
) -> Result<PlatformCommand, String> {
    let (name, rest) = words
        .split_first()
        .map(|(name, rest)| (name.as_str(), rest))
        .ok_or("no command")?;
    if folder.is_some() && name != "shortcut" {
        return Err("--folder goes with shortcut only".to_owned());
    }
    if exe.is_some() && name == "open-folder" {
        return Err("--exe does not go with open-folder".to_owned());
    }
    let one_profile = |rest: &[String]| -> Result<String, String> {
        <[String; 1]>::try_from(rest.to_vec())
            .map(|[profile]| profile)
            .map_err(|_| format!("{name} needs exactly one profile name"))
    };
    match name {
        "shortcut" => {
            allow(flags, &[])?;
            Ok(PlatformCommand::Shortcut {
                profile: one_profile(rest)?,
                folder,
                exe,
            })
        }
        "playnite-script" => {
            allow(flags, &[])?;
            Ok(PlatformCommand::PlayniteScript {
                profile: one_profile(rest)?,
                exe,
            })
        }
        "heroic-script" => {
            allow(flags, &[])?;
            Ok(PlatformCommand::HeroicScript {
                profile: one_profile(rest)?,
                exe,
            })
        }
        "autostart" => {
            allow(flags, &[])?;
            let action = match rest {
                [action] if action == "status" => AutostartAction::Status,
                [action] if action == "on" => AutostartAction::On,
                [action] if action == "off" => AutostartAction::Off,
                _ => return Err("autostart needs one action: status, on, off".to_owned()),
            };
            Ok(PlatformCommand::Autostart { action, exe })
        }
        _ => {
            allow(flags, &["--saves", "--print"])?;
            if rest.len() > 1 {
                return Err("open-folder takes at most one profile name".to_owned());
            }
            let saves = has(flags, "--saves");
            if saves && rest.is_empty() {
                return Err("open-folder --saves needs a profile name".to_owned());
            }
            Ok(PlatformCommand::OpenFolder {
                profile: rest.first().cloned(),
                saves,
                print: has(flags, "--print"),
            })
        }
    }
}

/// `detect`, `new-profile`, `delete-profile`, `group ...`, `import-config`,
/// `portable`, `steam-games`, `steam-cloud`, `minecraft`.
fn profile_command(
    words: &[String],
    flags: &[String],
    values: &[(String, String)],
    steam_dir: Option<PathBuf>,
    exe: Option<PathBuf>,
) -> Result<ProfileCommand, String> {
    let (name, rest) = words
        .split_first()
        .map(|(name, rest)| (name.as_str(), rest))
        .ok_or("no command")?;
    if name != "group"
        && let Some((option, _)) = values.first()
    {
        return Err(format!("{option} does not go with {name}"));
    }
    if exe.is_some() && name != "portable" {
        return Err(FOLDER_EXE_ONLY.to_owned());
    }
    let no_words = |rest: &[String]| match rest.first() {
        Some(extra) => Err(format!("unknown argument: {extra}")),
        None => Ok(()),
    };
    match name {
        "detect" => {
            allow(flags, &["--add"])?;
            let [target] = <[String; 1]>::try_from(rest.to_vec()).map_err(|_| {
                "detect needs one folder, program or shortcut (what you would drop)".to_owned()
            })?;
            Ok(ProfileCommand::Detect {
                target: PathBuf::from(target),
                steam_dir,
                add: has(flags, "--add"),
            })
        }
        "new-profile" => {
            allow(flags, &[])?;
            let [name, path] = <[String; 2]>::try_from(rest.to_vec())
                .map_err(|_| "new-profile needs a name and a save folder".to_owned())?;
            Ok(ProfileCommand::NewProfile {
                name,
                path: PathBuf::from(path),
            })
        }
        "delete-profile" => {
            allow(flags, &["--yes"])?;
            let [profile] = <[String; 1]>::try_from(rest.to_vec())
                .map_err(|_| "delete-profile needs exactly one profile or group name".to_owned())?;
            Ok(ProfileCommand::DeleteProfile {
                profile,
                yes: has(flags, "--yes"),
            })
        }
        "group" => group(rest, flags, values),
        "import-config" => {
            allow(flags, &["--yes"])?;
            no_words(rest)?;
            Ok(ProfileCommand::ImportConfig {
                yes: has(flags, "--yes"),
            })
        }
        "portable" => {
            allow(flags, &["--yes"])?;
            let on = match rest {
                [action] if action == "on" => true,
                [action] if action == "off" => false,
                _ => return Err("portable needs one action: on, off".to_owned()),
            };
            Ok(ProfileCommand::Portable {
                on,
                yes: has(flags, "--yes"),
                exe,
            })
        }
        "games" => {
            allow(flags, &["--saves"])?;
            no_words(rest)?;
            Ok(ProfileCommand::Games {
                saves: has(flags, "--saves"),
                steam_dir,
            })
        }
        "steam-games" => {
            allow(flags, &["--cloud", "--refresh"])?;
            no_words(rest)?;
            Ok(ProfileCommand::SteamGames {
                cloud: has(flags, "--cloud") || has(flags, "--refresh"),
                refresh: has(flags, "--refresh"),
                steam_dir,
            })
        }
        "steam-cloud" => steam_cloud(rest, flags),
        _ => {
            allow(flags, &[])?;
            no_words(rest)?;
            Ok(ProfileCommand::Minecraft)
        }
    }
}

/// `steam-cloud <app id>... [--refresh]`.
fn steam_cloud(rest: &[String], flags: &[String]) -> Result<ProfileCommand, String> {
    allow(flags, &["--refresh"])?;
    if rest.is_empty() {
        return Err("steam-cloud needs one or more Steam app ids".to_owned());
    }
    if let Some(bad) = rest
        .iter()
        .find(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(format!("not a Steam app id: {bad}"));
    }
    Ok(ProfileCommand::SteamCloud {
        app_ids: rest.to_vec(),
        refresh: has(flags, "--refresh"),
    })
}

/// `group create|rename|members|settings|delete ...` (`group delete` is
/// `delete-profile` of a group).
fn group(
    rest: &[String],
    flags: &[String],
    values: &[(String, String)],
) -> Result<ProfileCommand, String> {
    let settings = || -> Result<Vec<(String, String)>, String> {
        if let Some((option, _)) = values.iter().find(|(option, _)| option != "--set") {
            return Err(format!("{option} does not go with group"));
        }
        set_pairs(values.to_vec())
    };
    match rest {
        [action, name, members @ ..] if action == "create" => {
            allow(flags, &[])?;
            if members.is_empty() {
                return Err("group create needs a name and one or more profiles".to_owned());
            }
            Ok(ProfileCommand::GroupCreate {
                name: name.clone(),
                members: members.to_vec(),
                settings: settings()?,
            })
        }
        [action, group, name] if action == "rename" => {
            allow(flags, &[])?;
            settings_none(values)?;
            Ok(ProfileCommand::GroupRename {
                group: group.clone(),
                name: name.clone(),
            })
        }
        [action, group, members @ ..] if action == "members" && !members.is_empty() => {
            allow(flags, &[])?;
            settings_none(values)?;
            Ok(ProfileCommand::GroupMembers {
                group: group.clone(),
                members: members.to_vec(),
            })
        }
        [action, group] if action == "settings" => {
            allow(flags, &["--off"])?;
            let settings = settings()?;
            let off = has(flags, "--off");
            if off != settings.is_empty() {
                return Err("group settings needs --set key=value... or --off".to_owned());
            }
            Ok(ProfileCommand::GroupSettings {
                group: group.clone(),
                settings,
                off,
            })
        }
        [action, group] if action == "delete" => {
            allow(flags, &["--yes"])?;
            settings_none(values)?;
            Ok(ProfileCommand::DeleteProfile {
                profile: group.clone(),
                yes: has(flags, "--yes"),
            })
        }
        _ => Err(
            "group needs an action: create <name> <profile>..., rename <group> <name>, members <group> <profile>..., settings <group>, delete <group>"
                .to_owned(),
        ),
    }
}

fn settings_none(values: &[(String, String)]) -> Result<(), String> {
    match values.first() {
        Some((option, _)) => Err(format!(
            "{option} goes with group create and group settings only"
        )),
        None => Ok(()),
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
            let profile = match <[String; 1]>::try_from(rest) {
                Ok([profile]) => Some(profile),
                // A loose zip: its manifest says where it goes.
                Err(rest) if rest.is_empty() && has_archive => None,
                Err(_) => {
                    return Err(
                        "restore needs exactly one profile name (or only --archive <zip>)"
                            .to_owned(),
                    );
                }
            };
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
        if key.trim().ends_with("_password") || key.trim().ends_with("_token") {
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
        "cloud configure needs one provider: smb, ftp, webdav, git, romm or google-drive".to_owned()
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

/// Makes every path option absolute, from the current folder. The sandbox
/// refuses relative paths (they would change meaning with the folder), the
/// single-instance channel is named after the configuration folder, and a
/// relative `--save-path` would end up in a profile.
///
/// # Errors
/// The current folder cannot be read.
pub fn make_absolute(args: &mut Args) -> Result<(), String> {
    fn fix(path: &mut PathBuf) -> Result<(), String> {
        if !path.is_absolute() {
            *path = std::path::absolute(&*path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(())
    }
    let mut paths: Vec<&mut PathBuf> = Vec::new();
    paths.extend(args.config_dir.as_mut());
    paths.extend(args.sandbox.as_mut());
    match &mut args.command {
        Command::Restore { archive, .. } => paths.extend(archive.as_mut()),
        Command::Manage(ManageCommand::Lock { archive, .. }) => paths.push(archive),
        Command::Manage(ManageCommand::Delete { archives, .. }) => {
            paths.extend(archives.iter_mut());
        }
        Command::Cloud(CloudCommand::Link { save_paths, .. }) => {
            paths.extend(save_paths.iter_mut());
        }
        Command::Profiles(ProfileCommand::Detect {
            target, steam_dir, ..
        }) => {
            paths.push(target);
            paths.extend(steam_dir.as_mut());
        }
        Command::Profiles(ProfileCommand::NewProfile { path, .. }) => paths.push(path),
        Command::Profiles(ProfileCommand::Portable { exe, .. }) => paths.extend(exe.as_mut()),
        Command::Profiles(ProfileCommand::SteamGames { steam_dir, .. }) => {
            paths.extend(steam_dir.as_mut());
        }
        Command::Platform(PlatformCommand::Shortcut { folder, exe, .. }) => {
            paths.extend(folder.as_mut());
            paths.extend(exe.as_mut());
        }
        Command::Platform(
            PlatformCommand::PlayniteScript { exe, .. }
            | PlatformCommand::HeroicScript { exe, .. }
            | PlatformCommand::Autostart { exe, .. },
        )
        | Command::Update(UpdateCommand::Check { exe, .. } | UpdateCommand::Install { exe, .. }) => {
            paths.extend(exe.as_mut());
        }
        _ => {}
    }
    paths.into_iter().try_for_each(fix)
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
                profile: Some("A".to_owned()),
                archive: Some(PathBuf::from("x.zip")),
                yes: true,
            }
        );
        assert_eq!(
            command(&["restore", "--archive", "x.zip"]),
            Command::Restore {
                profile: None,
                archive: Some(PathBuf::from("x.zip")),
                yes: false,
            }
        );
        assert_eq!(command(&["doctor"]), Command::Doctor);
        assert_eq!(command(&["export-json"]), Command::ExportJson);
    }

    #[test]
    fn shortcut_backup_and_platform_commands() {
        assert_eq!(
            command(&["--backup", "Hollow Knight"]),
            Command::ShortcutBackup {
                profile: "Hollow Knight".to_owned()
            }
        );
        assert!(parse_words(&["--backup", "A", "list"]).is_err());
        assert!(parse_words(&["--backup"]).is_err());
        assert_eq!(
            command(&["shortcut", "A", "--folder", "desk", "--exe", "S.exe"]),
            Command::Platform(PlatformCommand::Shortcut {
                profile: "A".to_owned(),
                folder: Some(PathBuf::from("desk")),
                exe: Some(PathBuf::from("S.exe")),
            })
        );
        assert_eq!(
            command(&["autostart", "on"]),
            Command::Platform(PlatformCommand::Autostart {
                action: AutostartAction::On,
                exe: None
            })
        );
        assert_eq!(
            command(&["open-folder", "A", "--saves", "--print"]),
            Command::Platform(PlatformCommand::OpenFolder {
                profile: Some("A".to_owned()),
                saves: true,
                print: true
            })
        );
        assert!(parse_words(&["heroic-script", "A", "--folder", "x"]).is_err());
        assert!(parse_words(&["list", "--exe", "x"]).is_err());
        assert!(parse_words(&["autostart", "maybe"]).is_err());
        assert!(parse_words(&["open-folder", "--saves"]).is_err());
        assert!(parse_words(&["--sandbox", "box", "shortcut", "A"]).is_ok());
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
            command(&["cloud", "romm-link", "A", "7"]),
            Command::Cloud(CloudCommand::RommLink {
                folder: "A".to_owned(),
                game: Some(7),
            })
        );
        assert_eq!(
            command(&["cloud", "romm-games", "Lunar", "Farm"]),
            Command::Cloud(CloudCommand::RommGames {
                text: "Lunar Farm".to_owned(),
            })
        );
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
        parse_words(&["cloud", "configure", "romm", "--set", "romm_token=x"]).unwrap_err();
        assert!(error.contains("never"), "{error}");
        assert!(parse_words(&["cloud", "configure", "ftp", "--password", "x"]).is_err());
    }

    #[test]
    fn lock_unlock_and_delete_backups() {
        assert_eq!(
            command(&["lock", "Game", "b.zip"]),
            Command::Manage(ManageCommand::Lock {
                profile: "Game".to_owned(),
                archive: PathBuf::from("b.zip"),
            })
        );
        assert_eq!(
            command(&["unlock", "Game"]),
            Command::Manage(ManageCommand::Unlock {
                profile: "Game".to_owned()
            })
        );
        assert_eq!(
            command(&["delete-backup", "Game", "a.zip", "b.zip", "--yes"]),
            Command::Manage(ManageCommand::Delete {
                profile: "Game".to_owned(),
                archives: vec![PathBuf::from("a.zip"), PathBuf::from("b.zip")],
                yes: true,
            })
        );
        assert!(parse_words(&["lock", "Game"]).is_err());
        assert!(parse_words(&["unlock", "Game", "x.zip"]).is_err());
        assert!(parse_words(&["delete-backup", "Game"]).is_err());
        assert!(parse_words(&["lock", "Game", "b.zip", "--yes"]).is_err());
        let args = parse_words(&["unlock", "Game", "--sandbox", "box"]).unwrap();
        assert_eq!(args.sandbox, Some(PathBuf::from("box")));
    }

    #[test]
    fn path_options_become_absolute() {
        let mut args = parse_words(&[
            "--config-dir",
            "cfg",
            "--sandbox",
            "box",
            "shortcut",
            "Game",
            "--folder",
            "desk",
            "--exe",
            "S.exe",
        ])
        .unwrap();
        make_absolute(&mut args).unwrap();
        let here = std::env::current_dir().unwrap();
        assert_eq!(args.config_dir, Some(here.join("cfg")));
        assert_eq!(args.sandbox, Some(here.join("box")));
        assert_eq!(
            args.command,
            Command::Platform(PlatformCommand::Shortcut {
                profile: "Game".to_owned(),
                folder: Some(here.join("desk")),
                exe: Some(here.join("S.exe")),
            })
        );

        let mut link =
            parse_words(&["cloud", "link", "F", "--new", "N", "--save-path", "s"]).unwrap();
        make_absolute(&mut link).unwrap();
        let Command::Cloud(CloudCommand::Link { save_paths, .. }) = link.command else {
            panic!("{:?}", link.command);
        };
        assert_eq!(save_paths, [here.join("s")]);

        let absolute = here.join("x.zip");
        let mut restore =
            parse_words(&["restore", "G", "--archive", absolute.to_str().unwrap()]).unwrap();
        make_absolute(&mut restore).unwrap();
        assert!(
            matches!(restore.command, Command::Restore { archive: Some(ref a), .. } if *a == absolute)
        );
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
            &["cloud", "romm-link", "A"],
            &["cloud", "romm-link", "A", "x"],
            &["cloud", "romm-unlink"],
            &["cloud", "link", "A", "--profile", "P", "--new", "N"],
            &["list", "--set", "a=b"],
            &["restore", "--yes"],
            &["detect"],
            &["detect", "a", "b"],
            &["new-profile", "Name"],
            &["delete-profile"],
            &["group"],
            &["group", "create", "G"],
            &["group", "settings", "G"],
            &["group", "settings", "G", "--off", "--set", "max_backups=2"],
            &["group", "rename", "G", "N", "--set", "a=b"],
            &["portable"],
            &["portable", "maybe"],
            &["steam-cloud"],
            &["steam-cloud", "70x"],
            &["minecraft", "--steam-dir", "s"],
            &["list", "--steam-dir", "s"],
            &["detect", "x", "--exe", "y"],
            &["import-config", "now"],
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
    fn every_command_takes_the_sandbox() {
        for words in [
            &["list"][..],
            &["backup", "--all"],
            &["restore", "A"],
            &["export-json"],
            &["doctor"],
            &["detect", "x"],
            &["minecraft"],
        ] {
            let mut with = vec!["--sandbox", "box"];
            with.extend_from_slice(words);
            let args = parse_words(&with).unwrap();
            assert_eq!(args.sandbox, Some(PathBuf::from("box")), "{words:?}");
        }
    }

    #[test]
    fn profile_and_group_commands() {
        assert_eq!(
            command(&["detect", "Game.exe", "--steam-dir", "st", "--add"]),
            Command::Profiles(ProfileCommand::Detect {
                target: PathBuf::from("Game.exe"),
                steam_dir: Some(PathBuf::from("st")),
                add: true,
            })
        );
        assert_eq!(
            command(&["new-profile", "My Game", "saves"]),
            Command::Profiles(ProfileCommand::NewProfile {
                name: "My Game".to_owned(),
                path: PathBuf::from("saves"),
            })
        );
        assert_eq!(
            command(&["group", "delete", "Pack", "--yes"]),
            Command::Profiles(ProfileCommand::DeleteProfile {
                profile: "Pack".to_owned(),
                yes: true,
            })
        );
        assert_eq!(
            command(&[
                "group",
                "create",
                "Pack",
                "A",
                "B",
                "--set",
                "max_backups=3"
            ]),
            Command::Profiles(ProfileCommand::GroupCreate {
                name: "Pack".to_owned(),
                members: vec!["A".to_owned(), "B".to_owned()],
                settings: vec![("max_backups".to_owned(), "3".to_owned())],
            })
        );
        assert_eq!(
            command(&["group", "settings", "Pack", "--off"]),
            Command::Profiles(ProfileCommand::GroupSettings {
                group: "Pack".to_owned(),
                settings: Vec::new(),
                off: true,
            })
        );
        assert_eq!(
            command(&["portable", "on", "--exe", "S.exe", "--yes"]),
            Command::Profiles(ProfileCommand::Portable {
                on: true,
                yes: true,
                exe: Some(PathBuf::from("S.exe")),
            })
        );
        assert_eq!(
            command(&["steam-games", "--refresh"]),
            Command::Profiles(ProfileCommand::SteamGames {
                cloud: true,
                refresh: true,
                steam_dir: None,
            })
        );
        assert_eq!(
            command(&["steam-cloud", "70", "220"]),
            Command::Profiles(ProfileCommand::SteamCloud {
                app_ids: vec!["70".to_owned(), "220".to_owned()],
                refresh: false,
            })
        );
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

    #[test]
    fn update_commands() {
        assert_eq!(
            command(&["update", "check"]),
            Command::Update(UpdateCommand::Check {
                json: false,
                exe: None
            })
        );
        assert_eq!(
            command(&["update", "install", "--yes", "--exe", "S/SaveState.exe"]),
            Command::Update(UpdateCommand::Install {
                yes: true,
                exe: Some(PathBuf::from("S/SaveState.exe"))
            })
        );
        let with_sandbox = parse_words(&["--sandbox", "box", "update", "check", "--json"]).unwrap();
        assert_eq!(with_sandbox.sandbox, Some(PathBuf::from("box")));
        assert!(parse_words(&["update"]).is_err());
        assert!(parse_words(&["update", "now"]).is_err());
        assert!(parse_words(&["update", "check", "--yes"]).is_err());
        assert!(parse_words(&["update", "install", "--folder", "x"]).is_err());
        assert!(parse_words(&["list", "--exe", "x"]).is_err());
    }
}
