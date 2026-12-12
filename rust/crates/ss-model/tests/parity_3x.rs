//! Differential tests: Rust must compute what the Python 3.x computes on the
//! same files. The Python results are in `rust/tests/parity/`, written by
//! `cargo xtask parity-export`; these tests only read them.
//!
//! Every known difference is listed in `KNOWN_DIFFERENCES` with its reason.
//! A listed difference that disappears also fails the test, so the list stays
//! true.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_model::{
    CompressionMode, LoadedSettings, ProfileId, ProfileSet, SaveSource, Settings,
    effective_settings, read_profiles, read_settings, sanitize_folder_name,
};

/// Folder that `parity-export` writes in place of the sandbox path.
const SANDBOX_BACKUPS: &str = "<SANDBOX>/backups";

/// (case, profile, what differs). Each reason is written next to it.
const KNOWN_DIFFERENCES: &[(&str, &str, &str)] = &[
    // 3.x keeps an old-format entry only if its folder exists at load.
    ("profiles-old-format", "Lantern Keep", "loaded"),
    ("profiles-old-format", "Star Courier", "loaded"),
    ("profiles-old-format", "Moss Rally", "loaded"),
    // 3.x lists it but every backup fails; 4.0 keeps it as unreadable.
    ("profiles-emulators", "xemu - Bad Title", "loaded"),
    // `member_of_group` names Group A, which does not list it: 3.x hides it.
    ("profiles-groups-invalid", "Stale Member", "visible"),
    // Group B lists it but it has no `member_of_group`: 3.x shows it.
    ("profiles-groups-invalid", "Loyal Game", "visible"),
    // Group A lists a missing profile, a group and a profile that stays in Group B.
    ("profiles-groups-invalid", "Group A", "members"),
    // 3.x keeps `[a, 7, "", b]`; 4.0 keeps the usable paths only.
    ("profiles-invalid-entries", "Mixed Paths", "paths"),
];

fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parity")
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config-v3")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The settings text the Python read: the fixture with `backup_base_dir`
/// moved into the sandbox (a broken file is copied unchanged).
fn sandboxed_settings(name: &str) -> String {
    let text = fixture(name);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(mut object)) => {
            object.insert("backup_base_dir".into(), SANDBOX_BACKUPS.into());
            Value::Object(object).to_string()
        }
        _ => text,
    }
}

/// Collects every difference as `(profile, what)`, compared with the list.
struct Differences {
    case: String,
    found: BTreeSet<(String, String)>,
}

impl Differences {
    fn check(&mut self, profile: &str, what: &str, same: bool) {
        if !same {
            self.found.insert((profile.to_owned(), what.to_owned()));
        }
    }

    fn assert_known(self) {
        let expected: BTreeSet<(String, String)> = KNOWN_DIFFERENCES
            .iter()
            .filter(|(case, _, _)| *case == self.case)
            .map(|(_, profile, what)| ((*profile).to_owned(), (*what).to_owned()))
            .collect();
        assert_eq!(
            self.found, expected,
            "{}: differences from 3.x (left) do not match KNOWN_DIFFERENCES (right)",
            self.case
        );
    }
}

#[test]
fn settings_match_3x() {
    for entry in std::fs::read_dir(parity_dir().join("config")).expect("parity/config") {
        let path = entry.expect("dir entry").path();
        let case = path.file_stem().unwrap().to_string_lossy().into_owned();
        let python = read_json(&path);
        let expected = &python["settings"];

        let rust: Settings = match python["inputs"]["settings"].as_str() {
            None => Settings::defaults(PathBuf::from(SANDBOX_BACKUPS)),
            Some(name) => {
                let read = read_settings(&sandboxed_settings(name), Path::new(SANDBOX_BACKUPS));
                let Ok(LoadedSettings { settings, .. }) = read else {
                    // 3.x: a broken file is a first launch with defaults.
                    // 4.0: an error (see differs_from_3x_corrupt_settings_*).
                    assert_eq!(case, "settings-corrupt", "{case}");
                    assert_eq!(expected["first_launch"], true);
                    continue;
                };
                settings
            }
        };
        let first_launch = python["inputs"]["settings"].is_null();
        assert_eq!(expected["first_launch"], first_launch, "{case}");
        assert_eq!(
            expected["backup_base_dir"],
            rust.backup_base_dir.to_string_lossy().as_ref(),
            "{case}"
        );
        assert_eq!(expected["max_backups"], rust.max_backups, "{case}");
        assert_eq!(
            expected["max_source_size_mb"],
            rust.max_source_size.to_3x(),
            "{case}"
        );
        assert_eq!(
            expected["compression_mode"],
            rust.compression.as_str(),
            "{case}"
        );
        assert_eq!(
            expected["check_free_space_enabled"], rust.check_free_space,
            "{case}"
        );
        assert_eq!(
            expected["portable_config_only"], rust.portable_config_only,
            "{case}"
        );
        assert_eq!(
            expected["mirror_rotation_keep"], rust.mirror_rotation_keep,
            "{case}"
        );
    }
}

