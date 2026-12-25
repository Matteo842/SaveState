//! `--backup` from shortcuts and launcher scripts, the shortcut and script
//! commands, start with the system and the instance channel, on a
//! temporary sandbox. Nothing here touches the real desktop, registry or
//! autostart folder: the shortcut folder is in the sandbox, the registry
//! is a `MemoryRegistry`, the autostart folder a temporary one.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;
use ss_platform::instance::{Acquired, acquire};
use ss_service::{
    AppService, Env, InstanceMessage, MemoryRegistry, NoEvents, RunKey, SANDBOX_MARKER_FILE_NAME,
    ServiceConfig, ServiceError, ShortcutRequest, XdgAutostart, instance_name, run_shortcut_backup,
    shortcut_summary,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Sandbox with "Zelda `BotW`", "Celeste" and the group "Pack" (Celeste).
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::create_dir_all(root.join("backups")).expect("mkdir");
        fs::create_dir_all(root.join("desktop")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        for game in ["zelda", "celeste"] {
            let saves = root.join("saves").join(game);
            fs::create_dir_all(&saves).expect("mkdir");
            fs::write(saves.join("slot1.sav"), game).expect("save");
        }
        let settings = json!({
            "backup_base_dir": root.join("backups"),
            "max_backups": 3,
            "check_free_space_enabled": false
        });
        fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {
                "Zelda BotW": {"paths": [root.join("saves/zelda")], "backup_folder_name": "Zelda BotW"},
                "Celeste": {
                    "paths": [root.join("saves/celeste")],
                    "backup_folder_name": "Celeste",
                    "member_of_group": "Pack"
                },
                "Pack": {"type": "group", "profiles": ["Celeste"]}
            }
        });
        fs::write(
            root.join("config/game_save_profiles.json"),
            profiles.to_string(),
        )
        .expect("profiles");
        Self { _dir: dir, root }
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn env(&self) -> Env {
        Env::from_system(Some(self.config()))
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }

    fn open_without_sandbox(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: None,
        })
        .expect("open")
    }

    /// A stand-in for the window program (only its path is used).
    fn exe(&self) -> PathBuf {
        let exe = self.root.join("app").join(if cfg!(windows) {
            "SaveState.exe"
        } else {
            "SaveState"
        });
        fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
        fs::write(&exe, b"").expect("exe");
        exe
    }

    fn backups_of(&self, folder: &str) -> usize {
        fs::read_dir(self.root.join("backups").join(folder)).map_or(0, Iterator::count)
    }
}

/// The id of a profile, also of a group member (not a Home row of its own).
fn id(service: &AppService, name: &str) -> String {
    service
        .profiles()
        .into_iter()
        .flat_map(|row| {
            let members: Vec<(String, String)> = row
                .members
                .iter()
                .map(|member| (member.name.clone(), member.id.clone()))
                .collect();
            std::iter::once((row.name, row.id)).chain(members)
        })
        .find(|(row_name, _)| row_name == name)
        .map(|(_, id)| id)
        .expect("profile")
}

#[test]
fn shortcut_backup_by_exact_and_by_3x_cleaned_name() {
    let fixture = Fixture::new();
    let (name, report) = fixture
        .open()
        .shortcut_backup("Zelda BotW", &NoEvents)
        .expect("exact");
    assert_eq!(name, "Zelda BotW");
    assert_eq!(report.count(ss_service::OutcomeStatus::Done), 1);
    // A 3.x shortcut made before the profile name was cleaned: `Zelda:
    // BotW` finds `Zelda BotW` (03 §5). (A fresh sandbox: two backups in
    // the same second would get the same file name.)
    let fixture = Fixture::new();
    let (name, report) = fixture
        .open()
        .shortcut_backup("Zelda: BotW", &NoEvents)
        .expect("cleaned");
    assert_eq!(name, "Zelda BotW");
    assert_eq!(report.count(ss_service::OutcomeStatus::Done), 1);
    assert_eq!(fixture.backups_of("Zelda BotW"), 1);
}

#[test]
fn shortcut_backup_of_a_group_backs_up_its_members() {
    let fixture = Fixture::new();
    let (name, report) = fixture
        .open()
        .shortcut_backup("Pack", &NoEvents)
        .expect("group");
    assert_eq!(name, "Pack");
    assert_eq!(report.results.len(), 1);
    assert_eq!(report.results[0].profile, "Celeste");
    assert_eq!(fixture.backups_of("Celeste"), 1);
}

