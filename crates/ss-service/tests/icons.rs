//! Game icons, custom icons, notes, the group dialog and the desktop
//! shortcut, on a sandbox in a temporary folder.
#![allow(clippy::missing_panics_doc, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ss_platform::game_icon::{IconSource, build};
use ss_service::{
    AppService, GroupEdit, IconChange, NewGroup, SANDBOX_MARKER_FILE_NAME, ServiceConfig,
    ServiceError, ShortcutRequest,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

/// An SVG square of one color.
fn drawing(color: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="{color}"/></svg>"#
    )
    .into_bytes()
}

/// A program whose icon is a square of one color.
fn program(color: &str) -> Vec<u8> {
    let ico = IconSource::from_picture(&drawing(color))
        .expect("svg")
        .ico();
    build::program(&[(1, &ico)])
}

/// The PNG the service gives for a square of one color.
fn png(color: &str, size: u32) -> Vec<u8> {
    let svg = IconSource::from_picture(&drawing(color)).expect("svg");
    IconSource::from_picture(&svg.ico()).expect("ico").png(size)
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().to_path_buf();
        for folder in ["config", "backups", "saves", "games/deep/bin"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let save = |name: &str| {
            let path = root.join("saves").join(name);
            fs::create_dir_all(&path).expect("mkdir");
            path
        };
        fs::write(root.join("games/red.exe"), program("#ff0000")).expect("exe");
        fs::write(root.join("games/deep/bin/blue.exe"), program("#0000ff")).expect("exe");
        fs::write(root.join("games/plain.exe"), build::program(&[])).expect("exe");
        fs::write(root.join("old.png"), png("#00ff00", 64)).expect("png");
        let settings = json!({"backup_base_dir": root.join("backups"), "max_backups": 7});
        fs::write(root.join("config/settings.json"), settings.to_string()).expect("write");
        let profiles = json!({
            "__metadata__": {"version": 1},
            "profiles": {
                "Red": {"path": save("red"), "game_executable": root.join("games/red.exe")},
                "Deep": {"path": save("deep"), "game_install_dir": root.join("games/deep")},
                "Plain": {
                    "path": save("plain"),
                    "game_executable": root.join("games/plain.exe"),
                    "emulator_executable": root.join("games/red.exe")
                },
                "Old custom": {"path": save("old"), "custom_icon_path": root.join("old.png")},
                "World": {"path": save(".minecraft/saves/World")},
                "Member": {"path": save("member"), "member_of_group": "Pack"},
                "Nothing": {"path": save("nothing")},
                "Pack": {"type": "group", "profiles": ["Member"]}
            }
        });
        fs::write(
            root.join("config/game_save_profiles.json"),
            profiles.to_string(),
        )
        .expect("write");
        Self { _dir: dir, root }
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.root.join("config")),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }

    fn files(&self, folder: &str) -> Vec<PathBuf> {
        fs::read_dir(self.root.join("config").join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect()
    }

    fn profile(&self, name: &str) -> Value {
        let bytes = fs::read(self.root.join("config/game_save_profiles.json")).expect("read");
        let root: Value = serde_json::from_slice(&bytes).expect("json");
        match &root["profiles"] {
            Value::Object(profiles) => profiles.get(name).cloned().unwrap_or_default(),
            Value::Array(list) => list
                .iter()
                .find(|p| p["name"] == name)
                .cloned()
                .unwrap_or_default(),
            other => panic!("{other}"),
        }
    }
}

fn id(service: &AppService, name: &str) -> String {
    service
        .profiles()
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .id
}

fn icon(service: &AppService, name: &str, size: u32) -> Option<Vec<u8>> {
    service
        .profile_icon(&id(service, name), size)
        .expect("icon")
}

fn picked(path: PathBuf) -> IconChange {
    IconChange::Set { path }
}

#[test]
fn the_editor_can_show_the_icon_under_the_custom_one() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let red = id(&service, "Red");
    let automatic = service.automatic_icon(&red, 48).expect("icon");
    assert_eq!(automatic, Some(png("#ff0000", 48)));
    let old = id(&service, "Old custom");
    if cfg!(windows) {
        assert_eq!(service.automatic_icon(&old, 48).expect("icon"), None);
    }
}

