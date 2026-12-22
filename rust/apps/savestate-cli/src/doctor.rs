//! `doctor`: version, folders in use and problems found, to attach to an
//! issue. Reads only, also the cloud settings: the service would move the
//! passwords of a 3.x file to the keychain. Prints no secrets.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ss_archive::{PENDING_PREFIX, PREVIOUS_PREFIX, is_temporary_file_name};
use ss_cloud::{CLOUD_SETTINGS_FILE_NAME, read_cloud_settings};
use ss_engine::{AppContext, SaveHandler};
use ss_model::Severity;
use ss_store::{ConfigStore, FileStatus, LocationKind, LockedBackups};

use crate::text::size;

/// How many lines of the log are shown.
const LAST_ERRORS: usize = 10;

pub fn run(store: &ConfigStore) {
    let ctx = AppContext::from_store(store);
    println!(
        "savestate-cli {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    let location = store.location();
    let kind = match &location.kind {
        LocationKind::Explicit => "given with --config-dir".to_owned(),
        LocationKind::Portable { pointer, .. } => {
            format!("portable, pointer {}", pointer.display())
        }
        LocationKind::LegacyPortable => "3.x portable folder, read-only".to_owned(),
        LocationKind::AppData => "per-user folder".to_owned(),
    };
    println!("Configuration: {} ({kind})", location.dir.display());
    for note in &location.notes {
        println!("  note: {note:?}");
    }
    println!("settings.json: {}", status(store.settings_status()));
    for invalid in store.invalid_settings() {
        println!("  value ignored: {} = {}", invalid.field, invalid.value);
    }
    let format = store
        .profiles_format()
        .map_or_default(|format| format!(", format {format:?}"));
    println!(
        "game_save_profiles.json: {}{format}",
        status(store.profiles_status())
    );
    // Expected migration steps are only counted; everything else is listed.
    let (infos, warnings): (Vec<_>, Vec<_>) = store
        .profile_issues()
        .iter()
        .partition(|issue| issue.severity() == Severity::Info);
    for issue in warnings {
        println!("  warning: {issue:?}");
    }
    if !infos.is_empty() {
        println!("  {} expected migration step(s) from 3.x", infos.len());
    }
    match &ctx.locked {
        LockedBackups::Known(map) => println!("locked_backups.json: {} locked", map.len()),
        LockedBackups::Unreadable(reason) => {
            println!("locked_backups.json: cannot be read ({reason}); old backups are not deleted");
        }
    }

    let backups = &ctx.settings.backup_base_dir;
    let free = nearest_existing(backups)
        .and_then(|folder| ctx.disk.available_space(folder).ok())
        .map_or_else(|| "unknown".to_owned(), size);
    let exists = if backups.is_dir() {
        ""
    } else {
        ", does not exist yet"
    };
    println!(
        "Backup folder: {}{exists}, free space {free}",
        backups.display()
    );

    let groups = ctx
        .profiles
        .profiles
        .iter()
        .filter(|profile| profile.as_group().is_some())
        .count();
    let waiting = ctx
        .profiles
        .profiles
        .iter()
        .filter_map(|profile| profile.as_saves())
        .filter(|saves| SaveHandler::for_profile(saves).is_err())
        .count();
    println!(
        "Profiles: {} with saves, {groups} group(s), {} not usable, {waiting} waiting for an emulator handler",
        ctx.profiles.profiles.len() - groups,
        ctx.profiles.unreadable.len()
    );

    println!("Cloud: {}", cloud(&location.dir));

    let leftovers = leftovers(&ctx);
    if leftovers.is_empty() {
        println!("Leftovers of a crash: none");
    } else {
        println!("Leftovers of a crash (safe to check and delete by hand):");
        for path in leftovers {
            println!("  {}", path.display());
        }
    }

    print_errors(&location.dir);
}

fn print_errors(config_dir: &Path) {
    let logs = config_dir.join(ss_log::LOG_DIR_NAME);
    let errors = ss_log::last_errors(&logs, LAST_ERRORS);
    if errors.is_empty() {
        println!("Last errors in the log: none");
    } else {
        println!(
            "Last errors in the log ({}):",
            ss_log::current_file(&logs).display()
        );
        for error in errors {
            println!("  {error}");
        }
    }
}

/// Which provider is used, never where it is nor who signs in.
fn cloud(config_dir: &Path) -> String {
    let text = match fs::read_to_string(config_dir.join(CLOUD_SETTINGS_FILE_NAME)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return "not set up".to_owned();
        }
        Err(error) => return format!("cloud_settings.json cannot be read ({error})"),
    };
    match read_cloud_settings(&text) {
        Ok(loaded) => {
            let settings = loaded.settings;
            let periodic = if settings.auto_sync_enabled {
                format!("every {} h", settings.auto_sync_interval_hours)
            } else {
                "off".to_owned()
            };
            let provider = settings
                .provider()
                .map_or("no provider", ss_cloud::ProviderKind::as_str);
            format!("{provider}, periodic sync {periodic}")
        }
        Err(_) => "cloud_settings.json is broken".to_owned(),
    }
}

fn status(status: &FileStatus) -> String {
    match status {
        FileStatus::Read => "read".to_owned(),
        FileStatus::Missing => "missing".to_owned(),
        FileStatus::Corrupt { detail, copy } => match copy {
            Some(copy) => format!("broken ({detail}), copy in {}", copy.display()),
            None => format!("broken ({detail}), kept as it is"),
        },
        FileStatus::TooNew { version } => {
            format!("written by a newer SaveState (version {version})")
        }
        FileStatus::Unreadable { detail } => format!("cannot be read ({detail})"),
    }
}

fn nearest_existing(path: &Path) -> Option<&Path> {
    path.ancestors().find(|folder| folder.exists())
}

/// Restore copies left next to the saves (`.savestate-pending-...`,
/// `.savestate-previous-...`) and unfinished backups (`.zip.tmp`).
fn leftovers(ctx: &AppContext) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for profile in &ctx.profiles.profiles {
        let Some(saves) = profile.as_saves() else {
            continue;
        };
        for path in saves.source.paths() {
            let Some(parent) = path.parent() else {
                continue;
            };
            found.extend(entries(parent).into_iter().filter(|entry| {
                entry
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with(PENDING_PREFIX) || name.starts_with(PREVIOUS_PREFIX)
                    })
            }));
        }
        let profile_dir = ctx.profile_dir(&saves.backup_folder);
        found.extend(entries(&profile_dir).into_iter().filter(|entry| {
            entry
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_temporary_file_name)
        }));
    }
    found.into_iter().collect()
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect()
    })
}
