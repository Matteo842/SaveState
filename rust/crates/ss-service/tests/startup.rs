//! The questions before the first screen and portable mode, on a pretended
//! computer inside a temporary sandbox (`sandbox_env`): `config` is the
//! per-user folder, `app` the folder of the program.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use ss_service::{
    AppService, FirstSetup, SANDBOX_MARKER_FILE_NAME, StartupQuestion, StartupView, sandbox_env,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

const POINTER: &str = "app/.savestate_portable.json";
const SETTINGS: &str = "config/settings.json";
const PROFILES: &str = "config/game_save_profiles.json";

impl Fixture {
    /// An empty computer: nothing configured.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        // Resolved: on Windows the temporary folder may have a short name.
        let real = fs::canonicalize(dir.path()).expect("real path");
        let real = real.display().to_string();
        let root = PathBuf::from(real.trim_start_matches(r"\\?\")).join("sandbox");
        fs::create_dir_all(root.join("app")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        Self { _dir: dir, root }
    }

    /// With a 3.x configuration and its copy in the backup folder.
    fn configured() -> Self {
        let fixture = Self::new();
        fs::create_dir_all(fixture.path("backups")).expect("mkdir");
        fixture.write(SETTINGS, &fixture.settings());
        fixture.write(PROFILES, &profiles(&["Alpha", "Beta"]));
        fixture
    }

    fn settings(&self) -> Value {
        json!({"backup_base_dir": self.path("backups"), "max_backups": 7, "language": "it",
               "portable_config_only": false, "my_own_key": 1})
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write(&self, relative: &str, value: &Value) {
        self.write_text(relative, &value.to_string());
    }

    fn write_text(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn read(&self, relative: &str) -> Value {
        serde_json::from_slice(&fs::read(self.path(relative)).expect("read")).expect("json")
    }

    fn open(&self) -> AppService {
        let env = sandbox_env(&self.root, &self.path("config"));
        AppService::open_in(env, Some(&self.root)).expect("open")
    }

    /// What the page sends from the first launch window.
    fn setup(&self, backups: &str, portable: bool, restore: bool) -> FirstSetup {
        serde_json::from_value(json!({
            "settings": {
                "backupBaseDir": self.path(backups), "createDir": true, "maxBackups": 5,
                "maxSourceSizeMb": 500, "compression": "maximum", "checkFreeSpace": true,
                "shortenPaths": true, "showProfileIcons": true, "checkUpdates": false,
                "minimizeToTray": false
            },
            "language": "de", "portable": portable, "restore": restore
        }))
        .expect("setup")
    }
}

fn profiles(names: &[&str]) -> Value {
    let list: serde_json::Map<String, Value> = names
        .iter()
        .map(|name| {
            (
                (*name).to_owned(),
                json!({"paths": [format!("C:/none/{name}")]}),
            )
        })
        .collect();
    json!({"__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"}, "profiles": list})
}

fn names(service: &AppService) -> Vec<String> {
    service.profiles().into_iter().map(|row| row.name).collect()
}

fn question(service: &AppService) -> StartupQuestion {
    service.startup(false).question.expect("a question")
}

/// The start after the user read what 4.0 says once about the files of 3.x
/// (see `real_configuration.rs`).
fn settled(service: &AppService, problems_seen: bool) -> StartupView {
    let view = service.startup(problems_seen);
    let Some(StartupQuestion::From3x { copy, running }) = view.question else {
        return view;
    };
    assert!(copy.is_some() && !running);
    service.from_3x_seen();
    service.startup(problems_seen)
}

fn assert_ready(service: &AppService) {
    let StartupView {
        question,
        restart_needed,
        ..
    } = settled(service, false);
    assert_eq!((question, restart_needed), (None, false));
}

#[test]
fn a_3x_configuration_is_not_a_first_launch() {
    let fixture = Fixture::configured();
    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(names(&service), ["Alpha", "Beta"]);
    assert!(
        !fixture.path("backups/.savestate").exists(),
        "looking writes nothing"
    );
}

#[test]
fn first_launch_saves_what_was_chosen() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(question(&service), StartupQuestion::FirstLaunch);
    assert!(!fixture.path("config").exists(), "nothing before Save");

    let done = service
        .first_setup(&fixture.setup("mine", false, false))
        .expect("save");
    assert_eq!(done, None);
    assert_ready(&service);
    let saved = fixture.read(SETTINGS);
    assert_eq!(saved["backup_base_dir"], json!(fixture.path("mine")));
    assert_eq!(saved["max_backups"], 5);
    assert_eq!(saved["language"], "de");
    assert_eq!(saved["check_updates_on_startup"], false);
    assert!(fixture.path("mine").is_dir());
    assert_ready(&fixture.open());
}

#[test]
fn first_launch_cancelled_uses_the_defaults_only_after_a_yes() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(question(&service), StartupQuestion::FirstLaunch);
    service.use_defaults().expect("defaults");
    assert_ready(&service);
    assert!(fixture.path("backups").is_dir());
    assert_ready(&fixture.open());
}

#[test]
fn first_launch_takes_the_configuration_of_the_backup_folder() {
    let fixture = Fixture::new();
    // From another computer: the folder had another letter there.
    let mut old = fixture.settings();
    old["backup_base_dir"] = json!("Z:/GameSaveBackups");
    old["portable_config_only"] = json!(true);
    fixture.write("old/.savestate/settings.json", &old);
    fixture.write(
        "old/.savestate/game_save_profiles.json",
        &profiles(&["Gamma"]),
    );
    let service = fixture.open();
    let folder = fixture.path("old").display().to_string();
    assert!(service.has_configuration(&folder));
    assert!(!service.has_configuration(&fixture.path("app").display().to_string()));
    assert!(!service.has_configuration("old"), "not a whole path");

    let report = service
        .first_setup(&fixture.setup("old", false, true))
        .expect("restore")
        .expect("report");
    assert_eq!(report.copied.len(), 2);
    assert_ready(&service);
    assert_eq!(names(&service), ["Gamma"]);
    let saved = fixture.read(SETTINGS);
    assert_eq!(
        saved["backup_base_dir"],
        json!(fixture.path("old")),
        "the folder where it was found, not the letter of the other computer"
    );
    assert_eq!(
        saved["language"], "it",
        "its own settings, not the defaults"
    );
    assert_eq!(saved["my_own_key"], 1);
    assert_eq!(saved["portable_config_only"], false);
}

#[test]
fn notes_and_locks_of_a_portable_folder_come_back_but_never_replace_newer_ones() {
    let fixture = Fixture::new();
    fixture.write("old/.savestate/settings.json", &fixture.settings());
    fixture.write(
        "old/.savestate/game_save_profiles.json",
        &profiles(&["Gamma"]),
    );
    fixture.write(
        "old/.savestate/profile_notes.json",
        &json!({ "Gamma": "old note" }),
    );
    fixture.write_text("old/.savestate/locked_backups.json", "{broken");
    let service = fixture.open();
    service
        .first_setup(&fixture.setup("old", false, true))
        .expect("restore");
    let notes = "config/profile_notes.json";
    assert_eq!(fixture.read(notes)["Gamma"], "old note");
    assert!(!fixture.path("config/locked_backups.json").exists());

    fixture.write(notes, &json!({ "Gamma": "new note" }));
    service.import_config_from_mirror().expect("import again");
    assert_eq!(fixture.read(notes)["Gamma"], "new note");
}

#[test]
fn a_broken_copy_is_not_offered_and_not_taken() {
    let fixture = Fixture::new();
    fixture.write("old/.savestate/settings.json", &fixture.settings());
    fixture.write_text("old/.savestate/game_save_profiles.json", "{broken");
    let service = fixture.open();
    assert!(!service.has_configuration(&fixture.path("old").display().to_string()));
    assert!(
        service
            .first_setup(&fixture.setup("old", false, true))
            .is_err()
    );
    assert!(!fixture.path(SETTINGS).exists());
    assert_eq!(question(&service), StartupQuestion::FirstLaunch);
}

#[test]
fn portable_mode_on_and_off_as_the_window_does_it() {
    let fixture = Fixture::configured();
    let service = fixture.open();
    assert!(service.settings_for_edit().portable_available);
    let report = service.switch_portable(true).expect("on");
    assert!(report.restart_needed);
    assert!(fixture.path(SETTINGS).is_file(), "nothing is deleted");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let meta = fs::metadata(fixture.path(POINTER)).expect("pointer");
        assert_ne!(meta.file_attributes() & 0x2, 0, "hidden");
    }

