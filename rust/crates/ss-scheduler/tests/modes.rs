//! The three automatic backup modes, as 3.x defines them, with the
//! differences named.

mod common;

use common::{Call, World, mins, profile_json, profiles, secs};
use std::time::Duration;

use ss_scheduler::{
    BackupOutcome, NextRun, RecordedEvents, Scheduler, SchedulerEvent, Trigger, Tuning,
};

fn interval(mode: &str, minutes: u32) -> String {
    format!(r#"{{"enabled": true, "mode": "{mode}", "interval_minutes": {minutes}}}"#)
}

fn on_close(process: &str) -> String {
    format!(r#"{{"enabled": true, "mode": "process_close", "process_names": ["{process}"]}}"#)
}

fn world_with(name: &str, save: &str, auto: &str) -> World {
    World::build(
        |dir| profiles(&[profile_json(name, &dir.join(save), auto)]),
        ss_scheduler::CloudTiming::default(),
        Box::new(ss_scheduler::NoFeed),
    )
}

#[test]
fn interval_changed_looks_only_when_the_interval_ends() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 60));
    world.write_save(&world.path("saves/zelda/slot1.sav"), b"one");
    // As 3.x: nothing at start, the first look one interval later.
    world.run_for(mins(59));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    world.run_for(mins(2));
    assert_eq!(world.calls(), [Call::Backup("Zelda".into())]);
}

#[test]
fn interval_changed_backs_up_only_changed_saves() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 30));
    let save = world.path("saves/zelda/slot1.sav");
    world.write_save(&save, b"one");
    world.run_for(mins(31));
    assert_eq!(world.backups_of("Zelda"), 1);
    // Nothing written: the next looks find nothing.
    world.run_for(mins(60));
    assert_eq!(world.backups_of("Zelda"), 1);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::Unchanged {
            trigger: Trigger::Interval,
            ..
        }
    )));
    world.write_save(&save, b"two");
    world.run_for(mins(31));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn kept_from_3x_a_fixed_interval_skips_an_identical_save() {
    // A deliberate 3.x choice (auto_backup_manager.py, MODE_INTERVAL_FIXED):
    // a copy of the same save would only push an older backup out of the
    // rotation.
    let mut world = world_with("Doom", "saves/doom", &interval("interval_fixed", 10));
    world.write_save(&world.path("saves/doom/a.sav"), b"x");
    world.run_for(mins(11));
    assert_eq!(world.backups_of("Doom"), 1);
    world.run_for(mins(60));
    assert_eq!(world.backups_of("Doom"), 1);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::Unchanged {
            trigger: Trigger::Schedule,
            ..
        }
    )));
}

#[test]
fn a_game_close_backs_up_what_the_session_wrote() {
    let mut world = world_with("Hades", "saves/hades", &on_close("Hades.exe"));
    let save = world.path("saves/hades/profile1.sav");
    world.write_save(&save, b"before");
    world.run_for(secs(30));
    world.processes.set(&["explorer.exe", "hades.exe"]);
    world.run_for(mins(30));
    world.write_save(&save, b"after the session");
    // Still running: no backup.
    world.run_for(mins(30));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    world.processes.set(&["explorer.exe"]);
    world.run_for(mins(1));
    assert_eq!(world.calls(), [Call::Backup("Hades".into())]);
    let events = world.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SchedulerEvent::GameStarted { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SchedulerEvent::GameClosed { .. }))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        SchedulerEvent::BackupDone {
            trigger: Trigger::GameClosed,
            ..
        }
    )));
}

#[test]
fn a_game_already_running_at_start_is_watched() {
    let mut world = world_with("Hades", "saves/hades", &on_close("hades.exe"));
    let save = world.path("saves/hades/profile1.sav");
    world.write_save(&save, b"before");
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(5));
    world.write_save(&save, b"played");
    world.processes.set(&["explorer.exe"]);
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Hades"), 1);
}

#[test]
fn differs_from_3x_a_game_closed_without_saving_makes_no_copy() {
    // 3.x backed up on every close, also when the game wrote nothing; the
    // copy pushed an older backup out of the rotation (the reason 3.x gave
    // for skipping identical saves on a fixed interval).
    let mut world = world_with("Hades", "saves/hades", &on_close("hades.exe"));
    world.write_save(&world.path("saves/hades/profile1.sav"), b"x");
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(1));
    world.processes.set(&["explorer.exe"]);
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Hades"), 1, "first close: no backup yet");
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(10));
    world.processes.set(&["explorer.exe"]);
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Hades"), 1);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::Unchanged {
            trigger: Trigger::GameClosed,
            ..
        }
    )));
}

