//! `restore`: shows what would change; with `--yes` it restores.

use std::path::Path;

use ss_archive::{NoObserver, TargetContents};
use ss_engine::{
    AppContext, ProfileRestore, RestoreWarning, plan_latest_restore, plan_profile_restore,
    run_restore,
};
use ss_store::ConfigStore;

use crate::config::find;
use crate::text::{problem, size, skipped};

/// Restores `archive` into a profile, or the newest backup of a profile (of
/// each member, for a group). Without `yes` nothing is changed. Returns
/// `false` when a profile was skipped or a restore failed.
///
/// # Errors
/// Unknown profile, or the restore of one archive cannot be planned.
pub fn run(
    store: &ConfigStore,
    name: &str,
    archive: Option<&Path>,
    yes: bool,
) -> Result<bool, String> {
    let ctx = AppContext::from_store(store);
    let profile = find(&ctx, name)?;
    let (restores, skipped_profiles) = if let Some(archive) = archive {
        let restore = plan_profile_restore(&ctx, profile.id, archive)
            .map_err(|error| problem(&error).join("\n"))?;
        (vec![restore], Vec::new())
    } else {
        let plan = plan_latest_restore(&ctx, &[profile.id]);
        (plan.restores, plan.skipped)
    };

    for skip in &skipped_profiles {
        for (index, line) in skipped(skip).into_iter().enumerate() {
            if index == 0 {
                println!("SKIPPED {line}");
            } else {
                println!("{line}");
            }
        }
    }
    for restore in &restores {
        show(restore);
    }
    if restores.is_empty() {
        return Ok(false);
    }
    if !yes {
        println!("Nothing was changed. Run again with --yes to restore.");
        return Ok(skipped_profiles.is_empty());
    }

    let mut all_fine = skipped_profiles.is_empty();
    for restore in restores {
        let profile_name = restore.profile_name.clone();
        match run_restore(restore, &mut NoObserver) {
            Ok(report) => {
                println!(
                    "OK {profile_name}: {} file(s), {}",
                    report.files,
                    size(report.bytes)
                );
                for leftover in &report.leftovers {
                    println!(
                        "    old saves not deleted (can be deleted by hand): {}",
                        leftover.display()
                    );
                }
            }
            Err(error) => {
                all_fine = false;
                println!("FAILED {profile_name}: {error}");
            }
        }
    }
    Ok(all_fine)
}

fn show(restore: &ProfileRestore) {
    println!(
        "{} <- {} ({} file(s), {})",
        restore.profile_name,
        restore.plan.archive_path().display(),
        restore.plan.files(),
        size(restore.plan.bytes())
    );
    for warning in &restore.warnings {
        match warning {
            RestoreWarning::OtherProfile { archive_profile } => {
                println!("    note: this backup was made by the profile {archive_profile:?}");
            }
        }
    }
    for target in &restore.plan.targets {
        match target.contents {
            TargetContents::Nothing => println!(
                "    {} stays as it is (nothing for it in the backup)",
                target.destination.display()
            ),
            TargetContents::Folder { .. } | TargetContents::File { .. } => println!(
                "    {} will be replaced ({} file(s))",
                target.destination.display(),
                target.files
            ),
        }
    }
}