    // Started again.
    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(service.info().config_location, "portable");
    assert!(service.settings_for_edit().portable);
    assert_eq!(names(&service), ["Alpha", "Beta"]);
    service.set_language("fr").expect("save in the new place");
    service.switch_portable(false).expect("off");
    assert!(!fixture.path(POINTER).exists());

    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(service.info().config_location, "appData");
    assert_eq!(fixture.read(SETTINGS)["language"], "fr");
}

#[test]
fn a_portable_configuration_follows_the_backup_folder() {
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    let service = fixture.open();
    assert_ready(&service);
    service
        .update_settings(&fixture.setup("other", true, false).settings)
        .expect("save");
    assert!(service.restart_needed());
    // Already now this program writes in the new place.
    service.set_language("fr").expect("language");
    assert_eq!(
        fixture.read("other/.savestate/settings.json")["language"],
        "fr"
    );
    // The old copy can go away: nothing is lost.
    fs::remove_dir_all(fixture.path("backups")).expect("remove");
    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(service.info().config_location, "portable");
    assert_eq!(names(&service), ["Alpha", "Beta"]);
}

#[test]
fn first_launch_can_be_portable() {
    let fixture = Fixture::new();
    let service = fixture.open();
    service
        .first_setup(&fixture.setup("stick", true, false))
        .expect("save");
    let view = settled(&service, false);
    assert_eq!((view.question, view.restart_needed), (None, true));
    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(service.info().config_location, "portable");
}

