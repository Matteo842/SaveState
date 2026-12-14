//! Reads the synthetic 3.x configuration files in `rust/tests/fixtures/config-v3/`
//! and checks every variant, the round trip to the 4.0 layout, and each
//! intended difference from 3.x (named `differs_from_3x_*`).

use std::path::{Path, PathBuf};

use ss_model::{
    AutoBackupMode, CompressionMode, EffectiveSettings, EmulatorSave, LoadedProfiles, ModelError,
    Profile, ProfileId, ProfileIssue, ProfileSet, ProfilesFormat, SaveSource, Settings, SizeLimit,
    UnreadableReason, WriteInfo, effective_settings, read_profiles, read_settings, write_profiles,
    write_settings,
};

const PROFILE_FIXTURES: &[&str] = &[
    "profiles-old-format.json",
    "profiles-basic.json",
    "profiles-groups.json",
    "profiles-groups-invalid.json",
    "profiles-overrides-autobackup.json",
    "profiles-emulators.json",
    "profiles-invalid-entries.json",
    "profiles-unknown-fields.json",
];

const WRITE_INFO: WriteInfo<'static> = WriteInfo {
    saved_at: "2026-12-12T12:00:00",
    app: "SaveState 4.0.0-test",
};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config-v3")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn load(name: &str) -> LoadedProfiles {
    read_profiles(&fixture(name)).expect(name)
}

fn profile<'a>(set: &'a ProfileSet, name: &str) -> &'a Profile {
    set.find_by_name(name)
        .unwrap_or_else(|| panic!("profile {name:?} not found"))
}

fn source<'a>(set: &'a ProfileSet, name: &str) -> &'a SaveSource {
    &profile(set, name).as_saves().expect(name).source
}

fn folder(set: &ProfileSet, name: &str) -> String {
    profile(set, name)
        .as_saves()
        .expect(name)
        .backup_folder
        .as_str()
        .to_owned()
}

fn files(paths: &[&str]) -> SaveSource {
    SaveSource::Files {
        paths: paths.iter().map(PathBuf::from).collect(),
    }
}

fn global_settings() -> Settings {
    Settings::defaults(PathBuf::from("D:\\GameSaveBackups"))
}

// ---------------------------------------------------------------- reading 3.x

#[test]
fn differs_from_3x_old_flat_format_is_read_without_checking_the_disk() {
    // 3.x kept an old `name -> path` entry only if the folder existed at load,
    // and lost the others at the next save. 4.0 keeps them; a missing folder
    // is reported when a backup runs.
    let loaded = load("profiles-old-format.json");
    assert_eq!(loaded.format, ProfilesFormat::Flat);
    let set = &loaded.set;
    assert_eq!(set.profiles.len(), 3);
    assert_eq!(
        source(set, "Lantern Keep"),
        &files(&["C:\\Users\\Player\\Documents\\My Games\\Lantern Keep\\Saves"])
    );
    assert_eq!(
        source(set, "Moss Rally"),
        &files(&["/home/player/.local/share/MossRally"])
    );
    assert_eq!(folder(set, "Star Courier"), "Star Courier");
    assert!(
        loaded
            .issues
            .iter()
            .all(|issue| matches!(issue, ProfileIssue::BackupFolderAssigned { .. }))
    );
}

#[test]
fn basic_profiles_path_paths_and_backup_folders() {
    let loaded = load("profiles-basic.json");
    assert_eq!(loaded.format, ProfilesFormat::V1);
    let set = &loaded.set;

    assert_eq!(
        source(set, "Lantern Keep"),
        &files(&["C:\\Users\\Player\\Documents\\My Games\\Lantern Keep\\Saves"])
    );
    assert_eq!(
        source(set, "Star Courier"),
        &files(&[
            "C:\\Users\\Player\\AppData\\Roaming\\StarCourier\\profile1",
            "C:\\Users\\Player\\AppData\\Roaming\\StarCourier\\settings.cfg",
        ])
    );
    // The 3.x editor wrote both `path` and `paths`: `paths` wins, as in backups.
    assert_eq!(
        source(set, "Edited Twice"),
        &files(&[
            "D:\\Games\\EditedTwice\\saves-new",
            "D:\\Games\\EditedTwice\\extra"
        ])
    );

    // A renamed profile keeps its old backup folder.
    assert_eq!(folder(set, "Tidewatch Renamed"), "Tidewatch");
    // Missing backup_folder_name: made from the name like `sanitize_foldername`.
    assert_eq!(folder(set, "Moss Rally"), "Moss Rally");
    assert_eq!(folder(set, "  ..Dots and  Spaces..  "), "Dots and Spaces");
    assert_eq!(folder(set, "Odd<Chars>|Name?"), "OddCharsName");
    assert_eq!(folder(set, "Ninja Garden ゲーム"), "Ninja Garden ゲーム");

    assert_eq!(
        loaded.issues,
        vec![
            assigned("Moss Rally", "Moss Rally"),
            assigned("  ..Dots and  Spaces..  ", "Dots and Spaces"),
            assigned("Odd<Chars>|Name?", "OddCharsName"),
            assigned("Ninja Garden ゲーム", "Ninja Garden ゲーム"),
        ]
    );
}

