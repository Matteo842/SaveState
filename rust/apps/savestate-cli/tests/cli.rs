//! Runs the real `savestate-cli` binary and checks its output.
//!
//! Every command that reads a configuration gets `--config-dir` inside a
//! temporary folder, and the per-user folders (`LOCALAPPDATA`, `HOME`, ...)
//! point there too: nothing here can see or change a real configuration.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
}

#[test]
fn version_prints_package_version() {
    let output = cli().arg("--version").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("savestate-cli {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn no_arguments_prints_usage() {
    let output = cli().output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("Usage: savestate-cli"));
}

#[test]
fn unknown_argument_fails_with_exit_code_2() {
    let output = cli().arg("--does-not-exist").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("unknown argument: --does-not-exist"));
}

/// A temporary root with `config/`, `saves/` and `backups/`.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    /// Settings with the backup folder inside the sandbox and no free-space
    /// check (the temporary disk may be small).
    fn new() -> Self {
        let sandbox = Self {
            dir: tempfile::tempdir().expect("sandbox"),
        };
        fs::create_dir_all(sandbox.config()).expect("sandbox");
        let settings = json!({
            "backup_base_dir": sandbox.backups(),
            "max_backups": 2,
            "max_source_size_mb": 50,
            "compression_mode": "standard",
            "check_free_space_enabled": false,
            "portable_config_only": false,
        });
        fs::write(
            sandbox.config().join("settings.json"),
            serde_json::to_string_pretty(&settings).expect("sandbox"),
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

    /// `<root>/saves/<relative>` with `text` in it.
    fn save(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.root().join("saves").join(relative);
        fs::create_dir_all(path.parent().expect("sandbox")).expect("sandbox");
        fs::write(&path, text).expect("sandbox");
        path
    }

    /// `game_save_profiles.json` in the 3.x v1 layout.
    fn profiles(&self, profiles: &Value) {
        let file = json!({
            "__metadata__": { "version": 1, "saved_at": "2026-12-12T10:00:00" },
            "profiles": profiles,
        });
        fs::write(
            self.config().join("game_save_profiles.json"),
            serde_json::to_string_pretty(&file).expect("sandbox"),
        )
        .expect("sandbox");
    }

    fn run(&self, args: &[&str]) -> Output {
        let home = self.root().join("home");
        cli()
            .arg("--config-dir")
            .arg(self.config())
            .args(args)
            .env("LOCALAPPDATA", &home)
            .env("XDG_DATA_HOME", &home)
            .env("HOME", &home)
            .env_remove("APPIMAGE")
            .output()
            .expect("sandbox")
    }

    /// Runs and checks the exit code; returns what was printed.
    fn ok(&self, args: &[&str], code: i32) -> String {
        let output = self.run(args);
        let stdout = String::from_utf8(output.stdout).expect("sandbox");
        let stderr = String::from_utf8(output.stderr).expect("sandbox");
        assert_eq!(
            output.status.code(),
            Some(code),
            "{args:?}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        stdout + &stderr
    }

    fn zips_of(&self, folder: &str) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.backups().join(folder)) else {
            return Vec::new();
        };
        let mut zips: Vec<PathBuf> = entries
            .map(|entry| entry.expect("sandbox").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "zip"))
            .collect();
        zips.sort();
        zips
    }

    /// Every file of the sandbox with its content, to prove nothing changed.
    /// Every file but the log, where each command leaves its lines.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut found = BTreeMap::new();
        let mut pending = vec![self.root().to_path_buf()];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(&folder).expect("sandbox") {
                let path = entry.expect("sandbox").path();
                if path == self.root().join("config/logs") {
                    continue;
                }
                if path.is_dir() {
                    found.insert(path.clone(), Vec::new());
                    pending.push(path);
                } else {
                    found.insert(path.clone(), fs::read(&path).expect("sandbox"));
                }
            }
        }
        found
    }
}

#[test]
fn a_profile_is_backed_up_listed_and_restored() {
    let sandbox = Sandbox::new();
    let slot = sandbox.save("Lantern Keep/slot1.sav", "level 3");
    let folder = slot.parent().unwrap().to_path_buf();
    sandbox.profiles(&json!({ "Lantern Keep": { "paths": [folder] } }));

    let printed = sandbox.ok(&["backup", "Lantern Keep"], 0);
    assert!(printed.contains("OK Lantern Keep"), "{printed}");
    let zips = sandbox.zips_of("Lantern Keep");
    assert_eq!(zips.len(), 1);

    let printed = sandbox.ok(&["list"], 0);
    assert!(
        printed.contains("Lantern Keep - 1 backup(s), newest"),
        "{printed}"
    );
    let printed = sandbox.ok(&["list", "Lantern Keep"], 0);
    assert!(
        printed.contains(&zips[0].display().to_string()),
        "{printed}"
    );

    fs::write(&slot, "level 1").unwrap();
    // Without --yes: shown, not done.
    let printed = sandbox.ok(&["restore", "Lantern Keep"], 0);
    assert!(printed.contains("will be replaced"), "{printed}");
    assert!(printed.contains("Run again with --yes"), "{printed}");
    assert_eq!(fs::read_to_string(&slot).unwrap(), "level 1");

    let printed = sandbox.ok(&["restore", "Lantern Keep", "--yes"], 0);
    assert!(printed.contains("OK Lantern Keep"), "{printed}");
    assert_eq!(fs::read_to_string(&slot).unwrap(), "level 3");
}