#[test]
fn portable_drive_not_ready_then_retry() {
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    let away = fixture.path("unplugged");
    fs::rename(fixture.path("backups"), &away).expect("unplug");

    let service = fixture.open();
    let StartupQuestion::SettingsMissing { file } = question(&service) else {
        panic!("settings missing");
    };
    assert_eq!(
        PathBuf::from(file),
        fixture.path("backups/.savestate/settings.json")
    );
    service.read_again().expect("retry");
    assert!(matches!(
        question(&service),
        StartupQuestion::SettingsMissing { .. }
    ));
    assert!(!fixture.path("backups").exists(), "nothing is made there");

    fs::rename(&away, fixture.path("backups")).expect("plug in");
    service.read_again().expect("retry");
    assert_ready(&service);
    assert_eq!(names(&service), ["Alpha", "Beta"]);
}

#[test]
fn portable_drive_gone_then_set_up_again() {
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    fs::rename(fixture.path("backups"), fixture.path("unplugged")).expect("unplug");
    let pointer = fs::read(fixture.path(POINTER)).expect("pointer");

    let service = fixture.open();
    service.set_up_again().expect("set up again");
    assert_eq!(question(&service), StartupQuestion::FirstLaunch);
    assert_eq!(
        fs::read(fixture.path(POINTER)).expect("pointer"),
        pointer,
        "quitting now changes nothing"
    );
    service
        .first_setup(&fixture.setup("new", false, false))
        .expect("save");
    let view = settled(&service, false);
    assert_eq!((view.question, view.restart_needed), (None, true));
    assert!(!fixture.path(POINTER).exists());
    let kept = fs::read_dir(fixture.path("app"))
        .expect("list")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
        .count();
    assert_eq!(kept, 1, "a copy of the pointer is kept");
    assert_ready(&fixture.open());
}

#[test]
fn differs_from_3x_a_portable_configuration_without_pointer_can_be_used_again() {
    // 4.0 unpacked in a new folder: the pointer stayed next to the old
    // program. 3.x opened the old per-user files without a word, or kept
    // writing into the folder it guessed.
    for per_user in [true, false] {
        let fixture = Fixture::configured();
        fixture.open().switch_portable(true).expect("on");
        fs::remove_file(fixture.path(POINTER)).expect("rm");
        fixture.write(
            "backups/.savestate/game_save_profiles.json",
            &profiles(&["New"]),
        );
        if !per_user {
            fs::remove_dir_all(fixture.path("config")).expect("rm");
        }
        let service = fixture.open();
        assert_eq!(
            question(&service),
            StartupQuestion::PortableFound {
                folder: fixture
                    .path("backups")
                    .join(".savestate")
                    .display()
                    .to_string(),
                per_user
            }
        );
        service.use_portable_found().expect("use it");
        assert_eq!(settled(&service, false).question, None);
        let again = fixture.open();
        assert_ready(&again);
        assert_eq!(names(&again), ["New"]);
    }
}

