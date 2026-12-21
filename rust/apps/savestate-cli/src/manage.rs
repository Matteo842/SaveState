//! `lock`, `unlock` and `delete-backup`: the Manage Backups actions of 3.x,
//! through `ss-service` (the same code as the window program).

use std::path::PathBuf;

use ss_service::AppService;

use crate::args::ManageCommand;
use crate::platform::{message, open, profile_id};

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: ManageCommand,
) -> Result<bool, String> {
    let service = open(config_dir, sandbox).map_err(|e| message(&e))?;
    match command {
        ManageCommand::Lock { profile, archive } => {
            let id = profile_id(&service, &profile)?;
            service
                .set_lock(&id, Some(&archive))
                .map_err(|e| message(&e))?;
            println!(
                "Locked: {} (the rotation keeps it; {profile} has one locked backup)",
                archive.display()
            );
            Ok(true)
        }
        ManageCommand::Unlock { profile } => {
            let id = profile_id(&service, &profile)?;
            service.set_lock(&id, None).map_err(|e| message(&e))?;
            println!("{profile} has no locked backup now.");
            Ok(true)
        }
        ManageCommand::Delete {
            profile,
            archives,
            yes,
        } => delete(&service, &profile, &archives, yes),
    }
}

/// Without `yes`: what would be deleted. With it: deletes, prints each file.
fn delete(
    service: &AppService,
    profile: &str,
    archives: &[PathBuf],
    yes: bool,
) -> Result<bool, String> {
    let id = profile_id(service, profile)?;
    if !yes {
        let backups = service.backups(&id).map_err(|e| message(&e))?;
        for archive in archives {
            let row = backups
                .iter()
                .find(|row| ss_archive::same_file(std::path::Path::new(&row.path), archive));
            match row {
                Some(row) if row.locked => println!("would keep (locked) {}", row.path),
                Some(row) => println!("would delete {}", row.path),
                None => {
                    return Err(format!(
                        "{} is not a backup of {profile} (savestate-cli list {profile:?} shows them)",
                        archive.display()
                    ));
                }
            }
        }
        println!("Nothing was changed: add --yes to delete.");
        return Ok(true);
    }
    let report = service
        .delete_backups(&id, archives)
        .map_err(|e| message(&e))?;
    for path in &report.deleted {
        println!("deleted    {path}");
    }
    for path in &report.kept_locked {
        println!("kept       {path} (locked: unlock it first)");
    }
    for (path, reason) in &report.failed {
        println!("FAILED     {path}: {reason}");
    }
    Ok(report.failed.is_empty() && report.kept_locked.is_empty())
}