#[test]
fn profiles_match_3x() {
    let mut checked = 0;
    for entry in std::fs::read_dir(parity_dir().join("config")).expect("parity/config") {
        let path = entry.expect("dir entry").path();
        let python = read_json(&path);
        let Some(profiles_name) = python["inputs"]["profiles"].as_str() else {
            continue;
        };
        let case = path.file_stem().unwrap().to_string_lossy().into_owned();
        let settings_name = python["inputs"]["settings"].as_str().expect("settings");
        let global = read_settings(
            &sandboxed_settings(settings_name),
            Path::new(SANDBOX_BACKUPS),
        )
        .expect("settings")
        .settings;

        let mut next = 0;
        let mut ids = || {
            next += 1;
            ProfileId::from_u128(next)
        };
        let Ok(loaded) = read_profiles(&fixture(profiles_name), &mut ids) else {
            // 3.x: a broken profile file loads as empty (and is overwritten
            // at the next save). 4.0: an error; ss-store keeps a copy aside.
            assert_eq!(case, "profiles-corrupt");
            assert_eq!(python["profiles"], serde_json::json!({}));
            continue;
        };

        let mut differences = Differences {
            case: case.clone(),
            found: BTreeSet::new(),
        };
        compare_profiles(&python["profiles"], &loaded.set, &global, &mut differences);
        differences.assert_known();
        checked += 1;
    }
    assert_eq!(checked, 8, "every profiles fixture has a parity file");
}

fn compare_profiles(python: &Value, set: &ProfileSet, global: &Settings, diff: &mut Differences) {
    let python = python.as_object().expect("profiles object");

    // Same profiles, in the same order (ignoring the known extra/missing ones).
    let rust_names: Vec<&str> = set.profiles.iter().map(|p| p.name.as_str()).collect();
    for name in python.keys() {
        diff.check(name, "loaded", rust_names.contains(&name.as_str()));
    }
    for name in &rust_names {
        diff.check(name, "loaded", python.contains_key(*name));
    }
    let common: Vec<&str> = python
        .keys()
        .map(String::as_str)
        .filter(|name| rust_names.contains(name))
        .collect();
    let rust_order: Vec<&str> = rust_names
        .iter()
        .copied()
        .filter(|name| python.contains_key(*name))
        .collect();
    assert_eq!(common, rust_order, "{}: order", diff.case);

    let visible: Vec<&str> = set.visible().map(|p| p.name.as_str()).collect();
    for name in common {
        let expected = &python[name];
        let profile = set.find_by_name(name).expect("common name");
        assert_eq!(
            expected["is_group"],
            profile.as_group().is_some(),
            "{}: {name}",
            diff.case
        );
        diff.check(
            name,
            "visible",
            expected["visible"] == visible.contains(&name),
        );

        if profile.as_group().is_some() {
            let members: Vec<Value> = set
                .members_of(profile)
                .iter()
                .map(|p| p.name.as_str().into())
                .collect();
            diff.check(
                name,
                "members",
                expected["group_members"] == Value::from(members),
            );
            continue;
        }

        let saves = profile.as_saves().expect("saves profile");
        assert_eq!(
            expected["backup_folder_name"],
            saves.backup_folder.as_str(),
            "{}: {name}",
            diff.case
        );
        assert_eq!(
            expected["is_xemu"],
            matches!(
                saves.source,
                SaveSource::Emulator(ss_model::EmulatorSave::XemuTitle { .. })
            ),
            "{}: {name}",
            diff.case
        );
        let rust_paths: Vec<String> = saves
            .source
            .paths()
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        diff.check(name, "paths", python_paths(&expected["data"]) == rust_paths);

        let effective = effective_settings(set, profile, global);
        let python_effective = &expected["effective"];
        assert_eq!(
            python_effective["max_backups"], effective.max_backups,
            "{}: {name}",
            diff.case
        );
        assert_eq!(
            python_effective["max_source_size_mb"],
            effective.max_source_size.to_3x(),
            "{}: {name}",
            diff.case
        );
        // 3.x returns the value as written; aliases such as "best" mean the same mode.
        let python_mode = python_effective["compression_mode"]
            .as_str()
            .and_then(CompressionMode::parse);
        assert_eq!(
            python_mode,
            Some(effective.compression),
            "{}: {name}",
            diff.case
        );
    }
}

/// The paths a 3.x backup uses: the `paths` list if present, otherwise `path`.
fn python_paths(data: &Value) -> Vec<String> {
    match data["paths"].as_array() {
        Some(list) if !list.is_empty() => list
            .iter()
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
            .collect(),
        _ => vec![data["path"].as_str().unwrap_or_default().to_owned()],
    }
}

#[test]
fn sanitize_folder_name_matches_3x_on_the_python_sample() {
    let python = read_json(&parity_dir().join("sanitize.json"));
    let sample = python["sanitize"].as_array().expect("sanitize list");
    assert!(sample.len() > 300);
    for pair in sample {
        let input = pair["input"].as_str().expect("input");
        assert_eq!(
            sanitize_folder_name(input),
            pair["output"].as_str().expect("output"),
            "input {input:?}"
        );
    }
}
