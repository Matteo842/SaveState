//! Steam games, Minecraft worlds and several games at once, through the
//! service on a temporary sandbox with a pretended computer in `pc/`
//! (`src/computer.rs`). Nothing here reads the real Steam, launchers,
//! Minecraft, registry or user folders.

use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use ss_service::{
    AnalysisStep, AppService, BatchProfile, BatchProfiles, Detection, DropView, GameAnalyzed,
    GameItem, GameRequest, GameSource, GameToAnalyze, NewProfile, SANDBOX_COMPUTER_DIR,
    SANDBOX_MARKER_FILE_NAME, SANDBOX_STEAM_FILE_NAME, ServiceConfig, ServiceError, SteamCloudStep,
    SteamStore,
};
use ss_sources::drop::{DropPayload, DroppedItem};

static GO_ON: AtomicBool = AtomicBool::new(false);

/// `SteamID64` = this + `SteamID3`.
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Sandbox with one profile (Alpha) and an empty pretended computer.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        // The service resolves the sandbox folder: start from the same path.
        let base = fs::canonicalize(dir.path()).expect("resolve");
        let base = base.display().to_string();
        let root = Path::new(base.strip_prefix(r"\\?\").unwrap_or(&base)).join("sandbox");
        let fixture = Self { _dir: dir, root };
        fixture.write(SANDBOX_MARKER_FILE_NAME, "test");
        fixture.write("saves/alpha/slot1.sav", "alpha");
        fixture.write(
            "config/settings.json",
            &json!({"backup_base_dir": fixture.at("backups"), "check_free_space_enabled": false})
                .to_string(),
        );
        fixture.write(
            "config/game_save_profiles.json",
            &json!({
                "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
                "profiles": {"Alpha": {
                    "paths": [fixture.at("saves/alpha")],
                    "backup_folder_name": "Alpha",
                    "use_profile_overrides": true,
                    "overrides": {"max_backups": 9}
                }}
            })
            .to_string(),
        );
        fs::create_dir_all(fixture.pc("Users/Player")).expect("mkdir");
        fixture
    }

    fn at(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part))
    }

    fn pc(&self, relative: &str) -> PathBuf {
        self.at(&format!("{SANDBOX_COMPUTER_DIR}/{relative}"))
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.at(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write");
        path
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.at("config")),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }

    /// An installed Steam game.
    fn steam_game(&self, app_id: &str, name: &str) -> PathBuf {
        self.write(
            &format!("pc/Steam/steamapps/appmanifest_{app_id}.acf"),
            &format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n"
            ),
        );
        let folder = self.pc(&format!("Steam/steamapps/common/{name}"));
        fs::create_dir_all(&folder).expect("mkdir");
        fs::write(folder.join("game.exe"), "x").expect("write");
        folder
    }

    /// A Steam account, last used `hours_ago`.
    fn steam_account(&self, id3: u64, hours_ago: u64) {
        let file = self.write(
            &format!("pc/Steam/userdata/{id3}/config/localconfig.vdf"),
            "\"UserLocalConfigStore\"\n{\n}\n",
        );
        let time = SystemTime::now() - Duration::from_secs(hours_ago * 3600);
        let file = fs::File::options().write(true).open(file).expect("open");
        file.set_modified(time).expect("time");
    }

    /// Saves of a game in the `userdata` of an account.
    fn steam_save(&self, id3: u64, app_id: &str) -> PathBuf {
        let file = self.write(
            &format!("pc/Steam/userdata/{id3}/{app_id}/remote/slot1.sav"),
            "save",
        );
        file.parent().expect("parent").to_path_buf()
    }

    fn login_names(&self, names: &[(u64, &str)]) {
        let mut users = String::new();
        for (id3, name) in names {
            let id64 = STEAM_ID64_BASE + id3;
            let _ = writeln!(
                users,
                "\t\"{id64}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"{name}\"\n\t}}"
            );
        }
        self.write(
            "pc/Steam/config/loginusers.vdf",
            &format!("\"users\"\n{{\n{users}}}\n"),
        );
    }

    fn profiles_file(&self) -> Value {
        serde_json::from_slice(&fs::read(self.at("config/game_save_profiles.json")).expect("read"))
            .expect("json")
    }
}

