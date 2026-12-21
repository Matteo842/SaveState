//! The start of the window program before any window opens (3.x
//! `main.py`): `--backup "<profile>"`, `--minimized`, and the single
//! instance with its messages. Both `SaveState.exe` (the window program)
//! and `savestate-cli --backup` call [`run_shortcut_backup`], so the
//! desktop shortcuts, the Playnite and Heroic scripts made by 3.x keep
//! working unchanged.
//!
//! `--backup` runs in its own process, without a window, as in 3.x: it
//! backs the profile up, then sends the result to the running SaveState of
//! the same configuration, which shows the notification (02 §7.4). With no
//! SaveState running the result is printed, and the window program shows
//! the notification itself. Exit code 0 = backed up, 1 = not.
//!
//! The instance messages are one JSON object per line:
//! `{"kind":"activate","args":[...]}` from a second start of the window,
//! `{"kind":"backupFinished","result":{...}}` from a `--backup` process.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use ss_engine::{BackupOptions, Trigger};
use ss_platform::exe::{BACKUP_ARG, MINIMIZED_ARG};
use ss_platform::instance::{Acquired, InstanceName, acquire, send};
use ss_sources::names::sanitize_profile_name;
use ss_store::{ConfigLocation, Env};

pub use ss_platform::instance::InstanceListener;

use crate::error::{ErrorView, ServiceError};
use crate::events::EventSink;
use crate::guard::check;
use crate::service::AppService;
use crate::views::{JobReport, OutcomeStatus};

/// What the command line of the window program asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchArgs {
    /// `--backup "<profile>"` (or `--backup=<profile>`): back up, no window.
    pub backup: Option<String>,
    /// `--minimized`: start in the tray (start with the system).
    pub minimized: bool,
}

/// Reads `--backup` and `--minimized`; other arguments are left to the
/// window program (Tauri and Windows may add their own). The last
/// `--backup` wins, as with 3.x `argparse`.
pub fn launch_args(args: impl IntoIterator<Item = OsString>) -> LaunchArgs {
    let mut parsed = LaunchArgs::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if text == BACKUP_ARG {
            if let Some(value) = args.next() {
                parsed.backup = Some(value.to_string_lossy().into_owned());
            }
        } else if let Some(value) = text.strip_prefix("--backup=") {
            parsed.backup = Some(value.to_owned());
        } else if text == MINIMIZED_ARG {
            parsed.minimized = true;
        }
    }
    parsed
}

/// The instance channel of a configuration: the same folder the service
/// opens (`--config-dir`, portable pointer or `AppData`), so the window and
/// the `--backup` process agree.
pub fn instance_name(config_dir: Option<&Path>) -> InstanceName {
    let env = Env::from_system(config_dir.map(Path::to_path_buf));
    let dir = ConfigLocation::resolve(&env).map_or_else(
        |_| config_dir.map_or_else(PathBuf::new, Path::to_path_buf),
        |location| location.dir,
    );
    InstanceName::for_config(&dir)
}

/// How the window program starts.
pub enum InstanceStart {
    /// The first SaveState of this configuration: serve the listener.
    First(InstanceListener),
    /// Another one runs and was told to come to the front: exit.
    Forwarded,
    /// The channel failed: run without it.
    Failed(io::Error),
}