#[test]
fn shortcut_backup_of_an_unknown_profile() {
    let fixture = Fixture::new();
    let error = fixture
        .open()
        .shortcut_backup("Nope", &NoEvents)
        .expect_err("unknown");
    assert!(matches!(error, ServiceError::UnknownProfile(_)));
}

#[test]
fn differs_from_3x_shortcut_backup_needs_the_backup_folder() {
    // 3.x `perform_backup` created a missing backup folder: with the
    // backup drive unplugged, a launcher script filled another disk.
    let fixture = Fixture::new();
    fs::remove_dir_all(fixture.root.join("backups")).expect("rm");
    let error = fixture
        .open()
        .shortcut_backup("Celeste", &NoEvents)
        .expect_err("missing");
    assert!(matches!(error, ServiceError::BackupFolderMissing(_)));
    assert!(!fixture.root.join("backups").exists());
}

#[test]
fn run_without_a_running_window_prints_the_result() {
    let fixture = Fixture::new();
    let run = run_shortcut_backup(Ok(fixture.open()), &fixture.env(), "Celeste");
    assert!(run.view.ok);
    assert!(!run.delivered);
    assert_eq!(run.exit_code(), 0);
    let lines = shortcut_summary(&run.view);
    assert!(lines[0].starts_with("OK Celeste: "), "{lines:?}");
    assert!(lines[0].ends_with("(1 of 3 backups kept)"), "{lines:?}");

    let run = run_shortcut_backup(Ok(fixture.open()), &fixture.env(), "Nope");
    assert!(!run.view.ok);
    assert_eq!(run.exit_code(), 1);
    assert_eq!(
        run.view.error.as_ref().map(|e| e.code),
        Some("unknownProfile")
    );
}

#[test]
fn run_sends_the_result_to_the_running_window_of_the_same_configuration() {
    let fixture = Fixture::new();
    // The "window": the instance of this sandbox's configuration.
    let Acquired::Primary(listener) = acquire(&instance_name(&fixture.env())).expect("instance")
    else {
        panic!("the test instance must be the first");
    };
    let (tx, rx) = mpsc::channel();
    let _thread = listener.serve(move |line| {
        let _ = tx.send(line);
    });
    let run = run_shortcut_backup(Ok(fixture.open()), &fixture.env(), "Zelda BotW");
    assert!(run.delivered, "{:?}", run.send_error);
    let line = rx.recv_timeout(Duration::from_secs(5)).expect("message");
    let Some(InstanceMessage::BackupFinished(result)) = InstanceMessage::parse(&line) else {
        panic!("backup message: {line}");
    };
    assert_eq!(result["profile"], "Zelda BotW");
    assert_eq!(result["ok"], true);
    assert_eq!(result["report"]["results"][0]["kept"], 1);
}

#[test]
fn run_reports_a_service_that_could_not_open() {
    let fixture = Fixture::new();
    let error = ss_service::ErrorView::new("noSandbox", "no sandbox");
    let run = run_shortcut_backup(Err(error), &fixture.env(), "Celeste");
    assert_eq!(run.exit_code(), 1);
    assert_eq!(run.view.error.as_ref().map(|e| e.code), Some("noSandbox"));
}

#[test]
fn shortcut_goes_into_the_given_folder_inside_the_sandbox() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let exe = fixture.exe();
    let celeste = id(&service, "Celeste");
    let path = service
        .create_backup_shortcut(
            &celeste,
            &ShortcutRequest {
                folder: Some(fixture.root.join("desktop")),
                exe: Some(exe.clone()),
                description: Some("Esegue il backup di 'Celeste'".to_owned()),
            },
        )
        .expect("shortcut");
    assert_eq!(path.parent(), Some(fixture.root.join("desktop").as_path()));
    #[cfg(windows)]
    {
        let link = ss_sources::lnk::ShellLink::read(&path).expect("lnk");
        assert_eq!(link.arguments, r#"--backup "Celeste""#);
        assert_eq!(link.description, "Esegue il backup di 'Celeste'");
    }
    // Dropped on the window, it is not a game.
    let dropped = ss_sources::drop::DropPayload {
        text: None,
        items: vec![ss_sources::drop::DroppedItem::Local(
            path.display().to_string(),
        )],
    };
    let ss_service::DropView::Message { code, values } = service.identify_drop(&dropped, None)
    else {
        panic!("a game");
    };
    assert_eq!(code, "ownShortcut");
    assert_eq!(
        values,
        [path.file_name().expect("name").to_string_lossy().as_ref()]
    );
    #[cfg(not(windows))]
    {
        let text = fs::read_to_string(&path).expect("desktop file");
        assert!(text.contains("--backup \"Celeste\""), "{text}");
    }
    // Outside the sandbox: refused, nothing written.
    let outside = tempfile::tempdir().expect("tempdir");
    let error = service
        .create_backup_shortcut(
            &celeste,
            &ShortcutRequest {
                folder: Some(outside.path().to_path_buf()),
                exe: Some(exe),
                description: None,
            },
        )
        .expect_err("outside");
    assert!(matches!(error, ServiceError::OutsideSandbox { .. }));
    assert_eq!(fs::read_dir(outside.path()).expect("list").count(), 0);
}

