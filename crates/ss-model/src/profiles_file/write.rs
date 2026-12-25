//! Writes the profile file in the 4.0 layout (v2): known fields first, then
//! the unknown ones in their original order.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{PROFILES_FORMAT_VERSION, WriteInfo};
use crate::ModelError;
use crate::json::to_pretty_json;
use crate::profile::{
    AutoBackup, EmulatorSave, GroupSettings, Overrides, Profile, ProfileKind, ProfileSet,
    SaveSource,
};
use crate::settings::{CompressionMode, SizeLimit};

/// Writes the profile file in the 4.0 layout (v2).
///
/// # Errors
/// Two profiles (or a profile and an unreadable entry) have the same name.
pub fn write_profiles(set: &ProfileSet, info: &WriteInfo<'_>) -> Result<String, ModelError> {
    let mut metadata = Map::new();
    metadata.insert("version".into(), PROFILES_FORMAT_VERSION.into());
    metadata.insert("saved_at".into(), info.saved_at.into());
    metadata.insert("app".into(), info.app.into());
    metadata.extend(set.metadata_extra.clone());

    let mut profiles = Map::new();
    let entries = set
        .profiles
        .iter()
        .map(|profile| (profile.name.clone(), profile_to_json(profile)))
        .chain(
            set.unreadable
                .iter()
                .map(|entry| (entry.name.clone(), entry.raw.clone())),
        );
    for (name, value) in entries {
        if profiles.contains_key(&name) {
            return Err(ModelError::DuplicateName(name));
        }
        profiles.insert(name, value);
    }

    let mut root = Map::new();
    root.insert("__metadata__".into(), Value::Object(metadata));
    root.insert("profiles".into(), Value::Object(profiles));
    root.extend(set.top_level_extra.clone());
    to_pretty_json(&Value::Object(root))
}

fn profile_to_json(profile: &Profile) -> Value {
    let mut object = Map::new();
    object.insert("profile_id".into(), profile.id.to_string().into());
    match &profile.kind {
        ProfileKind::Group(group) => {
            object.insert("type".into(), "group".into());
            let members: Vec<Value> = group
                .members
                .iter()
                .map(|id| id.to_string().into())
                .collect();
            object.insert("members".into(), members.into());
            object.insert("settings".into(), group_settings_to_json(&group.settings));
        }
        ProfileKind::Saves(saves) => {
            object.insert(
                "backup_folder_name".into(),
                saves.backup_folder.as_str().into(),
            );
            source_to_json(&saves.source, &mut object);
            if !saves.overrides.is_empty() {
                object.insert(
                    "use_profile_overrides".into(),
                    saves.overrides.enabled.into(),
                );
                object.insert("overrides".into(), overrides_to_json(&saves.overrides));
            }
            if let Some(auto) = &saves.auto_backup {
                object.insert("auto_backup".into(), auto_backup_to_json(auto));
            }
        }
    }
    object.extend(profile.extra.clone());
    Value::Object(object)
}

fn source_to_json(source: &SaveSource, object: &mut Map<String, Value>) {
    match source {
        SaveSource::Files { paths } => {
            object.insert("paths".into(), paths_json(paths));
        }
        SaveSource::Emulator(save) => match save {
            EmulatorSave::Plain { emulator, paths } => {
                object.insert("emulator".into(), emulator.as_str().into());
                object.insert("paths".into(), paths_json(paths));
            }
            EmulatorSave::Pcsx2Memcard { card, save_dir } => {
                object.insert("emulator".into(), "PCSX2".into());
                object.insert("paths".into(), paths_json([card]));
                object.insert("save_dir".into(), save_dir.as_str().into());
            }
            EmulatorSave::YmirBup {
                backup_ram,
                save_id,
            } => {
                object.insert("emulator".into(), "Ymir".into());
                object.insert("paths".into(), paths_json([backup_ram]));
                object.insert("saturn_save_id".into(), save_id.as_str().into());
            }
            EmulatorSave::XemuTitle { hdd, title_id } => {
                object.insert("emulator".into(), "xemu".into());
                object.insert("paths".into(), paths_json([hdd]));
                object.insert("hdd_path".into(), path_text(hdd));
                object.insert("title_id".into(), title_id.as_str().into());
            }
        },
    }
}

fn overrides_to_json(overrides: &Overrides) -> Value {
    let mut object = Map::new();
    if let Some(n) = overrides.max_backups {
        object.insert("max_backups".into(), n.into());
    }
    if let Some(mode) = overrides.compression {
        object.insert("compression_mode".into(), mode.as_str().into());
    }
    if let Some(limit) = overrides.max_source_size {
        object.insert("max_source_size_mb".into(), limit.to_3x().into());
    }
    if let Some(flag) = overrides.check_free_space {
        object.insert("check_free_space_enabled".into(), flag.into());
    }
    object.extend(overrides.extra.clone());
    Value::Object(object)
}

fn group_settings_to_json(settings: &GroupSettings) -> Value {
    let mut object = Map::new();
    object.insert("enabled".into(), settings.enabled.into());
    object.insert("max_backups".into(), settings.max_backups.into());
    object.insert(
        "compression_mode".into(),
        settings.compression.map(CompressionMode::as_str).into(),
    );
    object.insert(
        "max_source_size_mb".into(),
        settings.max_source_size.map(SizeLimit::to_3x).into(),
    );
    object.extend(settings.extra.clone());
    Value::Object(object)
}

fn auto_backup_to_json(auto: &AutoBackup) -> Value {
    let mut object = Map::new();
    object.insert("enabled".into(), auto.enabled.into());
    object.insert("mode".into(), auto.mode.as_str().into());
    object.insert("interval_minutes".into(), auto.interval_minutes.into());
    object.insert("process_names".into(), auto.process_names.clone().into());
    object.insert("sync_online".into(), auto.sync_online.into());
    object.extend(auto.extra.clone());
    Value::Object(object)
}

/// Paths in the profile file are text. Paths read from JSON are always valid
/// UTF-8, so nothing is lost here.
fn paths_json<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Value {
    paths.into_iter().map(|path| path_text(path)).collect()
}

fn path_text(path: &Path) -> Value {
    path.to_string_lossy().into_owned().into()
}
