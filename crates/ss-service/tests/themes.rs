//! The themes of the user in a sandbox made here: the folder, the names,
//! the limits, and what happens to the choice of the theme.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use ss_service::{
    AppService, MAX_THEME_BYTES, MAX_THEMES, SANDBOX_MARKER_FILE_NAME, ServiceConfig,
    read_picked_themes,
};

const NIGHT: &str = r#"{"format":1,"id":"night","name":"Night","base":"dark"}"#;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let fixture = Self { _dir: dir, root };
        fixture.choose("dark", "dark", "light");
        fixture
    }

    fn choose(&self, side: &str, dark: &str, light: &str) {
        let settings = json!({
            "backup_base_dir": self.root.join("backups"),
            "theme": side, "theme_dark": dark, "theme_light": light,
        });
        fs::write(self.root.join("config/settings.json"), settings.to_string()).expect("settings");
    }

    /// Side, dark, light, as they are in the file.
    fn chosen(&self) -> [String; 3] {
        let text = fs::read_to_string(self.root.join("config/settings.json")).expect("settings");
        let value: Value = serde_json::from_str(&text).expect("json");
        ["theme", "theme_dark", "theme_light"]
            .map(|key| value[key].as_str().unwrap_or_default().to_owned())
    }

    fn themes(&self) -> PathBuf {
        self.root.join("config/themes")
    }

    fn put(&self, name: &str, text: &str) {
        fs::create_dir_all(self.themes()).expect("mkdir");
        fs::write(self.themes().join(name), text).expect("theme");
    }

    fn open_at(&self, config: &str) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.root.join(config)),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }

    fn open(&self) -> AppService {
        self.open_at("config")
    }
}

/// The ids; the ones whose file cannot be used with a `!`.
fn ids(service: &AppService) -> Vec<String> {
    service
        .user_themes()
        .into_iter()
        .map(|theme| {
            if theme.text.is_some() {
                theme.id
            } else {
                format!("{}!", theme.id)
            }
        })
        .collect()
}

#[test]
fn a_theme_is_written_read_replaced_and_deleted() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(ids(&service), Vec::<String>::new());
    service
        .save_user_theme("night", "dark", NIGHT)
        .expect("save");
    assert_eq!(service.user_theme("night").as_deref(), Some(NIGHT));
    service
        .save_user_theme("night", "dark", "{}")
        .expect("again");
    assert_eq!(service.user_theme("night").as_deref(), Some("{}"));
    assert_eq!(ids(&service), ["night"]);
    service.delete_user_theme("night").expect("delete");
    assert_eq!(service.user_themes(), []);
    service.delete_user_theme("night").expect("already gone");
    assert_eq!(
        fixture.chosen(),
        ["dark", "dark", "light"],
        "nothing chosen"
    );
}

#[test]
fn a_name_that_is_a_path_is_refused_everywhere() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let outside = fixture.root.join("config/settings.json");
    for id in [
        "../settings",
        "..\\settings",
        "a/b",
        "C:\\x",
        "/x",
        "",
        "con",
        "Night",
    ] {
        let save = service.save_user_theme(id, "dark", NIGHT).expect_err(id);
        let delete = service.delete_user_theme(id).expect_err(id);
        assert_eq!([save.code(), delete.code()], ["invalidValue"; 2], "{id}");
        assert_eq!(service.user_theme(id), None, "{id}");
    }
    assert!(service.save_user_theme("night", "blue", NIGHT).is_err());
    assert!(outside.is_file());
    assert!(!fixture.themes().exists(), "nothing was written");
}

#[test]
fn files_that_are_no_themes_stop_nothing() {
    let fixture = Fixture::new();
    fixture.put("good.json", &format!("\u{feff}{NIGHT}"));
    fixture.put("Upper.json", NIGHT);
    fixture.put("my theme.json", NIGHT);
    fixture.put("notes.txt", "x");
    fixture.put("good.json.bak-20261225_100000", "x");
    let big = " ".repeat(usize::try_from(MAX_THEME_BYTES).expect("size") + 1);
    fixture.put("big.json", &big);
    fs::write(fixture.themes().join("binary.json"), [0xff, 0xfe, 0x00]).expect("write");
    fs::create_dir(fixture.themes().join("folder.json")).expect("mkdir");
    let service = fixture.open();
    assert_eq!(
        ids(&service),
        ["upper!", "big!", "binary!", "folder!", "good", "my theme!"]
    );
    assert_eq!(service.user_theme("good").as_deref(), Some(NIGHT), "no BOM");
}

#[test]
fn a_link_in_the_folder_is_not_followed() {
    let fixture = Fixture::new();
    let elsewhere = tempfile::tempdir().expect("temp dir");
    let target = elsewhere.path().join("target.json");
    fs::write(&target, NIGHT).expect("target");
    fs::create_dir_all(fixture.themes()).expect("mkdir");
    let link = fixture.themes().join("link.json");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &link);
    if made.is_err() {
        // Windows without developer mode does not let a program make links.
        return;
    }
    let service = fixture.open();
    assert_eq!(ids(&service), ["link!"]);
    assert_eq!(service.user_theme("link"), None);
    let error = service
        .save_user_theme("link", "dark", "{}")
        .expect_err("outside");
    assert_eq!(error.code(), "outsideSandbox");
    assert_eq!(fs::read_to_string(&target).expect("target"), NIGHT);
}