#[test]
fn scripts_use_the_profile_name() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let exe = fixture.exe();
    let zelda = id(&service, "Zelda BotW");
    let line = service
        .playnite_script(&zelda, Some(&exe))
        .expect("playnite");
    assert!(line.ends_with(r#"-ArgumentList '--backup "Zelda BotW"' -WindowStyle Hidden"#));
    let path = service
        .write_heroic_script(&zelda, Some(&exe))
        .expect("heroic");
    assert_eq!(
        path.parent(),
        Some(fixture.root.join("backups/.savestate/scripts").as_path())
    );
    let text = fs::read_to_string(&path).expect("script");
    assert!(text.contains("--backup \"Zelda BotW\""), "{text}");
}

#[test]
fn differs_from_3x_heroic_script_needs_the_backup_folder() {
    // 3.x `os.makedirs(<backup>/.savestate/scripts)` also created a
    // missing backup folder.
    let fixture = Fixture::new();
    fs::remove_dir_all(fixture.root.join("backups")).expect("rm");
    let service = fixture.open();
    let exe = fixture.exe();
    let error = service
        .write_heroic_script(&id(&service, "Celeste"), Some(&exe))
        .expect_err("missing");
    assert!(matches!(error, ServiceError::BackupFolderMissing(_)));
    assert!(!fixture.root.join("backups").exists());
}

#[test]
fn autostart_with_a_sandbox_only_in_a_file_inside_it() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let exe = fixture.exe();
    let registry = RunKey {
        registry: MemoryRegistry::default(),
    };
    let error = service
        .set_autostart(&registry, true, Some(&exe))
        .expect_err("registry");
    assert!(matches!(error, ServiceError::NotWithSandbox(_)));
    assert!(service.check_autostart(&registry).is_err());
    let file = XdgAutostart {
        dir: fixture.root.join("xdg-config/autostart"),
    };
    assert!(service.check_autostart(&file).is_ok());
    let view = service.set_autostart(&file, true, Some(&exe)).expect("on");
    assert!(view.on);
    assert!(
        fixture
            .root
            .join("xdg-config/autostart/SaveState.desktop")
            .is_file()
    );
    let view = service
        .set_autostart(&file, false, Some(&exe))
        .expect("off");
    assert!(!view.on);
    assert_eq!(view.entry, None);
}

#[test]
fn autostart_in_the_registry_without_a_sandbox() {
    let fixture = Fixture::new();
    let service = fixture.open_without_sandbox();
    let exe = fixture.exe();
    let registry = RunKey {
        registry: MemoryRegistry::default(),
    };
    assert!(
        !service
            .autostart_status(&registry, Some(&exe))
            .expect("status")
            .on
    );
    let view = service
        .set_autostart(&registry, true, Some(&exe))
        .expect("on");
    assert!(view.on, "{view:?}");
    assert!(
        view.entry
            .as_deref()
            .is_some_and(|e| e.ends_with(" --minimized"))
    );
    let other = fixture.root.join("old").join("SaveState.exe");
    let view = service
        .autostart_status(&registry, Some(&other))
        .expect("status");
    assert!(view.other_program);
    assert!(!view.on);
}

#[test]
fn folders_to_open() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let celeste = id(&service, "Celeste");
    assert_eq!(
        service.folder_to_open(None, false).expect("root"),
        fixture.root.join("backups")
    );
    assert_eq!(
        service.folder_to_open(Some(&celeste), true).expect("saves"),
        fixture.root.join("saves/celeste")
    );
    fs::remove_dir_all(fixture.root.join("saves/celeste")).expect("rm");
    assert!(matches!(
        service.folder_to_open(Some(&celeste), true),
        Err(ServiceError::SaveFolderMissing(_))
    ));
    assert!(matches!(
        service.folder_to_open(Some("not-an-id"), false),
        Err(ServiceError::UnknownProfile(_))
    ));
}
