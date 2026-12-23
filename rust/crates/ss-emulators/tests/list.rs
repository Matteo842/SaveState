//! The list the user sees (`ss_emulators::list`), for every emulator of the
//! registry: never two rows with the same text, never two folders of one
//! game with the same text, no save lost on the way, and no question after
//! the list but for the yuzu family.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use ss_emulators::list::{Choice, Row, rows};
use ss_emulators::toolbox::sfo;
use ss_emulators::{EMULATORS, EmuContext, EmulatorGame, EmulatorScan, Emulators, fixture, xenia};
use ss_sources::py::{Environ, Os};

/// The emulators that ask which folder to use, as 3.x did.
const ASK_FOLDER: [&str; 5] = ["yuzu", "citron", "eden", "eglantine", "lichii"];

/// The rules of a list, whatever the emulator.
fn check(what: &str, key: &str, games: &[EmulatorGame], rows: &[Row]) {
    let asks = ASK_FOLDER.contains(&key);
    let mut names = HashSet::new();
    for row in rows {
        let text = (row.page.clone(), row.name.trim().to_lowercase());
        assert!(names.insert(text), "{what}: two rows '{}'", row.name);
        // The profile names too, or only one of them could be made.
        let mut places = HashSet::new();
        assert!(!row.choices.is_empty(), "{what}: '{}' is empty", row.name);
        if asks {
            assert!(row.aside.is_empty(), "{what}: '{}' hides a save", row.name);
        } else {
            assert_eq!(row.choices.len(), 1, "{what}: '{}' asks", row.name);
        }
        for choice in row.choices.iter().chain(&row.aside) {
            assert_eq!(
                choice.place.is_some(),
                row.choices.len() + row.aside.len() > 1,
                "{what}: '{}'",
                row.name
            );
            let place = choice.place.as_ref().map(ToString::to_string);
            assert!(
                places.insert(place.clone().unwrap_or_default().to_lowercase()),
                "{what}: '{}' has two folders called {place:?}",
                row.name
            );
        }
    }
    let saves = |game: &EmulatorGame| {
        let paths: Vec<PathBuf> = game.folders().cloned().collect();
        (paths, game.title_id.clone())
    };
    let mut given: Vec<_> = games.iter().map(saves).collect();
    let mut listed: Vec<_> = rows
        .iter()
        .flat_map(|row| row.choices.iter().chain(&row.aside))
        .map(|choice| saves(&choice.game))
        .collect();
    given.sort();
    listed.sort();
    assert_eq!(given, listed, "{what}: a save was lost or doubled");
}

/// Every synthetic world of the comparison with 3.x, family by family.
#[test]
fn no_equal_rows_in_any_world_of_any_emulator() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/emulators");
    let families: Vec<PathBuf> = fs::read_dir(&root)
        .expect("fixtures")
        .map(|entry| entry.expect("entry").path().join("cases.json"))
        .filter(|file| file.is_file())
        .collect();
    let seen: BTreeSet<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = families
            .iter()
            .map(|file| scope.spawn(|| family(file)))
            .collect();
        runs.into_iter()
            .flat_map(|run| run.join().expect("family"))
            .collect()
    });
    for info in &EMULATORS {
        assert!(
            seen.contains(info.key),
            "no world has games of {}: add one",
            info.key
        );
    }
}

/// Checks the worlds of one family; the emulators that had games.
fn family(cases: &Path) -> BTreeSet<String> {
    let spec: Value =
        serde_json::from_str(&fs::read_to_string(cases).expect("cases")).expect("json");
    let mut seen = BTreeSet::new();
    for world in spec["worlds"].as_array().expect("worlds") {
        let tmp = tempfile::tempdir().expect("tempdir");
        fixture::build_world(world, tmp.path()).expect("world");
        let emulators = Emulators::new(fixture::context(world, tmp.path()));
        for target in world["scans"].as_array().into_iter().flatten() {
            let target = target.as_str().expect("path");
            let path = tmp.path().join(target).display().to_string();
            // The folder of the test may have any name: what the emulator
            // is comes from the path in the world.
            let Some(key) = ss_emulators::registry::detect_key(target) else {
                continue;
            };
            let EmulatorScan::Games(games) = emulators.find_profiles(key, &path) else {
                continue;
            };
            if !games.is_empty() {
                seen.insert(key.to_owned());
            }
            check(
                &format!("{} {target}", world["name"]),
                key,
                &games,
                &rows(key, &games),
            );
        }
    }
    seen
}

fn game(emulator: &'static str, id: &str, name: &str, label: &str, path: &str) -> EmulatorGame {
    EmulatorGame {
        emulator,
        title_id: id.to_owned(),
        game_name: name.to_owned(),
        folder_label: label.to_owned(),
        label_in_name: !label.is_empty(),
        save_folder: PathBuf::from(path),
        extra_folders: Vec::new(),
    }
}