fn names(service: &AppService) -> Vec<String> {
    service.profiles().into_iter().map(|row| row.name).collect()
}

fn same(a: &str, b: &Path) -> bool {
    a.to_lowercase() == b.display().to_string().to_lowercase()
}

fn drop_files(service: &AppService, files: &[&Path]) -> DropView {
    let payload = DropPayload {
        text: None,
        items: files
            .iter()
            .map(|file| DroppedItem::Local(file.display().to_string()))
            .collect(),
    };
    service.identify_drop(&payload, service.steam_path().as_deref())
}

fn to_analyze(items: &[GameItem]) -> Vec<GameToAnalyze> {
    (0..)
        .zip(items)
        .map(|(id, item)| GameToAnalyze {
            id,
            name: item.name.clone(),
            path: item.path.clone(),
            app_id: None,
        })
        .collect()
}

fn analyze(
    service: &AppService,
    source: &GameSource,
    games: &[GameToAnalyze],
) -> Vec<GameAnalyzed> {
    let mut results = Vec::new();
    let finished = service
        .analyze_games(
            source,
            games,
            service.steam_path().as_deref(),
            &GO_ON,
            &mut |step| {
                if let AnalysisStep::Finished { game } = step {
                    results.push(game);
                }
            },
        )
        .expect("analyze");
    assert!(finished);
    // Several are searched together: they end in any order.
    results.sort_by_key(|game| game.id);
    results
}

fn profile(name: &str, path: &Path) -> BatchProfile {
    BatchProfile {
        name: name.into(),
        path: path.display().to_string(),
        executable: None,
        install_dir: None,
        replaces: None,
    }
}

/// A Steam store on this computer: every game has Steam Cloud. Counts the
/// questions; `on_question` runs before each answer.
fn fake_store(on_question: impl Fn(usize) + Send + 'static) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/appdetails", listener.local_addr().expect("addr"));
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..read]).into_owned();
            let id = text
                .split("appids=")
                .nth(1)
                .and_then(|rest| rest.split('&').next())
                .unwrap_or_default();
            on_question(count.fetch_add(1, Ordering::SeqCst) + 1);
            let body =
                json!({id: {"success": true, "data": {"categories": [{"id": 23}]}}}).to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, asked)
}

#[test]
fn a_sandbox_with_its_own_computer_never_looks_at_the_real_one() {
    let fixture = Fixture::new();
    let service = fixture.open();
    // No `pc/Steam`: no Steam, whatever is installed here.
    assert_eq!(service.steam_path(), None);
    assert_eq!(service.minecraft_worlds(), []);
    assert!(service.steam_store().is_none(), "the real store");

    fixture.steam_game("70", "Half-Life");
    let steam = service.steam_path().expect("steam");
    assert!(same(&steam, &fixture.pc("Steam")), "{steam}");

    // Only a store on this computer.
    fixture.write(
        SANDBOX_STEAM_FILE_NAME,
        r#"{"url": "https://store.steampowered.com/api/appdetails"}"#,
    );
    assert!(service.steam_store().is_none());
    fixture.write(
        SANDBOX_STEAM_FILE_NAME,
        r#"{"url": "http://127.0.0.1:9/appdetails"}"#,
    );
    assert!(service.steam_store().is_some());
}

#[test]
fn minecraft_worlds_of_the_sandbox() {
    let fixture = Fixture::new();
    let data = if cfg!(windows) {
        "pc/Users/Player/AppData/Roaming/.minecraft"
    } else {
        "pc/Users/Player/.minecraft"
    };
    // Not a real level.dat: the world has the name of its folder.
    fixture.write(&format!("{data}/saves/My Base/level.dat"), "x");
    let sources = fixture.open().minecraft_worlds();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].worlds[0].world_name, "My Base");
    let path = &sources[0].worlds[0].path;
    assert!(
        same(path, &fixture.at(&format!("{data}/saves/My Base"))),
        "{path}"
    );
}

