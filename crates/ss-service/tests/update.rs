//! Update check and install through the service, against the fake GitHub
//! of `ss_updater::testing` on 127.0.0.1. The "program" replaced is a file
//! inside a temporary sandbox; the real SaveState is never touched.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ss_service::{
    AppService, CancelToken, Restart, SANDBOX_MARKER_FILE_NAME, ServiceConfig, ServiceError,
    Updater, UpdaterConfig, finish_update,
};
use ss_updater::testing::{FakeGitHub, TEST_PUBLIC_KEY};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new(extra_settings: &Value) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        for folder in ["config", "backups", "app"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let mut settings = json!({
            "backup_base_dir": root.join("backups"),
            "max_backups": 3,
        });
        if let (Some(settings), Some(extra)) =
            (settings.as_object_mut(), extra_settings.as_object())
        {
            settings.extend(extra.clone());
        }
        fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
        Self { _dir: dir, root }
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.root.join("config")),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }

    /// The program of this system's package, inside the sandbox.
    fn program(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "SaveState.exe"
        } else {
            "SaveState.AppImage"
        };
        let path = self.root.join("app").join(name);
        fs::write(&path, b"old").expect("program");
        path
    }
}

fn updater(server: &FakeGitHub) -> Updater {
    Updater::new(UpdaterConfig {
        api_base: server.api_base(),
        repo: ss_updater::GITHUB_REPO.to_owned(),
        current_version: "4.0.0".to_owned(),
        public_key: Some(TEST_PUBLIC_KEY.to_owned()),
        check_authenticode: false,
    })
}

fn publish(server: &FakeGitHub, tag: &str, program: &[u8]) {
    if cfg!(windows) {
        server.publish_windows(tag, program);
    } else {
        server.publish_appimage(tag, program);
    }
}

#[test]
fn startup_check_is_on_without_the_key() {
    // Same default as 3.x (`True`), Matteo's choice on 2026-12-21.
    assert!(Fixture::new(&json!({})).open().update_check_on_startup());
    let on = Fixture::new(&json!({"check_updates_on_startup": true}));
    assert!(on.open().update_check_on_startup());
    let off = Fixture::new(&json!({"check_updates_on_startup": false}));
    assert!(!off.open().update_check_on_startup());
}

#[test]
fn check_reports_the_release_and_the_skipped_tag() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let fixture = Fixture::new(&json!({"skip_update_tag": "v4.1"}));
    let program = fixture.program();
    let view = fixture
        .open()
        .check_for_update(&updater(&server), Some(&program))
        .expect("check");
    assert!(view.newer);
    assert!(view.skipped);
    assert_eq!(view.latest, "v4.1");
    assert_eq!(view.current, "4.0.0");
    assert!(view.install.can_install, "{:?}", view.install);
    assert_eq!(view.install.program, Some(program.display().to_string()));
    let json = serde_json::to_value(&view).expect("json");
    assert_eq!(json["install"]["canInstall"], true);
}

#[test]
fn check_says_why_a_program_cannot_update_itself() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let fixture = Fixture::new(&json!({}));
    let dev_build = fixture.root.join("app").join("savestate-gui");
    fs::write(&dev_build, b"dev").expect("dev");
    let view = fixture
        .open()
        .check_for_update(&updater(&server), Some(&dev_build))
        .expect("check");
    assert!(!view.install.can_install);
    assert_eq!(view.install.problem_code, Some("updateNotInstallable"));
}

#[test]
fn install_replaces_the_program_and_finish_cleans_up() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new program");
    let fixture = Fixture::new(&json!({}));
    let program = fixture.program();
    let view = fixture
        .open()
        .install_update(
            &updater(&server),
            Some(&program),
            &mut |_| {},
            &CancelToken::new(),
            &Restart::No,
        )
        .expect("install");
    assert!(view.updated);
    assert_eq!(view.tag, "v4.1");
    assert_eq!(fs::read(&program).expect("new"), b"new program");
    let previous = PathBuf::from(view.previous.expect("previous"));
    assert_eq!(fs::read(&previous).expect("old"), b"old");
    assert_eq!(
        finish_update(Some(&program), std::time::Duration::ZERO),
        Vec::<PathBuf>::new()
    );
    assert!(!previous.exists());
}

#[test]
fn install_does_nothing_when_up_to_date() {
    let server = FakeGitHub::start();
    publish(&server, "v4.0.0", b"same");
    let fixture = Fixture::new(&json!({}));
    let program = fixture.program();
    let view = fixture
        .open()
        .install_update(
            &updater(&server),
            Some(&program),
            &mut |_| {},
            &CancelToken::new(),
            &Restart::No,
        )
        .expect("nothing to do");
    assert!(!view.updated);
    assert_eq!(fs::read(&program).expect("old"), b"old");
}

