//! A search of many games that share what they read ([`Reads`]) gives the
//! same folders, scores and order as one search for each game that asks
//! everything to the disk. Only made-up trees in a temporary folder.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use ss_detect::ini_scan::{Control, Engine, Outcome, PathEntry, Request, Status, detect};
use ss_detect::py::Environ;
use ss_detect::{DetectEnv, Reads, SteamGame, fixture};

/// The folders of the user, `(variable, folder)`.
const PLACES: &[(&str, &str)] = &[
    ("USERPROFILE", "Users/Player"),
    ("APPDATA", "Users/Player/AppData/Roaming"),
    ("LOCALAPPDATA", "Users/Player/AppData/Local"),
    ("PUBLIC", "Users/Public"),
    ("ProgramData", "ProgramData"),
    ("HOME", "home/player"),
];

/// Games that meet in the same places, each with something of its own that a
/// list of names could get wrong.
const GAMES: &[&str] = &[
    "Crystal Cave",
    "Crystal Cave II",
    "Moon Quest",
    "Éclat d'Hiver",
    "雪の道",
    "Iron Harbor",
    "Linked Lands",
    "Zqx Wvut",
    "Frost Bay",
    "Gone Game",
];

/// `path` as this system writes it.
fn native(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// A link to a folder: a junction on Windows (no special right needed).
fn link_folder(link: &Path, target: &Path) {
    fs::create_dir_all(link.parent().expect("parent")).expect("mkdir");
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("symlink");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([native(link), native(target)])
            .output()
            .expect("mklink");
        assert!(made.status.success(), "{made:?}");
    }
}

struct World {
    dir: tempfile::TempDir,
    env: DetectEnv,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let tree = json!({"tree": [
            // The same company folder for two games, and one inside it with
            // other capital letters than the name.
            "Users/Player/AppData/Local/North Studio/Crystal Cave/Saved/SaveGames/slot1.sav",
            "Users/Player/AppData/Local/North Studio/CRYSTAL CAVE II/Saves/slot1.sav",
            "Users/Player/AppData/Local/CrystalCave/Saved/SaveGames/slot2.sav",
            "home/player/.local/share/North Studio/Crystal Cave/Saves/slot1.sav",
            "home/player/.local/share/crystal cave ii/saves/slot1.sav",
            // The same name in many places, with and without saves.
            "Users/Player/Documents/My Games/Moon Quest/Save/save.dat",
            "Users/Player/Saved Games/Moon Quest/profile.sav",
            "Users/Player/AppData/Roaming/moon quest/config.txt",
            "home/player/.config/Moon Quest/save.dat",
            "home/player/.config/unity3d/North Studio/Moon Quest/save.dat",
            // Letters beyond ASCII, with other capital letters too.
            "Users/Player/AppData/Roaming/éclat d'hiver/saves/a.sav",
            "Users/Player/Documents/Éclat d'Hiver/b.sav",
            "home/player/.local/share/Éclat d'Hiver/saves/a.sav",
            "Users/Player/AppData/LocalLow/北の会社/雪の道/save1.sav",
            "home/player/.local/share/雪の道/save1.sav",
            // A file where a folder could be.
            "Users/Player/AppData/Local/Iron Harbor",
            "home/player/.config/Iron Harbor",
            "games/Iron Harbor/Saves/slot1.sav",
            // Folders with nothing of these games in them.
            "Users/Player/AppData/Local/Temp/",
            "Users/Player/AppData/Local/Unrelated/Saves/x.sav",
            "Users/Public/Documents/",
            "ProgramData/North Studio/",
            {"path": "games/Frost Bay/steam_emu.ini",
             "text": "[Settings]\nSavePath=%APPDATA%\\North Studio\\Frost Bay\n"},
            "Users/Player/AppData/Roaming/North Studio/Frost Bay/slot.sav",
            "elsewhere/lands/Saves/slot1.sav",
            "elsewhere/removed/x",
        ]});
        fixture::build_world(&tree, dir.path()).expect("world");
        for game in GAMES {
            let exe = dir.path().join("games").join(game).join("bin/game.exe");
            fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
            fs::write(exe, vec![0; 200_000]).expect("exe");
        }
        let at = |name: &str| dir.path().join(name);
        for place in [
            "Users/Player/AppData/Local/Linked Lands",
            "home/player/.local/share/Linked Lands",
        ] {
            link_folder(&at(place), &at("elsewhere/lands"));
        }
        link_folder(&at("games/Linked Lands/Data"), &at("elsewhere/lands"));
        // Links to a folder that is gone.
        for place in [
            "Users/Player/AppData/Local/Gone Game",
            "home/player/.config/Gone Game",
        ] {
            link_folder(&at(place), &at("elsewhere/removed"));
        }
        fs::remove_dir_all(at("elsewhere/removed")).expect("remove");