/// Becomes the instance of the configuration, or forwards `args` to the
/// running one (3.x sent `show`).
pub fn start_instance(config_dir: Option<&Path>, args: &[String]) -> InstanceStart {
    let name = instance_name(config_dir);
    match acquire(&name) {
        Ok(Acquired::Primary(listener)) => InstanceStart::First(listener),
        Ok(Acquired::Running) => {
            let line = outgoing_line(&Outgoing::Activate { args });
            match send(&name, &line) {
                Ok(true) => InstanceStart::Forwarded,
                // It ended in between: no window to bring up, start anyway.
                Ok(false) => match acquire(&name) {
                    Ok(Acquired::Primary(listener)) => InstanceStart::First(listener),
                    Ok(Acquired::Running) => InstanceStart::Forwarded,
                    Err(error) => InstanceStart::Failed(error),
                },
                Err(error) => InstanceStart::Failed(error),
            }
        }
        Err(error) => InstanceStart::Failed(error),
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Outgoing<'a> {
    Activate { args: &'a [String] },
    BackupFinished { result: &'a ShortcutBackupView },
}

fn outgoing_line(message: &Outgoing<'_>) -> String {
    // Compact JSON escapes line breaks: always one line.
    serde_json::to_string(message).unwrap_or_default()
}

/// A message the running instance received.
#[derive(Debug, Clone, PartialEq)]
pub enum InstanceMessage {
    /// A second start of the window program, with its arguments.
    Activate { args: Vec<String> },
    /// A `--backup` process finished; the [`ShortcutBackupView`] as JSON,
    /// for the notification (phase 5).
    BackupFinished(Value),
}

impl InstanceMessage {
    /// Reads one line; `None` for anything unknown (a newer or older
    /// SaveState may send more kinds).
    pub fn parse(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        match value.get("kind")?.as_str()? {
            "activate" => Some(Self::Activate {
                args: value
                    .get("args")?
                    .as_array()?
                    .iter()
                    .filter_map(|arg| arg.as_str().map(str::to_owned))
                    .collect(),
            }),
            "backupFinished" => Some(Self::BackupFinished(value.get("result")?.clone())),
            _ => None,
        }
    }

    /// Whether the window comes to the front. 3.x always showed it; a
    /// second start with `--minimized` (the start with the system while
    /// SaveState already runs) now leaves it where it is.
    pub fn shows_window(&self) -> bool {
        match self {
            Self::Activate { args } => !args.iter().any(|arg| arg == MINIMIZED_ARG),
            Self::BackupFinished(_) => false,
        }
    }
}

/// The result of one `--backup` run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBackupView {
    /// The name the shortcut passed.
    pub requested: String,
    /// The profile that was backed up (found by name, or by the 3.x
    /// cleaned name), `None` when none was found.
    pub profile: Option<String>,
    /// Every profile (every member of a group) was backed up.
    pub ok: bool,
    /// Why nothing ran (unknown profile, no backup folder, ...).
    pub error: Option<ErrorView>,
    pub report: Option<JobReport>,
}

impl AppService {
    /// `--backup "<name>"`: the profile with this name, else the one with
    /// the name 3.x shortcuts were made from (`sanitize_profile_name`, so
    /// `Zelda: BotW` finds `Zelda BotW`), backed up with the default
    /// choices (stop at missing paths and unreadable files), as 3.x
    /// `run_silent_backup`. A group backs up its members.
    ///
    /// Unlike the Backup button it never creates the backup folder: a
    /// shortcut or a launcher script runs with nobody looking, as the
    /// automatic backup (test
    /// `differs_from_3x_shortcut_backup_needs_the_backup_folder`).
    ///
    /// # Errors
    /// Busy, no such profile, no backup folder, outside the sandbox.
    pub fn shortcut_backup(
        &self,
        requested: &str,
        sink: &dyn EventSink,
    ) -> Result<(String, JobReport), ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        let profile = ctx
            .profiles
            .find_by_name(requested)
            .or_else(|| {
                let cleaned = sanitize_profile_name(requested);
                (!cleaned.is_empty())
                    .then(|| ctx.profiles.find_by_name(&cleaned))
                    .flatten()
            })
            .ok_or_else(|| ServiceError::UnknownProfile(requested.to_string()))?;
        let (id, name) = (profile.id, profile.name.clone());
        let root = &ctx.settings.backup_base_dir;
        check(self.sandbox(), root)?;
        if !root.is_dir() {
            return Err(ServiceError::BackupFolderMissing(root.clone()));
        }
        let report = self.run_backup_plan(
            &ctx,
            &[id],
            Trigger::Shortcut,
            BackupOptions::default(),
            sink,
        )?;
        Ok((name, report))
    }
}

/// What [`run_shortcut_backup`] did.
#[derive(Debug, Clone)]
pub struct ShortcutRun {
    pub view: ShortcutBackupView,
    /// The running SaveState received the result.
    pub delivered: bool,
    /// Why the result could not be sent, when an instance runs.
    pub send_error: Option<String>,
}

impl ShortcutRun {
    /// 0 = backed up, 1 = not (3.x `sys.exit(0 if backup_success else 1)`).
    pub fn exit_code(&self) -> i32 {
        i32::from(!self.view.ok)
    }
}

/// The whole `--backup` start: back up with `service` (or report why it
/// could not open), then send the result to the running SaveState of
/// `config_dir`'s configuration.
pub fn run_shortcut_backup(
    service: Result<AppService, ErrorView>,
    config_dir: Option<&Path>,
    requested: &str,
) -> ShortcutRun {
    let mut view = ShortcutBackupView {
        requested: requested.to_owned(),
        profile: None,
        ok: false,
        error: None,
        report: None,
    };
    match service.and_then(|service| {
        service
            .shortcut_backup(requested, &crate::events::NoEvents)
            .map_err(|error| error.view())
    }) {
        Ok((profile, report)) => {
            view.ok = !report.results.is_empty()
                && !report.cancelled
                && report.count(OutcomeStatus::Done) == report.results.len();
            view.profile = Some(profile);
            view.report = Some(report);
        }
        Err(error) => view.error = Some(error),
    }
    let name = instance_name(config_dir);
    let (delivered, send_error) = match send(
        &name,
        &outgoing_line(&Outgoing::BackupFinished { result: &view }),
    ) {
        Ok(delivered) => (delivered, None),
        Err(error) => (false, Some(error.to_string())),
    };
    ShortcutRun {
        view,
        delivered,
        send_error,
    }
}

/// English lines for the console or the log.
pub fn shortcut_summary(view: &ShortcutBackupView) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(error) = &view.error {
        lines.push(format!(
            "Backup of {:?} not run: {} [{}]",
            view.requested, error.message, error.code
        ));
        lines.extend(error.details.iter().map(|detail| format!("    {detail}")));
        return lines;
    }
    let Some(report) = &view.report else {
        return lines;
    };
    for outcome in &report.results {
        match outcome.status {
            OutcomeStatus::Done => lines.push(format!(
                "OK {}: {}{}",
                outcome.profile,
                outcome.archive.as_deref().unwrap_or(""),
                match (outcome.kept, outcome.max_backups) {
                    (Some(kept), Some(max)) => format!(" ({kept} of {max} backups kept)"),
                    _ => String::new(),
                }
            )),
            OutcomeStatus::Failed | OutcomeStatus::Skipped => {
                let word = if outcome.status == OutcomeStatus::Failed {
                    "FAILED"
                } else {
                    "SKIPPED"
                };
                lines.push(format!(
                    "{word} {}: {} [{}]",
                    outcome.profile,
                    outcome.message.as_deref().unwrap_or(""),
                    outcome.code.unwrap_or("")
                ));
                lines.extend(outcome.details.iter().map(|detail| format!("    {detail}")));
            }
        }
    }
    if report.cancelled {
        lines.push("Cancelled.".to_owned());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> LaunchArgs {
        launch_args(args.iter().map(OsString::from))
    }

    #[test]
    fn launch_arguments_as_3x() {
        assert_eq!(
            parse(&["--backup", "Hollow Knight"]),
            LaunchArgs {
                backup: Some("Hollow Knight".into()),
                minimized: false
            }
        );
        assert_eq!(
            parse(&["--backup=Celeste"]).backup.as_deref(),
            Some("Celeste")
        );
        assert!(parse(&["--minimized"]).minimized);
        assert_eq!(
            parse(&["--config-dir", "x", "--other"]),
            LaunchArgs::default()
        );
        assert_eq!(
            parse(&["--backup", "A", "--backup", "B"]).backup.as_deref(),
            Some("B")
        );
    }

    #[test]
    fn messages_round_trip() {
        let args = vec!["--config-dir".to_owned(), "box".to_owned()];
        let line = outgoing_line(&Outgoing::Activate { args: &args });
        let message = InstanceMessage::parse(&line).expect("parsed");
        assert_eq!(message, InstanceMessage::Activate { args });
        assert!(message.shows_window());
        assert!(!line.contains('\n'));
        assert_eq!(InstanceMessage::parse(r#"{"kind":"future"}"#), None);
        assert_eq!(InstanceMessage::parse("not json"), None);
    }

    #[test]
    fn differs_from_3x_minimized_second_start_keeps_the_window_hidden() {
        // 3.x sent `show` for every second start.
        let message = InstanceMessage::Activate {
            args: vec!["--minimized".to_owned()],
        };
        assert!(!message.shows_window());
    }

    #[test]
    fn backup_result_is_one_line_with_line_breaks_inside() {
        let view = ShortcutBackupView {
            requested: "Two\nLines".to_owned(),
            profile: None,
            ok: false,
            error: None,
            report: None,
        };
        let line = outgoing_line(&Outgoing::BackupFinished { result: &view });
        assert!(!line.contains('\n'));
        let Some(InstanceMessage::BackupFinished(value)) = InstanceMessage::parse(&line) else {
            panic!("backup message");
        };
        assert_eq!(value["requested"], "Two\nLines");
        assert!(!InstanceMessage::BackupFinished(value).shows_window());
    }
}
