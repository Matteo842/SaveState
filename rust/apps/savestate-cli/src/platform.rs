//! `--backup`, `shortcut`, `playnite-script`, `heroic-script`, `autostart`
//! and `open-folder`: the shortcuts, launcher scripts and system settings
//! of 3.x, through `ss-service` (the same code as the window program).

use std::path::{Path, PathBuf};

use ss_service::{
    AppService, AutostartView, Env, ServiceConfig, ServiceError, ShortcutRequest,
    run_shortcut_backup, shortcut_summary, system_autostart,
};

use crate::args::{AutostartAction, PlatformCommand};

pub fn message(error: &ServiceError) -> String {
    format!("{error} [{}]", error.code())
}

pub fn open(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
) -> Result<AppService, ServiceError> {
    AppService::open(ServiceConfig {
        config_dir,
        sandbox_root: sandbox,
    })
}

/// `--backup <profile>`: backs up, tells a running SaveState, prints.
/// Returns `false` when the profile was not backed up.
pub fn shortcut_backup(config_dir: Option<&Path>, sandbox: Option<PathBuf>, profile: &str) -> bool {
    let env = Env::from_system(config_dir.map(Path::to_path_buf));
    let service = open(config_dir.map(Path::to_path_buf), sandbox).map_err(|error| error.view());
    let run = run_shortcut_backup(service, &env, profile);
    for line in shortcut_summary(&run.view) {
        println!("{line}");
    }
    if run.delivered {
        println!("The running SaveState was told.");
    } else if let Some(error) = &run.send_error {
        eprintln!("The running SaveState could not be told: {error}");
    }
    run.view.ok
}

/// The id of the profile (or group, or group member) with this name.
pub fn profile_id(service: &AppService, name: &str) -> Result<String, String> {
    service
        .profiles()
        .into_iter()
        .flat_map(|row| {
            let members: Vec<(String, String)> = row
                .members
                .into_iter()
                .map(|member| (member.name, member.id))
                .collect();
            std::iter::once((row.name, row.id)).chain(members)
        })
        .find(|(row_name, _)| row_name == name)
        .map(|(_, id)| id)
        .ok_or_else(|| format!("no profile named {name:?} (savestate-cli list shows them)"))
}

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: PlatformCommand,
) -> Result<bool, String> {
    let service = open(config_dir, sandbox).map_err(|e| message(&e))?;
    match command {
        PlatformCommand::Shortcut {
            profile,
            folder,
            exe,
        } => {
            let id = profile_id(&service, &profile)?;
            let path = service
                .create_backup_shortcut(
                    &id,
                    &ShortcutRequest {
                        folder,
                        exe,
                        description: None,
                    },
                )
                .map_err(|e| message(&e))?;
            println!("Shortcut written: {}", path.display());
        }
        PlatformCommand::PlayniteScript { profile, exe } => {
            let id = profile_id(&service, &profile)?;
            let line = service
                .playnite_script(&id, exe.as_deref())
                .map_err(|e| message(&e))?;
            println!("{line}");
        }
        PlatformCommand::HeroicScript { profile, exe } => {
            let id = profile_id(&service, &profile)?;
            let path = service
                .write_heroic_script(&id, exe.as_deref())
                .map_err(|e| message(&e))?;
            println!("Heroic script written: {}", path.display());
        }
        PlatformCommand::Autostart { action, exe } => {
            return autostart(&service, action, exe.as_deref());
        }
        PlatformCommand::OpenFolder {
            profile,
            saves,
            print,
        } => {
            let id = profile
                .as_deref()
                .map(|name| profile_id(&service, name))
                .transpose()?;
            let folder = if print {
                service.folder_to_open(id.as_deref(), saves)
            } else {
                service.open_folder(id.as_deref(), saves)
            }
            .map_err(|e| message(&e))?;
            println!("{}", folder.display());
        }
    }
    Ok(true)
}

fn autostart(
    service: &AppService,
    action: AutostartAction,
    exe: Option<&Path>,
) -> Result<bool, String> {
    let entry = system_autostart().map_err(|e| message(&ServiceError::Autostart(e)))?;
    let view = match action {
        AutostartAction::Status => service.autostart_status(entry.as_ref(), exe),
        AutostartAction::On => service.set_autostart(entry.as_ref(), true, exe),
        AutostartAction::Off => service.set_autostart(entry.as_ref(), false, exe),
    }
    .map_err(|e| message(&e))?;
    print_autostart(&view);
    // `on` that the system still blocks is not done.
    Ok(action != AutostartAction::On || view.on)
}

fn print_autostart(view: &AutostartView) {
    let state = if view.on { "on" } else { "off" };
    println!("Start with the system: {state} ({})", view.location);
    if let Some(entry) = &view.entry {
        println!("    entry: {entry}");
    }
    if view.other_program {
        println!("    the entry starts another program; `autostart on` points it at this one");
    }
    if view.turned_off_by_system {
        println!(
            "    turned off by the system (Task Manager > Startup, or the desktop's autostart settings)"
        );
    }
}