#[test]
fn no_process_name_never_runs() {
    let mut world = world_with(
        "Celeste",
        "saves/celeste",
        r#"{"enabled": true, "mode": "process_close", "process_names": []}"#,
    );
    world.run_for(mins(120));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    assert_eq!(
        world.scheduler.status().profiles[0].next,
        NextRun::NoProcessNames
    );
}

#[test]
fn differs_from_3x_an_unreadable_process_list_is_not_a_game_close() {
    // 3.x read a failed list as "nothing runs": the game looked closed and
    // a backup was made while it was still running.
    let mut world = world_with("Hades", "saves/hades", &on_close("hades.exe"));
    world.write_save(&world.path("saves/hades/a.sav"), b"x");
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(1));
    world.processes.fail();
    world.run_for(mins(10));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    assert!(
        world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::ProcessListFailed { .. }))
    );
    // Still running when the list works again: no close.
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(1));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
}

#[test]
fn disabled_profiles_and_profiles_without_auto_backup_are_not_watched() {
    let mut world = World::build(
        |dir| {
            let off = r#"{"enabled": false, "mode": "interval_fixed", "interval_minutes": 1}"#;
            let plain = serde_json::to_string(&dir.join("plain").display().to_string()).unwrap();
            profiles(&[
                profile_json("Off", &dir.join("off"), off),
                format!(r#""Plain": {{"paths": [{plain}]}}"#),
            ])
        },
        ss_scheduler::CloudTiming::default(),
        Box::new(ss_scheduler::NoFeed),
    );
    world.write_save(&world.path("off/a.sav"), b"x");
    world.write_save(&world.path("plain/a.sav"), b"x");
    world.run_for(mins(30));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    assert_eq!(
        world.scheduler.status().profiles,
        Vec::<ss_scheduler::ProfileStatus>::new()
    );
}

#[test]
fn two_profiles_on_the_same_saves_back_up_one_at_a_time() {
    let mut world = World::build(
        |dir| {
            let auto = interval("interval_changed", 15);
            profiles(&[
                profile_json("Emu A", &dir.join("shared/saves"), &auto),
                profile_json("Emu B", &dir.join("shared/saves"), &auto),
            ])
        },
        ss_scheduler::CloudTiming::default(),
        Box::new(ss_scheduler::NoFeed),
    );
    world.write_save(&world.path("shared/saves/card.mcd"), b"x");
    // The fake host panics if two jobs overlap.
    world.run_for(mins(16));
    assert_eq!(world.backups_of("Emu A"), 1);
    assert_eq!(world.backups_of("Emu B"), 1);
}

#[test]
fn two_profiles_sharing_a_backup_folder_each_get_their_backup() {
    // Two names that make the same backup folder (the profile file reports
    // it as a problem). The newest backup there can be the other profile's:
    // it must not hide a change of this one.
    let mut world = World::build(
        |dir| {
            let auto = interval("interval_changed", 15);
            let mut set = profiles(&[
                profile_json("Game", &dir.join("a"), &auto),
                profile_json("Game:", &dir.join("b"), &auto),
            ]);
            let folder = set.profiles[0].as_saves().unwrap().backup_folder.clone();
            if let ss_model::ProfileKind::Saves(saves) = &mut set.profiles[1].kind {
                saves.backup_folder = folder;
            }
            set
        },
        ss_scheduler::CloudTiming::default(),
        Box::new(ss_scheduler::NoFeed),
    );
    world.write_save(&world.path("a/a.sav"), b"x");
    world.write_save(&world.path("b/b.sav"), b"x");
    world.run_for(mins(16));
    assert_eq!(world.backups_of("Game"), 1);
    assert_eq!(world.backups_of("Game:"), 1);
    world.take_calls();
    // Only "Game" changes; "Game:" made the newest backup of the folder.
    world.run_for(mins(5));
    world.write_save(&world.path("a/a.sav"), b"changed");
    world.run_for(mins(16));
    assert_eq!(world.backups_of("Game"), 1);
    assert_eq!(world.backups_of("Game:"), 0);
}

#[test]
fn a_failed_backup_waits_for_the_next_interval_and_is_reported() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 20));
    world.write_save(&world.path("saves/zelda/a.sav"), b"x");
    world.push_backup_result(BackupOutcome::NotDone {
        code: "pathsMissing",
        message: "gone".into(),
        retry: false,
    });
    world.run_for(mins(21));
    assert_eq!(world.backups_of("Zelda"), 1);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::BackupNotDone {
            code: "pathsMissing",
            retry_in_seconds: None,
            ..
        }
    )));
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 1);
    // The change is still there at the next interval.
    world.run_for(mins(11));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn a_missing_backup_drive_is_tried_again_after_a_game_close() {
    let mut world = world_with("Hades", "saves/hades", &on_close("hades.exe"));
    let save = world.path("saves/hades/a.sav");
    world.write_save(&save, b"x");
    world.processes.set(&["hades.exe"]);
    world.run_for(mins(1));
    world.write_save(&save, b"y");
    world.processes.set(&["explorer.exe"]);
    world.push_backup_result(BackupOutcome::NotDone {
        code: "backupFolderMissing",
        message: "E:\\Backups".into(),
        retry: true,
    });
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Hades"), 1);
    world.run_for(mins(6));
    assert_eq!(world.backups_of("Hades"), 2, "tried again after 5 minutes");
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::BackupDone {
            trigger: Trigger::GameClosed,
            ..
        }
    )));
}