#[test]
fn steam_games_by_name_with_the_profile_they_have() {
    let fixture = Fixture::new();
    fixture.steam_game("30", "zeta");
    fixture.steam_game("10", "Alpha");
    let renamed = fixture.steam_game("20", "Beta");
    let service = fixture.open();
    // A profile of Beta with another name: found by the game's folder.
    let mut mine = profile("My Beta run", &fixture.at("saves/alpha"));
    mine.install_dir = Some(renamed.display().to_string());
    service
        .create_profiles(&BatchProfiles {
            profiles: vec![mine],
            clean_names: false,
        })
        .expect("create");
    let rows = service.steam_games(service.steam_path().as_deref());
    let shown: Vec<(&str, Option<&str>)> = rows
        .iter()
        .map(|row| {
            let existing = row.existing.as_ref().map(|profile| profile.name.as_str());
            (row.name.as_str(), existing)
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Alpha", Some("Alpha")),
            ("Beta", Some("My Beta run")),
            ("zeta", None)
        ]
    );
}

#[test]
fn the_chosen_steam_account_reaches_the_search() {
    let fixture = Fixture::new();
    fixture.steam_game("4321", "Moon Harbor");
    fixture.steam_account(111, 48);
    fixture.steam_account(222, 1);
    fixture.login_names(&[(111, "Old one"), (222, "Player")]);
    let old = fixture.steam_save(111, "4321");
    let new = fixture.steam_save(222, "4321");
    // The save folders are new: the accounts' last use is the older file
    // or the folder, so make the order sure.
    fixture.steam_account(222, 0);
    let service = fixture.open();
    let steam = service.steam_path();
    let accounts = service.steam_accounts(steam.as_deref());
    let mut found: Vec<(&str, &str)> = accounts
        .iter()
        .map(|account| (account.id.as_str(), account.name.as_str()))
        .collect();
    found.sort_unstable();
    assert_eq!(found, [("111", "Old one"), ("222", "Player")]);
    assert_eq!(accounts.iter().filter(|a| a.recent).count(), 1);
    assert!(accounts[0].recent, "the most recent first");

    let best = |account: Option<&str>| {
        let Detection::Found { paths } = service
            .search_steam_game("4321", account, steam.as_deref())
            .expect("search")
        else {
            panic!("nothing found");
        };
        paths[0].path.clone()
    };
    for (account, folder) in [("111", &old), ("222", &new)] {
        let path = best(Some(account));
        assert!(path.contains(account), "{path}");
        assert!(folder.starts_with(&path) || same(&path, folder), "{path}");
    }
    // Several games: the same account for all.
    let games = [GameToAnalyze {
        id: 7,
        name: "Moon Harbor".into(),
        path: String::new(),
        app_id: Some("4321".into()),
    }];
    let source = GameSource::Steam {
        account: Some("111".into()),
    };
    let results = analyze(&service, &source, &games);
    assert_eq!(results[0].id, 7);
    let path = &results[0].found.as_ref().expect("found").path;
    assert!(path.contains("111"), "{path}");

    let refused = service.search_steam_game("4321", Some("999"), steam.as_deref());
    assert!(
        matches!(refused, Err(ServiceError::InvalidValue(_))),
        "{refused:?}"
    );
    let gone = service.search_steam_game("5", None, steam.as_deref());
    assert!(
        matches!(gone, Err(ServiceError::SteamGameNotInstalled(_))),
        "{gone:?}"
    );
}

#[test]
fn the_store_answers_come_one_by_one_and_can_be_stopped() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let (url, asked) = fake_store(move |question| {
        if question == 2 {
            stop.store(true, Ordering::SeqCst);
        }
    });
    let ids: Vec<String> = ["1", "2", "3", "4"].map(String::from).to_vec();
    let mut steps = Vec::new();
    let rows = service
        .steam_cloud(
            &ids,
            Some(&SteamStore::at(&url)),
            false,
            &cancel,
            &mut |step| {
                // Other jobs can run while the store is asked.
                assert!(!service.is_busy());
                steps.push(match step {
                    SteamCloudStep::Asking {
                        app_id,
                        done,
                        total,
                    } => format!("ask {app_id} {done}/{total}"),
                    SteamCloudStep::Answered { row, done, total } => {
                        format!("got {} {done}/{total}", row.app_id)
                    }
                });
            },
        )
        .expect("ask");
    assert_eq!(steps, ["ask 1 0/4", "got 1 1/4", "ask 2 1/4", "got 2 2/4"]);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    assert_eq!(rows[1].cloud, Some(true));
    assert_eq!(rows[2].cloud, None);
    // The answers so far are kept.
    let rows = service
        .steam_cloud(&ids, None, false, &GO_ON, &mut |_| {})
        .expect("cache");
    let known: Vec<Option<bool>> = rows.iter().map(|row| row.cloud).collect();
    assert_eq!(known, [Some(true), Some(true), None, None]);
}