#[test]
fn a_portable_configuration_found_can_be_refused() {
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    fs::remove_file(fixture.path(POINTER)).expect("rm");
    let service = fixture.open();
    service.refuse_portable_found().expect("refuse");
    let view = settled(&service, false);
    assert_eq!((view.question, view.restart_needed), (None, true));
    let service = fixture.open();
    assert_ready(&service);
    assert_eq!(service.info().config_location, "appData");
    assert_eq!(names(&service), ["Alpha", "Beta"]);
    // Without a per-user configuration it is a first launch.
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    fs::remove_file(fixture.path(POINTER)).expect("rm");
    fs::remove_dir_all(fixture.path("config")).expect("rm");
    let service = fixture.open();
    service.refuse_portable_found().expect("refuse");
    assert_eq!(question(&service), StartupQuestion::FirstLaunch);
}

/// The profile names in the `.bak-` copies of the backup folder.
fn kept_profiles(fixture: &Fixture, backups: &str) -> Vec<Vec<String>> {
    let folder = fixture.path(backups).join(".savestate");
    fs::read_dir(folder)
        .expect("list")
        .map(|entry| entry.expect("entry"))
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("game_save_profiles.json.bak-")
        })
        .map(|entry| {
            let text = fs::read(entry.path()).expect("read");
            let value: Value = serde_json::from_slice(&text).expect("json");
            let list = value["profiles"].as_object().expect("profiles");
            list.keys().cloned().collect()
        })
        .collect()
}

#[test]
fn a_refused_configuration_is_not_lost() {
    // The portable profiles are newer than the per-user ones. After "No"
    // the next save writes the per-user ones over them.
    let fixture = Fixture::configured();
    fixture.open().switch_portable(true).expect("on");
    fs::remove_file(fixture.path(POINTER)).expect("rm");
    let only_there = profiles(&["Only here"]);
    fixture.write("backups/.savestate/game_save_profiles.json", &only_there);
    let service = fixture.open();
    service.refuse_portable_found().expect("refuse");
    assert_eq!(kept_profiles(&fixture, "backups"), [["Only here"]]);

    // The same at a first launch that does not take what it found, portable
    // or not, and with "use the defaults".
    for portable in [false, true] {
        let fixture = Fixture::new();
        fixture.write("mine/.savestate/settings.json", &fixture.settings());
        fixture.write("mine/.savestate/game_save_profiles.json", &only_there);
        fixture
            .open()
            .first_setup(&fixture.setup("mine", portable, false))
            .expect("save");
        assert_eq!(kept_profiles(&fixture, "mine"), [["Only here"]]);
    }
    let fixture = Fixture::new();
    fixture.write("backups/.savestate/game_save_profiles.json", &only_there);
    fixture.open().use_defaults().expect("defaults");
    assert_eq!(kept_profiles(&fixture, "backups"), [["Only here"]]);
}

#[test]
fn differs_from_3x_a_missing_backup_folder_is_never_made_without_asking() {
    // 3.x called makedirs first: with the drive away the backups looked lost.
    let fixture = Fixture::configured();
    let mut settings = fixture.settings();
    settings["backup_base_dir"] = json!(fixture.path("drives").join("E").join("Backups"));
    fixture.write(SETTINGS, &settings);
    fs::create_dir_all(fixture.path("drives").join("F").join("Backups")).expect("mkdir");
    let service = fixture.open();
    let elsewhere = fixture.path("drives").join("F").join("Backups");
    assert_eq!(
        question(&service),
        StartupQuestion::BackupFolderMissing {
            folder: fixture
                .path("drives")
                .join("E")
                .join("Backups")
                .display()
                .to_string(),
            elsewhere: vec![elsewhere.display().to_string()],
        }
    );
    assert!(!fixture.path("drives/E").exists());

    assert_eq!(
        service
            .choose_backup_folder(&fixture.path("drives/none"), false)
            .expect_err("not there")
            .code(),
        "pathNotFound"
    );
    service
        .choose_backup_folder(&elsewhere, false)
        .expect("use");
    assert_ready(&service);
    let saved = fixture.read(SETTINGS);
    assert_eq!(saved["backup_base_dir"], json!(elsewhere));
    assert_eq!(saved["max_backups"], 7, "the rest stays");

    // Or made again in the old place.
    fs::remove_dir_all(fixture.path("drives")).expect("rm");
    let service = fixture.open();
    assert!(matches!(
        question(&service),
        StartupQuestion::BackupFolderMissing { .. }
    ));
    service
        .choose_backup_folder(&elsewhere, true)
        .expect("make");
    assert_ready(&service);
    // Never outside the sandbox.
    let outside = tempfile::tempdir().expect("temp");
    assert_eq!(
        service
            .choose_backup_folder(outside.path(), false)
            .expect_err("outside")
            .code(),
        "outsideSandbox"
    );
}