fn assigned(profile: &str, folder: &str) -> ProfileIssue {
    ProfileIssue::BackupFolderAssigned {
        profile: profile.into(),
        folder: folder.into(),
    }
}

#[test]
fn groups_members_visibility_and_settings() {
    let loaded = load("profiles-groups.json");
    assert_eq!(loaded.issues, vec![]);
    let set = &loaded.set;

    let rally = profile(set, "Rally Pack");
    let members: Vec<&str> = set
        .members_of(rally)
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(members, ["Moss Rally", "Dust Rally"]);
    let settings = &rally.as_group().unwrap().settings;
    assert!(settings.enabled);
    assert_eq!(settings.max_backups, Some(10));
    assert_eq!(settings.compression, Some(CompressionMode::Maximum));
    assert_eq!(settings.max_source_size, None);
    // The group icon is not typed yet: it stays among the unknown fields.
    assert!(rally.extra.contains_key("icon"));

    let visible: Vec<&str> = set.visible().map(|p| p.name.as_str()).collect();
    assert_eq!(visible, ["Rally Pack", "Quiet Group", "Solo Game"]);
}

#[test]
fn effective_settings_group_then_profile_then_global() {
    let set = load("profiles-groups.json").set;
    let global = global_settings();
    let effective = |name: &str| effective_settings(&set, profile(&set, name), &global);

    // Group enabled wins over the profile override; the group has no size
    // limit, so the profile's 50 MB stays; free space is never a group setting.
    assert_eq!(
        effective("Moss Rally"),
        EffectiveSettings {
            max_backups: 10,
            max_source_size: SizeLimit::Megabytes(50),
            compression: CompressionMode::Maximum,
            check_free_space: false,
        }
    );
    assert_eq!(
        effective("Dust Rally"),
        EffectiveSettings {
            max_backups: 10,
            max_source_size: SizeLimit::Megabytes(200),
            compression: CompressionMode::Maximum,
            check_free_space: true,
        }
    );
    // Group settings disabled: the profile's own override applies.
    assert_eq!(effective("Hidden Valley").max_backups, 4);
    assert_eq!(
        effective("Hidden Valley").compression,
        CompressionMode::Standard
    );
    // No group, no override: the global settings.
    assert_eq!(
        effective("Solo Game"),
        EffectiveSettings {
            max_backups: 3,
            max_source_size: SizeLimit::Megabytes(200),
            compression: CompressionMode::Standard,
            check_free_space: true,
        }
    );
}

#[test]
fn invalid_groups_are_repaired_with_typed_issues() {
    let loaded = load("profiles-groups-invalid.json");
    let set = &loaded.set;

    let member_names = |group: &str| -> Vec<String> {
        set.members_of(profile(set, group))
            .iter()
            .map(|p| p.name.clone())
            .collect()
    };
    assert_eq!(member_names("Group A"), Vec::<String>::new());
    assert_eq!(member_names("Group B"), ["Shared Game", "Loyal Game"]);
    assert_eq!(member_names("Empty Group"), Vec::<String>::new());
    assert!(set.find_by_name("Broken Group").is_none());
    assert_eq!(set.unreadable[0].name, "Broken Group");

    let s = String::from;
    assert_eq!(
        loaded.issues,
        vec![
            ProfileIssue::Unreadable {
                profile: s("Broken Group"),
                reason: UnreadableReason::GroupWithoutMemberList,
            },
            ProfileIssue::GroupMemberMissing {
                group: s("Group A"),
                member: s("Ghost Member"),
            },
            ProfileIssue::GroupMemberIsGroup {
                group: s("Group A"),
                member: s("Group B"),
            },
            // `member_of_group` of Shared Game says Group B: it stays there.
            ProfileIssue::ProfileInSeveralGroups {
                profile: s("Shared Game"),
                kept_in: s("Group B"),
                removed_from: vec![s("Group A")],
            },
            ProfileIssue::MemberOfGroupMissing {
                profile: s("Loyal Game"),
                group: s("Group B"),
            },
            ProfileIssue::StaleMemberOfGroup {
                profile: s("Stale Member"),
                group: s("Group A"),
            },
            ProfileIssue::EmptyGroup {
                group: s("Group A")
            },
            ProfileIssue::EmptyGroup {
                group: s("Empty Group"),
            },
            ProfileIssue::SharedBackupFolder {
                folder: s("same folder"),
                profiles: vec![s("Same Folder One"), s("Same Folder Two")],
            },
        ]
    );
}