#[test]
fn icons_come_from_the_program_the_folder_or_the_custom_picture() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(icon(&service, "Red", 32), Some(png("#ff0000", 32)));
    // A size between two gets the larger one.
    assert_eq!(icon(&service, "Red", 40), Some(png("#ff0000", 48)));
    assert_eq!(icon(&service, "Deep", 32), Some(png("#0000ff", 32)));
    // A 3.x custom icon anywhere on the disk.
    assert_eq!(icon(&service, "Old custom", 64), Some(png("#00ff00", 64)));
    assert!(icon(&service, "World", 32).is_some());
    assert_eq!(icon(&service, "Pack", 32), None);
    if cfg!(windows) {
        assert_eq!(icon(&service, "Nothing", 32), None);
    }
    let rows = service.profiles();
    let key = |name: &str| {
        rows.iter()
            .find(|r| r.name == name)
            .expect("row")
            .icon
            .clone()
    };
    assert!(key("Red").is_some() && key("World").is_some());
    assert_eq!(key("Pack"), None);
}

#[test]
fn differs_from_3x_a_program_without_an_icon_does_not_end_the_search() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(icon(&service, "Plain", 32), Some(png("#ff0000", 32)));
}

#[test]
fn differs_from_3x_an_updated_game_gets_its_new_icon() {
    let fixture = Fixture::new();
    let service = fixture.open();
    icon(&service, "Red", 32);
    icon(&service, "Red", 32);
    assert_eq!(fixture.files("icon_cache").len(), 1);
    // The cache is used while the program is the same.
    fs::write(&fixture.files("icon_cache")[0], b"\x89PNG cached").expect("write");
    assert_eq!(
        icon(&service, "Red", 32).as_deref(),
        Some(&b"\x89PNG cached"[..])
    );
    let mut new = program("#00ff00");
    new.push(0);
    fs::write(fixture.root.join("games/red.exe"), new).expect("update");
    assert_eq!(icon(&service, "Red", 32), Some(png("#00ff00", 32)));
    assert_eq!(fixture.files("icon_cache").len(), 1, "the old one is gone");
}

#[test]
fn a_picked_icon_is_stored_replaced_and_reset() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let red = id(&service, "Red");
    let edit = |icon: Option<IconChange>| {
        let view = service.profile_for_edit(&red).expect("view");
        service.update_profile(&ss_service::ProfileEdit {
            id: view.id,
            name: view.name,
            path: view.path,
            overrides: view.overrides,
            auto_backup: None,
            icon,
        })
    };
    let blue = fixture.root.join("blue.svg");
    fs::write(&blue, drawing("#0000ff")).expect("write");
    let preview = service.icon_preview(&blue, 48).expect("preview");
    assert!(preview.starts_with(b"\x89PNG"));
    assert_eq!(fixture.files("custom_icons").len(), 0);

    edit(Some(picked(blue))).expect("set");
    let first = fixture.files("custom_icons");
    assert_eq!(first.len(), 1);
    assert_eq!(
        fixture.profile("Red")["custom_icon_path"],
        json!(first[0].display().to_string())
    );
    assert!(
        service
            .profile_for_edit(&red)
            .expect("view")
            .has_custom_icon
    );
    let own = icon(&service, "Red", 32);
    assert_ne!(own, Some(png("#ff0000", 32)));

    // An edit without an icon change keeps it.
    edit(None).expect("other edit");
    assert_eq!(fixture.files("custom_icons"), first);
    // A program works too, and the old file goes.
    edit(Some(picked(fixture.root.join("games/red.exe")))).expect("program");
    let second = fixture.files("custom_icons");
    assert_eq!(second.len(), 1);
    assert_ne!(second, first);
    // Not a picture: nothing changes.
    let error = edit(Some(picked(fixture.root.join("config/settings.json")))).expect_err("text");
    assert_eq!(error.code(), "icon");
    assert_eq!(fixture.files("custom_icons"), second);

    edit(Some(IconChange::Reset)).expect("reset");
    assert_eq!(fixture.files("custom_icons").len(), 0);
    assert!(
        !service
            .profile_for_edit(&red)
            .expect("view")
            .has_custom_icon
    );
    assert_eq!(icon(&service, "Red", 32), Some(png("#ff0000", 32)));
}

