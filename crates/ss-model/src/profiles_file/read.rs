//! Reads one entry of the profile file into a [`Pending`] profile. Group
//! members are only collected here; `groups.rs` resolves them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{ProfileIssue, ProfilesFormat};
use crate::ids::{EmulatorKey, FolderName, ProfileId, TitleId};
use crate::json::{non_empty_str, python_int, strict_int, truthy, unknown_fields};
use crate::profile::{
    AutoBackup, AutoBackupMode, DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES, EmulatorSave, Group,
    GroupSettings, Overrides, Profile, ProfileKind, SaveProfile, SaveSource, UnreadableReason,
};
use crate::settings::{CompressionMode, SizeLimit};

/// A profile read from the file whose group members are not resolved yet.
pub(super) struct Pending {
    pub(super) profile: Profile,
    /// Saves profile: the 3.x `member_of_group` value.
    pub(super) member_of_group: Option<String>,
    /// Group: members as written in the file.
    pub(super) member_refs: Vec<MemberRef>,
}

pub(super) enum MemberRef {
    /// 3.x: member names (`profiles` list).
    Name(String),
    /// 4.0: member ids (`members` list).
    Id(String),
}

pub(super) struct Reader {
    pub(super) format: ProfilesFormat,
    pub(super) used_ids: HashSet<ProfileId>,
    /// Valid `profile_id`s stored anywhere in the file. A made id never takes
    /// one, so a later profile keeps its stored id.
    pub(super) stored_ids: HashSet<ProfileId>,
    pub(super) issues: Vec<ProfileIssue>,
}

impl Reader {
    pub(super) fn read_entry(
        &mut self,
        name: &str,
        value: &Value,
    ) -> Result<Pending, UnreadableReason> {
        match value {
            // Oldest 3.x format (also written by the 3.x Steam dialog): name -> path.
            Value::String(path) => {
                if !is_usable_path(path) {
                    return Err(UnreadableReason::NoSavePaths);
                }
                let backup_folder = self.folder_for(name, &Map::new());
                Ok(Pending {
                    profile: Profile {
                        id: self.id_for(name, &Map::new()),
                        name: name.to_owned(),
                        kind: ProfileKind::Saves(SaveProfile {
                            backup_folder,
                            source: SaveSource::Files {
                                paths: vec![PathBuf::from(path)],
                            },
                            overrides: Overrides::default(),
                            auto_backup: None,
                        }),
                        extra: Map::new(),
                    },
                    member_of_group: None,
                    member_refs: Vec::new(),
                })
            }
            Value::Object(object)
                if object.get("type").and_then(Value::as_str) == Some("group") =>
            {
                self.read_group(name, object)
            }
            Value::Object(object) => self.read_saves(name, object),
            _ => Err(UnreadableReason::NotAnObject),
        }
    }

    fn read_group(
        &mut self,
        name: &str,
        object: &Map<String, Value>,
    ) -> Result<Pending, UnreadableReason> {
        let mut consumed = vec!["profile_id", "type"];
        let member_refs: Vec<MemberRef> =
            if let Some(ids) = object.get("members").and_then(Value::as_array) {
                consumed.push("members");
                ids.iter().map(|v| MemberRef::Id(value_text(v))).collect()
            } else if let Some(names) = object.get("profiles").and_then(Value::as_array) {
                consumed.push("profiles");
                names
                    .iter()
                    .map(|v| MemberRef::Name(value_text(v)))
                    .collect()
            } else {
                return Err(UnreadableReason::GroupWithoutMemberList);
            };

        let mut settings = GroupSettings::default();
        if let Some(Value::Object(raw)) = object.get("settings") {
            consumed.push("settings");
            settings = GroupSettings {
                enabled: truthy(raw.get("enabled")),
                max_backups: self.optional_max_backups(name, raw, "settings.max_backups"),
                compression: self.optional_compression(name, raw, "settings.compression_mode"),
                max_source_size: self.optional_size(name, raw, "settings.max_source_size_mb"),
                extra: unknown_fields(
                    raw,
                    &[
                        "enabled",
                        "max_backups",
                        "compression_mode",
                        "max_source_size_mb",
                    ],
                ),
            };
        }

        Ok(Pending {
            profile: Profile {
                id: self.id_for(name, object),
                name: name.to_owned(),
                kind: ProfileKind::Group(Group {
                    members: Vec::new(),
                    settings,
                }),
                extra: unknown_fields(object, &consumed),
            },
            member_of_group: None,
            member_refs,
        })
    }