#[test]
fn differs_from_3x_stale_member_of_group_is_shown_in_the_list() {
    // 3.x hid a profile whose `member_of_group` named a group that did not
    // list it: the profile was in no group and invisible. 4.0 shows it.
    let set = load("profiles-groups-invalid.json").set;
    let visible: Vec<&str> = set.visible().map(|p| p.name.as_str()).collect();
    assert!(visible.contains(&"Stale Member"));
}

#[test]
fn overrides_on_off_and_partial() {
    let loaded = load("profiles-overrides-autobackup.json");
    let set = &loaded.set;
    let global = global_settings();
    let overrides = |name: &str| &profile(set, name).as_saves().unwrap().overrides;
    let effective = |name: &str| effective_settings(set, profile(set, name), &global);

    assert_eq!(
        effective("Overrides On"),
        EffectiveSettings {
            max_backups: 8,
            max_source_size: SizeLimit::Unlimited,
            compression: CompressionMode::Maximum,
            check_free_space: false,
        }
    );

    // Off: values are kept for the editor but not applied.
    let off = overrides("Overrides Off");
    assert!(!off.enabled);
    assert_eq!(off.max_backups, Some(1));
    assert_eq!(off.compression, Some(CompressionMode::Stored));
    assert_eq!(
        effective("Overrides Off"),
        EffectiveSettings {
            max_backups: 3,
            max_source_size: SizeLimit::Megabytes(200),
            compression: CompressionMode::Standard,
            check_free_space: true,
        }
    );

    // null means "use the global value"; the old alias "best" is read as maximum.
    let partial = overrides("Overrides Partial");
    assert_eq!(partial.max_backups, None);
    assert_eq!(partial.compression, Some(CompressionMode::Maximum));
    assert_eq!(effective("Overrides Partial").max_backups, 3);

    assert!(overrides("Overrides Flag Only").enabled);
    let no_flag = overrides("Overrides Without Flag");
    assert!(!no_flag.enabled);
    assert_eq!(no_flag.max_backups, Some(6));
    assert_eq!(effective("Overrides Without Flag").max_backups, 3);
}

#[test]
fn auto_backup_modes_and_3x_tolerance() {
    let loaded = load("profiles-overrides-autobackup.json");
    let set = &loaded.set;
    let auto = |name: &str| {
        profile(set, name)
            .as_saves()
            .unwrap()
            .auto_backup
            .clone()
            .unwrap()
    };

    let changed = auto("Auto Changed");
    assert!(changed.enabled);
    assert_eq!(changed.mode, AutoBackupMode::IntervalChanged);
    assert_eq!(changed.interval_minutes, 60);

    let fixed = auto("Auto Fixed");
    assert_eq!(fixed.mode, AutoBackupMode::IntervalFixed);
    assert_eq!(fixed.interval_minutes, 1440);
    assert!(fixed.sync_online);

    let close = auto("Auto Close");
    assert_eq!(close.mode, AutoBackupMode::ProcessClose);
    assert_eq!(
        close.process_names,
        ["AutoClose.exe", "AutoCloseLauncher.exe"]
    );

    let disabled = auto("Auto Disabled");
    assert!(!disabled.enabled);
    assert_eq!(disabled.mode, AutoBackupMode::ProcessClose);

    // Unknown mode -> on game close; interval 0 -> 1 minute; blank names dropped.
    let odd = auto("Auto Odd Values");
    assert_eq!(odd.mode, AutoBackupMode::ProcessClose);
    assert_eq!(odd.interval_minutes, 1);
    assert_eq!(odd.process_names, ["Odd.exe"]);
    assert_eq!(
        loaded.issues,
        vec![ProfileIssue::InvalidValueIgnored {
            profile: "Auto Odd Values".into(),
            field: "auto_backup.mode",
        }]
    );

    assert!(
        profile(set, "Overrides On")
            .as_saves()
            .unwrap()
            .auto_backup
            .is_none()
    );
}