#[test]
fn a_given_archive_is_restored_and_rotation_keeps_the_limit() {
    let sandbox = Sandbox::new();
    let save = sandbox.save("Star Courier/profile.dat", "first");
    sandbox.profiles(&json!({ "Star Courier": { "paths": [save] } }));

    sandbox.ok(&["backup", "Star Courier"], 0);
    let first = sandbox.zips_of("Star Courier").remove(0);
    for text in ["second", "third"] {
        // Backup names have a one-second resolution.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(&save, text).unwrap();
        sandbox.ok(&["backup", "Star Courier"], 0);
    }
    let zips = sandbox.zips_of("Star Courier");
    assert_eq!(zips.len(), 2, "max_backups is 2");
    assert!(!zips.contains(&first));

    let oldest_kept = zips[0].to_str().unwrap().to_owned();
    sandbox.ok(
        &[
            "restore",
            "Star Courier",
            "--archive",
            &oldest_kept,
            "--yes",
        ],
        0,
    );
    assert_eq!(fs::read_to_string(&save).unwrap(), "second");
}

#[test]
fn backup_all_goes_on_after_a_skipped_profile() {
    let sandbox = Sandbox::new();
    let good = sandbox.save("Moss Rally/save.dat", "ok");
    let gone = sandbox.root().join("saves").join("Uninstalled");
    let partial = sandbox.save("Tidewatch/save.dat", "ok");
    sandbox.profiles(&json!({
        "Moss Rally": { "paths": [good] },
        "Uninstalled": { "paths": [gone] },
        "Tidewatch": { "paths": [partial, sandbox.root().join("saves").join("Tidewatch extra")] },
    }));

    let printed = sandbox.ok(&["backup", "--all"], 1);
    assert!(
        printed.contains("SKIPPED Uninstalled: 1 save path(s) not found"),
        "{printed}"
    );
    assert!(printed.contains("SKIPPED Tidewatch"), "{printed}");
    assert!(printed.contains("OK Moss Rally"), "{printed}");
    assert_eq!(sandbox.zips_of("Tidewatch").len(), 0);

    // Going on without the missing path, as the 3.x button does.
    let printed = sandbox.ok(&["backup", "Tidewatch", "--skip-missing"], 0);
    assert!(printed.contains("OK Tidewatch"), "{printed}");
}

#[test]
fn a_group_is_backed_up_and_restored_through_its_members() {
    let sandbox = Sandbox::new();
    let first = sandbox.save("Dust Rally/save.dat", "dust");
    let second = sandbox.save("Moss Rally/save.dat", "moss");
    sandbox.profiles(&json!({
        "Rally Pack": { "type": "group", "profiles": ["Dust Rally", "Moss Rally"] },
        "Dust Rally": { "paths": [first], "member_of_group": "Rally Pack" },
        "Moss Rally": { "paths": [second], "member_of_group": "Rally Pack" },
    }));

    sandbox.ok(&["backup", "Rally Pack"], 0);
    assert_eq!(sandbox.zips_of("Dust Rally").len(), 1);
    assert_eq!(sandbox.zips_of("Moss Rally").len(), 1);
    let printed = sandbox.ok(&["list"], 0);
    assert!(
        printed.contains("Rally Pack (group)\n  Dust Rally - 1 backup(s)"),
        "{printed}"
    );

    fs::write(&first, "lost").unwrap();
    fs::write(&second, "lost").unwrap();
    sandbox.ok(&["restore", "Rally Pack", "--yes"], 0);
    assert_eq!(fs::read_to_string(&first).unwrap(), "dust");
    assert_eq!(fs::read_to_string(&second).unwrap(), "moss");
}

#[test]
fn an_unknown_name_stops_before_any_backup() {
    let sandbox = Sandbox::new();
    let save = sandbox.save("Game/save.dat", "x");
    sandbox.profiles(&json!({ "Game": { "paths": [save] } }));
    let printed = sandbox.ok(&["backup", "Game", "Nope"], 1);
    assert!(printed.contains("no profile named \"Nope\""), "{printed}");
    assert_eq!(sandbox.zips_of("Game").len(), 0);
}

