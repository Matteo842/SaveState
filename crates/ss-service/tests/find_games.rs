//! "Find Games" through the service, on a temporary sandbox with a
//! pretended computer in `pc/`: nothing here reads the real launchers, user
//! folders or internet.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::json;
use ss_service::{
    AnalysisStep, AppService, BatchProfile, BatchProfiles, FoundGamesView, GameSource,
    GameToAnalyze, SANDBOX_LIST_FILE_NAME, SANDBOX_MARKER_FILE_NAME, SAVE_LIST_FILE_NAME,
    SaveListSource, ServiceConfig, ServiceError,
};
use ss_sources::stores::LauncherPlaces;

const LIST: &str = r#"---
Alpha:
  files:
    "<home>/Alpha renamed":
      tags:
        - save
Harbor:
  files:
    "<home>/Harbor/<storeUserId>/*.sav":
      tags:
        - save
  steam:
    id: 10
Dolphin:
  files:
    "<home>/Dolphin": {}
Lone Portable:
  files:
    "<home>/Lone": {}
Not here:
  files:
    "<home>/Nothing": {}
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// One profile, `Mine`, that saves the folder the list calls Alpha.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = fs::canonicalize(dir.path()).expect("resolve");
        let base = base.display().to_string();
        let root = Path::new(base.strip_prefix(r"\\?\").unwrap_or(&base)).join("sandbox");
        let fixture = Self { _dir: dir, root };
        fixture.write(SANDBOX_MARKER_FILE_NAME, "test");
        let saves = fixture.write("pc/Users/Player/Alpha renamed/a.sav", "x");
        fixture.write(
            "config/settings.json",
            &json!({"backup_base_dir": fixture.at("backups"), "check_free_space_enabled": false})
                .to_string(),
        );
        fixture.write(
            "config/game_save_profiles.json",
            &json!({
                "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
                "profiles": {"Mine": {
                    "paths": [saves.parent()], "backup_folder_name": "Mine"
                }}
            })
            .to_string(),
        );
        fixture
    }

    fn at(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part))
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.at(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write");
        path
    }

    fn steam_game(&self, app_id: &str, name: &str) {
        self.write(
            &format!("pc/Steam/steamapps/appmanifest_{app_id}.acf"),
            &format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n"
            ),
        );
        self.write(&format!("pc/Steam/steamapps/common/{name}/game.exe"), "x");
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.at("config")),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }
}

/// Answers `body` (compressed) with an `ETag`, or 304 to who has it. Gives
/// the address and the questions it got.
fn fake_list(
    version: &'static str,
    body: &'static str,
) -> (SaveListSource, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/list", listener.local_addr().expect("addr"));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..read]).to_lowercase();
            let known = text.contains(&format!("if-none-match: \"{version}\""));
            log.lock().expect("log").push(text);
            if known {
                let _ = write!(
                    stream,
                    "HTTP/1.1 304 Not Modified\r\nconnection: close\r\n\r\n"
                );
                continue;
            }
            let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
            gzip.write_all(body.as_bytes()).expect("gzip");
            let bytes = gzip.finish().expect("gzip");
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\netag: \"{version}\"\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(&bytes);
        }
    });
    (SaveListSource::at(&url), asked)
}

/// The groups with the names of their games, and whether the saves of each
/// one are known.
fn shown(view: &FoundGamesView) -> Vec<(&str, Vec<(&str, bool)>)> {
    view.groups
        .iter()
        .map(|group| {
            let games = &group.games;
            (
                group.launcher.unwrap_or("-"),
                games
                    .iter()
                    .map(|game| (game.name.as_str(), game.found.is_some()))
                    .collect(),
            )
        })
        .collect()
}

fn find(service: &AppService) -> FoundGamesView {
    service.find_games(service.steam_path().as_deref(), &LauncherPlaces::default())
}

#[test]
fn games_are_found_by_launcher_and_by_the_saves_they_left() {
    let fixture = Fixture::new();
    fixture.steam_game("10", "Harbor");
    fixture.steam_game("20", "Unlisted");
    fixture.steam_game("431960", "Wallpaper Engine");
    fixture.write("pc/Users/Player/Harbor/123/a.sav", "x");
    fixture.write("pc/Users/Player/Lone/a.sav", "x");
    fixture.write("pc/Users/Player/Dolphin/a.sav", "x");
    let service = fixture.open();

    // Before the download: only what the launchers say.
    let view = find(&service);
    assert_eq!(view.list, None);
    assert_eq!(
        shown(&view),
        [("Steam", vec![("Harbor", false), ("Unlisted", false)])]
    );

    let (source, _) = fake_list("one", LIST);
    let list = service.update_save_list(Some(&source)).expect("download");
    assert_eq!(list.games, 5);
    let view = find(&service);
    assert_eq!(view.list, Some(list));
    // Alpha has a profile with another name, Dolphin is an emulator.
    assert_eq!(
        shown(&view),
        [
            ("Steam", vec![("Harbor", true), ("Unlisted", false)]),
            ("-", vec![("Lone Portable", true)])
        ]
    );
    let harbor = view.groups[0].games[0].found.as_ref().expect("found");
    assert_eq!(
        Path::new(&harbor.path),
        fixture.at("pc/Users/Player/Harbor")
    );
}