#[test]
fn emulator_profiles_get_a_typed_save_kind() {
    let loaded = load("profiles-emulators.json");
    let set = &loaded.set;
    let emulator = |name: &str| match source(set, name) {
        SaveSource::Emulator(save) => save.clone(),
        SaveSource::Files { .. } => panic!("{name} is not an emulator profile"),
    };

    assert_eq!(
        emulator("PCSX2 - Racing Spirits"),
        EmulatorSave::Pcsx2Memcard {
            card: PathBuf::from("C:\\Users\\Player\\Documents\\PCSX2\\memcards\\Mcd001.ps2"),
            save_dir: "BASLUS-99901".into(),
        }
    );
    // Fields 4.0 does not use yet stay as they were.
    let pcsx2 = profile(set, "PCSX2 - Racing Spirits");
    assert_eq!(pcsx2.extra["id"], "BASLUS-99901");
    assert_eq!(pcsx2.extra["name"], "PCSX2 - Racing Spirits");

    // No save_dir: the whole card is backed up, as in 3.x.
    assert!(matches!(
        emulator("PCSX2 Whole Card"),
        EmulatorSave::Plain { emulator, .. } if emulator.as_str() == "PCSX2"
    ));

    assert_eq!(
        emulator("Ymir - Sky Rally"),
        EmulatorSave::YmirBup {
            backup_ram: PathBuf::from(
                "C:\\Users\\Player\\AppData\\Roaming\\Ymir\\backup\\bup-int.bin"
            ),
            save_id: "SKYRALLY_01".into(),
        }
    );
    assert!(matches!(
        emulator("Ymir External Cart"),
        EmulatorSave::YmirBup { save_id, .. } if save_id == "CARTGAME_02"
    ));
    // Without saturn_save_id 3.x backs up the folder like normal files.
    assert!(matches!(
        emulator("Ymir No Save Id"),
        EmulatorSave::Plain { .. }
    ));

    assert!(matches!(
        emulator("xemu - Halo Ring"),
        EmulatorSave::XemuTitle { title_id, .. } if title_id.as_str() == "4d53004e"
    ));
    // Old profiles store the title id in `id`; the emulator name may have spaces.
    assert!(matches!(
        emulator("xemu - Old Id Key"),
        EmulatorSave::XemuTitle { title_id, .. } if title_id.as_str() == "abcd1234"
    ));

    assert!(matches!(
        emulator("DuckStation - Shared Card"),
        EmulatorSave::Plain { emulator, paths }
            if emulator.as_str() == "DuckStation" && paths.len() == 1
    ));
    assert!(matches!(
        emulator("RetroArch - Pocket Quest"),
        EmulatorSave::Plain { emulator, .. } if emulator.as_str() == "RetroArch"
    ));
    assert!(
        profile(set, "RetroArch - Pocket Quest")
            .extra
            .contains_key("emulator_executable")
    );
}

#[test]
fn differs_from_3x_duckstation_name_prefix_is_not_used() {
    // 3.x code saves only `<name>.mcd` when a single *string* path ends in
    // duckstation/memcards, but every 3.4 caller passes a list, so the rule
    // never runs: the folder is backed up whole. 4.0 keeps that behaviour and
    // never looks at the profile name (bug 9 in the analysis).
    let set = load("profiles-emulators.json").set;
    assert_eq!(
        source(&set, "DuckStation - Old Folder Style"),
        &files(&["C:\\Users\\Player\\Documents\\DuckStation\\memcards"])
    );
}

#[test]
fn xemu_without_valid_title_id_is_unreadable_not_a_full_disk_backup() {
    // 3.x lists this profile but every backup of it fails. 4.0 keeps the raw
    // entry and reports it; it must never become a zip of the whole disk image.
    let loaded = load("profiles-emulators.json");
    assert!(loaded.set.find_by_name("xemu - Bad Title").is_none());
    assert!(loaded.issues.contains(&ProfileIssue::Unreadable {
        profile: "xemu - Bad Title".into(),
        reason: UnreadableReason::InvalidXemuTitleId,
    }));
}

