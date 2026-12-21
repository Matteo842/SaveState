//! `lock`, `unlock` and `delete-backup`, run as the real binary on a
//! temporary sandbox with two backups made by `backup`.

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
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::create_dir_all(root.join("backups")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let saves = root.join("saves/celeste");
        fs::create_dir_all(&saves).expect("mkdir");
        fs::write(saves.join("slot1.sav"), "celeste").expect("save");
        let settings = json!({
            "backup_base_dir": root.join("backups"),
            "max_backups": 5,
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
        sandbox
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn run(&self, args: &[&str], code: i32) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_savestate-cli"));
        command.arg("--config-dir").arg(self.root().join("config"));
        // `backup` does not take --sandbox (it does not go through ss-service).
        if args.first() != Some(&"backup") {
            command.arg("--sandbox").arg(self.root());
        }
        let output: Output = command.args(args).output().expect("run");
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{args:?}\n{text}");
        text
    }

    /// Backups of Celeste, oldest first.
    fn backups(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = fs::read_dir(self.root().join("backups/Celeste"))
            .map_or_else(
                |_| Vec::new(),
                |entries| entries.map(|entry| entry.expect("entry").path()).collect(),
            );
        paths.sort();
        paths
    }
}

fn text(path: &Path) -> &str {
    path.to_str().expect("path")
}

#[test]
fn lock_delete_and_unlock() {
    let sandbox = Sandbox::new();
    // Two backups in a row: the second one gets the next second.
    sandbox.run(&["backup", "Celeste"], 0);
    sandbox.run(&["backup", "Celeste"], 0);
    let backups = sandbox.backups();
    assert_eq!(backups.len(), 2, "{backups:?}");
    let (old, new) = (&backups[0], &backups[1]);

    let out = sandbox.run(&["lock", "Celeste", text(old)], 0);
    assert!(out.starts_with("Locked: "), "{out}");
    let locks = fs::read_to_string(sandbox.root().join("config/locked_backups.json"))
        .expect("locked_backups.json");
    assert!(locks.contains("Backup_Celeste_"), "{locks}");

    // Without --yes nothing changes.
    let out = sandbox.run(&["delete-backup", "Celeste", text(old), text(new)], 0);
    assert!(out.contains("would keep (locked)"), "{out}");
    assert!(out.contains("Nothing was changed"), "{out}");
    assert_eq!(sandbox.backups().len(), 2);

    // The locked one is kept, so the exit code says not everything went.
    let out = sandbox.run(
        &["delete-backup", "Celeste", text(old), text(new), "--yes"],
        1,
    );
    assert!(out.contains("deleted "), "{out}");
    assert!(out.contains("(locked: unlock it first)"), "{out}");
    assert_eq!(sandbox.backups(), std::slice::from_ref(old));

    sandbox.run(&["unlock", "Celeste"], 0);
    sandbox.run(&["delete-backup", "Celeste", text(old), "--yes"], 0);
    assert_eq!(sandbox.backups(), Vec::<PathBuf>::new());
}

#[test]
fn only_backups_of_the_profile_are_accepted() {
    let sandbox = Sandbox::new();
    let save = sandbox.root().join("saves/celeste/slot1.sav");
    let out = sandbox.run(&["lock", "Celeste", text(&save)], 1);
    assert!(out.contains("[notABackup]"), "{out}");
    let out = sandbox.run(&["delete-backup", "Celeste", text(&save), "--yes"], 1);
    assert!(out.contains("[notABackup]"), "{out}");
    assert!(save.is_file());
    let out = sandbox.run(&["unlock", "Nobody"], 1);
    assert!(out.contains("no profile named"), "{out}");
}