#[test]
fn several_files_are_a_list_and_each_gets_its_best_folder() {
    let fixture = Fixture::new();
    let with_saves = fixture.write("games/Crystal Cave/Crystal Cave.exe", "x");
    fixture.write("games/Crystal Cave/Saves/slot1.sav", "save");
    let without = fixture.write("games/Zqx Wvut/Zqx Wvut.exe", "x");
    let taken = fixture.write("games/Alpha/Alpha.exe", "x");
    let service = fixture.open();
    let DropView::Games { launcher, items } =
        drop_files(&service, &[&with_saves, &without, &taken])
    else {
        panic!("not a list");
    };
    assert_eq!(launcher, None);
    let marks: Vec<(&str, bool)> = items
        .iter()
        .map(|item| (item.name.as_str(), item.existing.is_some()))
        .collect();
    assert_eq!(
        marks,
        [
            ("Crystal Cave", false),
            ("Zqx Wvut", false),
            ("Alpha", true)
        ]
    );

    let results = analyze(&service, &GameSource::Items, &to_analyze(&items));
    assert_eq!(results.len(), 3);
    let found = results[0].found.as_ref().expect("found");
    assert!(
        same(&found.path, &fixture.at("games/Crystal Cave/Saves")),
        "{found:?}"
    );
    assert_eq!(results[1].found, None, "no path is not a text");
    assert!(!service.is_busy());
}

/// A list of games with nothing but their program, called `A0`, `A1`, ...
fn many_games(fixture: &Fixture, service: &AppService, count: usize) -> Vec<GameItem> {
    let files: Vec<PathBuf> = (0..count)
        .map(|at| fixture.write(&format!("games/A{at}/A{at}.exe"), "x"))
        .collect();
    let refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let DropView::Games { items, .. } = drop_files(service, &refs) else {
        panic!("not a list");
    };
    items
}

/// Stop at the first result: the games being searched together with it give
/// none, the ones that follow never start, and nothing is created.
#[test]
fn stopping_the_analysis_stops_before_the_next_games() {
    const TOGETHER: usize = 4;
    let fixture = Fixture::new();
    let service = fixture.open();
    let items = many_games(&fixture, &service, 12);
    let before = names(&service);
    let cancel = AtomicBool::new(false);
    let mut started = Vec::new();
    let mut finished = 0;
    let all = service
        .analyze_games(
            &GameSource::Items,
            &to_analyze(&items),
            None,
            &cancel,
            &mut |step| match step {
                AnalysisStep::Started { id } => started.push(id),
                AnalysisStep::Finished { .. } => {
                    finished += 1;
                    cancel.store(true, Ordering::SeqCst);
                }
            },
        )
        .expect("analyze");
    assert!(!all);
    assert_eq!(finished, 1, "nothing is told after the stop");
    // The thread that gave the result may have taken one more.
    assert!((1..=TOGETHER + 1).contains(&started.len()), "{started:?}");
    assert_eq!(names(&service), before, "nothing was created");
    assert!(!service.is_busy());
}

#[test]
fn an_analysis_stopped_before_it_starts_searches_nothing() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let items = many_games(&fixture, &service, 3);
    let cancel = AtomicBool::new(true);
    let all = service
        .analyze_games(
            &GameSource::Items,
            &to_analyze(&items),
            None,
            &cancel,
            &mut |step| panic!("{step:?}"),
        )
        .expect("analyze");
    assert!(!all);
}

