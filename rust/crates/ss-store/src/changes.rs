//! What a save changed, for the log: one line for each value, old and new.
//! Made here, where both sides are known, so every action that changes the
//! settings or the profiles leaves its lines, whatever window it comes from.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use serde_json::{Map, Value};
use ss_model::{
    AutoBackup, CompressionMode, EmulatorSave, Group, Profile, ProfileId, ProfileKind, ProfileSet,
    SaveProfile, SaveSource, SizeLimit,
};

/// Longer values are cut: a line of the log stays readable.
const LONGEST_VALUE: usize = 300;
/// More changes than these in one save go to the details.
const LINES: usize = 100;

/// The values that differ between two JSON objects, as `key: old -> new`.
/// Objects inside are compared too (`smb.path`). Names of users and
/// anything that could be a secret are told without their value.
pub fn json_changes(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    compare("", before, after, &mut out);
    out
}

fn compare(
    prefix: &str,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    out: &mut Vec<String>,
) {
    let removed = before.keys().filter(|key| !after.contains_key(*key));
    for key in after.keys().chain(removed) {
        let (old, new) = (before.get(key), after.get(key));
        if old == new {
            continue;
        }
        let name = format!("{prefix}{key}");
        if let (Some(Value::Object(old)), Some(Value::Object(new))) = (old, new) {
            compare(&format!("{name}."), old, new, out);
        } else if is_private(key) {
            out.push(format!("{name}: changed"));
        } else {
            out.push(format!("{name}: {} -> {}", shown(old), shown(new)));
        }
    }
}

fn is_private(key: &str) -> bool {
    let key = key.to_lowercase();
    ["username", "password", "token", "secret", "credential"]
        .iter()
        .any(|word| key.contains(word) && !key.starts_with("use_"))
}

fn shown(value: Option<&Value>) -> String {
    let text = match value {
        None | Some(Value::Null) => return "none".to_owned(),
        Some(Value::Bool(on)) => return if *on { "yes" } else { "no" }.to_owned(),
        Some(Value::String(text)) if text.is_empty() => return "empty".to_owned(),
        Some(Value::String(text)) => text.clone(),
        // Paths inside read like all the others.
        Some(other) => other.to_string().replace(r"\\", r"\"),
    };
    match text.char_indices().nth(LONGEST_VALUE) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    }
}

/// The settings that changed, from the two texts of `settings.json`.
pub(crate) fn settings_changes(before: &str, after: &str) -> Vec<String> {
    let object = |text: &str| match serde_json::from_str(text) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    };
    json_changes(&object(before), &object(after))
        .into_iter()
        .map(|change| format!("Setting {change}"))
        .collect()
}

