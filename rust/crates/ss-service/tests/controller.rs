//! The settings of the controller, on a sandbox in a temporary folder.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use ss_service::{
    AppService, ControllerShortcut, GroupEdit, ProfileEdit, SANDBOX_MARKER_FILE_NAME,
    ServiceConfig, ServiceError,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Alpha, Gamma in the group Pack, and `controller` added to the settings.
    fn new(controller: &Value) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let saves = |game: &str| {
            let folder = root.join("saves").join(game);
            fs::create_dir_all(&folder).expect("mkdir");
            folder
        };
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {
                "Alpha": {"paths": [saves("alpha")], "backup_folder_name": "Alpha"},
                "Pack": {"type": "group", "profiles": ["Gamma"]},
                "Gamma": {
                    "paths": [saves("gamma")],
                    "backup_folder_name": "Gamma",
                    "member_of_group": "Pack"
                }
            }
        });
        let mut settings = json!({
            "backup_base_dir": root.join("backups"),
            "theme": "dark",
            "future_setting": {"kept": true},
        });
        for (key, value) in controller.as_object().expect("object") {
            settings[key] = value.clone();
        }
        let config = root.join("config");
        for (file, value) in [
            ("game_save_profiles.json", profiles),
            ("settings.json", settings),
        ] {
            let text = serde_json::to_string_pretty(&value).expect("json");
            fs::write(config.join(file), text).expect("file");
        }
        Self { _dir: dir, root }
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.root.join("config")),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("opens")
    }

    fn settings(&self) -> Value {
        let path = self.root.join("config").join("settings.json");
        serde_json::from_slice(&fs::read(path).expect("read")).expect("json")
    }
}