    fn read_saves(
        &mut self,
        name: &str,
        object: &Map<String, Value>,
    ) -> Result<Pending, UnreadableReason> {
        let mut consumed = vec![
            "profile_id",
            "path",
            "paths",
            "backup_folder_name",
            "member_of_group",
            "use_profile_overrides",
        ];
        let (paths, from_list) = self.read_paths(name, object)?;
        let source = self.read_source(name, object, paths, from_list, &mut consumed)?;

        let mut overrides = Overrides {
            enabled: truthy(object.get("use_profile_overrides")),
            ..Overrides::default()
        };
        if let Some(Value::Object(raw)) = object.get("overrides") {
            consumed.push("overrides");
            overrides = self.read_overrides(name, overrides.enabled, raw);
        }
        let auto_backup = match object.get("auto_backup") {
            Some(Value::Object(raw)) => {
                consumed.push("auto_backup");
                Some(self.read_auto_backup(name, raw))
            }
            // Not an object: 3.x ignores it. It stays in `extra`, unchanged.
            _ => None,
        };

        Ok(Pending {
            profile: Profile {
                id: self.id_for(name, object),
                name: name.to_owned(),
                kind: ProfileKind::Saves(SaveProfile {
                    backup_folder: self.folder_for(name, object),
                    source,
                    overrides,
                    auto_backup,
                }),
                extra: unknown_fields(object, &consumed),
            },
            member_of_group: non_empty_str(object.get("member_of_group")).map(str::to_owned),
            member_refs: Vec::new(),
        })
    }

