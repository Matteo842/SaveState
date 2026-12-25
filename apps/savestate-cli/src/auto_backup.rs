//! `auto-backup`: the automatic backups of the profiles and the cloud sync
//! timing, without the GUI. 3.x ran them only while its window (or tray
//! icon) was open; `auto-backup run` does the same work in a terminal until
//! Ctrl+C. Starting it with the system is not done here (phase 4, piece 4).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ss_service::{
    AppService, MissingKind, NextRun, NoEvents, SchedulerEvent, SchedulerSink, ServiceConfig,
    ServiceError, Signal, StatusView, SyncKind, Trigger,
};

use crate::args::AutoBackupCommand;

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: AutoBackupCommand,
) -> Result<bool, String> {
    let service = AppService::open(ServiceConfig {
        config_dir,
        sandbox_root: sandbox,
    })
    .map_err(|e| message(&e))?;
    match command {
        AutoBackupCommand::Status { json } => {
            let view = service.auto_backup_status();
            if json {
                let text = serde_json::to_string_pretty(&view).map_err(|e| e.to_string())?;
                println!("{text}");
            } else {
                print_status(&view);
            }
            Ok(true)
        }
        AutoBackupCommand::Run => run_until_stopped(service),
    }
}

fn message(error: &ServiceError) -> String {
    format!("{error} [{}]", error.code())
}

fn run_until_stopped(service: AppService) -> Result<bool, String> {
    let service = Arc::new(service);
    let signal = Signal::new();
    {
        let signal = signal.clone();
        let service = Arc::clone(&service);
        let pressed = AtomicBool::new(false);
        ctrlc::set_handler(move || {
            if pressed.swap(true, Ordering::SeqCst) {
                eprintln!("Stopped.");
                std::process::exit(130);
            }
            eprintln!("Stopping after the current job (Ctrl+C again to quit now)...");
            service.cancel();
            signal.stop();
        })
        .map_err(|e| format!("cannot catch Ctrl+C: {e}"))?;
    }
    let view = service.auto_backup_status();
    print_status(&view);
    println!("Automatic backup is running. Press Ctrl+C to stop.");
    service
        .run_auto_backup(&signal, &PrintEvents, &NoEvents)
        .map_err(|e| message(&e))?;
    println!("Automatic backup stopped.");
    Ok(true)
}

/// Prints each decision with the local time.
struct PrintEvents;

impl SchedulerSink for PrintEvents {
    fn emit(&self, event: SchedulerEvent) {
        let now = Timestamp::now()
            .to_zoned_datetime(TimeZone::system())
            .strftime("%H:%M:%S")
            .to_string();
        println!("[{now}] {}", describe(&event));
    }
}

fn trigger(trigger: Trigger) -> &'static str {
    match trigger {
        Trigger::Interval => "interval, saves changed",
        Trigger::Schedule => "fixed interval",
        Trigger::GameClosed => "game closed",
    }
}

fn retry(seconds: Option<u64>) -> String {
    match seconds {
        Some(seconds) if seconds >= 120 => format!("; trying again in {} min", seconds / 60),
        Some(seconds) => format!("; trying again in {seconds} s"),
        None => String::new(),
    }
}

fn sync_kind(kind: SyncKind) -> &'static str {
    match kind {
        SyncKind::Startup => "Sync at startup",
        SyncKind::Periodic => "Periodic sync",
    }
}

