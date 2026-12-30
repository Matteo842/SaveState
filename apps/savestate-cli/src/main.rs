//! `savestate-cli`: command line of SaveState 4.0, for tests, power users
//! and diagnostics. Every command goes through `ss-service`, as the GUI.
//!
//! Exit codes: 0 = done, 1 = something failed or was skipped, 2 = wrong usage.

mod args;
mod auto_backup;
mod backup;
mod cloud;
mod config;
mod doctor;
mod export;
mod list;
mod manage;
mod platform;
mod profiles;
mod restore;
mod text;
mod update;

use std::process::ExitCode;
use std::time::Duration;

use args::Command;

const USAGE: &str = "\
Usage: savestate-cli [--config-dir <folder>] <command>
       savestate-cli [--config-dir <folder>] --backup <profile>

Commands:
  list                       the profiles, with their number of backups
  list <profile>             the backups of a profile, newest first
  backup <profile>...        back up profiles (a group backs up its members)
  backup --all               back up every profile (Backup All)
      --skip-missing         go on without save paths that do not exist
      --skip-unreadable      go on without files that cannot be read
  restore <profile>          restore the newest backup (of each member, for a group)
      --archive <zip>        restore this backup instead
  restore --archive <zip>    restore a zip of no profile to the folders in its manifest
      --yes                  really restore; without it nothing is changed
  lock <profile> <zip>       lock this backup: the rotation never deletes it
  unlock <profile>           the profile has no locked backup any more
  delete-backup <profile> <zip>...  delete backups of the profile (locked ones are kept)
      --yes                  really delete; without it nothing is changed
  export-json                what was read from the configuration, as JSON
  doctor                     version, folders in use, cloud, last errors, problems found
  detect <folder|program|shortcut>  what dropping it on the window finds: the game
                             and its save folders, or the emulator and its games
      --add                  also create the profile(s) the window offers first
      --steam-dir <folder>   detect, games, steam-games: this Steam folder (default:
                             Steam's own)
  new-profile <name> <save folder>  create a profile
  delete-profile <profile>   delete a profile or a group (backups and members stay)
      --yes                  really delete; without it nothing is changed
  group create <name> <profile>...  make a group of profiles
  group rename <group> <name>
  group members <group> <profile>...  the whole new list of members
  group settings <group>     --set max_backups=N, compression=standard|maximum|stored,
                             max_source_size_mb=N (-1 = no limit); --off: the members'
                             own settings again
  group delete <group>       as delete-profile <group>
  import-config              take the configuration from <backup folder>/.savestate;
                             replaced files are kept as .bak copies; --yes to do it
  portable on|off            keep the configuration in <backup folder>/.savestate
                             (pointer next to the program) or in the per-user folder;
                             --yes to do it, --exe <program> for the pointer's folder
  games                      installed games of every launcher (Steam, GOG, Epic, Ubisoft,
                             EA, Xbox, Heroic, Playnite), and which have a profile
      --saves                also search the saves of the ones without a profile
  steam-games                installed Steam games, with the known Steam Cloud status
      --cloud                ask the Steam store for the games it does not know yet
      --refresh              ask again for every game
  steam-cloud <app id>...    the Steam Cloud status (asks the Steam store when unknown)
      --refresh              ask again even when known
  minecraft                  Minecraft worlds (official launcher and Prism Launcher)
  cloud status               the cloud settings (never a password)
  cloud configure <provider> make smb, ftp, webdav, git or romm the cloud and change its settings
      --set <key>=<value>    a cloud_settings.json key, for example webdav_url=https://nas/dav
      --password             ask for the password without showing it (kept in the keychain)
      --password-stdin       read the password from the first line of stdin
      --no-password          remove the stored password
  cloud configure google-drive  sign in to Google in the browser and make Drive the cloud
      --no-browser           only print the sign-in address (paste the final address back)
  cloud logout               forget the Google Drive sign-in
  cloud list                 the profile folders in the cloud
  cloud upload [<folder>...] send backups (all profiles without names)
      --latest               only the newest backup of each folder
  cloud download [<folder>...] fetch backups (every cloud folder without names)
  cloud sync                 send the profiles that \"Sync all profiles\" selects
  cloud delete <folder>      delete a cloud folder; --yes to really delete
  cloud link <folder>        bind a backup folder to --profile <name> or --new <name>
      --save-path <path>     the save folder of the profile (repeatable)
  cloud romm-games [<text>]  the games of the RomM library that look like a text, with their IDs
  cloud romm-link <folder> <id>  put the backups of a folder on a game of RomM
  cloud romm-unlink <folder>  take that link away (the backups in RomM stay)
  auto-backup run            automatic backups and cloud sync timing until Ctrl+C
                             (the profiles' \"Automatic Backup\" settings, as in the GUI)
  auto-backup status         what would run when; nothing is run
      --json                 as JSON
  --backup <profile>         what desktop shortcuts and Playnite/Heroic scripts run:
                             back up (a cleaned 3.x name works too), tell the open
                             SaveState; exit code 1 when not backed up
  shortcut <profile>         write the desktop shortcut that runs --backup <profile>
      --folder <folder>      write it there instead of the desktop
  playnite-script <profile>  print the line for Playnite's \"after exiting a game\" script
  heroic-script <profile>    write <backup folder>/.savestate/scripts/savestate_backup_<profile>
  autostart status|on|off    start SaveState with the system, in the tray (--minimized)
      --exe <program>        shortcut, scripts, autostart: launch this program
                             (default: the SaveState program next to this one)
  open-folder [<profile>]    show the backup folder (of the profile) in the file manager
      --saves                the profile's save folder instead
      --print                only print the folder
  update check               ask GitHub whether a newer stable SaveState is out
      --json                 as JSON
  update install             download it, check its signature, replace the program;
                             without --yes nothing is changed
      --yes                  really install it
      --exe <program>        update: replace this program instead of the SaveState
                             next to this one

Options:
  --config-dir <folder>      use this configuration folder
  --sandbox <folder>         every command: refuse writes outside this folder (the
                             configuration must be inside it), keep passwords in memory
  --help, --version

Put -- before a profile name that starts with -.";

fn main() -> ExitCode {
    let code = run();
    // The last lines reach `<config>/logs` before the end.
    ss_log::flush(Duration::from_secs(2));
    code
}

/// What was asked, as typed. A password is never on the command line
/// (`args.rs` refuses it) and each line of the log is cleaned anyway.
fn log_command() {
    let typed: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    tracing::info!(
        "savestate-cli {} on {}: {}",
        env!("CARGO_PKG_VERSION"),
        ss_service::system_name(),
        typed.join(" ")
    );
}

fn run() -> ExitCode {
    // Together with the window: each line says which program wrote it.
    ss_log::start("cli");
    let args = match args::parse(std::env::args_os().skip(1)) {
        Ok(mut args) => {
            if let Err(message) = args::make_absolute(&mut args) {
                eprintln!("{message}");
                return ExitCode::FAILURE;
            }
            args
        }
        Err(message) => {
            eprintln!("{message}\nRun savestate-cli --help to see the commands.");
            return ExitCode::from(2);
        }
    };
    log_command();
    let result = match args.command {
        Command::Help => {
            println!("{USAGE}");
            Ok(true)
        }
        Command::Version => {
            println!("savestate-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        Command::Cloud(cloud) => cloud::run(args.config_dir, args.sandbox, cloud),
        Command::AutoBackup(action) => auto_backup::run(args.config_dir, args.sandbox, action),
        Command::ShortcutBackup { profile } => Ok(platform::shortcut_backup(
            args.config_dir.as_deref(),
            args.sandbox,
            &profile,
        )),
        Command::Platform(command) => platform::run(args.config_dir, args.sandbox, command),
        Command::Update(command) => update::run(args.config_dir, args.sandbox, command),
        Command::Manage(command) => manage::run(args.config_dir, args.sandbox, command),
        Command::Profiles(command) => profiles::run(args.config_dir, args.sandbox, command),
        command => platform::open(args.config_dir, args.sandbox)
            .map_err(|error| platform::message(&error))
            .and_then(|service| match command {
                Command::List { profile } => {
                    service.read_config(|store| list::run(store, profile.as_deref()))
                }
                Command::Backup {
                    profiles,
                    all,
                    options,
                } => backup::run(&service, &profiles, all, options),
                Command::Restore {
                    profile,
                    archive,
                    yes,
                } => restore::run(&service, profile.as_deref(), archive.as_deref(), yes),
                Command::ExportJson => {
                    service.read_config(export::run);
                    Ok(true)
                }
                Command::Doctor => {
                    service.read_config(doctor::run);
                    Ok(true)
                }
                Command::Help
                | Command::Version
                | Command::Cloud(_)
                | Command::AutoBackup(_)
                | Command::ShortcutBackup { .. }
                | Command::Platform(_)
                | Command::Update(_)
                | Command::Manage(_)
                | Command::Profiles(_) => Ok(true),
            }),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            tracing::error!("{message}");
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