fn shortcut(buttons: &[&str], action: &str, target: &str) -> ControllerShortcut {
    ControllerShortcut {
        buttons: buttons.iter().map(ToString::to_string).collect(),
        action: action.into(),
        target_profile: target.into(),
        in_background: false,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn without_the_keys_the_defaults_are_the_3x_ones() {
    let fixture = Fixture::new(&json!({}));
    let settings = fixture.open().controller_settings();
    assert!(settings.enabled && settings.shortcuts.is_empty());
    let expected = json!({
        "A": "backup", "B": "back", "X": "restore", "Y": "manage_backups",
        "Start": "context_menu", "View/Select": "delete",
        "LB": "page_up", "RB": "page_down", "LT+RT": "backup_all",
    });
    assert_eq!(Value::Object(settings.mappings), expected);
    // Looking writes nothing.
    assert!(
        fixture
            .settings()
            .get("controller_button_mappings")
            .is_none()
    );
}

/// 3.x wrote "" for "(None — disabled)" and then used the default action:
/// a button turned off still deleted the profile.
#[test]
fn differs_from_3x_a_button_turned_off_stays_off() {
    let fixture = Fixture::new(&json!({
        "controller_button_mappings": {"View/Select": "", "X": 5},
    }));
    let mappings = fixture.open().controller_settings().mappings;
    assert_eq!(mappings["View/Select"], "");
    assert_eq!(mappings["X"], "restore");
}

#[test]
fn saving_keeps_what_this_version_does_not_know() {
    let odd = json!({"buttons": ["Paddle 1"], "action": "backup"});
    let fixture = Fixture::new(&json!({
        "controller_support_enabled": true,
        "controller_button_mappings": {"A": "dance", "Paddle 1": "restore", "Y": "backup"},
        "controller_shortcut_profiles": [
            odd,
            {"buttons": ["LB", "A"], "action": "backup", "target_profile": "Alpha",
             "background_enabled": true, "color": "red"},
            "nonsense",
        ],
    }));
    let service = fixture.open();
    let mut settings = service.controller_settings();
    assert_eq!(settings.mappings["A"], "dance");
    assert_eq!(settings.shortcuts.len(), 1);
    assert!(settings.shortcuts[0].in_background);

    // Something else changes the file while the panel is open.
    let mut file = fixture.settings();
    file["max_backups"] = 7.into();
    file["controller_button_mappings"]["Paddle 2"] = "back".into();
    let path = fixture.root.join("config").join("settings.json");
    fs::write(path, serde_json::to_string_pretty(&file).expect("json")).expect("file");

    settings.enabled = false;
    settings.mappings["Y"] = "".into();
    settings
        .shortcuts
        .push(shortcut(&["LT", "RT", "D-Up"], "delete", ""));
    service.save_controller_settings(&settings).expect("saved");

    let saved = fixture.settings();
    assert_eq!(saved["controller_support_enabled"], false);
    assert_eq!(saved["max_backups"], 7);
    assert_eq!(saved["future_setting"]["kept"], true);
    let mappings = &saved["controller_button_mappings"];
    assert_eq!(
        (&mappings["A"], &mappings["Y"], &mappings["B"]),
        (&"dance".into(), &"".into(), &"back".into())
    );
    assert_eq!(
        (&mappings["Paddle 1"], &mappings["Paddle 2"]),
        (&"restore".into(), &"back".into())
    );
    assert_eq!(
        saved["controller_shortcut_profiles"],
        json!([
            {"buttons": ["LB", "A"], "action": "backup", "target_profile": "Alpha",
             "background_enabled": true, "color": "red"},
            {"buttons": ["LT", "RT", "D-Up"], "action": "delete", "target_profile": "",
             "background_enabled": false},
            odd,
            "nonsense",
        ])
    );
    assert_eq!(fixture.open().controller_settings(), settings);
}

#[test]
fn broken_values_are_the_defaults_and_can_be_saved_again() {
    let fixture = Fixture::new(&json!({
        "controller_support_enabled": "yes",
        "controller_button_mappings": ["A"],
        "controller_shortcut_profiles": {},
    }));
    let service = fixture.open();
    let settings = service.controller_settings();
    assert!(settings.enabled && settings.shortcuts.is_empty());
    assert_eq!(settings.mappings["A"], "backup");
    service.save_controller_settings(&settings).expect("saved");
    let saved = fixture.settings();
    assert_eq!(saved["controller_button_mappings"]["A"], "backup");
    assert_eq!(saved["controller_shortcut_profiles"], json!([]));
}

#[test]
fn a_shortcut_with_unknown_or_too_many_buttons_is_refused() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let before = fixture.settings();
    for buttons in [&["Turbo"][..], &["A", "B", "X", "Y"][..]] {
        let mut settings = service.controller_settings();
        settings.shortcuts = vec![shortcut(buttons, "backup", "")];
        let error = service.save_controller_settings(&settings);
        assert!(matches!(error, Err(ServiceError::InvalidValue(_))));
    }
    assert_eq!(fixture.settings(), before);
}

/// In 3.x the shortcut kept the old name and did nothing any more.
#[test]
fn differs_from_3x_a_shortcut_follows_a_renamed_profile() {
    let target = |name: &str| {
        json!({"buttons": ["LB", "A"], "action": "backup", "target_profile": name,
               "background_enabled": false})
    };
    let fixture = Fixture::new(&json!({
        "controller_shortcut_profiles": [target("Alpha"), target("Pack"), target("Other")],
    }));
    let service = fixture.open();
    let rows = service.profiles();
    let id = |name: &str| {
        let row = rows.iter().find(|row| row.name == name);
        row.expect("in the list").id.clone()
    };
    let view = service.profile_for_edit(&id("Alpha")).expect("view");
    let edit = ProfileEdit {
        id: view.id,
        name: "Alpha 2".into(),
        path: view.path,
        overrides: view.overrides,
        auto_backup: None,
        icon: None,
    };
    service.update_profile(&edit).expect("renamed");
    let edit = GroupEdit {
        group: id("Pack"),
        name: Some("Box".into()),
        ..GroupEdit::default()
    };
    service.update_group(&edit).expect("renamed");
    let targets: Vec<String> = service
        .controller_settings()
        .shortcuts
        .into_iter()
        .map(|shortcut| shortcut.target_profile)
        .collect();
    assert_eq!(targets, ["Alpha 2", "Box", "Other"]);
}