#[test]
fn a_picture_of_the_user_is_never_deleted() {
    let fixture = Fixture::new();
    let service = fixture.open();
    service
        .delete_profile(&id(&service, "Old custom"))
        .expect("delete");
    assert!(fixture.root.join("old.png").is_file());
}

#[test]
fn a_shared_custom_icon_goes_with_its_last_profile() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let picture = fixture.root.join("old.png");
    let new = |name: &str, member: &str| {
        service.add_group(&NewGroup {
            name: name.to_owned(),
            members: vec![member.to_owned()],
            settings: None,
            icon: Some(picked(picture.clone())),
        })
    };
    // The same start of the name and the same picture: the same file.
    let long = "A group with a name longer than thirty letters";
    let first = new(&format!("{long} 1"), "Red").expect("group");
    let second = new(&format!("{long} 2"), "Deep").expect("group");
    assert_eq!(fixture.files("custom_icons").len(), 1);
    assert!(service.profile_icon(&first, 32).expect("icon").is_some());
    service.delete_profile(&first).expect("delete");
    assert_eq!(fixture.files("custom_icons").len(), 1);
    service
        .update_group(&GroupEdit {
            group: second.clone(),
            icon: Some(IconChange::Reset),
            ..GroupEdit::default()
        })
        .expect("reset");
    assert_eq!(fixture.files("custom_icons").len(), 0);
    assert_eq!(service.profile_icon(&second, 32).expect("icon"), None);
}

#[test]
fn the_group_dialog_offers_only_free_profiles() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let new = service.group_for_edit(None).expect("new");
    let names: Vec<&str> = new.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        ["Deep", "Nothing", "Old custom", "Plain", "Red", "World"]
    );
    assert!(new.profiles.iter().all(|profile| !profile.member));
    assert!(new.taken_names.iter().any(|name| name == "Member"));
    assert_eq!(new.settings.max_backups, Some(7));

    let pack = id(&service, "Pack");
    let edit = service.group_for_edit(Some(&pack)).expect("edit");
    let members: Vec<&str> = edit
        .profiles
        .iter()
        .filter(|profile| profile.member)
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(members, ["Member"]);
    assert_eq!(edit.profiles.len(), 7);
    assert!(!edit.taken_names.iter().any(|name| name == "Pack"));
    assert!(matches!(
        service.group_for_edit(Some(&id(&service, "Red"))),
        Err(ServiceError::NotAGroup(_))
    ));
}

#[test]
fn a_note_is_saved_for_profiles_and_groups() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let note = |name: &str| {
        service
            .profiles()
            .into_iter()
            .find(|row| row.name == name)
            .and_then(|row| row.note)
    };
    for name in ["Red", "Pack"] {
        service
            .set_note(&id(&service, name), " a\nb ")
            .expect("set");
        assert_eq!(note(name).as_deref(), Some("a\nb"));
        service.set_note(&id(&service, name), "").expect("remove");
        assert_eq!(note(name), None);
    }
}

#[test]
fn a_sandbox_shortcut_stays_inside_and_has_the_icon_of_the_game() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let request = ShortcutRequest {
        exe: Some(fixture.root.join("games/plain.exe")),
        ..ShortcutRequest::default()
    };
    let path = service
        .create_backup_shortcut(&id(&service, "Red"), &request)
        .expect("shortcut");
    let root = fs::canonicalize(&fixture.root).expect("root");
    let folder = fs::canonicalize(path.parent().expect("parent")).expect("folder");
    assert_eq!(folder, root.join("Desktop"));
    let icons = fixture.files("shortcut_icons");
    assert_eq!(icons.len(), 1);
    // Not the plain icon of the game: the two shortcuts looked the same.
    let made = fs::read(&icons[0]).expect("icon");
    let made = ss_platform::game_icon::IconSource::from_picture(&made).expect("picture");
    let body = made.render(256).get_pixel(20, 160).0;
    assert!(body[2] > body[0], "the blue floppy around it: {body:?}");
    let same = |text: &str| {
        assert_eq!(
            fs::canonicalize(Path::new(text)).expect("icon"),
            fs::canonicalize(&icons[0]).expect("icon")
        );
    };
    if cfg!(windows) {
        let link = ss_sources::lnk::ShellLink::read(&path).expect("lnk");
        same(&link.icon_location);
    } else {
        let entry = ss_sources::desktop::parse_desktop_entry(&path);
        same(&entry.icon.expect("icon"));
    }
}