#[test]
fn invalid_entries_are_kept_and_reported() {
    let loaded = load("profiles-invalid-entries.json");
    let set = &loaded.set;

    let unreadable: Vec<(&str, UnreadableReason)> = set
        .unreadable
        .iter()
        .map(|entry| (entry.name.as_str(), entry.reason))
        .collect();
    assert_eq!(
        unreadable,
        [
            ("No Path At All", UnreadableReason::NoSavePaths),
            ("Empty Paths List", UnreadableReason::NoSavePaths),
            ("Paths Not Strings", UnreadableReason::NoSavePaths),
            ("Root Only Path", UnreadableReason::NoSavePaths),
            ("A Number", UnreadableReason::NotAnObject),
            ("A List", UnreadableReason::NotAnObject),
        ]
    );

    assert_eq!(source(set, "Good Game"), &files(&["C:\\Games\\Good"]));
    assert_eq!(
        source(set, "Empty Paths But Path"),
        &files(&["C:\\Games\\Fallback"])
    );
    // An unreadable entry is reported once, as unreadable, not path by path.
    assert!(!loaded.issues.iter().any(|issue| matches!(
        issue,
        ProfileIssue::InvalidPathsDropped { profile, .. } if profile == "Paths Not Strings"
    )));
}

#[test]
fn differs_from_3x_bad_entries_in_paths_are_dropped() {
    // 3.x kept `[a, 7, "", b]` and the silent backup crashed on the number.
    // 4.0 keeps the usable paths and reports the rest.
    let loaded = load("profiles-invalid-entries.json");
    assert_eq!(
        source(&loaded.set, "Mixed Paths"),
        &files(&["C:\\Games\\Mixed\\a", "C:\\Games\\Mixed\\b"])
    );
    assert!(loaded.issues.contains(&ProfileIssue::InvalidPathsDropped {
        profile: "Mixed Paths".into(),
        count: 2,
    }));
}

#[test]
fn differs_from_3x_unreadable_entries_are_written_back_unchanged() {
    // 3.x skipped these at load and lost them at the next save.
    let loaded = load("profiles-invalid-entries.json");
    let text = write_profiles(&loaded.set, &WRITE_INFO).unwrap();
    let written: serde_json::Value = serde_json::from_str(&text).unwrap();
    let original: serde_json::Value =
        serde_json::from_str(&fixture("profiles-invalid-entries.json")).unwrap();
    for entry in &loaded.set.unreadable {
        assert_eq!(
            written["profiles"][&entry.name], original["profiles"][&entry.name],
            "{}",
            entry.name
        );
    }
}

#[test]
fn unknown_fields_survive_the_round_trip() {
    let loaded = load("profiles-unknown-fields.json");
    let text = write_profiles(&loaded.set, &WRITE_INFO).unwrap();
    let written: serde_json::Value = serde_json::from_str(&text).unwrap();
    let original: serde_json::Value =
        serde_json::from_str(&fixture("profiles-unknown-fields.json")).unwrap();

    let keys = [
        "custom_icon_path",
        "icon",
        "game_executable",
        "game_install_dir",
        "controller_shortcut",
        "future_number",
        "future_flag",
        "future_null",
    ];
    for key in keys {
        assert_eq!(
            written["profiles"]["Icon Game"][key], original["profiles"]["Icon Game"][key],
            "{key}"
        );
    }
    assert_eq!(written["future_top_level"], original["future_top_level"]);
    assert_eq!(
        written["__metadata__"]["written_by"],
        original["__metadata__"]["written_by"]
    );
    assert_eq!(written["__metadata__"]["version"], 2);
}

// ------------------------------------------------------------- 4.0 round trip

#[test]
fn every_fixture_round_trips_through_the_v2_layout() {
    for name in PROFILE_FIXTURES {
        let first = load(name);
        let text = write_profiles(&first.set, &WRITE_INFO).unwrap();

        // Reading v2 back must not need any new id (checked by the issue
        // list below: `NewProfileId` is not allowed there).
        let second = read_profiles(&text).unwrap();
        assert_eq!(second.format, ProfilesFormat::V2, "{name}");
        assert_eq!(second.set, first.set, "{name}");

        // Repairs are done once: only lasting problems are reported again.
        for issue in &second.issues {
            assert!(
                matches!(
                    issue,
                    ProfileIssue::Unreadable { .. }
                        | ProfileIssue::EmptyGroup { .. }
                        | ProfileIssue::SharedBackupFolder { .. }
                ),
                "{name}: repeated issue {issue:?}"
            );
        }

        // Writing again gives the same text.
        assert_eq!(
            write_profiles(&second.set, &WRITE_INFO).unwrap(),
            text,
            "{name}"
        );
    }
}

