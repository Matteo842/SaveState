//! `--backup`, `shortcut`, `playnite-script`, `heroic-script`, `autostart`
//! and `open-folder`, run as the real binary inside a temporary sandbox.
//! The per-user folders point into the sandbox; the shortcut goes into a
//! folder of the sandbox (never the real desktop) and `autostart on/off`
//! is only run where it is a file inside the sandbox (Linux) — on Windows
//! the test checks that the sandbox refuses the registry.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::json;
use ss_service::SANDBOX_MARKER_FILE_NAME;

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let sandbox = Self {
            dir: tempfile::tempdir().expect("sandbox"),
        };
        let root = sandbox.root();
        for folder in ["config", "backups", "desktop", "home", "xdg-config", "app"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let saves = root.join("saves/celeste");
        fs::create_dir_all(&saves).expect("mkdir");
        fs::write(saves.join("slot1.sav"), "celeste").expect("save");
        let settings = json!({
            "backup_base_dir": root.join("backups"),
            "max_backups": 2,
            "check_free_space_enabled": false
        });
        fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-12T10:00:00"},
            "profiles": {
                "Celeste": {"paths": [saves], "backup_folder_name": "Celeste"}
            }
        });
        fs::write(
            root.join("config/game_save_profiles.json"),
            profiles.to_string(),
        )
        .expect("profiles");
        fs::write(sandbox.exe(), b"").expect("exe");
        sandbox
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    /// A stand-in for the window program.
    fn exe(&self) -> PathBuf {
        self.root().join("app").join(if cfg!(windows) {
            "SaveState.exe"
        } else {
            "SaveState"
        })
    }

    fn run(&self, args: &[&str]) -> Output {
        let home = self.root().join("home");
        Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
            .arg("--config-dir")
            .arg(self.root().join("config"))
            .arg("--sandbox")
            .arg(self.root())
            .args(args)
            .env("LOCALAPPDATA", &home)
            .env("XDG_DATA_HOME", &home)
            .env("XDG_CONFIG_HOME", self.root().join("xdg-config"))
            .env("HOME", &home)
            .env_remove("APPIMAGE")
            .env_remove("FLATPAK_ID")
            .env_remove("SNAP")
            .output()
            .expect("run")
    }

    fn ok(&self, args: &[&str], code: i32) -> String {
        let output = self.run(args);
        let stdout = String::from_utf8(output.stdout).expect("utf-8");
        let stderr = String::from_utf8(output.stderr).expect("utf-8");
        assert_eq!(
            output.status.code(),
            Some(code),
            "{args:?}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        stdout + &stderr
    }
}

#[test]
fn backup_as_the_shortcuts_run_it() {
    let sandbox = Sandbox::new();
    let out = sandbox.ok(&["--backup", "Celeste"], 0);
    assert!(out.contains("OK Celeste: "), "{out}");
    assert_eq!(
        fs::read_dir(sandbox.root().join("backups/Celeste"))
            .expect("backups")
            .count(),
        1
    );
    let out = sandbox.ok(&["--backup", "Nobody"], 1);
    assert!(out.contains("[unknownProfile]"), "{out}");
}

/// `--config-dir config --sandbox .` typed inside the sandbox folder: the
/// relative paths are taken from the current folder (they were refused as
/// "outside the sandbox" before).
#[test]
fn relative_folders_work_with_the_sandbox() {
    let sandbox = Sandbox::new();
    let home = sandbox.root().join("home");
    let output = Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
        .current_dir(sandbox.root())
        .args([
            "--config-dir",
            "config",
            "--sandbox",
            ".",
            "--backup",
            "Celeste",
        ])
        .env("LOCALAPPDATA", &home)
        .env("XDG_DATA_HOME", &home)
        .env("HOME", &home)
        .output()
        .expect("run");
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(text.contains("OK Celeste: "), "{text}");
}

#[test]
fn shortcut_into_a_sandbox_folder() {
    let sandbox = Sandbox::new();
    let desktop = sandbox.root().join("desktop");
    let exe = sandbox.exe();
    let out = sandbox.ok(
        &[
            "shortcut",
            "Celeste",
            "--folder",
            desktop.to_str().expect("path"),
            "--exe",
            exe.to_str().expect("path"),
        ],
        0,
    );
    assert!(out.starts_with("Shortcut written: "), "{out}");
    let name = if cfg!(windows) {
        "Backup - Celeste.lnk"
    } else {
        "SaveState-Backup-Celeste.desktop"
    };
    assert!(desktop.join(name).is_file(), "{out}");
    // Outside the sandbox: refused.
    let outside = tempfile::tempdir().expect("tempdir");
    let out = sandbox.ok(
        &[
            "shortcut",
            "Celeste",
            "--folder",
            outside.path().to_str().expect("path"),
            "--exe",
            exe.to_str().expect("path"),
        ],
        1,
    );
    assert!(out.contains("[outsideSandbox]"), "{out}");
    assert_eq!(fs::read_dir(outside.path()).expect("list").count(), 0);
}

#[test]
fn launcher_scripts() {
    let sandbox = Sandbox::new();
    let exe = sandbox.exe();
    let exe_text = exe.to_str().expect("path");
    let out = sandbox.ok(&["playnite-script", "Celeste", "--exe", exe_text], 0);
    assert_eq!(
        out.trim_end(),
        format!(
            "Start-Process -FilePath \"{exe_text}\" -ArgumentList '--backup \"Celeste\"' -WindowStyle Hidden"
        )
    );
    let out = sandbox.ok(&["heroic-script", "Celeste", "--exe", exe_text], 0);
    assert!(out.starts_with("Heroic script written: "), "{out}");
    let scripts = sandbox.root().join("backups/.savestate/scripts");
    assert_eq!(fs::read_dir(&scripts).expect("scripts").count(), 1);
}

#[test]
fn autostart_with_the_sandbox() {
    let sandbox = Sandbox::new();
    let exe = sandbox.exe();
    let exe_text = exe.to_str().expect("path");
    if cfg!(windows) {
        // The Run key is outside every sandbox: refused, nothing written.
        let out = sandbox.ok(&["autostart", "on", "--exe", exe_text], 1);
        assert!(out.contains("[notWithSandbox]"), "{out}");
    } else {
        let out = sandbox.ok(&["autostart", "on", "--exe", exe_text], 0);
        assert!(out.starts_with("Start with the system: on"), "{out}");
        let file = sandbox
            .root()
            .join("xdg-config/autostart/SaveState.desktop");
        assert!(file.is_file());
        let out = sandbox.ok(&["autostart", "status", "--exe", exe_text], 0);
        assert!(out.starts_with("Start with the system: on"), "{out}");
        sandbox.ok(&["autostart", "off", "--exe", exe_text], 0);
        assert!(!file.exists());
    }
}

#[test]
fn open_folder_prints_without_opening() {
    let sandbox = Sandbox::new();
    let out = sandbox.ok(&["open-folder", "Celeste", "--saves", "--print"], 0);
    assert_eq!(
        PathBuf::from(out.trim_end()),
        sandbox.root().join("saves/celeste")
    );
    let out = sandbox.ok(&["open-folder", "--print"], 0);
    assert_eq!(
        PathBuf::from(out.trim_end()),
        sandbox.root().join("backups")
    );
}
