//! The state of each folder against the cloud, for the list of the Cloud
//! panel. The last listing of the cloud stays in memory, so a new backup
//! here is compared at once, without another request to the server.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::PoisonError;

use jiff::tz::TimeZone;
use serde::Serialize;
use ss_cloud::sync::{Comparison, compare, local_folder};
use ss_cloud::{CloudSettings, RemoteFolder};
use ss_engine::AppContext;
use ss_log::count;
use ss_model::FolderName;

use crate::cloud::{CloudDirection, sync_policy};
use crate::cloud_panel::{CloudLocalRow, owner};
use crate::log_games::some_names;
use crate::service::AppService;

/// One folder, here and in the cloud (see [`Comparison`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudComparedRow {
    pub folder: String,
    /// Everything that should be in the cloud is there and nothing newer
    /// is. False also when something is not known.
    pub up_to_date: bool,
    pub to_upload: usize,
    pub to_download: usize,
    pub different: usize,
    pub no_room: usize,
    pub held: usize,
    pub left_out: usize,
    pub older_in_cloud: usize,
    pub unsure: usize,
}

impl CloudComparedRow {
    fn new(folder: &str, found: &Comparison) -> Self {
        Self {
            folder: folder.to_owned(),
            up_to_date: found.is_up_to_date(),
            to_upload: found.to_upload,
            to_download: found.to_download,
            different: found.different,
            no_room: found.no_room,
            held: found.held,
            left_out: found.left_out,
            older_in_cloud: found.older_in_cloud,
            unsure: found.unsure,
        }
    }
}

/// The last listing of the cloud.
#[derive(Debug, Default)]
pub(crate) struct KeptListing {
    /// Grows with each change of SaveState in the cloud: a listing asked
    /// before one and answered after it is already old.
    changes: u64,
    /// `None`: what is in the cloud now is not known.
    remote: Option<Vec<RemoteFolder>>,
    /// The last line in the log: the same one is not written twice.
    logged: String,
}

impl AppService {
    fn listing<T>(&self, work: impl FnOnce(&mut KeptListing) -> T) -> T {
        work(
            &mut self
                .cloud_listing
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// To pass to [`AppService::keep_listing`] after asking the server.
    pub(crate) fn listing_changes(&self) -> u64 {
        self.listing(|kept| kept.changes)
    }

    /// Keeps what the server answered; `changes` is from before the
    /// question.
    pub(crate) fn keep_listing(&self, changes: u64, remote: &[RemoteFolder]) {
        self.listing(|kept| {
            kept.remote = (kept.changes == changes).then(|| remote.to_vec());
        });
    }

    /// SaveState changed the cloud: `change` gives what is there now.
    pub(crate) fn listing_changed(
        &self,
        change: impl FnOnce(Option<Vec<RemoteFolder>>) -> Option<Vec<RemoteFolder>>,
    ) {
        self.listing(|kept| {
            kept.changes += 1;
            kept.remote = change(kept.remote.take());
        });
    }

    /// Compares every folder with the last listing of the cloud. `here`
    /// are the folders of this computer with the number of their backups.
    /// `None` when nothing is known of the cloud; a folder that cannot be
    /// compared has no row.
    pub(crate) fn compare_with_cloud(
        &self,
        ctx: &AppContext,
        here: &[CloudLocalRow],
    ) -> Option<Vec<CloudComparedRow>> {
        let remote = self.listing(|kept| kept.remote.clone())?;
        let settings = match self.read_cloud() {
            Ok(loaded) => loaded.settings,
            Err(error) => {
                tracing::warn!("Cloud: nothing compared, the limits cannot be read: {error}");
                return None;
            }
        };
        let (rows, unknown) = compare_folders(ctx, &settings, here, &remote);
        let line = compared_line(&rows, &unknown);
        let new = self.listing(|kept| {
            let new = kept.logged != line;
            kept.logged.clone_from(&line);
            new
        });
        if new {
            tracing::info!("{line}");
        } else {
            tracing::debug!("{line}");
        }
        Some(rows)
    }
}

/// The rows, and the folders that could not be compared.
fn compare_folders(
    ctx: &AppContext,
    settings: &CloudSettings,
    here: &[CloudLocalRow],
    remote: &[RemoteFolder],
) -> (Vec<CloudComparedRow>, Vec<String>) {
    let root: &Path = &ctx.settings.backup_base_dir;
    let time_zone = TimeZone::system();
    let policy = sync_policy(settings, CloudDirection::Upload, remote, time_zone.clone());
    let only_there = remote
        .iter()
        .map(|folder| folder.name.as_str())
        .filter(|name| !here.iter().any(|row| row.folder == *name))
        .map(|name| (name, 0));
    let names = here
        .iter()
        .map(|row| (row.folder.as_str(), row.backups))
        .chain(only_there);
    let mut rows = Vec::new();
    let mut unknown = Vec::new();
    for (name, backups) in names {
        let there = remote.iter().find(|folder| folder.name == name);
        if backups == 0 && there.is_none() {
            continue;
        }
        let local = FolderName::from_stored(name).and_then(|folder| {
            let profile = owner(&ctx.profiles, name).map(|profile| profile.name.as_str());
            local_folder(root, &folder, profile, &ctx.locked, &time_zone).ok()
        });
        match local {
            // Another number: a backup that cannot be read, or one that
            // came or went right now.
            Some(local) if local.backups.len() == backups => {
                rows.push(CloudComparedRow::new(
                    name,
                    &compare(&local, there, &policy),
                ));
            }
            _ => unknown.push(name.to_owned()),
        }
    }
    (rows, unknown)
}

/// `Cloud: 19 folders compared: 16 up to date; to upload: 2 (Alpha, Beta)`.
fn compared_line(rows: &[CloudComparedRow], unknown: &[String]) -> String {
    let mut line = format!(
        "Cloud: {} compared: {} up to date",
        count(rows.len() + unknown.len(), "folder"),
        rows.iter().filter(|row| row.up_to_date).count()
    );
    let mut add = |what: &str, names: Vec<&str>| {
        if !names.is_empty() {
            let number = names.len();
            let _ = write!(
                line,
                "; {what}: {number} ({})",
                some_names(names.into_iter())
            );
        }
    };
    let with = |test: fn(&CloudComparedRow) -> bool| {
        rows.iter()
            .filter(|row| test(row))
            .map(|row| row.folder.as_str())
            .collect::<Vec<_>>()
    };
    add("to upload", with(|row| row.to_upload > 0));
    add("to download", with(|row| row.to_download > 0));
    add("another size", with(|row| row.different > 0));
    add("no room in the cloud", with(|row| row.no_room > 0));
    add("kept out by the cloud limit", with(|row| row.held > 0));
    let mut doubts = with(|row| row.unsure > 0);
    doubts.extend(unknown.iter().map(String::as_str));
    add("not known", doubts);
    line
}