    /// The save paths: usable entries of `paths`, otherwise the `path` string.
    /// Returns the paths and whether they came from the `paths` list.
    fn read_paths(
        &mut self,
        name: &str,
        object: &Map<String, Value>,
    ) -> Result<(Vec<PathBuf>, bool), UnreadableReason> {
        let list = object.get("paths").and_then(Value::as_array);
        let usable: Vec<PathBuf> = list
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|path| is_usable_path(path))
            .map(PathBuf::from)
            .collect();
        let from_list = !usable.is_empty();
        let paths = if from_list {
            usable
        } else {
            match object.get("path").and_then(Value::as_str) {
                Some(path) if is_usable_path(path) => vec![PathBuf::from(path)],
                // The whole entry is kept as it is: no need to list its bad paths.
                _ => return Err(UnreadableReason::NoSavePaths),
            }
        };
        let dropped = list.map_or(0, Vec::len) - if from_list { paths.len() } else { 0 };
        if dropped > 0 {
            self.issues.push(ProfileIssue::InvalidPathsDropped {
                profile: name.to_owned(),
                count: dropped,
            });
        }
        Ok((paths, from_list))
    }

    /// Chooses the save type from the `emulator` field, with the same rules
    /// 3.x uses when it decides how to back up (see `EmulatorSave`).
    fn read_source(
        &mut self,
        name: &str,
        object: &Map<String, Value>,
        paths: Vec<PathBuf>,
        from_list: bool,
        consumed: &mut Vec<&'static str>,
    ) -> Result<SaveSource, UnreadableReason> {
        let Some(emulator) = non_empty_str(object.get("emulator")) else {
            return Ok(SaveSource::Files { paths });
        };
        consumed.push("emulator");
        let lowered = emulator.trim().to_lowercase();

        // PCSX2: exact name, `save_dir` set, card = first entry of `paths`.
        if emulator == "PCSX2"
            && from_list
            && let Some(save_dir) = non_empty_str(object.get("save_dir"))
        {
            consumed.push("save_dir");
            let card = paths[0].clone();
            self.report_extra_paths(name, &paths, &card);
            return Ok(SaveSource::Emulator(EmulatorSave::Pcsx2Memcard {
                card,
                save_dir: save_dir.to_owned(),
            }));
        }

        // Ymir: `saturn_save_id` set and a backup RAM file among the paths.
        if lowered == "ymir"
            && let Some(save_id) = non_empty_str(object.get("saturn_save_id"))
            && let Some(backup_ram) = paths.iter().find(|p| is_saturn_backup_ram(p)).cloned()
        {
            consumed.push("saturn_save_id");
            self.report_extra_paths(name, &paths, &backup_ram);
            return Ok(SaveSource::Emulator(EmulatorSave::YmirBup {
                backup_ram,
                save_id: save_id.to_owned(),
            }));
        }

        // xemu: always the surgical handler, never a zip of the whole disk image.
        if lowered == "xemu" {
            let (key, raw_title) = match non_empty_str(object.get("title_id")) {
                Some(title) => ("title_id", Some(title)),
                None => ("id", non_empty_str(object.get("id"))),
            };
            let title_id = raw_title
                .and_then(TitleId::parse)
                .ok_or(UnreadableReason::InvalidXemuTitleId)?;
            consumed.extend(["title_id", key, "hdd_path"]);
            let hdd = non_empty_str(object.get("hdd_path"))
                .map(PathBuf::from)
                .or_else(|| {
                    paths
                        .iter()
                        .find(|p| p.to_string_lossy().to_lowercase().ends_with(".qcow2"))
                        .cloned()
                })
                .unwrap_or_else(|| paths[0].clone());
            self.report_extra_paths(name, &paths, &hdd);
            return Ok(SaveSource::Emulator(EmulatorSave::XemuTitle {
                hdd,
                title_id,
            }));
        }

        Ok(SaveSource::Emulator(EmulatorSave::Plain {
            emulator: EmulatorKey::new(emulator),
            paths,
        }))
    }

    fn report_extra_paths(&mut self, name: &str, paths: &[PathBuf], kept: &Path) {
        let others: Vec<String> = paths
            .iter()
            .filter(|path| *path != kept)
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if !others.is_empty() {
            self.issues.push(ProfileIssue::ExtraPathsIgnored {
                profile: name.to_owned(),
                paths: others,
            });
        }
    }

    fn read_overrides(&mut self, name: &str, enabled: bool, raw: &Map<String, Value>) -> Overrides {
        Overrides {
            enabled,
            max_backups: self.optional_max_backups(name, raw, "overrides.max_backups"),
            compression: self.optional_compression(name, raw, "overrides.compression_mode"),
            max_source_size: self.optional_size(name, raw, "overrides.max_source_size_mb"),
            // 3.x: bool(value) whenever the key exists.
            check_free_space: raw
                .get("check_free_space_enabled")
                .map(|value| truthy(Some(value))),
            extra: unknown_fields(
                raw,
                &[
                    "max_backups",
                    "compression_mode",
                    "max_source_size_mb",
                    "check_free_space_enabled",
                ],
            ),
        }
    }

    /// Same tolerance as `AutoBackupManager` in 3.x: unknown mode means
    /// "on game close", the interval is at least 1 minute (60 if unreadable),
    /// empty process names are dropped.
    fn read_auto_backup(&mut self, name: &str, raw: &Map<String, Value>) -> AutoBackup {
        let mode = match raw.get("mode") {
            None => AutoBackupMode::ProcessClose,
            Some(value) => value
                .as_str()
                .and_then(AutoBackupMode::parse)
                .unwrap_or_else(|| {
                    self.invalid(name, "auto_backup.mode");
                    AutoBackupMode::ProcessClose
                }),
        };
        let interval_minutes = match raw.get("interval_minutes").map(|v| python_int(Some(v))) {
            None => DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES,
            Some(Some(minutes)) => u32::try_from(minutes.max(1)).unwrap_or(u32::MAX),
            Some(None) => {
                self.invalid(name, "auto_backup.interval_minutes");
                DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES
            }
        };
        let process_names = match raw.get("process_names") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(names)) => names
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
            Some(_) => {
                self.invalid(name, "auto_backup.process_names");
                Vec::new()
            }
        };
        AutoBackup {
            enabled: truthy(raw.get("enabled")),
            mode,
            interval_minutes,
            process_names,
            sync_online: truthy(raw.get("sync_online")),
            extra: unknown_fields(
                raw,
                &[
                    "enabled",
                    "mode",
                    "interval_minutes",
                    "process_names",
                    "sync_online",
                ],
            ),
        }
    }

    fn optional_max_backups(
        &mut self,
        name: &str,
        raw: &Map<String, Value>,
        field: &'static str,
    ) -> Option<u32> {
        let value = raw.get(field_key(field)).filter(|v| !v.is_null())?;
        let parsed = strict_int(Some(value))
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n >= 1);
        if parsed.is_none() {
            self.invalid(name, field);
        }
        parsed
    }

    fn optional_compression(
        &mut self,
        name: &str,
        raw: &Map<String, Value>,
        field: &'static str,
    ) -> Option<CompressionMode> {
        let value = raw.get(field_key(field)).filter(|v| !v.is_null())?;
        let parsed = value.as_str().and_then(CompressionMode::parse);
        if parsed.is_none() {
            self.invalid(name, field);
        }
        parsed
    }

    fn optional_size(
        &mut self,
        name: &str,
        raw: &Map<String, Value>,
        field: &'static str,
    ) -> Option<SizeLimit> {
        let value = raw.get(field_key(field)).filter(|v| !v.is_null())?;
        let parsed = strict_int(Some(value)).and_then(SizeLimit::from_3x);
        if parsed.is_none() {
            self.invalid(name, field);
        }
        parsed
    }

    fn invalid(&mut self, name: &str, field: &'static str) {
        self.issues.push(ProfileIssue::InvalidValueIgnored {
            profile: name.to_owned(),
            field,
        });
    }

    /// The stored `profile_id` if valid and not used yet, otherwise one made
    /// from the name ([`ProfileId::from_name`]): never random, so reading the
    /// same file twice gives the same ids.
    fn id_for(&mut self, name: &str, object: &Map<String, Value>) -> ProfileId {
        let stored = object
            .get("profile_id")
            .and_then(Value::as_str)
            .and_then(ProfileId::parse)
            .filter(|id| !self.used_ids.contains(id));
        let id = stored.unwrap_or_else(|| {
            if self.format == ProfilesFormat::V2 {
                self.issues.push(ProfileIssue::NewProfileId {
                    profile: name.to_owned(),
                });
            }
            (0..=u32::MAX)
                .map(|attempt| ProfileId::from_name(name, attempt))
                .find(|id| !self.used_ids.contains(id) && !self.stored_ids.contains(id))
                .expect("u32 attempts cannot all be taken")
        });
        self.used_ids.insert(id);
        id
    }

    /// The stored `backup_folder_name`, or the 3.x name-based one if missing.
    fn folder_for(&mut self, name: &str, object: &Map<String, Value>) -> FolderName {
        let Some(stored) = non_empty_str(object.get("backup_folder_name")) else {
            let folder = FolderName::from_profile_name(name);
            self.issues.push(ProfileIssue::BackupFolderAssigned {
                profile: name.to_owned(),
                folder: folder.as_str().to_owned(),
            });
            return folder;
        };
        FolderName::from_stored(stored).unwrap_or_else(|| {
            let used = FolderName::from_profile_name(stored);
            self.issues.push(ProfileIssue::UnsafeBackupFolder {
                profile: name.to_owned(),
                stored: stored.to_owned(),
                used: used.as_str().to_owned(),
            });
            used
        })
    }
}

