//! The quiet check before a backup, and the clock: sleep, suspend, the
//! time of day changed by hand.

mod common;

use common::{World, mins, profile_json, profiles, secs};
use ss_scheduler::{CloudTiming, NoFeed, SchedulerEvent};

fn interval(minutes: u32) -> String {
    format!(r#"{{"enabled": true, "mode": "interval_changed", "interval_minutes": {minutes}}}"#)
}

fn on_close() -> String {
    r#"{"enabled": true, "mode": "process_close", "process_names": ["game.exe"]}"#.to_owned()
}

fn world(auto: &str) -> World {
    World::build(
        |dir| profiles(&[profile_json("Game", &dir.join("saves"), auto)]),
        CloudTiming::default(),
        Box::new(NoFeed),
    )
}

/// The game keeps writing for `span`: a bigger file every second.
fn keep_writing(world: &mut World, span: std::time::Duration) {
    let save = world.path("saves/slot.sav");
    for i in 0..span.as_secs() {
        world.write_save(
            &save,
            "x".repeat(usize::try_from(i).expect("small") + 10)
                .as_bytes(),
        );
        world.tick(secs(1));
    }
}

#[test]
fn a_save_still_being_written_is_backed_up_once_it_is_quiet() {
    let mut world = world(&interval(5));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(secs(295));
    keep_writing(&mut world, secs(15));
    assert_eq!(world.backups_of("Game"), 0, "never while being written");
    world.run_for(secs(10));
    assert_eq!(world.backups_of("Game"), 1);
}

#[test]
fn saves_that_never_get_quiet_are_not_archived() {
    let mut world = world(&interval(5));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(5));
    keep_writing(&mut world, secs(50));
    assert_eq!(world.backups_of("Game"), 0);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::InUse {
            retry_in_seconds: 60,
            ..
        }
    )));
}

#[test]
fn differs_from_3x_a_skipped_backup_after_a_game_close_is_tried_again() {
    // 3.x consumed the "closed" edge: if the save was still being written
    // for 45 s (a cloud client syncing after the game), the session was
    // never backed up.
    let mut world = world(&on_close());
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.processes.set(&["game.exe"]);
    world.run_for(mins(2));
    world.processes.set(&["explorer.exe"]);
    keep_writing(&mut world, secs(60));
    assert_eq!(world.backups_of("Game"), 0);
    world.run_for(mins(2));
    assert_eq!(world.backups_of("Game"), 1);
}

#[test]
fn differs_from_3x_a_skipped_interval_backup_is_tried_again_soon() {
    // 3.x (interval_changed) had already moved its last check: after a
    // skip it waited a whole interval (an hour by default).
    let mut world = world(&interval(60));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(60));
    keep_writing(&mut world, secs(50));
    assert_eq!(world.backups_of("Game"), 0);
    world.run_for(mins(2));
    assert_eq!(world.backups_of("Game"), 1);
}

#[test]
fn differs_from_3x_time_suspended_counts_toward_the_interval() {
    // Linux: the monotonic clock of 3.x stops during a suspend, so an hourly
    // check came an hour after waking up.
    let mut world = world(&interval(60));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(30));
    world.clock.suspend(mins(120));
    // A minute to let disks and network wake up, then the look.
    world.run_for(secs(30));
    assert_eq!(world.backups_of("Game"), 0);
    assert!(
        world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::Resumed { .. }))
    );
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Game"), 1);
}

#[test]
fn a_long_sleep_makes_one_backup_not_one_per_missed_interval() {
    let mut world = world(&interval(15));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(16));
    assert_eq!(world.backups_of("Game"), 1);
    world.write_save(&world.path("saves/slot.sav"), b"changed");
    // Windows: the monotonic clock keeps counting while asleep.
    world.clock.advance(mins(8 * 60));
    world.run_for(mins(5));
    assert_eq!(world.backups_of("Game"), 2);
    world.run_for(mins(30));
    assert_eq!(world.backups_of("Game"), 2);
}

#[test]
fn a_clock_set_back_or_forward_makes_no_extra_backup() {
    let mut world = world(&interval(60));
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(61));
    assert_eq!(world.backups_of("Game"), 1);
    let wall = common::WallNow::now_wall(world.clock.as_ref());
    world.clock.set_wall(
        wall.checked_sub(jiff::SignedDuration::from_hours(3))
            .unwrap(),
    );
    world.run_for(mins(30));
    assert_eq!(world.backups_of("Game"), 1);
    let wall = common::WallNow::now_wall(world.clock.as_ref());
    world.clock.set_wall(
        wall.checked_add(jiff::SignedDuration::from_hours(6))
            .unwrap(),
    );
    world.run_for(mins(120));
    assert_eq!(world.backups_of("Game"), 1, "nothing changed: no copy");
}

#[test]
fn a_game_closed_during_sleep_is_backed_up_after_waking() {
    let mut world = world(&on_close());
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.processes.set(&["game.exe"]);
    world.run_for(mins(1));
    world.write_save(&world.path("saves/slot.sav"), b"played");
    world.processes.set(&["explorer.exe"]);
    world.clock.advance(mins(600));
    world.run_for(secs(30));
    assert_eq!(world.backups_of("Game"), 0, "waits for the wake-up grace");
    world.run_for(mins(1));
    assert_eq!(world.backups_of("Game"), 1);
}

#[test]
fn a_long_backup_is_not_taken_for_a_sleep() {
    let mut world = world(&interval(5));
    *world.host.backup_takes.lock().unwrap() = mins(10);
    world.write_save(&world.path("saves/slot.sav"), b"x");
    world.run_for(mins(6));
    assert_eq!(world.backups_of("Game"), 1);
    assert!(
        !world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::Resumed { .. }))
    );
}