/// The profiles and groups added, removed and changed.
pub(crate) fn profile_changes(before: &ProfileSet, after: &ProfileSet) -> Vec<String> {
    let old: HashMap<ProfileId, &Profile> = before.profiles.iter().map(|p| (p.id, p)).collect();
    let new: HashMap<ProfileId, &Profile> = after.profiles.iter().map(|p| (p.id, p)).collect();
    let names = |ids: &[ProfileId]| {
        let names: Vec<&str> = ids
            .iter()
            .filter_map(|id| new.get(id).or_else(|| old.get(id)))
            .map(|profile| profile.name.as_str())
            .collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    let mut out = Vec::new();
    for profile in &before.profiles {
        if new.contains_key(&profile.id) {
            continue;
        }
        out.push(match &profile.kind {
            ProfileKind::Saves(saves) => format!(
                "Profile '{}' deleted; its saves in {} are not touched",
                profile.name,
                paths(&saves.source)
            ),
            ProfileKind::Group(group) => format!(
                "Group '{}' deleted; its profiles stay: {}",
                profile.name,
                names(&group.members)
            ),
        });
    }
    for profile in &after.profiles {
        let Some(old) = old.get(&profile.id) else {
            out.push(match &profile.kind {
                ProfileKind::Saves(saves) => created(profile, saves),
                ProfileKind::Group(group) => {
                    let members = names(&group.members);
                    format!("Group '{}' created with {members}", profile.name)
                }
            });
            continue;
        };
        if *old == profile {
            continue;
        }
        let kind = if profile.as_group().is_some() {
            "Group"
        } else {
            "Profile"
        };
        let start = format!("{kind} '{}' changed: ", old.name);
        let mut tell = |what: String| out.push(format!("{start}{what}"));
        if old.name != profile.name {
            tell(format!("name '{}' -> '{}'", old.name, profile.name));
        }
        match (&old.kind, &profile.kind) {
            (ProfileKind::Saves(old), ProfileKind::Saves(new)) => {
                saves_changes(old, new, &mut tell);
            }
            (ProfileKind::Group(old), ProfileKind::Group(new)) => {
                if old.members != new.members {
                    let (old, new) = (names(&old.members), names(&new.members));
                    tell(format!("profiles {old} -> {new}"));
                }
                group_changes(old, new, &mut tell);
            }
            _ => tell("it is of another kind now".to_owned()),
        }
        for change in json_changes(&old.extra, &profile.extra) {
            tell(change);
        }
    }
    out
}

fn created(profile: &Profile, saves: &SaveProfile) -> String {
    let mut text = format!(
        "Profile '{}' created: saves in {}; backups in the folder '{}'",
        profile.name,
        paths(&saves.source),
        saves.backup_folder.as_str()
    );
    for (key, what) in [
        ("game_install_dir", "game folder"),
        ("game_executable", "game program"),
        ("emulator_executable", "emulator"),
    ] {
        if let Some(value) = profile.extra.get(key).and_then(Value::as_str) {
            let _ = write!(text, "; {what} {value}");
        }
    }
    text
}

fn paths(source: &SaveSource) -> String {
    let all: Vec<String> = source
        .paths()
        .into_iter()
        .map(|path: &PathBuf| path.display().to_string())
        .collect();
    let paths = if all.is_empty() {
        "no folder".to_owned()
    } else {
        all.join(" + ")
    };
    match source {
        SaveSource::Emulator(EmulatorSave::Pcsx2Memcard { save_dir, .. }) => {
            format!("{paths} (save {save_dir})")
        }
        SaveSource::Emulator(EmulatorSave::YmirBup { save_id, .. }) => {
            format!("{paths} (save {save_id})")
        }
        SaveSource::Emulator(EmulatorSave::XemuTitle { title_id, .. }) => {
            format!("{paths} (title {title_id:?})")
        }
        SaveSource::Files { .. } | SaveSource::Emulator(EmulatorSave::Plain { .. }) => paths,
    }
}

fn yes(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

fn limit(size: Option<SizeLimit>) -> String {
    match size {
        None => "none".to_owned(),
        Some(SizeLimit::Unlimited) => "no limit".to_owned(),
        Some(SizeLimit::Megabytes(mb)) => format!("{mb} MB"),
    }
}

fn number(value: Option<u32>) -> String {
    value.map_or_else(|| "none".to_owned(), |n| n.to_string())
}

fn compression(value: Option<CompressionMode>) -> &'static str {
    value.map_or("none", CompressionMode::as_str)
}

/// Tells `what old -> new` when they differ.
fn tell_if(tell: &mut dyn FnMut(String), what: &str, old: &str, new: &str) {
    if old != new {
        tell(format!("{what} {old} -> {new}"));
    }
}

fn saves_changes(old: &SaveProfile, new: &SaveProfile, tell: &mut dyn FnMut(String)) {
    tell_if(tell, "saves", &paths(&old.source), &paths(&new.source));
    let (a, b) = (old.backup_folder.as_str(), new.backup_folder.as_str());
    tell_if(tell, "backup folder", a, b);
    let (a, b) = (&old.overrides, &new.overrides);
    tell_if(tell, "its own settings", yes(a.enabled), yes(b.enabled));
    let (x, y) = (number(a.max_backups), number(b.max_backups));
    tell_if(tell, "backups kept", &x, &y);
    let (x, y) = (limit(a.max_source_size), limit(b.max_source_size));
    tell_if(tell, "size limit", &x, &y);
    let (x, y) = (compression(a.compression), compression(b.compression));
    tell_if(tell, "compression", x, y);
    let space = |value: Option<bool>| value.map_or("none", yes);
    let (x, y) = (space(a.check_free_space), space(b.check_free_space));
    tell_if(tell, "free space check", x, y);
    let (x, y) = (
        auto(old.auto_backup.as_ref()),
        auto(new.auto_backup.as_ref()),
    );
    tell_if(tell, "automatic backup", &x, &y);
}

fn group_changes(old: &Group, new: &Group, tell: &mut dyn FnMut(String)) {
    let (a, b) = (&old.settings, &new.settings);
    tell_if(tell, "its own settings", yes(a.enabled), yes(b.enabled));
    let (x, y) = (number(a.max_backups), number(b.max_backups));
    tell_if(tell, "backups kept", &x, &y);
    let (x, y) = (limit(a.max_source_size), limit(b.max_source_size));
    tell_if(tell, "size limit", &x, &y);
    let (x, y) = (compression(a.compression), compression(b.compression));
    tell_if(tell, "compression", x, y);
}

fn auto(auto: Option<&AutoBackup>) -> String {
    match auto {
        None => "off".to_owned(),
        Some(auto) => format!(
            "{} ({}, every {} min, programs: {}, sent to the cloud: {})",
            if auto.enabled { "on" } else { "off" },
            auto.mode.as_str(),
            auto.interval_minutes,
            auto.process_names.join(", "),
            yes(auto.sync_online)
        ),
    }
}

/// Writes the lines; a save that changes a whole list (an imported
/// configuration) leaves the rest to the details.
pub(crate) fn log(lines: &[String]) {
    for line in lines.iter().take(LINES) {
        tracing::info!("{line}");
    }
    for line in lines.iter().skip(LINES) {
        tracing::debug!("{line}");
    }
    if lines.len() > LINES {
        tracing::info!("... and {} more changes", lines.len() - LINES);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ss_model::{FolderName, GroupSettings, Overrides};

    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(object) => object,
            _ => Map::new(),
        }
    }

    fn game(name: &str, path: &str) -> Profile {
        Profile {
            id: ProfileId::from_name(name, 0),
            name: name.to_owned(),
            kind: ProfileKind::Saves(SaveProfile {
                backup_folder: FolderName::from_profile_name(name),
                source: SaveSource::Files {
                    paths: vec![PathBuf::from(path)],
                },
                overrides: Overrides::default(),
                auto_backup: None,
            }),
            extra: Map::new(),
        }
    }

    #[test]
    fn a_setting_is_told_with_its_old_and_new_value() {
        assert_eq!(
            settings_changes(
                r#"{"max_backups": 3, "theme": "dark", "check": true}"#,
                r#"{"max_backups": 5, "theme": "dark", "check": false, "language": "it"}"#,
            ),
            [
                "Setting max_backups: 3 -> 5",
                "Setting check: yes -> no",
                "Setting language: none -> it",
            ]
        );
    }

    #[test]
    fn users_and_secrets_are_told_without_their_value() {
        let before = object(json!({"smb": {"username": "matteo", "path": "\\\\nas\\a"}}));
        let after = object(json!({
            "smb": {"username": "anna", "path": "\\\\nas\\b"},
            "password": "hunter2",
        }));
        let text = json_changes(&before, &after).join("\n");
        assert_eq!(
            text,
            "smb.username: changed\nsmb.path: \\\\nas\\a -> \\\\nas\\b\npassword: changed"
        );
    }

    #[test]
    fn profiles_and_groups_are_told_by_name() {
        let before = ProfileSet {
            profiles: vec![game("Hades", "D:/a"), game("Celeste", "D:/c")],
            ..ProfileSet::default()
        };
        let mut hades = game("Hades", "D:/b");
        hades.name = "Hades 2".to_owned();
        if let ProfileKind::Saves(saves) = &mut hades.kind {
            saves.overrides.enabled = true;
            saves.overrides.max_backups = Some(7);
        }
        let group = Profile {
            id: ProfileId::from_name("Best", 0),
            name: "Best".to_owned(),
            kind: ProfileKind::Group(Group {
                members: vec![hades.id],
                settings: GroupSettings::default(),
            }),
            extra: Map::new(),
        };
        let after = ProfileSet {
            profiles: vec![hades, group],
            ..ProfileSet::default()
        };
        assert_eq!(
            profile_changes(&before, &after),
            [
                "Profile 'Celeste' deleted; its saves in D:/c are not touched",
                "Profile 'Hades' changed: name 'Hades' -> 'Hades 2'",
                "Profile 'Hades' changed: saves D:/a -> D:/b",
                "Profile 'Hades' changed: its own settings no -> yes",
                "Profile 'Hades' changed: backups kept none -> 7",
                "Group 'Best' created with Hades 2",
            ]
        );
        assert_eq!(profile_changes(&before, &before), Vec::<String>::new());
    }
}
