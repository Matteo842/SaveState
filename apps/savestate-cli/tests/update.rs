//! `update check` and `update install`, run as the real binary against the
//! fake GitHub of `ss_updater::testing` (127.0.0.1). The test build of the
//! binary reads the fake address and the test key from
//! `SAVESTATE_UPDATER_TEST_*`; the program it replaces is a file inside a
//! temporary sandbox.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use ss_service::SANDBOX_MARKER_FILE_NAME;
use ss_updater::testing::{FakeGitHub, OTHER_PUBLIC_KEY, TEST_PUBLIC_KEY};

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let sandbox = Self {
            dir: tempfile::tempdir().expect("sandbox"),
        };
        let root = sandbox.root();
        for folder in ["config", "backups", "app"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let settings = json!({"backup_base_dir": root.join("backups")});
        fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
        sandbox
    }

    fn root(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }

    fn program(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "SaveState.exe"
        } else {
            "SaveState.AppImage"
        };
        let path = self.root().join("app").join(name);
        if !path.exists() {
            fs::write(&path, b"old").expect("program");
        }
        path
    }

    fn run(&self, server: &FakeGitHub, key: &str, args: &[&str]) -> Output {
        let root = self.root();
        Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
            .arg("--config-dir")
            .arg(root.join("config"))
            .arg("--sandbox")
            .arg(&root)
            .args(args)
            .arg("--exe")
            .arg(self.program())
            .env("SAVESTATE_UPDATER_TEST_API", server.api_base())
            .env("SAVESTATE_UPDATER_TEST_PUBLIC_KEY", key)
            .env("SAVESTATE_UPDATER_TEST_VERSION", "4.0.0")
            .env("SAVESTATE_UPDATER_TEST_NO_AUTHENTICODE", "1")
            .output()
            .expect("run savestate-cli")
    }
}

fn publish(server: &FakeGitHub, tag: &str, program: &[u8]) {
    if cfg!(windows) {
        server.publish_windows(tag, program);
    } else {
        server.publish_appimage(tag, program);
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn check_prints_the_newer_release() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let sandbox = Sandbox::new();
    let output = sandbox.run(&server, TEST_PUBLIC_KEY, &["update", "check"]);
    assert!(output.status.success(), "{}", text(&output));
    let out = text(&output);
    assert!(out.contains("This SaveState: 4.0.0"), "{out}");
    assert!(out.contains("Newest release: v4.1"), "{out}");
    assert!(out.contains("newer"), "{out}");

    let output = sandbox.run(&server, TEST_PUBLIC_KEY, &["update", "check", "--json"]);
    let view: Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(view["latest"], "v4.1");
    assert_eq!(view["newer"], true);
    assert_eq!(view["install"]["canInstall"], true);
}

#[test]
fn install_without_yes_changes_nothing() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let sandbox = Sandbox::new();
    let output = sandbox.run(&server, TEST_PUBLIC_KEY, &["update", "install"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("--yes"));
    assert_eq!(fs::read(sandbox.program()).expect("program"), b"old");
    // Only the API was asked; nothing was downloaded.
    assert_eq!(server.requests(), [FakeGitHub::latest_path()]);
}

#[test]
fn install_with_yes_replaces_the_program() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new program");
    let sandbox = Sandbox::new();
    let output = sandbox.run(&server, TEST_PUBLIC_KEY, &["update", "install", "--yes"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("Updated"), "{}", text(&output));
    let program = sandbox.program();
    assert_eq!(fs::read(&program).expect("new"), b"new program");
    let mut previous = program.into_os_string();
    previous.push(".old");
    assert_eq!(fs::read(Path::new(&previous)).expect("old kept"), b"old");
}

#[test]
fn install_with_the_wrong_key_fails_and_changes_nothing() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new program");
    let sandbox = Sandbox::new();
    let output = sandbox.run(&server, OTHER_PUBLIC_KEY, &["update", "install", "--yes"]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(
        text(&output).contains("updateBadSignature"),
        "{}",
        text(&output)
    );
    assert_eq!(fs::read(sandbox.program()).expect("old"), b"old");
    let names: Vec<_> = fs::read_dir(sandbox.root().join("app"))
        .expect("dir")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
}

#[test]
fn update_needs_an_action() {
    let output = Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
        .arg("update")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(2));
}
