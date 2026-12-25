//! Save folders that are not there any more: told once, never backed up,
//! and a drive that is only unplugged is not a problem.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Call, World, mins, profile_json, profiles, secs};
use ss_scheduler::{CloudTiming, MissingKind, MissingSaves, NoFeed, SchedulerEvent};

const INTERVAL: &str = r#"{"enabled": true, "mode": "interval_changed", "interval_minutes": 10}"#;
const ON_CLOSE: &str =
    r#"{"enabled": true, "mode": "process_close", "process_names": ["game.exe"]}"#;

/// Profiles called as given, each with its folder `saves/<name>`, with one
/// save and one backup already made.
fn world_with(names: &[&str], auto: &str) -> World {
    let mut world = World::build(
        |dir| {
            let entries: Vec<String> = names
                .iter()
                .map(|name| profile_json(name, &dir.join("saves").join(name), auto))
                .collect();
            profiles(&entries)
        },
        CloudTiming::default(),
        Box::new(NoFeed),
    );
    for name in names {
        world.write_save(&world.path("saves").join(name).join("a.sav"), b"one");
    }
    if auto == INTERVAL {
        world.run_for(mins(12));
        assert_eq!(world.take_calls().len(), names.len());
    } else {
        world.run_for(mins(1));
    }
    world.events();
    world
}

fn told(world: &World) -> Vec<(MissingKind, Vec<MissingSaves>)> {
    world
        .events()
        .into_iter()
        .filter_map(|event| match event {
            SchedulerEvent::SavesMissing { kind, profiles } => Some((kind, profiles)),
            _ => None,
        })
        .collect()
}

fn missing(name: &str, paths: &[&Path], partly: bool) -> MissingSaves {
    MissingSaves {
        profile: name.to_owned(),
        paths: paths.iter().map(|p| p.display().to_string()).collect(),
        partly,
    }
}

/// A folder on a drive that this computer does not have.
fn on_a_drive_away() -> PathBuf {
    if cfg!(windows) {
        ('D'..='Z')
            .rev()
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .find(|root| fs::metadata(root).is_err())
            .expect("a free drive letter")
            .join("Saves")
    } else {
        PathBuf::from("/run/media/savestate-test/USB/Saves")
    }
}

#[test]
fn differs_from_3x_a_missing_save_folder_is_told_once() {
    // 3.x took a missing folder for "nothing changed": the backups stopped
    // and nobody was told.
    let mut world = world_with(&["Zelda"], INTERVAL);
    let folder = world.path("saves").join("Zelda");
    fs::remove_dir_all(&folder).expect("remove");
    // Not at the first look: a game may be replacing its folder.
    world.run_for(secs(90));
    assert_eq!(told(&world), []);
    world.run_for(mins(3));
    assert_eq!(
        told(&world),
        [(MissingKind::Gone, vec![missing("Zelda", &[&folder], false)])]
    );
    // Hours later, and after a restart: the same situation, nothing new.
    world.run_for(mins(300));
    assert_eq!(told(&world), []);
    world.restart();
    world.run_for(mins(60));
    assert_eq!(told(&world), []);
    // No backup was tried, and the one there is still there.
    assert_eq!(world.calls(), []);
    assert_eq!(
        fs::read_dir(world.backup_root.join("Zelda"))
            .expect("backups")
            .count(),
        1
    );
}

#[test]
fn a_folder_that_came_back_and_disappeared_again_is_told_again() {
    let mut world = world_with(&["Zelda"], INTERVAL);
    let (folder, away) = (world.path("saves").join("Zelda"), world.path("moved"));
    fs::rename(&folder, &away).expect("move");
    world.run_for(mins(5));
    assert_eq!(told(&world).len(), 1);
    fs::rename(&away, &folder).expect("back");
    world.run_for(mins(5));
    assert_eq!(told(&world), []);
    assert!(world.host.missing.lock().expect("lock").is_empty());
    // It came back while SaveState was closed: also seen.
    fs::rename(&folder, &away).expect("move");
    world.run_for(mins(5));
    assert_eq!(told(&world).len(), 1);
    fs::rename(&away, &folder).expect("back");
    world.restart();
    world.run_for(mins(5));
    fs::rename(&folder, &away).expect("move");
    world.run_for(mins(5));
    assert_eq!(told(&world).len(), 1);
}

#[test]
fn the_backups_go_on_when_the_folder_is_back() {
    let mut world = world_with(&["Zelda"], INTERVAL);
    let (folder, away) = (world.path("saves").join("Zelda"), world.path("moved"));
    fs::rename(&folder, &away).expect("move");
    world.run_for(mins(30));
    assert_eq!(world.calls(), []);
    fs::rename(&away, &folder).expect("back");
    world.write_save(&folder.join("a.sav"), b"two");
    world.run_for(mins(12));
    assert_eq!(world.calls(), [Call::Backup("Zelda".into())]);
}