#[test]
fn steam_shows_also_the_games_with_a_profile() {
    let fixture = Fixture::new();
    fixture.steam_game("10", "Mine");
    fixture.steam_game("20", "harbor");
    fixture.steam_game("30", "Renamed one");
    fixture.write("pc/Users/Player/Harbor/123/a.sav", "x");
    fixture.write(
        "config/steam_cloud_cache.json",
        r#"{"20": {"has_cloud_saves": true, "source": "store"}}"#,
    );
    let service = fixture.open();
    // A profile with another name: found by the game's folder.
    service
        .create_profiles(&BatchProfiles {
            profiles: vec![BatchProfile {
                name: "My run".to_owned(),
                path: fixture.at("pc/Users/Player/Harbor").display().to_string(),
                executable: None,
                install_dir: Some(
                    fixture
                        .at("pc/Steam/steamapps/common/Renamed one")
                        .display()
                        .to_string(),
                ),
                replaces: None,
            }],
            clean_names: false,
        })
        .expect("create");
    let view = find(&service);
    let [steam] = &view.groups[..] else {
        panic!("{:?}", view.groups);
    };
    let games: Vec<_> = steam
        .games
        .iter()
        .map(|game| {
            let existing = game.existing.as_ref().map(|profile| &*profile.name);
            (&*game.name, existing, game.cloud)
        })
        .collect();
    assert_eq!(
        games,
        [
            ("harbor", None, Some(true)),
            ("Mine", Some("Mine"), None),
            ("Renamed one", Some("My run"), None)
        ]
    );
}

#[test]
fn the_list_is_downloaded_once_and_kept_when_the_next_download_fails() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(service.save_list(), None);
    let (source, asked) = fake_list("one", LIST);
    let first = service.update_save_list(Some(&source)).expect("download");
    let kept = fs::read(fixture.at("config").join(SAVE_LIST_FILE_NAME)).expect("kept");
    assert!(kept.len() < LIST.len(), "only what is used");

    // The second time the server only says that nothing changed.
    let second = service.update_save_list(Some(&source)).expect("again");
    assert_eq!(second.games, first.games);
    assert_eq!(asked.lock().expect("log").len(), 2);

    let (page, _) = fake_list(
        "page",
        "<html>\n<body>Sign in to this network</body>\n</html>",
    );
    let error = service.update_save_list(Some(&page));
    assert!(matches!(error, Err(ServiceError::SaveList(_))), "{error:?}");
    let nobody = SaveListSource::at("http://127.0.0.1:9/list");
    let error = service.update_save_list(Some(&nobody)).expect_err("nobody");
    assert_eq!(error.code(), "saveList");
    assert_eq!(service.save_list().expect("kept").games, first.games);

    // A file that is not a list is as none.
    fixture.write(&format!("config/{SAVE_LIST_FILE_NAME}"), "{");
    assert_eq!(service.save_list(), None);
}

#[test]
fn a_sandbox_never_downloads_the_real_list() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert!(service.save_list_source().is_none());
    let error = service.update_save_list(None).expect_err("no address");
    assert_eq!(error.code(), "saveList");
    fixture.write(SANDBOX_LIST_FILE_NAME, r#"{"url": "https://example.com/"}"#);
    assert!(service.save_list_source().is_none());
    fixture.write(SANDBOX_LIST_FILE_NAME, r#"{"url": "http://127.0.0.1:9/"}"#);
    assert!(service.save_list_source().is_some());
}

#[test]
fn the_search_says_when_a_profile_has_the_folder_already() {
    let fixture = Fixture::new();
    let game = fixture.write("pc/Games/Alpha renamed/game.exe", "x");
    let service = fixture.open();
    let games = [GameToAnalyze {
        id: 7,
        name: "Alpha renamed".to_owned(),
        path: game.parent().expect("parent").display().to_string(),
        app_id: None,
    }];
    let mut results = Vec::new();
    service
        .analyze_games(
            &GameSource::Installed,
            &games,
            None,
            &AtomicBool::new(false),
            &mut |step| {
                if let AnalysisStep::Finished { game } = step {
                    results.push(game);
                }
            },
        )
        .expect("analyze");
    let [result] = &results[..] else {
        panic!("{results:?}");
    };
    if let Some(found) = &result.found {
        let existing = result.existing.as_ref().map(|profile| &*profile.name);
        assert_eq!(existing, Some("Mine"), "{}", found.path);
    } else {
        panic!("not found");
    }
}
