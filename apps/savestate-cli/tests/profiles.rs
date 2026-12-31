//! `detect`, `new-profile`, `delete-profile`, `group`, `import-config`,
//! `portable`, `games`, `steam-games`, `steam-cloud`, `minecraft` and the restore of
//! a loose zip, run as the real binary on a temporary sandbox.
//!
//! Every folder the commands look at (the per-user folders, Steam, the
//! program folder) points inside the sandbox; the Steam store is never
//! asked (its answers come from the cache file).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use ss_service::SANDBOX_MARKER_FILE_NAME;

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    /// Alpha and Beta, each with one save file.
    fn new() -> Self {
        let sandbox = Self {
            dir: tempfile::tempdir().expect("sandbox"),
        };
        let root = sandbox.root();
        for folder in ["config", "backups", "home", "appdata", "local", "public"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        for game in ["alpha", "beta"] {
            let saves = root.join("saves").join(game);
            fs::create_dir_all(&saves).expect("mkdir");
            fs::write(saves.join("slot1.sav"), format!("{game} v1")).expect("save");
        }
        sandbox.write(
            "config/settings.json",
            &json!({
                "backup_base_dir": root.join("backups"),
                "max_backups": 5,
                "check_free_space_enabled": false
            }),
        );
        sandbox.write(
            "config/game_save_profiles.json",
            &json!({
                "__metadata__": {"version": 1, "saved_at": "2026-12-12T10:00:00"},
                "profiles": {
                    "Alpha": {"paths": [root.join("saves/alpha")], "backup_folder_name": "Alpha"},
                    "Beta": {"paths": [root.join("saves/beta")], "backup_folder_name": "Beta"}
                }
            }),
        );
        sandbox
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, relative: &str, value: &Value) {
        let path = self.root().join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, value.to_string()).expect("write");
    }

    fn read(&self, relative: &str) -> Value {
        serde_json::from_slice(&fs::read(self.root().join(relative)).expect("read")).expect("json")
    }

    /// Runs with `--config-dir` and `--sandbox`, every per-user folder in
    /// the sandbox; checks the exit code, returns what was printed.
    fn run(&self, args: &[&str], code: i32) -> String {
        let root = self.root();
        let home = root.join("home");
        let output = Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
            .arg("--config-dir")
            .arg(root.join("config"))
            .arg("--sandbox")
            .arg(root)
            .args(args)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("HOMEDRIVE", "")
            .env("HOMEPATH", &home)
            .env("USERNAME", "tester")
            .env("APPDATA", root.join("appdata"))
            .env("LOCALAPPDATA", root.join("local"))
            .env("PUBLIC", root.join("public"))
            .env("XDG_DATA_HOME", root.join("local"))
            .env("XDG_CONFIG_HOME", root.join("appdata"))
            .env_remove("APPIMAGE")
            .env_remove("GAMES")
            .output()
            .expect("run");
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{args:?}\n{text}");
        text
    }

    fn profile_names(&self) -> Vec<String> {
        let file = self.read("config/game_save_profiles.json");
        let mut names: Vec<String> = file["profiles"]
            .as_object()
            .map_or_else(Vec::new, |profiles| profiles.keys().cloned().collect());
        names.sort();
        names
    }

    fn zips(&self, folder: &str) -> Vec<PathBuf> {
        let mut zips: Vec<PathBuf> = fs::read_dir(self.root().join("backups").join(folder))
            .map_or_else(
                |_| Vec::new(),
                |entries| entries.map(|entry| entry.expect("entry").path()).collect(),
            );
        zips.retain(|path| path.extension().is_some_and(|extension| extension == "zip"));
        zips.sort();
        zips
    }
}