#[test]
fn install_refuses_a_program_outside_the_sandbox() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let fixture = Fixture::new(&json!({}));
    let outside = tempfile::tempdir().expect("outside");
    let program = outside.path().join(if cfg!(windows) {
        "SaveState.exe"
    } else {
        "SaveState.AppImage"
    });
    fs::write(&program, b"old").expect("program");
    let error = fixture
        .open()
        .install_update(
            &updater(&server),
            Some(Path::new(&program)),
            &mut |_| {},
            &CancelToken::new(),
            &Restart::No,
        )
        .expect_err("outside");
    assert!(
        matches!(error, ServiceError::OutsideSandbox { .. }),
        "{error}"
    );
    assert_eq!(fs::read(&program).expect("old"), b"old");
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn update_errors_have_their_codes() {
    let server = FakeGitHub::start();
    let fixture = Fixture::new(&json!({}));
    let error = fixture
        .open()
        .check_for_update(&updater(&server), None)
        .expect_err("no release");
    assert_eq!(error.code(), "updateNoRelease");
}

#[test]
fn the_two_steps_of_the_window_download_then_install() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new program");
    let fixture = Fixture::new(&json!({}));
    let program = fixture.program();
    let service = fixture.open();
    let updater = updater(&server);
    let mut last = 0;
    let update = service
        .download_update(
            &updater,
            Some(&program),
            &mut |p| last = p.done,
            &CancelToken::new(),
        )
        .expect("download")
        .expect("newer");
    assert_eq!(update.tag(), "v4.1");
    assert!(last > 0);
    assert_eq!(fs::read(&program).expect("old"), b"old", "not yet");
    // Somebody changes the waiting program: what is installed is written
    // again from the signed download.
    let mut staged = program.clone().into_os_string();
    staged.push(".new");
    fs::write(&staged, b"something else").expect("tamper");
    let view = service
        .install_downloaded(&updater, update, &Restart::No)
        .expect("install");
    assert_eq!(view.tag, "v4.1");
    assert_eq!(fs::read(&program).expect("new"), b"new program");
}

#[test]
fn a_download_given_up_leaves_nothing() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new program");
    let fixture = Fixture::new(&json!({}));
    let program = fixture.program();
    let service = fixture.open();
    let cancel = CancelToken::new();
    cancel.cancel();
    let error = service
        .download_update(&updater(&server), Some(&program), &mut |_| {}, &cancel)
        .expect_err("cancelled");
    assert_eq!(error.code(), "updateCancelled");
    let update = service
        .download_update(
            &updater(&server),
            Some(&program),
            &mut |_| {},
            &CancelToken::new(),
        )
        .expect("download");
    drop(update);
    let left = fs::read_dir(fixture.root.join("app"))
        .expect("list")
        .count();
    assert_eq!(left, 1, "only the program");
}

#[test]
fn a_build_without_key_says_so_before_the_download() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let fixture = Fixture::new(&json!({}));
    let program = fixture.program();
    let mut config = updater(&server).config().clone();
    config.public_key = None;
    let view = fixture
        .open()
        .check_for_update(&Updater::new(config), Some(&program))
        .expect("check");
    assert!(view.newer);
    assert!(!view.install.can_install);
    assert_eq!(view.install.problem_code, Some("updateNoKey"));
}

#[test]
fn a_release_is_skipped_and_shown_again() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let fixture = Fixture::new(&json!({"theme": "light"}));
    let service = fixture.open();
    let skipped = |service: &AppService| {
        service
            .check_for_update(&updater(&server), None)
            .expect("check")
            .skipped
    };
    service.skip_update(Some("v4.1")).expect("skip");
    assert!(skipped(&service));
    assert!(skipped(&fixture.open()), "saved");
    publish(&server, "v4.2", b"newer");
    assert!(!skipped(&service), "only that release is hidden");
    service.skip_update(None).expect("show");
    assert_eq!(service.skipped_update_tag(), None);
}

#[test]
fn a_sandbox_asks_only_its_own_github() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    assert_eq!(
        service.updater().expect_err("none").code(),
        "notWithSandbox"
    );
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let file = json!({"api": server.api_base(), "publicKey": TEST_PUBLIC_KEY, "version": "4.0.0"});
    let path = fixture.root.join(ss_service::SANDBOX_UPDATE_FILE_NAME);
    fs::write(&path, file.to_string()).expect("file");
    let updater = service.updater().expect("fake");
    assert!(
        service
            .check_for_update(&updater, None)
            .expect("check")
            .newer
    );
    // An address elsewhere is refused before a connection.
    fs::write(&path, json!({"api": "https://api.github.com"}).to_string()).expect("file");
    let updater = service.updater().expect("built");
    assert_eq!(
        service
            .check_for_update(&updater, None)
            .expect_err("refused")
            .code(),
        "updateRefusedAddress"
    );
}
