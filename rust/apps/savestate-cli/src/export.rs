//! `export-json`: what 4.0 read from the configuration, as JSON. The
//! `settings` and `profiles` parts use the names and shape of the 3.x
//! export (`cargo xtask parity-export`), so the two can be compared on the
//! same files.

use serde_json::{Map, Value, json};
use ss_engine::SaveHandler;
use ss_model::{EmulatorSave, Profile, ProfileSet, SaveSource, Settings, effective_settings};
use ss_store::{ConfigStore, LocationKind, LockedBackups, read_locked_backups};

pub fn run(store: &ConfigStore) {
    let text = serde_json::to_string_pretty(&export(store)).unwrap_or_default();
    println!("{text}");
}

pub fn export(store: &ConfigStore) -> Value {
    let settings = store.settings();
    let profiles = store.profiles();
    let location = store.location();
    let kind = match &location.kind {
        LocationKind::Explicit => "explicit",
        LocationKind::Portable { .. } => "portable",
        LocationKind::LegacyPortable => "legacy-portable",
        LocationKind::AppData => "app-data",
    };
    let locked = match read_locked_backups(&location.dir) {
        LockedBackups::Known(map) => Value::Object(
            map.into_iter()
                .map(|(name, path)| (name, Value::from(path.to_string_lossy().into_owned())))
                .collect(),
        ),
        LockedBackups::Unreadable(reason) => json!({ "unreadable": reason }),
    };
    json!({
        "app": ss_archive::APP_NAME,
        "config": {
            "dir": location.dir.to_string_lossy(),
            "kind": kind,
            "notes": location.notes.iter().map(|note| format!("{note:?}")).collect::<Vec<_>>(),
            "settings_file": format!("{:?}", store.settings_status()),
            "profiles_file": format!("{:?}", store.profiles_status()),
        },
        "settings": {
            "first_launch": store.is_first_launch(),
            "backup_base_dir": settings.backup_base_dir.to_string_lossy(),
            "max_backups": settings.max_backups,
            "max_source_size_mb": settings.max_source_size.to_3x(),
            "compression_mode": settings.compression.as_str(),
            "check_free_space_enabled": settings.check_free_space,
            "portable_config_only": settings.portable_config_only,
            "mirror_rotation_keep": settings.mirror_rotation_keep,
        },
        "profiles": export_profiles(profiles, settings),
        "unreadable_profiles": profiles.unreadable.iter().map(|entry| json!({
            "name": entry.name,
            "reason": format!("{:?}", entry.reason),
        })).collect::<Vec<_>>(),
        "issues": store.profile_issues().iter().map(|issue| format!("{issue:?}")).collect::<Vec<_>>(),
        "locked_backups": locked,
    })
}

fn export_profiles(set: &ProfileSet, global: &Settings) -> Value {
    let visible: Vec<&str> = set.visible().map(|profile| profile.name.as_str()).collect();
    let mut exported = Map::new();
    for profile in &set.profiles {
        let mut entry = Map::new();
        entry.insert("is_group".into(), profile.as_group().is_some().into());
        entry.insert(
            "visible".into(),
            visible.contains(&profile.name.as_str()).into(),
        );
        if profile.as_group().is_some() {
            let members: Vec<Value> = set
                .members_of(profile)
                .iter()
                .map(|member| member.name.as_str().into())
                .collect();
            entry.insert("group_members".into(), members.into());
        } else {
            saves_fields(set, global, profile, &mut entry);
        }
        exported.insert(profile.name.clone(), Value::Object(entry));
    }
    Value::Object(exported)
}

fn saves_fields(
    set: &ProfileSet,
    global: &Settings,
    profile: &Profile,
    entry: &mut Map<String, Value>,
) {
    let Some(saves) = profile.as_saves() else {
        return;
    };
    entry.insert(
        "is_xemu".into(),
        matches!(
            saves.source,
            SaveSource::Emulator(EmulatorSave::XemuTitle { .. })
        )
        .into(),
    );
    entry.insert(
        "backup_folder_name".into(),
        saves.backup_folder.as_str().into(),
    );
    let paths: Vec<Value> = saves
        .source
        .paths()
        .iter()
        .map(|path| path.to_string_lossy().into_owned().into())
        .collect();
    entry.insert("paths".into(), paths.into());
    let handler = match SaveHandler::for_profile(saves) {
        Ok(SaveHandler::Generic { .. }) => "generic",
        Ok(SaveHandler::Pcsx2Memcard { .. }) => "pcsx2-memcard",
        Ok(SaveHandler::XemuTitle { .. }) => "xemu-title",
        Ok(SaveHandler::YmirBup { .. }) => "ymir-bup",
        Err(missing) => missing.as_str(),
    };
    entry.insert("handler".into(), handler.into());
    let effective = effective_settings(set, profile, global);
    entry.insert(
        "effective".into(),
        json!({
            "max_backups": effective.max_backups,
            "max_source_size_mb": effective.max_source_size.to_3x(),
            "compression_mode": effective.compression.as_str(),
            "check_free_space_enabled": effective.check_free_space,
        }),
    );
}