/// The worst lists an emulator could give, for each of them: the same game
/// in places with the same label, different games with the same name, names
/// that become the same only after they were told apart.
#[test]
fn no_equal_rows_from_the_worst_lists() {
    const USER: &str = "97A1DAE861CD445AB9645267B3AB99BE";
    const LONG: &str = "ember trials-0123456789abcdef0123456789abcdef";
    for info in &EMULATORS {
        let one =
            |id: &str, name: &str, label: &str, path: &str| game(info.key, id, name, label, path);
        let lists = [
            vec![
                one("A1", "Ember", "", "/one/saves/A1"),
                one("A1", "Ember", "", "/two/saves/A1"),
                one("A1", "A1", "", "/two/copy/saves/A1"),
                one("A1", "Ember", "Citra Folder", "/three/saves/A1"),
                one("A1", "Ember", "Citra Folder", "/four/saves/A1"),
            ],
            vec![
                one("A1", "Ember", "", "/one/A1"),
                one("B2", "EMBER", "", "/one/B2"),
                one("C3", "Ember (A1)", "", "/one/C3"),
                one("C4", "ember ", "", "/one/C4"),
            ],
            vec![
                one(&format!("{LONG}1"), "Ember", "", "/one/a.sav"),
                one(&format!("{LONG}2"), "Ember", "", "/one/b.sav"),
            ],
            vec![
                one("", "Ember", "", "/one/a.sav"),
                one("", "Ember", "", "/one/b.sav"),
                one("", "Ember", "", "/one/b.sav"),
                one("", "Ember (2)", "", "/one/c.sav"),
            ],
            vec![
                one("A1", "Ember", "Yuzu Folder", &format!("/nand/{USER}/A1")),
                one(
                    "A1",
                    "Ember",
                    "Yuzu Folder",
                    &format!("/nand/{}/A1", "1".repeat(32)),
                ),
                one("A1", "Ember", "Yuzu Folder", &format!("/other/{USER}/A1")),
            ],
            vec![
                one("A1", "Ember", "card.ps2", "/cards/card.ps2"),
                one("A1", "Ember", "card.ps2", "/cards/card.ps2"),
                one("A2", "Ember", "card.ps2", "/cards/card.ps2"),
            ],
        ];
        for (at, list) in lists.iter().enumerate() {
            check(
                &format!("{} list {at}", info.key),
                info.key,
                list,
                &rows(info.key, list),
            );
        }
    }
}

struct World {
    tmp: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        Self {
            tmp: tempfile::tempdir().expect("tempdir"),
        }
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.tmp.path().join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    /// Every file in `rel` was written `seconds` after 1970.
    fn saved(&self, rel: &str, seconds: u64) {
        fn set(path: &Path, time: SystemTime) {
            for entry in fs::read_dir(path).expect("folder") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    set(&path, time);
                } else {
                    let file = fs::File::options().write(true).open(&path).expect("open");
                    file.set_modified(time).expect("time");
                }
            }
        }
        set(
            &self.tmp.path().join(rel),
            UNIX_EPOCH + Duration::from_secs(seconds),
        );
    }

    /// `(row, its place, the places not used)` of the emulator `key` in the
    /// folder `emu`.
    fn list(&self, key: &str) -> Vec<(String, Vec<String>)> {
        let at = |rel: &str| self.tmp.path().join(rel).display().to_string();
        let emulators = Emulators::new(EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", at("appdata").as_str()),
                ("USERPROFILE", at("home").as_str()),
            ]),
        });
        let EmulatorScan::Games(games) = emulators.find_profiles(key, &at("emu")) else {
            panic!("{key}: no games");
        };
        let rows = rows(key, &games);
        check(key, key, &games, &rows);
        rows.into_iter()
            .map(|row| {
                let places = |choices: &[Choice]| -> Vec<String> {
                    choices
                        .iter()
                        .filter_map(|choice| choice.place.as_ref())
                        .map(|place| place.to_string().replace(&at(""), "").replace('\\', "/"))
                        .collect()
                };
                let mut aside = places(&row.aside);
                aside.sort();
                let mut places = places(&row.choices);
                places.extend(aside);
                (row.name, places)
            })
            .collect()
    }
}

/// The row `name`, the place of its save, then those not used.
fn row(name: &str, places: &[&str]) -> (String, Vec<String>) {
    (
        name.to_owned(),
        places.iter().map(|place| (*place).to_owned()).collect(),
    )
}