/// A program that is a link to nothing: its size cannot be read, and the
/// search of that game ends with an error, as in 3.x. The others go on.
#[test]
fn a_game_whose_search_fails_does_not_stop_the_others() {
    let fixture = Fixture::new();
    let exe = fixture.write("games/Crystal Cave/Crystal Cave.exe", "x");
    fixture.write("games/Crystal Cave/Saves/slot1.sav", "save");
    let last = fixture.write("games/Moon Quest/Moon Quest.exe", "x");
    fixture.write("games/Moon Quest/Saves/slot1.sav", "save");
    let broken = fixture.at("games/Broken");
    fs::create_dir_all(broken.join("Saves")).expect("mkdir");
    let gone = fixture.at("gone");
    fs::create_dir_all(&gone).expect("mkdir");
    let link = broken.join("game.exe");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&gone, &link).expect("symlink");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &gone])
            .output()
            .expect("mklink");
        assert!(made.status.success(), "{made:?}");
    }
    fs::remove_dir(&gone).expect("remove");

    let service = fixture.open();
    let game = |id: u32, name: &str, path: &Path| GameToAnalyze {
        id,
        name: name.into(),
        path: path.display().to_string(),
        app_id: None,
    };
    let broken = game(1, "Broken", &broken);
    // Alone it is an error, not "nothing found".
    let request = GameRequest {
        profile_name: "Broken".into(),
        install_dir: Some(broken.path.clone()),
        steam_app_id: None,
        executable: None,
        with_steam_games: false,
    };
    let alone = service.detect_save_paths(&request, None).expect("search");
    if cfg!(windows) {
        assert!(matches!(alone, Detection::Error { .. }), "{alone:?}");
    }

    let games = [
        game(0, "Crystal Cave", &exe),
        broken,
        game(2, "Moon Quest", &last),
    ];
    let results = analyze(&service, &GameSource::Items, &games);
    assert_eq!(results.len(), 3);
    let folder = |at: usize| results[at].found.as_ref().expect("found").path.clone();
    assert!(same(&folder(0), &fixture.at("games/Crystal Cave/Saves")));
    assert_eq!(results[1].found.is_none(), cfg!(windows));
    assert!(same(&folder(2), &fixture.at("games/Moon Quest/Saves")));
}

/// The lists read by one search are not used by the next one.
#[test]
fn saves_made_after_a_search_are_found_by_the_next_one() {
    let fixture = Fixture::new();
    let exe = fixture.write("games/Crystal Cave/Crystal Cave.exe", "x");
    let service = fixture.open();
    let game = GameToAnalyze {
        id: 0,
        name: "Crystal Cave".into(),
        path: exe.display().to_string(),
        app_id: None,
    };
    let search = || analyze(&service, &GameSource::Items, std::slice::from_ref(&game));
    let before = search();
    fixture.write("games/Crystal Cave/Saves/slot1.sav", "save");
    let after = search();
    assert_ne!(before, after);
    let found = after[0].found.as_ref().expect("found");
    assert!(same(&found.path, &fixture.at("games/Crystal Cave/Saves")));
}

/// Playnite's database with one game, and an empty one.
#[cfg(windows)]
#[test]
fn a_launcher_library_is_a_list() {
    use ss_sources::playnite::build::{Field, database, document};

    let fixture = Fixture::new();
    let game = fixture.at("games/Frost Bay");
    fs::create_dir_all(&game).expect("mkdir");
    let exe = fixture.write("pc/Playnite/Playnite.DesktopApp.exe", "x");
    let library = fixture.pc("Users/Player/AppData/Roaming/Playnite/library");
    fs::create_dir_all(&library).expect("mkdir");
    fs::write(library.join("games.db"), database(&[], 0)).expect("write");
    let service = fixture.open();
    assert_eq!(
        drop_files(&service, &[&exe]),
        DropView::Message {
            code: "libraryEmpty",
            values: vec!["Playnite".into()]
        }
    );
    let folder = game.display().to_string();
    let document = document(&[
        Field::Str("Name", "Frost Bay"),
        Field::Str("InstallDirectory", &folder),
        Field::Bool("IsInstalled", true),
    ]);
    fs::write(library.join("games.db"), database(&[document], 0)).expect("write");
    let DropView::Games { launcher, items } = drop_files(&service, &[&exe]) else {
        panic!("not a list");
    };
    assert_eq!(launcher.as_deref(), Some("Playnite"));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Frost Bay");

    // 3.x saved the game's folder as its program too.
    let results = analyze(&service, &GameSource::Items, &to_analyze(&items));
    assert_eq!(results[0].executable, None);
    let install = results[0].install_dir.as_deref().expect("folder");
    assert!(same(install, &game), "{install}");
}