#[test]
fn there_is_a_limit_to_the_size_and_to_the_number() {
    let fixture = Fixture::new();
    for number in 0..MAX_THEMES + 5 {
        fixture.put(&format!("t{number:03}.json"), NIGHT);
    }
    let service = fixture.open();
    assert_eq!(service.user_themes().len(), MAX_THEMES);
    let error = service
        .save_user_theme("one-more", "dark", NIGHT)
        .expect_err("full");
    assert_eq!(error.code(), "themeTooMany");
    service
        .save_user_theme("t001", "dark", "{}")
        .expect("in place of one");
    let long = " ".repeat(usize::try_from(MAX_THEME_BYTES).expect("size") + 1);
    let error = service
        .save_user_theme("t001", "dark", &long)
        .expect_err("long");
    assert_eq!(error.code(), "themeTooBig");
}

#[test]
fn picked_files_are_read_or_refused_one_by_one() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("downloads");
    fs::create_dir_all(folder.join("dir.json")).expect("mkdir");
    fs::write(folder.join("Any name.json"), NIGHT).expect("write");
    let big = fs::File::create(folder.join("big.json")).expect("create");
    big.set_len(3 << 30).expect("three gigabytes, not written");
    fs::write(folder.join("picture.json"), [0x89, b'P', b'N', b'G', 0xff]).expect("write");
    let picked = read_picked_themes(
        &[
            "Any name.json",
            "big.json",
            "picture.json",
            "dir.json",
            "gone.json",
        ]
        .map(|name| folder.join(name)),
    );
    let seen: Vec<(&str, Option<&str>)> = picked
        .iter()
        .map(|one| (one.name.as_str(), one.problem))
        .collect();
    assert_eq!(
        seen,
        [
            ("Any name.json", None),
            ("big.json", Some("themeTooBig")),
            ("picture.json", Some("notATheme")),
            ("dir.json", Some("notATheme")),
            ("gone.json", Some("io")),
        ]
    );
    assert_eq!(picked[0].text.as_deref(), Some(NIGHT));
}

#[test]
fn nothing_is_written_outside_the_sandbox() {
    let fixture = Fixture::new();
    let elsewhere = tempfile::tempdir().expect("temp dir");
    let service = fixture.open();
    let outside = elsewhere.path().join("night.json");
    let error = service.export_theme(&outside, NIGHT).expect_err("outside");
    assert_eq!(error.code(), "outsideSandbox");
    assert!(!outside.exists());
    let inside = fixture.root.join("Night of mine.json");
    service.export_theme(&inside, NIGHT).expect("inside");
    assert_eq!(fs::read_to_string(inside).expect("read"), NIGHT);
}

#[test]
fn a_deleted_theme_leaves_the_side_that_used_it() {
    let fixture = Fixture::new();
    fixture.put("night.json", NIGHT);
    fixture.choose("light", "night", "light");
    let now = fixture.open().delete_user_theme("night").expect("delete");
    assert_eq!(
        (now.theme.as_str(), now.theme_dark.as_str()),
        ("light", "dark")
    );
    assert_eq!(
        fixture.chosen(),
        ["light", "dark", "light"],
        "the side stays"
    );
}

#[test]
fn a_theme_that_changes_side_takes_the_choice_along() {
    let fixture = Fixture::new();
    fixture.put("night.json", NIGHT);
    // In use: it stays in use, on its new side.
    fixture.choose("dark", "night", "light");
    fixture
        .open()
        .save_user_theme("night", "light", NIGHT)
        .expect("save");
    assert_eq!(fixture.chosen(), ["light", "dark", "night"]);
    // Only waiting on the other side: the one on screen does not change.
    fixture.choose("light", "night", "light");
    fixture
        .open()
        .save_user_theme("night", "light", NIGHT)
        .expect("save");
    assert_eq!(fixture.chosen(), ["light", "dark", "light"]);
    // The same side: nothing to do.
    fixture.choose("dark", "night", "light");
    fixture
        .open()
        .save_user_theme("night", "dark", NIGHT)
        .expect("save");
    assert_eq!(fixture.chosen(), ["dark", "night", "light"]);
}

#[test]
fn portable_mode_takes_the_themes_along_and_back() {
    let fixture = Fixture::new();
    fixture.put("night.json", NIGHT);
    fixture.put("sea.json", "{}");
    let pointer = fixture.root.join("program/.savestate_portable.json");
    let app_data = fixture.root.join("config");
    fixture
        .open()
        .set_portable(true, &pointer, &app_data)
        .expect("on");
    let portable = fixture.open_at("backups/.savestate");
    assert_eq!(ids(&portable), ["night", "sea"]);
    portable.delete_user_theme("sea").expect("delete");
    portable
        .save_user_theme("new", "dark", NIGHT)
        .expect("save");
    portable
        .set_portable(false, &pointer, &app_data)
        .expect("off");
    assert_eq!(
        ids(&fixture.open()),
        ["new", "night"],
        "sea does not come back"
    );
    let kept = fs::read_dir(fixture.themes())
        .expect("folder")
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("sea.json.bak-")
        });
    assert!(kept, "but a copy of it is there");
}
