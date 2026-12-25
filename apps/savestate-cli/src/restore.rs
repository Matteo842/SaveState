//! `restore`: shows what would change; with `--yes` it restores. Through
//! the service, like the Restore window.

use std::path::Path;

use ss_service::{AppService, NoEvents, OutcomeStatus, RestorePlanView, RestoreRequest};

use crate::platform::profile_id;
use crate::text::{service_problem, size};

/// Restores `archive` into a profile, or the newest backup of a profile (of
/// each member, for a group). Without a profile, `archive` goes back to the
/// paths written in its manifest (a loose zip). Without `yes` nothing is
/// changed. Returns `false` when a profile was skipped or a restore failed.
///
/// # Errors
/// Unknown profile, or the restore of one archive cannot be planned.
pub fn run(
    service: &AppService,
    name: Option<&str>,
    archive: Option<&Path>,
    yes: bool,
) -> Result<bool, String> {
    let request = match (name, archive) {
        (Some(name), Some(archive)) => RestoreRequest::Archive {
            profile: profile_id(service, name)?,
            archive: archive.to_path_buf(),
        },
        (Some(name), None) => RestoreRequest::Latest {
            profiles: vec![profile_id(service, name)?],
        },
        (None, Some(archive)) => RestoreRequest::Loose {
            archive: archive.to_path_buf(),
        },
        (None, None) => return Err("restore needs a profile name or --archive <zip>".to_owned()),
    };
    let preview = service
        .preview_restore(&request)
        .map_err(|error| service_problem(&error))?;

    for skip in &preview.skipped {
        println!(
            "SKIPPED {}: {}",
            skip.profile,
            skip.message.as_deref().unwrap_or_default()
        );
        for detail in &skip.details {
            println!("    {detail}");
        }
    }
    for restore in &preview.restores {
        show(restore);
    }
    if preview.restores.is_empty() {
        return Ok(false);
    }
    if !yes {
        println!("Nothing was changed. Run again with --yes to restore.");
        return Ok(preview.skipped.is_empty());
    }

    let report = service
        .restore(&request, &NoEvents)
        .map_err(|error| service_problem(&error))?;
    let mut all_fine = true;
    for outcome in &report.results {
        match outcome.status {
            // Already printed above.
            OutcomeStatus::Skipped => all_fine = false,
            OutcomeStatus::Done => {
                println!(
                    "OK {}: {} file(s), {}",
                    outcome.profile,
                    outcome.files.unwrap_or_default(),
                    size(outcome.bytes.unwrap_or_default())
                );
                for note in &outcome.notes {
                    println!("    {note} (can be deleted by hand)");
                }
            }
            OutcomeStatus::Failed => {
                all_fine = false;
                println!(
                    "FAILED {}: {}",
                    outcome.profile,
                    outcome.message.as_deref().unwrap_or_default()
                );
                for detail in &outcome.details {
                    println!("    {detail}");
                }
            }
        }
    }
    Ok(all_fine)
}

fn show(restore: &RestorePlanView) {
    println!(
        "{} <- {} ({} file(s), {})",
        restore.profile,
        restore.archive,
        restore.files,
        size(restore.bytes)
    );
    if let Some(other) = &restore.other_profile {
        println!("    note: this backup was made by the profile {other:?}");
    }
    for target in &restore.targets {
        if target.replaced {
            println!(
                "    {} will be replaced ({} file(s))",
                target.destination, target.files
            );
        } else {
            println!(
                "    {} stays as it is (nothing for it in the backup)",
                target.destination
            );
        }
    }
}
