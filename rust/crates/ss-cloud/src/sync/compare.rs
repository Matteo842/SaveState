//! What a sync would find in one folder, in numbers: the words of the Cloud
//! panel ("Up to date", "To upload", "To download").
//!
//! The rules are those of [`plan`]: both directions are planned and
//! counted, nothing is moved. "Up to date" is a promise about somebody's
//! saves, so it is said only when nothing speaks against it.

use jiff::civil::DateTime;
use ss_archive::{is_backup_file_name, time_in_name};

use crate::names::is_safe_remote_name;
use crate::provider::RemoteFolder;
use crate::sync::plan::{
    Action, Direction, LocalFolder, SkipReason, SyncPolicy, plan, time_of_remote,
};

/// The two sides of one folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Comparison {
    /// What "Upload" would send, the copies of another size included.
    pub to_upload: usize,
    /// Backups of the cloud newer than the newest one here.
    pub to_download: usize,
    /// Same name on both sides, another size: which one is good is not
    /// known. An upload replaces the one in the cloud, a download the one
    /// here.
    pub different: usize,
    /// Not in the cloud, and an upload would go above "max cloud storage".
    pub no_room: usize,
    /// Not in the cloud, and the cloud limit keeps it out even if it is the
    /// newest one here: the cloud is full of newer ones.
    pub held: usize,
    /// Old ones that the cloud limit leaves only here, on purpose.
    pub left_out: usize,
    /// Only in the cloud, and not newer than what is here: usually deleted
    /// here by the limit of the profile. "Download" would bring them back,
    /// but nothing is missing.
    pub older_in_cloud: usize,
    /// Only in the cloud, and perhaps newer: no time is known, or this
    /// system cannot use the name.
    pub unsure: usize,
}

impl Comparison {
    /// Every backup that should be in the cloud is there, and the cloud has
    /// nothing newer. Any doubt is a no.
    pub fn is_up_to_date(&self) -> bool {
        self.to_upload == 0
            && self.to_download == 0
            && self.different == 0
            && self.no_room == 0
            && self.held == 0
            && self.unsure == 0
    }
}

/// Compares one folder with its copy in the cloud (`None` = not there).
/// `policy` has the limits of the cloud settings; its direction is ignored.
pub fn compare(
    local: &LocalFolder,
    remote: Option<&RemoteFolder>,
    policy: &SyncPolicy,
) -> Comparison {
    let mut out = Comparison::default();
    // Only the time in the name: the time of a file renamed by hand can be
    // the one of its download, and would hide newer backups of the cloud.
    let newest = local
        .backups
        .iter()
        .filter_map(|backup| time_in_name(&backup.name))
        .max();
    let there = remote.map_or(&[][..], std::slice::from_ref);
    let planned = |direction| {
        let policy = SyncPolicy {
            direction,
            ..policy.clone()
        };
        plan(std::slice::from_ref(local), there, &policy)
    };

    let upload = planned(Direction::Upload);
    out.to_upload = upload
        .actions
        .iter()
        .filter(|action| matches!(action, Action::Upload { .. }))
        .count();
    for skipped in &upload.skipped {
        match (skipped.reason, &skipped.file) {
            (SkipReason::StorageLimit, _) => out.no_room += 1,
            (SkipReason::RotatedAway, Some(file)) => {
                if newest.is_some() && time_in_name(file) == newest {
                    out.held += 1;
                } else {
                    out.left_out += 1;
                }
            }
            _ => {}
        }
    }

    let count_missing = |out: &mut Comparison, time: Option<DateTime>, usable: bool| {
        if newest.is_some() && time.is_some() && time <= newest {
            out.older_in_cloud += 1;
        } else if usable && (time.is_some() || newest.is_none()) {
            out.to_download += 1;
        } else {
            out.unsure += 1;
        }
    };
    for action in &planned(Direction::Download).actions {
        match action {
            Action::Download { replaces: true, .. } => out.different += 1,
            Action::Download { file, .. } => {
                count_missing(&mut out, time_of_remote(file, &policy.time_zone), true);
            }
            _ => {}
        }
    }
    // The plan never downloads these, but one could be newer.
    for file in remote.iter().flat_map(|folder| &folder.files) {
        if is_backup_file_name(&file.name) && !is_safe_remote_name(&file.name) {
            count_missing(&mut out, time_of_remote(file, &policy.time_zone), false);
        }
    }
    out
}

#[cfg(test)]
mod tests;