#[test]
fn a_taken_name_becomes_the_next_number_in_one_write() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let folder = fixture.at("saves/alpha");
    let saved = service
        .create_profiles(&BatchProfiles {
            profiles: vec![
                profile("Alpha", &folder),
                profile("Play Alpha.exe", &folder),
                profile("Omega", &folder),
            ],
            clean_names: true,
        })
        .expect("create");
    let added: Vec<&str> = saved.added.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(added, ["Alpha (2)", "Alpha (3)", "Omega"]);
    assert!(saved.updated.is_empty() && saved.failed.is_empty());
    let file = fixture.profiles_file();
    assert_eq!(file["profiles"]["Alpha"]["overrides"]["max_backups"], 9);
    assert!(file["profiles"]["Alpha (3)"].is_object());
}

/// The command line or 3.x can add a profile while the window is open.
#[test]
fn profiles_added_by_another_program_are_kept() {
    let fixture = Fixture::new();
    let window = fixture.open();
    let other = fixture.open();
    let folder = fixture.at("saves/alpha");
    let batch = |name: &str| BatchProfiles {
        profiles: vec![profile(name, &folder)],
        clean_names: true,
    };
    other.create_profiles(&batch("Omega")).expect("other");
    let saved = window.create_profiles(&batch("Omega")).expect("window");
    assert_eq!(saved.added[0].name, "Omega (2)");
    assert_eq!(names(&window), ["Alpha", "Omega", "Omega (2)"]);
}

/// A profile with several save folders, picked again with a folder it
/// already saves, does not lose the others.
#[test]
fn a_known_folder_does_not_remove_the_other_ones() {
    let fixture = Fixture::new();
    fixture.write("saves/more/slot1.sav", "more");
    let folders = [fixture.at("saves/alpha"), fixture.at("saves/more")];
    fixture.write(
        "config/game_save_profiles.json",
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Alpha": {"paths": folders, "backup_folder_name": "Alpha"}}
        })
        .to_string(),
    );
    let service = fixture.open();
    let again = BatchProfile {
        replaces: Some("Alpha".into()),
        ..profile("Alpha", &folders[0])
    };
    let saved = service
        .create_profiles(&BatchProfiles {
            profiles: vec![again],
            clean_names: false,
        })
        .expect("update");
    assert_eq!(saved.updated.len(), 1);
    assert_eq!(
        fixture.profiles_file()["profiles"]["Alpha"]["paths"],
        json!(folders)
    );
}

/// 3.x: "Foo" renamed to "Bar" keeps the backup folder `Foo`; a new "Foo"
/// got the same folder, and each one's rotation deleted the other's backups.
#[test]
fn differs_from_3x_two_profiles_never_share_a_backup_folder() {
    let fixture = Fixture::new();
    let folder = fixture.at("saves/alpha");
    fixture.write(
        "config/game_save_profiles.json",
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Bar": {"paths": [folder], "backup_folder_name": "Foo"}}
        })
        .to_string(),
    );
    let service = fixture.open();
    service
        .create_profiles(&BatchProfiles {
            profiles: vec![profile("foo", &folder), profile("Free", &folder)],
            clean_names: false,
        })
        .expect("create");
    let single: NewProfile =
        serde_json::from_value(json!({"name": "FOO", "path": folder})).expect("new profile");
    service.create_profile(&single).expect("create one");
    let file = fixture.profiles_file();
    let backups = |name: &str| file["profiles"][name]["backup_folder_name"].clone();
    assert_eq!(backups("Bar"), "Foo");
    assert_eq!(backups("foo"), "foo (2)");
    assert_eq!(backups("FOO"), "FOO (3)");
    assert_eq!(backups("Free"), "Free");
}

/// 3.x saved "(No path found)", translated, as the path of a Steam game.
#[test]
fn differs_from_3x_no_path_found_is_never_a_profile() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let mut lost = profile("Lost Game", Path::new("(Nessun percorso trovato)"));
    lost.install_dir = Some(fixture.root.display().to_string());
    let saved = service
        .create_profiles(&BatchProfiles {
            profiles: vec![lost, profile("Good Game", &fixture.at("saves/alpha"))],
            clean_names: false,
        })
        .expect("create");
    assert_eq!(saved.added.len(), 1, "the others are saved");
    assert_eq!(saved.failed.len(), 1);
    assert_eq!(saved.failed[0].name, "Lost Game");
    assert_eq!(saved.failed[0].error.code, "pathNotFound");
    assert_eq!(names(&service), ["Alpha", "Good Game"]);
}