#[test]
fn a_folder_replaced_in_a_moment_is_not_told() {
    let mut world = world_with(&["Zelda"], INTERVAL);
    let (folder, away) = (world.path("saves").join("Zelda"), world.path("moved"));
    for _ in 0..5 {
        fs::rename(&folder, &away).expect("move");
        world.run_for(secs(70));
        fs::rename(&away, &folder).expect("back");
        world.run_for(secs(70));
    }
    assert_eq!(told(&world), []);
}

#[test]
fn many_profiles_missing_together_are_one_event() {
    let names = ["A", "B", "C", "D", "E", "F"];
    let mut world = world_with(&names, INTERVAL);
    fs::remove_dir_all(world.path("saves")).expect("remove");
    world.run_for(mins(60));
    let told = told(&world);
    assert_eq!(told.len(), 1);
    let profiles: Vec<&str> = told[0].1.iter().map(|m| m.profile.as_str()).collect();
    assert_eq!(profiles, names);
}

#[test]
fn one_missing_folder_of_several_is_told_and_nothing_is_backed_up() {
    // The engine backs up all the folders or none: a backup without some
    // of the saves would push the complete ones out of the rotation.
    let mut world = World::build(
        |dir| {
            let path = |name: &str| {
                serde_json::to_string(&dir.join(name).display().to_string()).expect("path")
            };
            profiles(&[format!(
                r#""Two": {{"paths": [{}, {}], "auto_backup": {INTERVAL}}}"#,
                path("one"),
                path("two")
            )])
        },
        CloudTiming::default(),
        Box::new(NoFeed),
    );
    world.write_save(&world.path("one/a.sav"), b"one");
    world.write_save(&world.path("two/b.sav"), b"two");
    world.run_for(mins(12));
    assert_eq!(world.take_calls().len(), 1);
    world.events();

    let two = world.path("two");
    fs::remove_dir_all(&two).expect("remove");
    world.write_save(&world.path("one/a.sav"), b"changed");
    world.run_for(mins(30));
    assert_eq!(
        told(&world),
        [(MissingKind::Gone, vec![missing("Two", &[&two], true)])]
    );
    assert_eq!(world.calls(), []);
    // The other folder goes too: this is new.
    fs::remove_dir_all(world.path("one")).expect("remove");
    world.run_for(mins(30));
    assert_eq!(
        told(&world),
        [(
            MissingKind::Gone,
            vec![missing("Two", &[&world.path("one"), &two], false)]
        )]
    );
}

#[test]
fn an_unplugged_drive_is_told_only_after_a_week() {
    let folder = on_a_drive_away();
    let mut world = World::new(&[profile_json("Usb", &folder, INTERVAL)]);
    world.run_for(mins(60 * 24));
    assert_eq!(told(&world), []);
    assert_eq!(world.calls(), []);
    // Six days switched off, then started again: a week in all.
    world.clock.advance(mins(60 * 24 * 6));
    world.restart();
    world.run_for(mins(1));
    assert_eq!(told(&world), []);
    world.run_for(mins(5));
    let expected = vec![missing("Usb", &[&folder], false)];
    assert_eq!(told(&world), [(MissingKind::DriveAway, expected)]);
    world.run_for(mins(60 * 24 * 8));
    world.restart();
    world.run_for(mins(60));
    assert_eq!(told(&world), []);
}

#[test]
fn a_game_session_waits_for_its_folder() {
    let mut world = world_with(&["Hades"], ON_CLOSE);
    let (folder, away) = (world.path("saves").join("Hades"), world.path("moved"));
    world.processes.set(&["game.exe"]);
    world.run_for(mins(1));
    world.write_save(&folder.join("a.sav"), b"played");
    fs::rename(&folder, &away).expect("move");
    world.processes.set(&["explorer.exe"]);
    world.run_for(mins(10));
    assert_eq!(world.calls(), []);
    assert_eq!(told(&world).len(), 1);
    fs::rename(&away, &folder).expect("back");
    world.run_for(mins(6));
    assert_eq!(world.calls(), [Call::Backup("Hades".into())]);
}

#[test]
fn a_profile_without_automatic_backup_is_not_told() {
    let mut world = world_with(&["Zelda"], INTERVAL);
    let folder = world.path("saves").join("Zelda");
    world.set_profiles(profiles(&[profile_json(
        "Zelda",
        &folder,
        r#"{"enabled": false}"#,
    )]));
    fs::remove_dir_all(&folder).expect("remove");
    world.run_for(mins(30));
    assert_eq!(told(&world), []);
}

#[test]
fn the_status_view_keeps_nothing() {
    let mut world = world_with(&["Zelda"], INTERVAL);
    fs::remove_dir_all(world.path("saves").join("Zelda")).expect("remove");
    world.restart();
    world.scheduler.preview(world.host.as_ref(), &world.events);
    assert!(world.host.missing.lock().expect("lock").is_empty());
}