#[test]
fn group_members_survive_a_rename() {
    let mut set = load("profiles-groups.json").set;
    let moss = set.find_by_name("Moss Rally").unwrap().id;
    set.profiles.iter_mut().find(|p| p.id == moss).unwrap().name = "Moss Rally Deluxe".into();

    let text = write_profiles(&set, &WRITE_INFO).unwrap();
    let reread = read_profiles(&text).unwrap().set;
    let group = reread.find_by_name("Rally Pack").unwrap();
    let members: Vec<&str> = reread
        .members_of(group)
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(members, ["Moss Rally Deluxe", "Dust Rally"]);
    // The backup folder does not follow the name.
    assert_eq!(folder(&reread, "Moss Rally Deluxe"), "Moss Rally");
}

#[test]
fn writing_refuses_two_profiles_with_the_same_name() {
    let mut set = load("profiles-basic.json").set;
    set.profiles[1].name = set.profiles[0].name.clone();
    assert!(matches!(
        write_profiles(&set, &WRITE_INFO),
        Err(ModelError::DuplicateName(name)) if name == "Lantern Keep"
    ));
}

#[test]
fn ids_kept_by_a_3x_save_are_reused() {
    // If 3.x saves a file 4.0 wrote, the `profile_id` fields stay inside each
    // profile (3.x copies unknown fields). 4.0 reuses them.
    let text = r#"{"__metadata__": {"version": 1}, "profiles": {
        "Kept": {"path": "C:\\Kept", "profile_id": "00000000-0000-0000-0000-000000000063"}
    }}"#;
    let loaded = read_profiles(text).unwrap();
    assert_eq!(loaded.set.profiles[0].id, ProfileId::from_u128(99));
}

#[test]
fn ids_of_a_3x_file_are_the_same_on_every_read() {
    // A 3.x file stores no ids. Each read must still give the same ids, so
    // the GUI can keep an id between two reads, and v2 then stores that id.
    for name in PROFILE_FIXTURES {
        let ids = |set: &ProfileSet| -> Vec<(String, ProfileId)> {
            set.profiles
                .iter()
                .map(|p| (p.name.clone(), p.id))
                .collect()
        };
        let first = load(name);
        let second = load(name);
        assert_eq!(ids(&first.set), ids(&second.set), "{name}");

        let text = write_profiles(&first.set, &WRITE_INFO).unwrap();
        let written = read_profiles(&text).unwrap();
        assert_eq!(ids(&written.set), ids(&first.set), "{name}");
    }
    let one = r#"{"Lantern Keep": "C:\\Saves\\Lantern"}"#;
    let id = read_profiles(one).unwrap().set.profiles[0].id;
    assert_eq!(id, ProfileId::from_name("Lantern Keep", 0));
}

#[test]
fn a_made_id_never_takes_a_stored_one() {
    // "New" has no id; its name-made id is already stored by "Renamed"
    // (a profile 4.0 renamed, then 3.x created "New" again). "Renamed"
    // keeps its id even though it comes later in the file.
    let taken = ProfileId::from_name("New", 0);
    let text = format!(
        r#"{{"__metadata__": {{"version": 1}}, "profiles": {{
        "New": {{"path": "C:\\New"}},
        "Renamed": {{"path": "C:\\Renamed", "profile_id": "{taken}"}}
    }}}}"#
    );
    let set = read_profiles(&text).unwrap().set;
    assert_eq!(set.find_by_name("Renamed").unwrap().id, taken);
    assert_eq!(
        set.find_by_name("New").unwrap().id,
        ProfileId::from_name("New", 1)
    );
}

// ------------------------------------------------------------ broken files