/// What Matteo saw: a game that is in no title list, saved by one user in
/// the old layout and in the new one.
#[test]
fn shadps4_same_user_in_both_layouts_is_one_row() {
    let world = World::new();
    let save_title = |title: &str| sfo::build(&[("MAINTITLE", title), ("SUBTITLE", "")]);
    for user in ["savedata/1", "home/1000/savedata"] {
        let dir = format!("emu/user/{user}/CUSA99901");
        world.write(
            &format!("{dir}/A/sce_sys/param.sfo"),
            &save_title("GAME DATA"),
        );
        world.write(
            &format!("{dir}/B/sce_sys/param.sfo"),
            &save_title("Ember Trials SaveData"),
        );
    }
    // The one played last.
    let old = "emu/user/savedata/1/CUSA99901";
    world.saved(old, 1_000_000);
    world.saved("emu/user/home/1000/savedata/CUSA99901", 2_000_000);
    let places = ["new ShadPS4 folder", "old ShadPS4 folder"];
    assert_eq!(world.list("shadps4"), [row("Ember Trials", &places)]);

    world.saved(old, 3_000_000);
    let places = ["old ShadPS4 folder", "new ShadPS4 folder"];
    assert_eq!(world.list("shadps4"), [row("Ember Trials", &places)]);

    // A second user has a row.
    world.write("emu/user/home/1001/savedata/CUSA99901/B/data", b"x");
    world.write(
        "emu/user/users.json",
        br#"{"Users": {"user": [{"user_id": 1000, "user_name": "Anna"}]}}"#,
    );
    assert_eq!(
        world.list("shadps4"),
        [
            row("CUSA99901 (user 2)", &[]),
            row("Ember Trials (Anna)", &places),
        ]
    );
}

#[test]
fn rpcs3_same_user_in_two_installs_is_one_row() {
    let world = World::new();
    for (install, id) in [
        ("emu", "BLES99901"),
        ("appdata/rpcs3", "BLES99901"),
        // Another edition of the game: another game, not another folder.
        ("emu", "BLUS99902"),
    ] {
        let dir = format!("{install}/dev_hdd0/home/00000001/savedata/{id}-SAVE");
        world.write(
            &format!("{dir}/PARAM.SFO"),
            &sfo::build(&[("TITLE", "Paper Harbor")]),
        );
        world.saved(
            &dir,
            if install == "emu" {
                2_000_000
            } else {
                1_000_000
            },
        );
    }
    assert_eq!(
        world.list("rpcs3"),
        [
            row(
                "Paper Harbor (BLES99901)",
                &["RPCS3 folder, emu", "RPCS3 folder, appdata/rpcs3"]
            ),
            row("Paper Harbor (BLUS99902)", &[]),
        ]
    );
}

/// What Matteo saw: the same game in the folders of Azahar and of Citra.
#[test]
fn azahar_and_citra_use_their_own_folder() {
    let world = World::new();
    let save = "sdmc/Nintendo 3DS/0/0/title/00040000/0f9a1100/data/00000001/save.bin";
    world.write(&format!("appdata/Azahar/{save}"), b"x");
    world.write(&format!("appdata/Citra/{save}"), b"x");
    let name = "000400000f9a1100";
    assert_eq!(
        world.list("azahar"),
        [row(name, &["Azahar folder", "Citra folder"])]
    );
    // Played last in Azahar, but it is Citra that was dropped.
    world.saved("appdata/Citra", 1_000_000);
    assert_eq!(
        world.list("citra"),
        [row(name, &["Citra folder", "Azahar folder"])]
    );
    world.write(&format!("emu/user/{save}"), b"x");
    world.saved("emu/user", 1_000_000);
    assert_eq!(
        world.list("azahar"),
        [row(
            name,
            &[
                "Azahar folder, appdata/Azahar",
                "Azahar folder, emu/user",
                "Citra folder",
            ]
        )]
    );
}

/// What Matteo saw: a choice between a profile code and `Xenia`, with one
/// profile and a folder left by an old Xenia.
#[test]
fn xenia_uses_the_folder_of_the_xenia_dropped() {
    let world = World::new();
    let title = "99990001";
    let canary = "emu/content/E030000000000B0B";
    world.write(&format!("{canary}/{title}/00000001/slot/data"), b"x");
    world.write(
        &format!("{canary}/{title}/Headers/00000001/slot.header"),
        &xenia::header_bytes("Moss Kingdom"),
    );
    // Nothing to choose: only folders inside.
    fs::create_dir_all(
        world
            .tmp
            .path()
            .join(format!("emu/content/{title}/00000001/slot/empty")),
    )
    .expect("mkdir");
    assert_eq!(world.list("xenia"), [row("Moss Kingdom", &[])]);

    let old = format!("home/Documents/Xenia/content/{title}/00000001/slot/data");
    world.write(&old, b"x");
    assert_eq!(
        world.list("xenia"),
        [row(
            "Moss Kingdom",
            &["Xenia Canary folder", "Xenia folder"]
        )]
    );

    world.write(
        &format!("emu/content/E030000000000A0A/{title}/00000001/slot/data"),
        b"x",
    );
    world.saved(canary, 1_000_000);
    assert_eq!(
        world.list("xenia"),
        [row(
            "Moss Kingdom",
            &[
                "Xenia Canary folder, profile 1",
                "Xenia Canary folder, profile 2",
                "Xenia folder",
            ]
        )]
    );
}