fn text(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

#[test]
fn every_command_refuses_a_configuration_outside_the_sandbox() {
    let sandbox = Sandbox::new();
    let other = tempfile::tempdir().expect("temp dir");
    let output = Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
        .arg("--config-dir")
        .arg(sandbox.root().join("config"))
        .arg("--sandbox")
        .arg(other.path())
        .arg("list")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let printed = String::from_utf8_lossy(&output.stderr);
    assert!(printed.contains("outsideSandbox"), "{printed}");
}

#[test]
fn backup_list_and_restore_take_the_sandbox() {
    let sandbox = Sandbox::new();
    let printed = sandbox.run(&["backup", "Alpha"], 0);
    assert!(printed.contains("OK Alpha"), "{printed}");
    let printed = sandbox.run(&["list"], 0);
    assert!(printed.contains("Alpha - 1 backup(s)"), "{printed}");
    fs::write(sandbox.root().join("saves/alpha/slot1.sav"), "alpha v2").expect("change");
    let printed = sandbox.run(&["restore", "Alpha", "--yes"], 0);
    assert!(printed.contains("OK Alpha"), "{printed}");
    assert_eq!(
        fs::read_to_string(sandbox.root().join("saves/alpha/slot1.sav")).expect("read"),
        "alpha v1"
    );
}

#[test]
fn a_loose_zip_is_restored_to_the_folders_of_its_manifest() {
    let sandbox = Sandbox::new();
    sandbox.run(&["backup", "Alpha"], 0);
    let zip = sandbox.zips("Alpha").remove(0);
    sandbox.run(&["delete-profile", "Alpha", "--yes"], 0);
    fs::write(sandbox.root().join("saves/alpha/slot1.sav"), "alpha v2").expect("change");

    let printed = sandbox.run(&["restore", "--archive", text(&zip)], 0);
    assert!(printed.contains("Alpha <- "), "{printed}");
    assert!(printed.contains("Run again with --yes"), "{printed}");
    let printed = sandbox.run(&["restore", "--archive", text(&zip), "--yes"], 0);
    assert!(printed.contains("OK Alpha"), "{printed}");
    assert_eq!(
        fs::read_to_string(sandbox.root().join("saves/alpha/slot1.sav")).expect("read"),
        "alpha v1"
    );
}

#[test]
fn new_profile_and_delete_profile() {
    let sandbox = Sandbox::new();
    let saves = sandbox.root().join("saves/gamma");
    fs::create_dir_all(&saves).expect("mkdir");
    let printed = sandbox.run(&["new-profile", "Gamma", text(&saves)], 0);
    assert!(printed.contains("Profile created: Gamma"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta", "Gamma"]);
    sandbox.run(&["new-profile", "Gamma", text(&saves)], 1);

    let printed = sandbox.run(&["delete-profile", "Gamma"], 0);
    assert!(printed.contains("Nothing was changed"), "{printed}");
    assert_eq!(sandbox.profile_names().len(), 3);
    let printed = sandbox.run(&["delete-profile", "Gamma", "--yes"], 0);
    assert!(printed.contains("Profile deleted: Gamma"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta"]);
}

#[test]
fn groups_from_the_command_line() {
    let sandbox = Sandbox::new();
    sandbox.run(
        &[
            "group",
            "create",
            "Pack",
            "Alpha",
            "Beta",
            "--set",
            "max_backups=3",
        ],
        0,
    );
    let printed = sandbox.run(&["list"], 0);
    assert!(printed.contains("Pack (group)"), "{printed}");
    let exported = export(&sandbox);
    assert_eq!(exported["Pack"]["group_members"], json!(["Alpha", "Beta"]));
    assert_eq!(exported["Alpha"]["effective"]["max_backups"], 3);

    sandbox.run(&["group", "rename", "Pack", "Bundle"], 0);
    sandbox.run(&["group", "members", "Bundle", "Beta"], 0);
    sandbox.run(&["group", "settings", "Bundle", "--off"], 0);
    let exported = export(&sandbox);
    assert_eq!(exported["Bundle"]["group_members"], json!(["Beta"]));
    assert_eq!(
        exported["Beta"]["effective"]["max_backups"], 5,
        "group settings off"
    );
    assert_eq!(exported["Alpha"]["visible"], true, "Alpha left the group");

    let printed = sandbox.run(&["group", "create", "Other", "Beta"], 1);
    assert!(printed.contains("alreadyInGroup"), "{printed}");
    let printed = sandbox.run(&["group", "delete", "Bundle", "--yes"], 0);
    assert!(
        printed.contains("Beta is a profile on its own again"),
        "{printed}"
    );
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta"]);
}

/// The profiles as `export-json` shows them.
fn export(sandbox: &Sandbox) -> Value {
    let printed = sandbox.run(&["export-json"], 0);
    serde_json::from_str::<Value>(&printed).expect("json")["profiles"].clone()
}

#[test]
fn import_config_from_the_mirror() {
    let sandbox = Sandbox::new();
    sandbox.write(
        "backups/.savestate/game_save_profiles.json",
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-12T10:00:00"},
            "profiles": {"Gamma": {"paths": [sandbox.root().join("saves/alpha")]}}
        }),
    );
    let printed = sandbox.run(&["import-config"], 0);
    assert!(printed.contains("Nothing was changed"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta"]);
    let printed = sandbox.run(&["import-config", "--yes"], 0);
    assert!(printed.contains("game_save_profiles.json"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Gamma"]);
}

#[test]
fn portable_on_writes_the_pointer_next_to_the_program() {
    let sandbox = Sandbox::new();
    let exe = sandbox.root().join("program/SaveState.exe");
    let printed = sandbox.run(&["portable", "on", "--exe", text(&exe)], 0);
    assert!(printed.contains("Nothing was changed"), "{printed}");
    assert!(!exe.with_file_name(".savestate_portable.json").exists());

    let printed = sandbox.run(&["portable", "on", "--exe", text(&exe), "--yes"], 0);
    assert!(printed.contains("Pointer written"), "{printed}");
    assert!(exe.with_file_name(".savestate_portable.json").is_file());
    assert!(
        sandbox
            .root()
            .join("backups/.savestate/game_save_profiles.json")
            .is_file()
    );
}

/// A Steam folder with Half-Life (app 70) installed; returns the folder.
fn fake_steam(sandbox: &Sandbox) -> PathBuf {
    let steam = sandbox.root().join("steam");
    let apps = steam.join("steamapps");
    fs::create_dir_all(apps.join("common/Half-Life")).expect("mkdir");
    fs::write(apps.join("common/Half-Life/hl.exe"), "MZ").expect("exe");
    fs::write(
        apps.join("appmanifest_70.acf"),
        "\"AppState\"\n{\n\t\"appid\"\t\t\"70\"\n\t\"name\"\t\t\"Half-Life\"\n\t\"installdir\"\t\t\"Half-Life\"\n\t\"StateFlags\"\t\t\"4\"\n}\n",
    )
    .expect("manifest");
    steam
}

#[test]
fn detect_finds_a_game_and_adds_its_profile() {
    let sandbox = Sandbox::new();
    let steam = fake_steam(&sandbox);
    // The Steam link of the game, as dropped from the desktop (works the
    // same on every system).
    let link = sandbox.root().join("Half-Life.url");
    fs::write(&link, "[InternetShortcut]\nURL=steam://rungameid/70\n").expect("link");
    let saves = sandbox.root().join("appdata").join("Half-Life");
    fs::create_dir_all(&saves).expect("mkdir");
    fs::write(saves.join("save1.sav"), "lambda").expect("save");

    let args = ["detect", text(&link), "--steam-dir", text(&steam)];
    let printed = sandbox.run(&args, 0);
    assert!(printed.contains("Game: Half-Life"), "{printed}");
    assert!(printed.contains("Steam app id: 70"), "{printed}");
    assert!(printed.contains(text(&saves)), "{printed}");
    assert!(printed.contains("Nothing was changed"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta"]);

    let mut add = args.to_vec();
    add.push("--add");
    let printed = sandbox.run(&add, 0);
    assert!(printed.contains("Profile created: Half-Life"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta", "Half-Life"]);
}

#[test]
fn detect_says_why_nothing_can_be_done() {
    let sandbox = Sandbox::new();
    let missing = sandbox.root().join("nothing here");
    let printed = sandbox.run(&["detect", text(&missing)], 1);
    assert!(printed.contains("does not exist"), "{printed}");
}

#[test]
fn steam_games_and_their_cloud_status_from_the_cache() {
    let sandbox = Sandbox::new();
    let steam = fake_steam(&sandbox);
    sandbox.write(
        "config/steam_cloud_cache.json",
        &json!({"70": {"has_cloud_saves": true, "source": "store_api", "checked_at": "x"}}),
    );

    let printed = sandbox.run(&["steam-games", "--steam-dir", text(&steam)], 0);
    assert!(
        printed.contains("70  Half-Life  [Steam Cloud: yes]"),
        "{printed}"
    );
    // Known in the cache: the store is not asked.
    let printed = sandbox.run(&["steam-cloud", "70"], 0);
    assert!(printed.contains("70  yes"), "{printed}");
}

/// Steam and Heroic of the sandbox: the registry of the computer that runs
/// the test is not read, because `APPDATA` is another folder.
#[test]
fn games_lists_the_installed_games_of_every_launcher() {
    let sandbox = Sandbox::new();
    let steam = fake_steam(&sandbox);
    let games = sandbox.root().join("games");
    for folder in ["Alpha", "Tiny Harbor", "Half-Life"] {
        fs::create_dir_all(games.join(folder)).expect("mkdir");
    }
    // On Linux Heroic keeps its files in the home folder.
    let heroic = if cfg!(windows) {
        "appdata/heroic/gog_store/installed.json"
    } else {
        "home/.config/heroic/gog_store/installed.json"
    };
    sandbox.write(
        heroic,
        &json!({"installed": [
            {"title": "Tiny Harbor", "install_path": games.join("Tiny Harbor"), "appName": "1"},
            {"title": "Alpha", "install_path": games.join("Alpha"), "appName": "2"},
            {"title": "Half-Life", "install_path": games.join("Half-Life"), "appName": "3"},
            {"title": "Removed", "install_path": games.join("Removed"), "appName": "4"}
        ]}),
    );
    let saves = sandbox.root().join("appdata").join("Tiny Harbor");
    fs::create_dir_all(&saves).expect("mkdir");
    fs::write(saves.join("save1.sav"), "sea").expect("save");

    let printed = sandbox.run(&["games", "--steam-dir", text(&steam)], 0);
    assert!(printed.contains("Steam (1)"), "{printed}");
    // Half-Life is of Steam, Removed is gone.
    assert!(printed.contains("Heroic (2)"), "{printed}");
    assert!(!printed.contains("Removed"), "{printed}");
    assert!(printed.contains("[profile: Alpha]"), "{printed}");
    assert!(!printed.contains(text(&saves)), "{printed}");

    let printed = sandbox.run(&["games", "--saves", "--steam-dir", text(&steam)], 0);
    let found = format!("Tiny Harbor  {}", text(&saves));
    assert!(printed.contains(&found), "{printed}");
    assert!(printed.contains("Nothing was changed"), "{printed}");
    assert_eq!(sandbox.profile_names(), ["Alpha", "Beta"]);
}

/// A gzip `level.dat` with `Data.LevelName`.
fn level_dat(name: &str) -> Vec<u8> {
    let mut nbt = vec![10, 0, 0, 10, 0, 4];
    nbt.extend(b"Data");
    nbt.extend([8, 0, 9]);
    nbt.extend(b"LevelName");
    nbt.extend(u16::try_from(name.len()).expect("short").to_be_bytes());
    nbt.extend(name.as_bytes());
    nbt.extend([0, 0]);
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(&nbt).expect("gzip");
    packed.finish().expect("gzip")
}

#[test]
fn minecraft_lists_the_worlds() {
    let sandbox = Sandbox::new();
    let minecraft = if cfg!(windows) {
        sandbox.root().join("appdata/.minecraft")
    } else {
        sandbox.root().join("home/.minecraft")
    };
    let world = minecraft.join("saves/New World");
    fs::create_dir_all(&world).expect("mkdir");
    fs::write(world.join("level.dat"), level_dat("Castle")).expect("level.dat");
    let printed = sandbox.run(&["minecraft"], 0);
    assert!(printed.contains("Minecraft (vanilla)"), "{printed}");
    assert!(printed.contains("Castle"), "{printed}");
}
