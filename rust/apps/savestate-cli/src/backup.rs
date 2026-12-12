//! `backup`: the same plan and run as every other trigger.

use ss_archive::NoObserver;
use ss_engine::{AppContext, BackupOptions, Rotation, Trigger, plan_backup, run_backup};
use ss_model::ProfileId;
use ss_store::ConfigStore;

use crate::config::find;
use crate::text::{size, skipped};

/// Backs up the named profiles (a group backs up its members), or every
/// profile with `all` (Backup All). Returns `false` when a profile was
/// skipped or failed.
///
/// # Errors
/// An unknown name (then nothing is backed up), or no plan could be made.
pub fn run(
    store: &ConfigStore,
    names: &[String],
    all: bool,
    options: BackupOptions,
) -> Result<bool, String> {
    let ctx = AppContext::from_store(store);
    let ids: Vec<ProfileId> = if all {
        ctx.profiles
            .profiles
            .iter()
            .filter(|profile| profile.as_saves().is_some())
            .map(|profile| profile.id)
            .collect()
    } else {
        names
            .iter()
            .map(|name| find(&ctx, name).map(|profile| profile.id))
            .collect::<Result<_, _>>()?
    };
    if ids.is_empty() {
        println!("No profiles to back up.");
        return Ok(true);
    }
    let plan = plan_backup(&ctx, &ids, Trigger::Cli, options).map_err(|error| error.to_string())?;

    for skip in &plan.skipped {
        let mut lines = skipped(skip).into_iter();
        if let Some(first) = lines.next() {
            println!("SKIPPED {first}");
        }
        for line in lines {
            println!("{line}");
        }
    }
    if !plan.jobs.is_empty() {
        println!(
            "Backing up {} profile(s), {} before compression.",
            plan.jobs.len(),
            size(plan.bytes())
        );
    }

    let mut all_fine = plan.skipped.is_empty();
    for outcome in run_backup(&ctx, &plan, &mut NoObserver) {
        match outcome.result {
            Ok(done) => {
                println!(
                    "OK {}: {} ({})",
                    outcome.profile_name,
                    done.written.path.display(),
                    size(done.written.bytes)
                );
                for file in &done.written.skipped {
                    println!("    left out, unreadable: {}", file.path.display());
                }
                match done.rotation {
                    Rotation::Done(report) => {
                        for deleted in &report.deleted {
                            println!("    old backup deleted: {}", deleted.display());
                        }
                        for (path, error) in &report.failed {
                            println!("    old backup not deleted: {}: {error}", path.display());
                        }
                    }
                    Rotation::SkippedLocksUnreadable(reason) => println!(
                        "    old backups kept: locked_backups.json cannot be read ({reason})"
                    ),
                    Rotation::Failed(reason) => println!("    old backups kept: {reason}"),
                }
            }
            Err(error) => {
                all_fine = false;
                println!("FAILED {}: {error}", outcome.profile_name);
                if let ss_archive::ArchiveError::Unreadable(files) = &error {
                    for file in files {
                        println!("    {}: {}", file.path.display(), file.error);
                    }
                }
            }
        }
    }
    Ok(all_fine)
}