/// `"overrides.max_backups"` -> `"max_backups"`.
fn field_key(field: &'static str) -> &'static str {
    field.rsplit('.').next().unwrap_or(field)
}

/// Text of a JSON value used as a member reference.
fn value_text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// A path that can be backed up: not empty and not just a drive or root
/// (`C:`, `C:\`, `/`). Unlike 3.x, a trailing separator is fine.
fn is_usable_path(path: &str) -> bool {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let is_drive = trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':';
    !trimmed.is_empty() && !is_drive
}

/// Saturn backup RAM files: the names 3.x recognized (`bup-int.bin`,
/// `bup-ext*`), plus the other images 4.0 makes Ymir profiles of: the
/// per-game ones of Ymir (`bup-int-<game>.bin`) and any `.bin` / `.sav`
/// image (a name chosen in Ymir's settings). A folder (what 3.x profiles
/// made by the 3.x Ymir finder hold) is not one: those stay plain files.
fn is_saturn_backup_ram(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let file_name = text
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&text)
        .to_lowercase();
    let extension = file_name.rsplit_once('.').map(|(_, extension)| extension);
    file_name.starts_with("bup-int")
        || file_name.starts_with("bup-ext")
        || matches!(extension, Some("bin" | "sav"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_paths() {
        assert!(is_usable_path("C:\\Games\\Saves"));
        assert!(is_usable_path("C:\\Games\\Saves\\"));
        assert!(is_usable_path("/home/player/save.dat"));
        assert!(!is_usable_path(""));
        assert!(!is_usable_path("C:"));
        assert!(!is_usable_path("C:\\"));
        assert!(!is_usable_path("/"));
        assert!(!is_usable_path("\\\\"));
    }

    #[test]
    fn saturn_backup_ram_names() {
        assert!(is_saturn_backup_ram(&PathBuf::from(
            "C:\\Ymir\\backup\\BUP-INT.BIN"
        )));
        assert!(is_saturn_backup_ram(&PathBuf::from(
            "/ymir/bup-ext-32M.bin"
        )));
        assert!(is_saturn_backup_ram(&PathBuf::from(
            "C:\\Ymir\\backup\\games\\bup-int-Grandia [T-4507G].bin"
        )));
        assert!(is_saturn_backup_ram(&PathBuf::from("/saturn/mine.sav")));
        assert!(!is_saturn_backup_ram(&PathBuf::from("C:\\Ymir\\backup")));
        assert!(!is_saturn_backup_ram(&PathBuf::from("C:\\Ymir\\state")));
    }

    #[test]
    fn field_keys() {
        assert_eq!(field_key("overrides.max_backups"), "max_backups");
        assert_eq!(field_key("plain"), "plain");
    }
}