#[test]
fn broken_profile_files_are_errors() {
    assert!(matches!(
        read_profiles(&fixture("profiles-corrupt.json")),
        Err(ModelError::InvalidJson(_))
    ));
    assert!(matches!(
        read_profiles("[1, 2]"),
        Err(ModelError::NotAnObject)
    ));
    assert!(matches!(
        read_profiles(r#"{"__metadata__": {"version": 1}}"#),
        Err(ModelError::MissingProfilesKey)
    ));
    assert!(matches!(
        read_profiles(r#"{"__metadata__": {}, "profiles": []}"#),
        Err(ModelError::ProfilesNotAnObject)
    ));
    assert!(matches!(
        read_profiles(r#"{"__metadata__": {"version": 3}, "profiles": {}}"#),
        Err(ModelError::UnsupportedVersion(3))
    ));
}

// ------------------------------------------------------------------ settings

fn default_dir() -> &'static Path {
    Path::new("C:\\GameSaveBackups")
}

#[test]
fn full_settings_are_read_and_unknown_fields_kept() {
    let loaded = read_settings(&fixture("settings-full.json"), default_dir()).unwrap();
    assert_eq!(loaded.invalid, vec![]);
    let settings = &loaded.settings;
    assert_eq!(
        settings.backup_base_dir,
        PathBuf::from("D:\\GameSaveBackups")
    );
    assert_eq!(settings.max_backups, 5);
    assert_eq!(settings.max_source_size, SizeLimit::Megabytes(500));
    assert_eq!(settings.compression, CompressionMode::Maximum);
    assert!(settings.check_free_space);
    assert!(!settings.portable_config_only);
    assert_eq!(settings.mirror_rotation_keep, 10);
    for key in [
        "theme",
        "language",
        "ini_whitelist",
        "controller_button_mappings",
    ] {
        assert!(settings.extra.contains_key(key), "{key}");
    }
}

#[test]
fn missing_settings_get_3x_defaults() {
    let loaded = read_settings(&fixture("settings-minimal.json"), default_dir()).unwrap();
    let settings = &loaded.settings;
    assert_eq!(
        settings.backup_base_dir,
        PathBuf::from("/home/player/GameSaveBackups")
    );
    assert_eq!(settings.max_backups, 3);
    assert_eq!(settings.max_source_size, SizeLimit::Megabytes(200));
    assert_eq!(settings.compression, CompressionMode::Standard);
    assert!(settings.check_free_space);
    assert_eq!(settings.extra["theme"], "light");
}

#[test]
fn invalid_setting_values_fall_back_to_defaults_and_are_listed() {
    let loaded = read_settings(&fixture("settings-invalid-values.json"), default_dir()).unwrap();
    let settings = &loaded.settings;
    assert_eq!(settings.max_backups, 3);
    assert_eq!(settings.max_source_size, SizeLimit::Megabytes(200));
    assert_eq!(settings.compression, CompressionMode::Standard);
    assert!(settings.check_free_space);
    let fields: Vec<&str> = loaded.invalid.iter().map(|i| i.field).collect();
    assert_eq!(
        fields,
        [
            "max_backups",
            "max_source_size_mb",
            "compression_mode",
            "check_free_space_enabled"
        ]
    );
    // Not typed yet: kept exactly as written, even when invalid.
    assert_eq!(settings.extra["theme"], "purple");
    assert_eq!(settings.extra["ini_whitelist"], "config.ini");
}

#[test]
fn portable_settings() {
    let loaded = read_settings(&fixture("settings-portable.json"), default_dir()).unwrap();
    assert!(loaded.settings.portable_config_only);
    assert!(!loaded.settings.check_free_space);
    assert_eq!(loaded.settings.mirror_rotation_keep, 0);
}

#[test]
fn differs_from_3x_corrupt_settings_are_an_error_not_a_first_launch() {
    // 3.x returned the defaults with first_launch = true, so the first-launch
    // dialog ran and overwrote the file (bug 11 in the analysis).
    assert!(matches!(
        read_settings(&fixture("settings-corrupt.json"), default_dir()),
        Err(ModelError::InvalidJson(_))
    ));
}

#[test]
fn settings_round_trip() {
    for name in [
        "settings-full.json",
        "settings-minimal.json",
        "settings-invalid-values.json",
        "settings-portable.json",
    ] {
        let first = read_settings(&fixture(name), default_dir()).unwrap();
        let text = write_settings(&first.settings).unwrap();
        let second = read_settings(&text, default_dir()).unwrap();
        assert_eq!(second.settings, first.settings, "{name}");
        assert_eq!(second.invalid, vec![], "{name}");
        assert!(text.contains("\"schema_version\": 2"), "{name}");
    }
}