fn describe(event: &SchedulerEvent) -> String {
    match event {
        SchedulerEvent::Watching { profiles } if profiles.is_empty() => {
            "No profile has automatic backup on (Edit Profile > Automatic Backup).".to_owned()
        }
        SchedulerEvent::Watching { profiles } => format!("Watching: {}", profiles.join(", ")),
        SchedulerEvent::GameStarted { profile } => format!("{profile}: game started"),
        SchedulerEvent::GameClosed { profile } => format!("{profile}: game closed"),
        SchedulerEvent::Unchanged {
            profile,
            trigger: t,
        } => {
            format!(
                "{profile}: saves unchanged since the last backup ({})",
                trigger(*t)
            )
        }
        SchedulerEvent::InUse {
            profile,
            retry_in_seconds,
        } => format!(
            "{profile}: saves still being written, not backed up{}",
            retry(Some(*retry_in_seconds))
        ),
        SchedulerEvent::BackupDone {
            profile,
            trigger: t,
            archive,
        } => format!("{profile}: backed up ({}): {archive}", trigger(*t)),
        SchedulerEvent::BackupNotDone {
            profile,
            code,
            message,
            retry_in_seconds,
        } => format!(
            "{profile}: NOT backed up [{code}] {message}{}",
            retry(*retry_in_seconds)
        ),
        SchedulerEvent::SavesMissing { kind, profiles } => profiles
            .iter()
            .map(|missing| {
                let what = match kind {
                    MissingKind::Gone => "saves not found",
                    MissingKind::DriveAway => "the drive of the saves is not there for a long time",
                };
                format!(
                    "{}: NOT backed up until the saves are back: {what}: {}",
                    missing.profile,
                    missing.paths.join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        SchedulerEvent::UploadDone { folders, uploaded } => format!(
            "Uploaded to the cloud: {} ({} file(s))",
            folders.join(", "),
            uploaded.len()
        ),
        SchedulerEvent::UploadWaiting { folder, seconds } => format!(
            "{folder}: upload waits {} min (one upload every 15 min per folder)",
            seconds.div_ceil(60)
        ),
        SchedulerEvent::UploadNotDone {
            folders,
            code,
            message,
            retry_in_seconds,
        } => format!(
            "Saved here but NOT uploaded: {} [{code}] {message}{}",
            folders.join(", "),
            retry(*retry_in_seconds)
        ),
        SchedulerEvent::SyncDone { kind, uploaded } => {
            format!("{}: done, {uploaded} file(s) uploaded", sync_kind(*kind))
        }
        SchedulerEvent::SyncNotDone {
            kind,
            code,
            message,
            retry_in_seconds,
        } => format!(
            "{}: not done [{code}] {message}{}",
            sync_kind(*kind),
            retry(*retry_in_seconds)
        ),
        SchedulerEvent::ProcessListFailed { message } => {
            format!("Cannot read the running programs ({message}): \"when the game closes\" waits")
        }
        SchedulerEvent::Resumed { away_seconds } => format!(
            "Woke up after {} min: waiting a minute before backing up",
            away_seconds / 60
        ),
    }
}

/// `2026-12-20T14:00:00Z` as local `2026-12-20 15:00`.
fn local(at: &str) -> String {
    at.parse::<Timestamp>().map_or_else(
        |_| at.to_owned(),
        |t| {
            t.to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

fn print_status(view: &StatusView) {
    if view.profiles.is_empty() {
        println!("No profile has automatic backup on.");
    }
    for profile in &view.profiles {
        let rule = match profile.mode {
            "process_close" if profile.process_names.is_empty() => {
                "when the game closes (no process name: never runs)".to_owned()
            }
            "process_close" => format!("when {} closes", profile.process_names.join(" or ")),
            "interval_fixed" => format!(
                "every {} min (skipped when nothing changed)",
                profile.interval_minutes
            ),
            _ => format!(
                "every {} min, if the saves changed",
                profile.interval_minutes
            ),
        };
        let next = match &profile.next {
            NextRun::CheckAt { at } => format!("next look {}", local(at)),
            NextRun::OnGameClose {
                running: Some(true),
            } => "running now".to_owned(),
            NextRun::OnGameClose {
                running: Some(false),
            } => "not running".to_owned(),
            NextRun::OnGameClose { running: None } => "process list not read".to_owned(),
            NextRun::NoProcessNames => "never".to_owned(),
            NextRun::WaitingForQuiet => "waiting for the saves to be quiet".to_owned(),
            NextRun::RetryAt { at } => format!("trying again {}", local(at)),
        };
        let changed = match profile.changed {
            Some(true) => "; changed since the last backup",
            Some(false) => "; unchanged",
            None => "",
        };
        let cloud = if profile.sync_online {
            "; then upload"
        } else {
            ""
        };
        println!("{}: {rule}; {next}{changed}{cloud}", profile.name);
    }
    let cloud = &view.cloud;
    let periodic = match (cloud.periodic_hours, &cloud.next_sync) {
        (Some(hours), Some(next)) => format!("every {hours} h, next {}", local(next)),
        (Some(hours), None) => format!("every {hours} h"),
        (None, _) => "off".to_owned(),
    };
    println!(
        "Cloud sync at startup: {}; periodic sync: {periodic}",
        if cloud.startup_sync { "on" } else { "off" }
    );
    for (folder, at) in &cloud.pending_uploads {
        println!("Upload waiting: {folder}, {}", local(at));
    }
    if view.process_list == Some(false) {
        println!("The running programs cannot be read on this system.");
    }
}
