//! The log of a whole session: from the lines alone it must be clear what
//! the user did, what the program decided and how it ended, and no secret
//! may be in them. One test: the log is one for each program.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::json;
use ss_cloud::{ProviderKind, Secret};
use ss_emulators::{EmuContext, Emulators};
use ss_service::{
    AppService, BackupChoices, DropView, EmulatorProfiles, ForgetRomFolder, GameRequest,
    GameSource, GameToAnalyze, GroupEdit, NewGroup, NewProfile, NoEvents, RestoreRequest,
    RomFolderRequest, SANDBOX_COMPUTER_DIR, SANDBOX_MARKER_FILE_NAME, ServiceConfig, ss_log,
};
use ss_sources::drop::{DropPayload, DroppedItem};
use ss_sources::py::{Environ, Os};

const SECRETS: [&str; 5] = [
    "hunter2Secret",
    "k3yOfTheShop",
    "shadNetT0ken",
    "keychainW0rd",
    "anna.rossi@example.com",
];

struct Session {
    _dir: tempfile::TempDir,
    root: PathBuf,
    service: AppService,
    /// The number of the last line read.
    seen: u64,
}

impl Session {
    fn at(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn text(&self, relative: &str) -> String {
        self.at(relative).display().to_string()
    }

    /// The INFO lines (and worse) since the last call, one text.
    fn told(&mut self) -> String {
        let lines = ss_log::lines_after(self.seen);
        self.seen = lines.last().map_or(self.seen, |line| line.number);
        lines
            .iter()
            .filter(|line| line.level > ss_log::Level::Debug)
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn drop(&self, relative: &str) -> DropView {
        self.service
            .identify_drop(&payload(&self.at(relative)), None)
    }
}

fn payload(path: &Path) -> DropPayload {
    DropPayload {
        text: None,
        items: vec![DroppedItem::Local(path.display().to_string())],
    }
}

#[track_caller]
fn has(text: &str, wanted: &[&str]) {
    for want in wanted {
        assert!(text.contains(want), "no {want:?} in:\n{text}");
    }
}

fn start() -> Session {
    let dir = tempfile::tempdir().expect("temp dir");
    let base = fs::canonicalize(dir.path()).expect("resolve");
    let base = base.display().to_string();
    let root = Path::new(base.strip_prefix(r"\\?\").unwrap_or(&base)).join("sandbox");
    let at = |relative: &str| root.join(relative);
    let world = json!({
        "dirs": ["backups", format!("{SANDBOX_COMPUTER_DIR}/Users/Player/AppData/Roaming")],
        "files": [
            {"path": SANDBOX_MARKER_FILE_NAME, "text": "test"},
            {"path": "saves/alpha/slot1.sav", "text": "alpha"},
            {"path": "games/Moon Quest/Moon Quest.exe", "text": "x"},
            {"path": "games/Moon Quest/saves/slot1.sav", "text": "moon"},
            {"path": "desk/notes.txt", "text": "x"},
            {"path": "desk/Shop.url", "text": "[InternetShortcut]\r\nURL=https://shop.example/\r\n"},
            {"path": "desk/Far.url", "text": "[InternetShortcut]\r\nURL=steam://rungameid/70\r\n"},
        ],
        "json": [
            {"path": "config/settings.json", "value": {
                "backup_base_dir": at("backups"),
                "check_free_space_enabled": false,
                "max_source_size_mb": 200,
            }},
            {"path": "config/game_save_profiles.json", "value": {
                "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
                "profiles": {
                    "Alpha": {"paths": [at("saves/alpha")], "backup_folder_name": "Alpha"},
                    "Lost": {"paths": [at("saves/lost")], "backup_folder_name": "Lost"},
                },
            }},
        ],
        "links": [{
            "path": "desk/Moon Quest.lnk",
            "target": at("games/Moon Quest/Moon Quest.exe"),
            "working_dir": at("games/Moon Quest"),
            "arguments": format!("-windowed -password {} --token={}", SECRETS[0], SECRETS[1]),
        }],
    });
    ss_sources::fixture::build_world(&world, &root).expect("files");
    ss_log::start("test");
    let service = AppService::open(ServiceConfig {
        config_dir: Some(root.join("config")),
        sandbox_root: Some(root.clone()),
    })
    .expect("open");
    Session {
        _dir: dir,
        root,
        service,
        seen: 0,
    }
}

#[test]
fn the_log_alone_tells_the_session_and_holds_no_secret() {
    let mut s = start();
    has(
        &s.told(),
        &[
            "Configuration folder (given at the start): ",
            "2 profiles, 0 groups; automatic backup for 0",
            "size limit 200 MB",
            "Cloud: not set up",
        ],
    );
    drops_and_searches(&mut s);
    emulators(&mut s);
    backups(&mut s);
    changes(&mut s);
    cloud(&mut s);

    // Nothing of all this, at any level, holds a secret: in memory and in
    // the file.
    ss_log::flush(Duration::from_secs(5));
    let file = ss_log::current_file(&s.at("config").join(ss_log::LOG_DIR_NAME));
    let file = fs::read_to_string(file).expect("log file");
    let memory: Vec<String> = ss_log::lines_after(0).into_iter().map(|l| l.text).collect();
    for text in [&file, &memory.join("\n")] {
        for secret in SECRETS {
            assert!(!text.contains(secret), "{secret} in:\n{text}");
        }
    }
}

fn drops_and_searches(s: &mut Session) {
    s.drop("desk/notes.txt");
    has(
        &s.told(),
        &[
            "Dropped: file ",
            "Refused, not a shortcut or a program SaveState knows [fileTypeNotSupported]: notes.txt",
        ],
    );

    if cfg!(windows) {
        s.drop("desk/Moon Quest.lnk");
        let told = s.told();
        has(
            &told,
            &[
                "Dropped: shortcut ",
                "The shortcut starts ",
                "arguments: -windowed -password ***",
                "working folder: ",
                "Recognised as the game 'Moon Quest'",
            ],
        );
        s.drop("desk");
        has(
            &s.told(),
            &[
                "Dropped: folder ",
                "The folder has 4 items, 1 can start a game",
                "Left out 1 item, a Steam game that is not installed: Far.url",
                "Left out 1 item, a link that is not of a game launcher: Shop.url",
                "Left out 1 item, not a program or a shortcut: notes.txt",
            ],
        );
    }

    let game = GameRequest {
        profile_name: "Moon Quest".into(),
        install_dir: Some(s.text("games/Moon Quest")),
        steam_app_id: None,
        executable: None,
        with_steam_games: false,
    };
    s.service.detect_save_paths(&game, None).expect("search");
    has(
        &s.told(),
        &[
            "Search of the saves of 'Moon Quest': installed in ",
            "Looks in: the game folder",
            "Search of 'Moon Quest' done: ",
            " looked at)",
            "  1. ",
            "(score ",
        ],
    );

    let games: Vec<GameToAnalyze> = ["Moon Quest", "Nowhere Land"]
        .into_iter()
        .zip(1..)
        .map(|(name, id)| GameToAnalyze {
            id,
            name: name.into(),
            path: s.text(&format!("games/{name}")),
            app_id: None,
        })
        .collect();
    let search = |cancel: bool| {
        let cancel = AtomicBool::new(cancel);
        s.service
            .analyze_games(&GameSource::Items, &games, None, &cancel, &mut |_| {})
            .expect("search of many")
    };
    assert!(search(false));
    assert!(!search(true));
    has(
        &s.told(),
        &[
            "Search of the saves of 2 games of the list",
            "  1 of 2, 'Moon Quest': ",
            "  2 of 2, 'Nowhere Land': no save folder found (",
            "Search of 2 games done after ",
            "1 with a save folder, 1 without, 0 failed",
            "Slowest: '",
            "Search of 2 games stopped at game 0 after ",
        ],
    );
}

/// A ROM folder chosen for `SameBoy`, then forgotten; the second time there is
/// nothing to forget.
fn rom_folder(s: &Session, emulators: &Emulators) {
    s.service
        .emulator_rom_folder_with(
            &RomFolderRequest {
                key: "sameboy".into(),
                folder: s.at("emu/roms").display().to_string(),
                target: s.at("emu/sameboy/sameboy.exe").display().to_string(),
            },
            emulators,
        )
        .expect("ROM folder");
    let forget = ForgetRomFolder {
        key: "sameboy".into(),
        target: s.at("emu/sameboy/sameboy.exe").display().to_string(),
    };
    for _ in 0..2 {
        s.service
            .forget_rom_folder_with(&forget, emulators)
            .expect("forgotten");
    }
}

/// shadPS4 with the tokens of shadNet in its files, and a yuzu whose games
/// become profiles.
fn emulators(s: &mut Session) {
    let roaming = s.at("emu/Roaming");
    let world = json!({
        "files": [
            {"path": "emu/shadps4/shadPS4.exe", "text": "x"},
            {"path": "emu/yuzu/yuzu.exe", "text": "x"},
            {"path": "emu/sameboy/sameboy.exe", "text": "x"},
            {"path": "emu/roms/GameCube/Moon Quest.rvz", "text": "x"},
            {"path": "emu/roms/GameCube/Another.sav", "text": "x"},
            {"path": "emu/roms/Blue Quest.gb", "text": "x"},
            {"path": "emu/roms/Blue Quest.sav", "text": "x"},
            {"path": "emu/Roaming/yuzu/nand/user/save/0000000000000000/\
                      97A1DAE861CD445AB9645267B3AB99BE/0100000000010000/slot.bin", "text": "x"},
        ],
        "json": [{"path": "emu/Roaming/shadPS4/users.json", "value": {"Users": {"user": [{
            "user_id": 1000, "user_name": "Anna", "shadnet_password": SECRETS[0],
            "shadnet_token": SECRETS[2], "shadnet_email": SECRETS[4],
        }]}}}],
    });
    ss_sources::fixture::build_world(&world, &s.root).expect("files");
    let emulators = Emulators::new(EmuContext {
        os: Os::Windows,
        environ: Environ::from_pairs([
            ("APPDATA", roaming.to_str().expect("utf-8")),
            ("USERPROFILE", s.at("emu/home").to_str().expect("utf-8")),
        ]),
    });
    let find = |exe: &str| {
        s.service
            .identify_drop_with(&payload(&s.at(exe)), None, &emulators)
    };
    // Played with an old shadPS4, then with the one of today: the second
    // folder gets a profile of its own.
    for played in [
        "emu/shadps4/user/savedata/1/CUSA00900/SPRJ0005/memory.dat",
        "emu/Roaming/shadPS4/home/1000/savedata/CUSA00900/SPRJ0005/memory.dat",
    ] {
        fs::create_dir_all(s.at(played).parent().expect("parent")).expect("folder");
        fs::write(s.at(played), "x").expect("save");
        if played.contains("savedata/1/") {
            let file = fs::File::options().write(true).open(s.at(played));
            let past = std::time::UNIX_EPOCH + Duration::from_secs(1);
            file.expect("save").set_modified(past).expect("time");
        }
        let shadps4 = find("emu/shadps4/shadPS4.exe");
        let DropView::Emulator { key, games, .. } = shadps4 else {
            panic!("expected the games of shadPS4, got {shadps4:?}");
        };
        let mut game = games[0].options[0].clone();
        game.other_name = "CUSA00900 (other folder)".into();
        s.service
            .create_emulator_profiles(&EmulatorProfiles {
                key: key.clone(),
                executable: None,
                games: vec![game],
            })
            .expect("profile");
    }
    rom_folder(s, &emulators);
    let yuzu = find("emu/yuzu/yuzu.exe");
    let DropView::Emulator { key, games, .. } = yuzu else {
        panic!("expected the games of yuzu, got {yuzu:?}");
    };
    s.service
        .create_emulator_profiles(&EmulatorProfiles {
            key,
            executable: None,
            games: games[0].options.clone(),
        })
        .expect("profiles");
    has(
        &s.told(),
        &[
            "Recognised as the emulator ShadPS4: ",
            "ShadPS4: 1 game in the list, 1 save (",
            "'CUSA00900' has saves in 2 folders: the list has ",
            " (new ShadPS4 folder); not used: ",
            "the new one is called 'shadps4 - CUSA00900 (other folder)'",
            "Left out 1 save without a ROM in ",
            "a folder of GameCube: Another",
            "The user made SaveState forget the ROM folder of SameBoy: ",
            "roms. No file was touched",
            "No ROM folder of SameBoy to forget",
            "Recognised as the emulator Yuzu: ",
            "Looked in ",
            "1 save",
            "does not exist",
            "Yuzu: 1 game in the list, 1 save (",
            "  Super Mario Odyssey™: ",
            "Profile 'yuzu - Super Mario Odyssey™ (Yuzu Folder)' created: saves in ",
            "Emulator yuzu: 1 profile added, 0 games left out",
        ],
    );
}

fn id_of(service: &AppService, name: &str) -> String {
    let rows = service.profiles();
    let row = rows.iter().find(|row| row.name == name).expect("profile");
    row.id.clone()
}

fn backups(s: &mut Session) {
    let service = &s.service;
    let (alpha, lost) = (id_of(service, "Alpha"), id_of(service, "Lost"));
    let both = [alpha.clone(), lost];
    service
        .backup(&both, false, BackupChoices::default(), &NoEvents)
        .expect("backup");
    // Over the size limit.
    let mut settings = service.settings_for_edit();
    settings.max_source_size_mb = 1;
    let edit = settings_edit(&settings);
    service.update_settings(&edit).expect("settings");
    let big = s.at("saves/alpha/big.sav");
    fs::File::create(&big)
        .and_then(|file| file.set_len(3 * 1024 * 1024))
        .expect("big save");
    service
        .backup(&both[..1], false, BackupChoices::default(), &NoEvents)
        .expect("refused backup");
    let archive = PathBuf::from(&service.backups(&alpha).expect("backups")[0].path);
    service
        .restore(
            &RestoreRequest::Archive {
                profile: alpha.clone(),
                archive: archive.clone(),
            },
            &NoEvents,
        )
        .expect("restore");
    service.set_lock(&alpha, Some(&archive)).expect("lock");
    service.set_lock(&alpha, None).expect("unlock");
    service.set_favorite(&alpha, true).expect("star");
    service.set_note(&alpha, "at the third boss").expect("note");
    service.delete_backups(&alpha, &[archive]).expect("delete");
    let told = s.told();
    has(
        &told,
        &[
            "Backup starts (selected): 1 profile, 1 KB in 1 file: Alpha",
            "Backup of 'Alpha' done: ",
            "Backup of 'Lost' skipped [",
            "Backup ended after ",
            ": 1 done, 1 left out, 0 failed",
            "Setting max_source_size_mb: 200 -> 1",
            "Backup of 'Alpha' skipped [",
            "Restore starts (a chosen backup): 1 profile",
            " goes over ",
            "Restore ended after ",
            "Backup of 'Alpha' locked: ",
            "No backup of 'Alpha' is locked any more",
            "'Alpha' added to the favorites",
            "Note of 'Alpha' saved (17 characters)",
            "Backup of 'Alpha' deleted: ",
        ],
    );
    assert!(!told.contains("third boss"), "{told}");
    assert!(!told.contains(&alpha), "an id instead of a name:\n{told}");
}

fn settings_edit(view: &ss_service::SettingsView) -> ss_service::SettingsEdit {
    ss_service::SettingsEdit {
        backup_base_dir: view.backup_base_dir.clone(),
        create_dir: false,
        max_backups: view.max_backups,
        max_source_size_mb: view.max_source_size_mb,
        compression: view.compression.clone(),
        check_free_space: view.check_free_space,
        shorten_paths: view.shorten_paths,
        show_profile_icons: view.show_profile_icons,
        check_updates: view.check_updates,
        minimize_to_tray: view.minimize_to_tray,
        disable_auto_backup: false,
    }
}

fn changes(s: &mut Session) {
    let service = &s.service;
    let new = NewProfile {
        name: "Beta".into(),
        path: s.text("games/Moon Quest/saves"),
        executable: None,
        install_dir: None,
        overwrite: false,
    };
    service.create_profile(&new).expect("new profile");
    service
        .create_profile(&new)
        .expect_err("the name is taken")
        .view();
    let group = service
        .add_group(&NewGroup {
            name: "Best".into(),
            members: vec![id_of(service, "Alpha"), id_of(service, "Beta")],
            ..NewGroup::default()
        })
        .expect("group");
    service
        .update_group(&GroupEdit {
            group,
            name: Some("Loved".into()),
            ..GroupEdit::default()
        })
        .expect("rename");
    service.set_theme("light", Some("light")).expect("theme");
    let lost = id_of(service, "Lost");
    service.delete_profile(&lost).expect("delete");
    has(
        &s.told(),
        &[
            "Profile 'Beta' created: saves in ",
            "Refused [profileExists]: ",
            "Group 'Best' created with Alpha, Beta",
            "Group 'Best' changed: name 'Best' -> 'Loved'",
            "Setting theme: ",
            "-> light",
            "Setting theme_light: none -> light",
            "Profile 'Lost' deleted; its saves in ",
        ],
    );
}

fn cloud(s: &mut Session) {
    s.service
        .update_cloud_settings(|settings| {
            settings.active_provider = "webdav".into();
            settings.webdav.url = format!("https://anna:{}@nas.example/dav", SECRETS[1]);
            settings.webdav.username = SECRETS[4].into();
        })
        .expect("cloud settings");
    s.service
        .set_cloud_password(ProviderKind::WebDav, Some(&Secret::new(SECRETS[3])))
        .expect("password");
    has(
        &s.told(),
        &[
            "Cloud setting active_provider: google_drive -> webdav",
            "Cloud setting webdav_url: empty -> https://***@nas.example/dav",
            "Cloud setting webdav_username: changed",
            "Cloud: password of ",
        ],
    );
}