/// 3.x replaced the profile of a Steam game picked again: its settings and
/// its auto-backup were lost, and nothing told the user.
#[test]
fn differs_from_3x_a_steam_profile_changes_only_when_asked() {
    let fixture = Fixture::new();
    let new_folder = fixture.at("saves/new");
    fs::create_dir_all(&new_folder).expect("mkdir");
    let service = fixture.open();
    let id = service.profiles()[0].id.clone();
    let batch = |replaces: Option<&str>| BatchProfiles {
        profiles: vec![BatchProfile {
            replaces: replaces.map(String::from),
            ..profile("Alpha", &new_folder)
        }],
        clean_names: false,
    };
    let saved = service.create_profiles(&batch(None)).expect("create");
    assert_eq!(saved.added[0].name, "Alpha (2)");
    let old = fixture.at("saves/alpha").display().to_string();
    let alpha = |file: &Value| file["profiles"]["Alpha"]["paths"][0].clone();
    assert_eq!(alpha(&fixture.profiles_file()), old.as_str());

    let saved = service
        .create_profiles(&batch(Some("Alpha")))
        .expect("update");
    assert_eq!(saved.added, []);
    assert_eq!(saved.updated[0].id, id, "the same profile");
    let file = fixture.profiles_file();
    assert_eq!(alpha(&file), new_folder.display().to_string().as_str());
    assert_eq!(file["profiles"]["Alpha"]["overrides"]["max_backups"], 9);
    assert_eq!(file["profiles"]["Alpha"]["backup_folder_name"], "Alpha");
}

#[test]
fn several_profiles_are_never_written_outside_the_sandbox() {
    let fixture = Fixture::new();
    let outside = tempfile::tempdir().expect("temp dir");
    fixture.write(
        "config/settings.json",
        &json!({"backup_base_dir": outside.path()}).to_string(),
    );
    let service = fixture.open();
    let refused = service.create_profiles(&BatchProfiles {
        profiles: vec![profile("New", &fixture.at("saves/alpha"))],
        clean_names: true,
    });
    assert!(
        matches!(refused, Err(ServiceError::OutsideSandbox { .. })),
        "{refused:?}"
    );
    assert_eq!(names(&service), ["Alpha"]);
}

/// `RetroArch` and ares: each game says its core or console, the first page
/// of the list. The other emulators have no such page.
#[test]
fn games_of_retroarch_and_ares_have_their_page() {
    let fixture = Fixture::new();
    // Linux reads the user folders, Windows the program's folder.
    let retroarch = if cfg!(windows) {
        "pc/RetroArch"
    } else {
        "pc/Users/Player/.config/retroarch"
    };
    let exe = fixture.write("pc/RetroArch/retroarch.exe", "x");
    fixture.write(&format!("{retroarch}/retroarch.cfg"), "");
    for save in [
        "Snes9x/Star Courier (USA).srm",
        "mGBA/Pocket Knights (USA).srm",
        "Loose (USA).srm",
    ] {
        fixture.write(&format!("{retroarch}/saves/{save}"), "x");
    }
    let ares = fixture.write("pc/ares/ares.exe", "x");
    let saves = fixture.pc("ares/Saves").display().to_string();
    fixture.write(
        "pc/ares/settings.bml",
        &format!("Paths\n  Saves: {}/\n", saves.replace('\\', "/")),
    );
    fixture.write("pc/ares/Saves/Nintendo 64/Moon Base (USA).ram", "x");
    let service = fixture.open();
    let pages = |exe: &Path| -> Vec<(String, Option<String>)> {
        let DropView::Emulator { games, .. } = drop_files(&service, &[exe]) else {
            panic!("no games");
        };
        let mut pages: Vec<_> = games
            .into_iter()
            .map(|group| (group.name, group.page))
            .collect();
        pages.sort();
        pages
    };
    let found = pages(&exe);
    let cores: Vec<Option<&str>> = found.iter().map(|(_, page)| page.as_deref()).collect();
    assert_eq!(
        cores,
        [Some("RetroArch"), Some("mGBA"), Some("Snes9x")],
        "{found:?}"
    );
    let found = pages(&ares);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1.as_deref(), Some("Nintendo 64"));
}