#[test]
fn export_json_shows_what_was_read() {
    let sandbox = Sandbox::new();
    let save = sandbox.save("Game/save.dat", "x");
    sandbox.profiles(&json!({
        "Pack": { "type": "group", "profiles": ["Game"] },
        "Game": {
            "paths": [save],
            "member_of_group": "Pack",
            "use_profile_overrides": true,
            "overrides": { "max_backups": 7 },
        },
    }));
    let printed = sandbox.ok(&["export-json"], 0);
    let exported: Value = serde_json::from_str(&printed).unwrap();
    assert_eq!(exported["config"]["kind"], "explicit");
    assert_eq!(exported["settings"]["first_launch"], false);
    assert_eq!(
        exported["settings"]["backup_base_dir"],
        sandbox.backups().to_string_lossy().as_ref()
    );
    assert_eq!(
        exported["profiles"]["Pack"]["group_members"],
        json!(["Game"])
    );
    let game = &exported["profiles"]["Game"];
    assert_eq!(game["visible"], false);
    assert_eq!(game["handler"], "generic");
    assert_eq!(game["backup_folder_name"], "Game");
    assert_eq!(game["effective"]["max_backups"], 7);
    assert_eq!(game["effective"]["max_source_size_mb"], 50);
}

#[test]
fn doctor_reports_what_a_crash_left_behind() {
    let sandbox = Sandbox::new();
    let save = sandbox.save("Game/save.dat", "x");
    let folder = save.parent().unwrap().to_path_buf();
    sandbox.profiles(&json!({ "Game": { "paths": [folder] } }));
    let staging = sandbox
        .root()
        .join("saves")
        .join(".savestate-pending-0123456789ab");
    fs::create_dir_all(&staging).unwrap();
    let unfinished = sandbox
        .backups()
        .join("Game")
        .join("Backup_Game_20261212_170550.zip.tmp");
    fs::create_dir_all(unfinished.parent().unwrap()).unwrap();
    fs::write(&unfinished, "half").unwrap();

    let printed = sandbox.ok(&["doctor"], 0);
    assert!(printed.contains(&format!("savestate-cli {}", env!("CARGO_PKG_VERSION"))));
    assert!(printed.contains("settings.json: read"), "{printed}");
    assert!(printed.contains("Profiles: 1 with saves"), "{printed}");
    assert!(
        printed.contains(&staging.display().to_string()),
        "{printed}"
    );
    assert!(
        printed.contains(&unfinished.display().to_string()),
        "{printed}"
    );
}

#[test]
fn doctor_shows_the_cloud_and_the_last_errors_without_secrets() {
    let sandbox = Sandbox::new();
    sandbox.profiles(&json!({ "Gone": { "paths": [sandbox.root().join("saves/none")] } }));
    let config = sandbox.root().join("config");
    assert!(
        config.join("settings.json").is_file(),
        "the folder of the fixture"
    );
    fs::write(
        config.join("cloud_settings.json"),
        json!({
            "active_provider": "webdav", "webdav_url": "https://nas.example/dav",
            "webdav_username": "matteo", "webdav_password": "hunter2Secret",
            "auto_sync_enabled": true, "auto_sync_interval_hours": 12
        })
        .to_string(),
    )
    .unwrap();
    let printed = sandbox.ok(&["doctor"], 0);
    assert!(
        printed.contains("Cloud: webdav, periodic sync every 12 h"),
        "{printed}"
    );
    assert!(
        printed.contains("Last errors in the log: none"),
        "{printed}"
    );

    // A failure of any command is found there afterwards.
    sandbox.ok(&["backup", "Nobody"], 1);
    let printed = sandbox.ok(&["doctor"], 0);
    assert!(printed.contains(" - ERROR - [cli "), "{printed}");
    assert!(printed.contains("Nobody"), "{printed}");
    for secret in ["hunter2Secret", "nas.example", "matteo"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    let log = fs::read_to_string(config.join("logs/savestate.log")).unwrap();
    assert!(log.contains("Nobody"));
}

#[test]
fn reading_commands_change_nothing() {
    let sandbox = Sandbox::new();
    let save = sandbox.save("Game/save.dat", "x");
    sandbox.profiles(&json!({ "Game": { "paths": [save.clone()] } }));
    sandbox.ok(&["backup", "Game"], 0);
    fs::write(&save, "changed").unwrap();

    let before = sandbox.snapshot();
    for args in [
        &["list"][..],
        &["list", "Game"],
        &["export-json"],
        &["doctor"],
        &["restore", "Game"],
    ] {
        sandbox.ok(args, 0);
    }
    assert!(
        sandbox.snapshot() == before,
        "a reading command changed the sandbox"
    );
}

#[test]
fn wrong_usage_exits_with_2() {
    let sandbox = Sandbox::new();
    for args in [
        &["backup"][..],
        &["restore"],
        &["restore", "A", "B"],
        &["list", "--archive", "x.zip"],
        &["frobnicate"],
    ] {
        // A short hint, not the whole help.
        let printed = sandbox.ok(args, 2);
        assert!(printed.contains("savestate-cli --help"), "{printed}");
        assert!(!printed.contains("Usage: savestate-cli"), "{printed}");
    }
}