#[test]
fn differs_from_3x_broken_files_are_told_and_restored_from_their_copy() {
    // 3.x started with an empty list and wrote it over the broken file.
    let fixture = Fixture::configured();
    fixture.open().set_language("es").expect("writes a mirror");
    fixture.write(
        "backups/.savestate/game_save_profiles.json",
        &profiles(&["Alpha", "Beta", "Delta"]),
    );
    fixture.write_text(PROFILES, "{\"profiles\": {\"Alp");
    let service = fixture.open();
    let StartupQuestion::Problems {
        problems,
        can_restore,
    } = question(&service)
    else {
        panic!("problems");
    };
    assert!(can_restore);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].code, "broken");
    let copy = PathBuf::from(problems[0].copy.as_ref().expect("copy"));
    assert_eq!(
        fs::read_to_string(copy).expect("copy"),
        "{\"profiles\": {\"Alp"
    );
    // The user may go on without.
    assert_eq!(settled(&service, true).question, None);

    let report = service.restore_broken(None).expect("restore");
    assert_eq!(report.copied, ["game_save_profiles.json"]);
    assert_ready(&service);
    assert_eq!(names(&service), ["Alpha", "Beta", "Delta"]);
    assert_eq!(
        fixture.read(SETTINGS)["language"],
        "es",
        "a good file stays"
    );
}

#[test]
fn broken_settings_come_back_from_the_folder_the_user_shows() {
    let fixture = Fixture::configured();
    fs::rename(fixture.path("backups"), fixture.path("far")).expect("mv");
    fixture.write("far/.savestate/settings.json", &fixture.settings());
    fixture.write_text(SETTINGS, "not json");
    let service = fixture.open();
    let StartupQuestion::Problems { can_restore, .. } = question(&service) else {
        panic!("problems");
    };
    assert!(!can_restore, "its backup folder is unknown");
    service
        .restore_broken(Some(&fixture.path("far")))
        .expect("restore");
    assert_ready(&service);
    let saved = fixture.read(SETTINGS);
    assert_eq!(saved["backup_base_dir"], json!(fixture.path("far")));
    assert_eq!(saved["language"], "it");
    assert_eq!(names(&service), ["Alpha", "Beta"], "not touched");
}

#[test]
fn a_file_of_a_newer_version_is_never_written() {
    let fixture = Fixture::configured();
    let newer = json!({"__metadata__": {"version": 99}, "profiles": {}});
    fixture.write(PROFILES, &newer);
    let service = fixture.open();
    let StartupQuestion::Problems {
        problems,
        can_restore,
    } = question(&service)
    else {
        panic!("problems");
    };
    assert_eq!(problems[0].code, "tooNew");
    assert!(!can_restore);
    assert_eq!(fixture.read(PROFILES), newer);
}

#[test]
fn small_problems_are_notes_and_do_not_stop_the_start() {
    let fixture = Fixture::configured();
    let mut settings = fixture.settings();
    settings["max_backups"] = json!("many");
    fixture.write(SETTINGS, &settings);
    let mut list = profiles(&["Alpha"]);
    list["profiles"]["Odd"] = json!(5);
    fixture.write(PROFILES, &list);
    fixture.write_text(POINTER, "12");
    let service = fixture.open();
    let view = settled(&service, false);
    assert_eq!(view.question, None);
    let codes: Vec<&str> = view.notes.iter().map(|note| note.code).collect();
    assert_eq!(
        codes,
        ["profilesUnreadable", "valuesIgnored", "pointerUnreadable"]
    );
    assert_eq!(view.notes[0].items, ["Odd"]);
}