#[test]
fn another_job_running_delays_the_backup_by_seconds() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 5));
    world.write_save(&world.path("saves/zelda/a.sav"), b"x");
    world.push_backup_result(BackupOutcome::Busy);
    world.run_for(mins(5) + secs(10));
    assert_eq!(world.backups_of("Zelda"), 1);
    world.run_for(secs(40));
    assert_eq!(world.backups_of("Zelda"), 2);
    assert!(
        world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::BackupDone { .. }))
    );
}

#[test]
fn a_reload_keeps_the_timers_of_unchanged_profiles() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 60));
    world.write_save(&world.path("saves/zelda/a.sav"), b"x");
    world.run_for(mins(40));
    // Another profile is added: Zelda keeps its hour.
    let dir = world.dir.path().to_path_buf();
    world.set_profiles(profiles(&[
        profile_json(
            "Zelda",
            &dir.join("saves/zelda"),
            &interval("interval_changed", 60),
        ),
        profile_json(
            "Other",
            &dir.join("other"),
            &interval("interval_changed", 600),
        ),
    ]));
    world.run_for(mins(21));
    assert_eq!(world.backups_of("Zelda"), 1);
}

#[test]
fn a_shorter_interval_takes_effect_from_the_last_look() {
    let mut world = world_with("Zelda", "saves/zelda", &interval("interval_changed", 600));
    world.write_save(&world.path("saves/zelda/a.sav"), b"x");
    world.run_for(mins(30));
    let dir = world.dir.path().to_path_buf();
    world.set_profiles(profiles(&[profile_json(
        "Zelda",
        &dir.join("saves/zelda"),
        &interval("interval_changed", 20),
    )]));
    world.run_for(mins(2));
    assert_eq!(world.backups_of("Zelda"), 1);
}

#[test]
fn a_reload_is_read_at_once_by_the_running_loop() {
    // The real clock and the real loop: the window calls `reload` after the
    // user saved a profile, and must not wait for the minute check.
    let world = World::new(&[]);
    let changed = profiles(&[profile_json(
        "Alpha",
        &world.path("alpha"),
        r#"{"enabled": true, "mode": "interval_fixed", "interval_minutes": 60}"#,
    )]);
    let host = std::sync::Arc::clone(&world.host);
    let signal = ss_scheduler::Signal::new();
    let events = RecordedEvents::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut scheduler = Scheduler::new(
                std::sync::Arc::new(ss_scheduler::SystemClock::new()),
                Box::new(world.processes.clone()),
                Box::new(ss_scheduler::NoFeed),
                Tuning::default(),
            );
            ss_scheduler::run(&mut scheduler, host.as_ref(), &events, &signal);
        });
        let watching = |expected: &[&str]| {
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_secs(20) {
                let seen = events.take().iter().any(|event| {
                    matches!(event, SchedulerEvent::Watching { profiles } if profiles == expected)
                });
                if seen {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        };
        let before = watching(&[]);
        world.host.snapshot.lock().expect("lock").profiles = changed;
        signal.reload();
        let after = watching(&["Alpha"]);
        signal.stop();
        assert!(before && after);
    });
}