        let mut environ = Environ::from_pairs([]);
        for (name, folder) in PLACES {
            environ.set(name, &native(&at(folder)));
        }
        let env = DetectEnv {
            environ,
            steam_install_path: None,
        };
        Self { dir, env }
    }

    fn write(&self, relative: &str) {
        let path = self.dir.path().join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, "x").expect("write");
    }

    fn search(&self, game: &str) -> Outcome {
        let request = Request {
            game_install_dir: Some(native(&self.dir.path().join("games").join(game))),
            profile_name_suggestion: game.to_owned(),
            ini_whitelist: vec!["steam_emu.ini".to_owned()],
            ini_blacklist: Vec::new(),
            installed_steam_games: GAMES
                .iter()
                .zip(1..)
                .map(|(name, id)| SteamGame {
                    appid: format!("{id}0"),
                    name: (*name).to_owned(),
                })
                .collect(),
            steam_app_id: None,
        };
        let engine = if cfg!(windows) {
            Engine::Windows
        } else {
            Engine::Linux
        };
        let control = Control {
            cancellation_requested: false,
            is_running: &|| true,
            manager: None,
        };
        detect(&request, &self.env, engine, control, &mut |_| {})
    }

    /// Each game on its own, everything asked to the disk.
    fn one_by_one(&self, games: &[&str]) -> Vec<Outcome> {
        games.iter().map(|game| self.search(game)).collect()
    }
}

fn paths(outcome: &Outcome) -> &[PathEntry] {
    let Outcome::Finished { path_data, .. } = outcome else {
        panic!("not started");
    };
    path_data
}

fn found(outcome: &Outcome, end: &str) -> bool {
    let end = end.replace('/', std::path::MAIN_SEPARATOR_STR);
    paths(outcome)
        .iter()
        .any(|entry| entry.path.ends_with(&end))
}

#[test]
fn a_shared_search_finds_what_separate_searches_find() {
    let world = World::new();
    let alone = world.one_by_one(GAMES);
    // The trees say something: most games have a folder, one has none.
    let with_folder = alone.iter().filter(|o| !paths(o).is_empty()).count();
    assert!(with_folder >= 6, "{alone:#?}");
    let nothing = GAMES.iter().position(|g| *g == "Zqx Wvut").expect("game");
    assert!(
        matches!(
            &alone[nothing],
            Outcome::Finished {
                status: Status::NotFound,
                ..
            }
        ),
        "{:?}",
        alone[nothing]
    );

    // One after the other, in both directions: what is read first changes.
    for backwards in [false, true] {
        let reads = Arc::<Reads>::default();
        let _sharing = reads.share();
        let mut order: Vec<usize> = (0..GAMES.len()).collect();
        if backwards {
            order.reverse();
        }
        for at in order {
            assert_eq!(world.search(GAMES[at]), alone[at], "{}", GAMES[at]);
        }
    }

    // Four at a time, some times over: every run meets in other places.
    for _ in 0..3 {
        let reads = Arc::<Reads>::default();
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let _sharing = reads.share();
                    while let Some(game) = GAMES.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let at = GAMES.iter().position(|g| g == game).expect("game");
                        assert_eq!(world.search(game), alone[at], "{game}");
                    }
                });
            }
        });
    }
}

#[test]
fn a_folder_that_changes_between_two_searches_is_read_again() {
    let world = World::new();
    let (place, saves) = if cfg!(windows) {
        ("Users/Player/AppData/Roaming/Zqx Wvut", "Zqx Wvut/Saves")
    } else {
        ("home/player/.local/share/Zqx Wvut", "Zqx Wvut/Saves")
    };
    let games = ["Crystal Cave", "Zqx Wvut"];
    let search_all = || -> Vec<Outcome> {
        let reads = Arc::<Reads>::default();
        let _sharing = reads.share();
        world.one_by_one(&games)
    };
    let before = search_all();
    assert!(!found(&before[1], saves));

    // The game is played for the first time...
    world.write(&format!("{place}/Saves/slot1.sav"));
    let after = search_all();
    assert!(found(&after[1], saves), "{:#?}", after[1]);
    assert_eq!(after, world.one_by_one(&games));

    // ... and its folder is removed.
    fs::remove_dir_all(world.dir.path().join(place)).expect("remove");
    assert_eq!(search_all(), before);
}
