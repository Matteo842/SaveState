//! `savestate-cli`: command line of SaveState 4.0, for tests, power users
//! and diagnostics. Every command goes through the same engine as the GUI.
//!
//! Exit codes: 0 = done, 1 = something failed or was skipped, 2 = wrong usage.

mod args;
mod backup;
mod config;
mod doctor;
mod export;
mod list;
mod restore;
mod text;

use std::process::ExitCode;

use args::Command;

const USAGE: &str = "\
Usage: savestate-cli [--config-dir <folder>] <command>

Commands:
  list                       the profiles, with their number of backups
  list <profile>             the backups of a profile, newest first
  backup <profile>...        back up profiles (a group backs up its members)
  backup --all               back up every profile (Backup All)
      --skip-missing         go on without save paths that do not exist
      --skip-unreadable      go on without files that cannot be read
  restore <profile>          restore the newest backup (of each member, for a group)
      --archive <zip>        restore this backup instead
      --yes                  really restore; without it nothing is changed
  export-json                what was read from the configuration, as JSON
  doctor                     version, folders in use, problems found

Options:
  --config-dir <folder>      use this configuration folder
  --help, --version

Put -- before a profile name that starts with -.";

fn main() -> ExitCode {
    let args = match args::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match args.command {
        Command::Help => {
            println!("{USAGE}");
            Ok(true)
        }
        Command::Version => {
            println!("savestate-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        command => config::open(args.config_dir).and_then(|store| match command {
            Command::List { profile } => list::run(&store, profile.as_deref()),
            Command::Backup {
                profiles,
                all,
                options,
            } => backup::run(&store, &profiles, all, options),
            Command::Restore {
                profile,
                archive,
                yes,
            } => restore::run(&store, &profile, archive.as_deref(), yes),
            Command::ExportJson => {
                export::run(&store);
                Ok(true)
            }
            Command::Doctor => {
                doctor::run(&store);
                Ok(true)
            }
            Command::Help | Command::Version => Ok(true),
        }),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
