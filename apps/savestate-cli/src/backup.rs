//! `backup`: through the service, the same plan and run as every other
//! trigger.

use ss_archive::UnreadablePolicy;
use ss_engine::{BackupOptions, MissingPaths};
use ss_service::{
    AppService, BackupChoices, EventSink, JobKind, OutcomeStatus, ProfileOutcome, ServiceEvent,
};

use crate::platform::profile_id;
use crate::text::{service_problem, size};

/// Backs up the named profiles (a group backs up its members), or every
/// profile with `all` (Backup All). Returns `false` when a profile was
/// skipped or failed.
///
/// # Errors
/// An unknown name (then nothing is backed up), or no plan could be made.
pub fn run(
    service: &AppService,
    names: &[String],
    all: bool,
    options: BackupOptions,
) -> Result<bool, String> {
    let ids = names
        .iter()
        .map(|name| profile_id(service, name))
        .collect::<Result<Vec<_>, _>>()?;
    let nothing = if all {
        !service.read_config(has_saves_profiles)
    } else {
        ids.is_empty()
    };
    if nothing {
        println!("No profiles to back up.");
        return Ok(true);
    }
    let choices = BackupChoices {
        skip_missing: options.missing_paths == MissingPaths::Skip,
        skip_unreadable: options.unreadable_files == UnreadablePolicy::Skip,
    };
    let report = service
        .backup(&ids, all, choices, &PrintStart)
        .map_err(|error| service_problem(&error))?;
    // Skipped profiles come first in the report, as the engine planned them.
    for outcome in &report.results {
        print_outcome(outcome);
    }
    Ok(report
        .results
        .iter()
        .all(|outcome| outcome.status == OutcomeStatus::Done))
}

fn has_saves_profiles(store: &ss_store::ConfigStore) -> bool {
    store
        .profiles()
        .profiles
        .iter()
        .any(|profile| profile.as_saves().is_some())
}

/// Prints the size of the job when it starts (it can take a while).
struct PrintStart;

impl EventSink for PrintStart {
    fn emit(&self, event: ServiceEvent) {
        if let ServiceEvent::JobStarted {
            kind: JobKind::Backup,
            profiles,
            bytes,
        } = event
            && !profiles.is_empty()
        {
            println!(
                "Backing up {} profile(s), {} before compression.",
                profiles.len(),
                size(bytes)
            );
        }
    }
}

fn print_outcome(outcome: &ProfileOutcome) {
    let message = outcome.message.as_deref().unwrap_or_default();
    match outcome.status {
        OutcomeStatus::Done => println!(
            "OK {}: {} ({})",
            outcome.profile,
            outcome.archive.as_deref().unwrap_or_default(),
            size(outcome.bytes.unwrap_or_default())
        ),
        OutcomeStatus::Skipped => println!("SKIPPED {}: {message}", outcome.profile),
        OutcomeStatus::Failed => println!("FAILED {}: {message}", outcome.profile),
    }
    for detail in &outcome.details {
        println!("    {detail}");
    }
    for note in &outcome.notes {
        println!("    {note}");
    }
    for deleted in &outcome.rotated {
        println!("    old backup deleted: {deleted}");
    }
}
