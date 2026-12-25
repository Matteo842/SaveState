//! `savestate-cli auto-backup ...` on a temporary sandbox. `run` is started
//! as a child process of the test and killed by the test: no other process
//! is ever stopped or signalled.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use ss_cloud_testkit::WebDavServer;
use ss_service::{AppService, SANDBOX_MARKER_FILE_NAME, ServiceConfig};

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    /// One profile, "Alpha", backed up every minute when its saves change.
    fn new() -> Self {
        let sandbox = Self {
            dir: tempfile::tempdir().expect("sandbox"),
        };
        let root = sandbox.root();
        fs::create_dir_all(sandbox.config()).expect("sandbox");
        fs::create_dir_all(sandbox.backups()).expect("sandbox");
        fs::create_dir_all(root.join("saves/alpha")).expect("sandbox");
        fs::write(root.join("saves/alpha/slot1.sav"), "level 3").expect("sandbox");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("sandbox");
        let settings = json!({
            "backup_base_dir": sandbox.backups(),
            "max_backups": 5,
            "check_free_space_enabled": false
        });
        fs::write(sandbox.config().join("settings.json"), settings.to_string()).expect("sandbox");
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Alpha": {
                "paths": [root.join("saves/alpha")],
                "backup_folder_name": "Alpha",
                "auto_backup": {"enabled": true, "mode": "interval_changed", "interval_minutes": 1}
            }}
        });
        fs::write(
            sandbox.config().join("game_save_profiles.json"),
            profiles.to_string(),
        )
        .expect("sandbox");
        sandbox
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn config(&self) -> PathBuf {
        self.root().join("config")
    }

    fn backups(&self) -> PathBuf {
        self.root().join("backups")
    }

    fn command(&self, args: &[&str]) -> Command {
        let home = self.root().join("home");
        let mut command = Command::new(env!("CARGO_BIN_EXE_savestate-cli"));
        command
            .arg("--config-dir")
            .arg(self.config())
            .arg("--sandbox")
            .arg(self.root())
            .args(args)
            .env("LOCALAPPDATA", &home)
            .env("XDG_DATA_HOME", &home)
            .env("HOME", &home)
            .env_remove("APPIMAGE");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("savestate-cli")
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Kills the child even when an assertion fails.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn status_shows_what_would_run_and_changes_nothing() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["auto-backup", "status"]);
    let printed = text(&output);
    assert!(output.status.success(), "{printed}");
    assert!(
        printed.contains("Alpha: every 1 min, if the saves changed"),
        "{printed}"
    );
    assert!(
        printed.contains("changed since the last backup"),
        "{printed}"
    );
    assert!(printed.contains("periodic sync: off"), "{printed}");

    let output = sandbox.run(&["auto-backup", "status", "--json"]);
    assert!(output.status.success(), "{}", text(&output));
    let view: Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(view["profiles"][0]["name"], "Alpha");
    assert_eq!(view["profiles"][0]["mode"], "interval_changed");
    assert_eq!(view["profiles"][0]["changed"], true);
    assert_eq!(view["cloud"]["startupSync"], false);

    // Looking made no backup and no lock file.
    assert_eq!(fs::read_dir(sandbox.backups()).expect("backups").count(), 0);
    assert!(!sandbox.config().join("auto_backup.lock").exists());
}

#[test]
fn run_refuses_to_start_twice() {
    let sandbox = Sandbox::new();
    let service = AppService::open(ServiceConfig {
        config_dir: Some(sandbox.config()),
        sandbox_root: Some(sandbox.root().to_path_buf()),
    })
    .expect("open");
    let _lock = service.lock_auto_backup().expect("lock");
    let output = sandbox.run(&["auto-backup", "run"]);
    let printed = text(&output);
    assert_eq!(output.status.code(), Some(1), "{printed}");
    assert!(printed.contains("autoBackupRunning"), "{printed}");
    assert_eq!(fs::read_dir(sandbox.backups()).expect("backups").count(), 0);
}

/// The first look at the saves comes one interval after the start (as in
/// 3.x), so this test waits for the cloud sync at startup instead: it runs
/// at once and shows that the real loop starts jobs and prints them. The
/// backups themselves run through the service in `ss-service`'s tests.
#[test]
fn run_starts_the_sync_at_startup_and_prints_it() {
    let remote = tempfile::tempdir().expect("remote");
    let server = WebDavServer::start(remote.path());
    let sandbox = Sandbox::new();
    let cloud = json!({
        "active_provider": "webdav",
        "webdav_url": server.url(),
        "auto_sync_on_startup": true
    });
    fs::write(
        sandbox.config().join("cloud_settings.json"),
        cloud.to_string(),
    )
    .expect("cloud");
    let mut child = sandbox
        .command(&["auto-backup", "run"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("savestate-cli");
    let stdout = child.stdout.take().expect("stdout");
    let _running = Running(child);
    let (lines, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let mut printed = Vec::new();
    while !printed
        .iter()
        .any(|line: &String| line.contains("Sync at startup: done"))
    {
        match receive.recv_timeout(Duration::from_secs(30)) {
            Ok(line) => printed.push(line),
            Err(error) => panic!("no sync within 30 s ({error}):\n{}", printed.join("\n")),
        }
    }
    let all = printed.join("\n");
    assert!(all.contains("Cloud sync at startup: on"), "{all}");
    assert!(all.contains("Press Ctrl+C to stop."), "{all}");
    assert!(all.contains("Watching: Alpha"), "{all}");
    assert!(sandbox.config().join("auto_backup.lock").is_file());
}
