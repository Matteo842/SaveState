//! Cloud timing (sync at startup, periodic sync, upload after a backup),
//! file events, and the status view.

mod common;

use common::{Call, World, mins, profile_json, profiles, secs};
use ss_scheduler::{
    CloudFailure, CloudOutcome, CloudTiming, FakeFeed, NextRun, NoFeed, SchedulerEvent, SyncKind,
};

fn synced(minutes: u32) -> String {
    format!(
        r#"{{"enabled": true, "mode": "interval_changed", "interval_minutes": {minutes}, "sync_online": true}}"#
    )
}

fn cloud_world(auto: &str, cloud: CloudTiming) -> World {
    World::build(
        |dir| profiles(&[profile_json("Zelda", &dir.join("saves"), auto)]),
        cloud,
        Box::new(NoFeed),
    )
}

/// Only cloud timing: the one profile has automatic backup off.
fn cloud_only(cloud: CloudTiming) -> World {
    cloud_world(
        r#"{"enabled": false, "mode": "interval_changed", "interval_minutes": 1}"#,
        cloud,
    )
}

fn offline() -> CloudOutcome {
    CloudOutcome::Failed {
        code: "cloudConnect",
        message: "no route to host".into(),
    }
}

fn uploads(world: &World) -> usize {
    world
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Upload(_)))
        .count()
}

#[test]
fn a_backup_with_sync_online_is_uploaded() {
    let mut world = cloud_world(&synced(15), CloudTiming::default());
    world.write_save(&world.path("saves/a.sav"), b"x");
    world.run_for(mins(16));
    let folder = world.scheduler.status().profiles[0].name.clone();
    assert_eq!(
        world.calls(),
        [Call::Backup(folder.clone()), Call::Upload(vec![folder])]
    );
    assert!(
        world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::UploadDone { .. }))
    );
}

#[test]
fn uploads_of_one_folder_wait_fifteen_minutes_between_them() {
    // 3.x AUTO_UPLOAD_COOLDOWN_SEC: spares the cloud's API; then only the
    // newest backup goes.
    let mut world = cloud_world(&synced(1), CloudTiming::default());
    let save = world.path("saves/a.sav");
    world.write_save(&save, b"1");
    world.run_for(mins(2));
    assert_eq!(uploads(&world), 1);
    for i in 0..5 {
        world.write_save(&save, format!("change {i}").as_bytes());
        world.run_for(mins(2));
    }
    assert_eq!(uploads(&world), 1);
    assert!(
        world
            .events()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::UploadWaiting { .. }))
    );
    world.run_for(mins(10));
    assert_eq!(uploads(&world), 2, "one upload for all the waiting backups");
}

#[test]
fn differs_from_3x_an_upload_that_could_not_connect_is_tried_again() {
    // 3.x dropped it with "saved locally, NOT uploaded" and waited for the
    // periodic sync, if any.
    let mut world = cloud_world(&synced(15), CloudTiming::default());
    world.write_save(&world.path("saves/a.sav"), b"x");
    world.push_cloud_result(offline());
    world.push_cloud_result(offline());
    world.run_for(mins(16));
    assert_eq!(uploads(&world), 1);
    let events = world.events();
    assert!(events.iter().any(|e| matches!(
        e,
        SchedulerEvent::UploadNotDone {
            retry_in_seconds: Some(60),
            ..
        }
    )));
    world.run_for(mins(1));
    assert_eq!(uploads(&world), 2);
    world.run_for(mins(2));
    assert_eq!(uploads(&world), 3, "then after 2 minutes, and it works");
    world.run_for(mins(60));
    assert_eq!(uploads(&world), 3);
}

#[test]
fn an_upload_without_a_cloud_set_up_is_reported_and_dropped() {
    let mut world = cloud_world(&synced(15), CloudTiming::default());
    world.write_save(&world.path("saves/a.sav"), b"x");
    world.push_cloud_result(CloudOutcome::NeedsSetup {
        code: "cloudLoginNeeded",
        message: "sign in to Google Drive".into(),
    });
    world.run_for(mins(16));
    world.run_for(mins(60));
    assert_eq!(uploads(&world), 1);
    assert!(world.events().iter().any(|e| matches!(
        e,
        SchedulerEvent::UploadNotDone {
            code: "cloudLoginNeeded",
            retry_in_seconds: None,
            ..
        }
    )));
}

#[test]
fn a_folder_that_failed_is_sent_again_alone() {
    let mut world = World::build(
        |dir| {
            profiles(&[
                profile_json("A", &dir.join("a"), &synced(15)),
                profile_json("B", &dir.join("b"), &synced(15)),
            ])
        },
        CloudTiming::default(),
        Box::new(NoFeed),
    );
    world.write_save(&world.path("a/x.sav"), b"x");
    world.write_save(&world.path("b/x.sav"), b"x");
    world.push_cloud_result(CloudOutcome::Done {
        uploaded: vec!["A/Backup_A.zip".into()],
        failed: vec![CloudFailure {
            folder: "B".into(),
            code: "cloudServer",
            message: "507".into(),
        }],
    });
    world.run_for(mins(16));
    world.run_for(mins(2));
    let upload_calls: Vec<Call> = world
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Upload(_)))
        .collect();
    assert_eq!(
        upload_calls,
        [
            Call::Upload(vec!["A".into(), "B".into()]),
            Call::Upload(vec!["B".into()])
        ]
    );
}

#[test]
fn the_startup_sync_runs_first() {
    let mut world = cloud_only(CloudTiming {
        startup_sync: true,
        ..CloudTiming::default()
    });
    world.run_for(secs(1));
    assert_eq!(world.calls(), [Call::Sync]);
    world.run_for(mins(24 * 60));
    assert_eq!(world.calls(), [Call::Sync], "no periodic sync");
}

#[test]
fn differs_from_3x_a_startup_sync_while_offline_is_tried_again() {
    // 3.x tried once; with the network not up yet at login, nothing was
    // synced until the next period (12 hours by default).
    let mut world = cloud_only(CloudTiming {
        startup_sync: true,
        periodic: true,
        interval_hours: 12.0,
    });
    world.push_cloud_result(offline());
    world.push_cloud_result(offline());
    world.run_for(secs(1));
    world.run_for(mins(1));
    world.run_for(mins(2));
    assert_eq!(world.calls(), [Call::Sync, Call::Sync, Call::Sync]);
    let events = world.events();
    assert!(events.iter().any(|e| matches!(
        e,
        SchedulerEvent::SyncDone {
            kind: SyncKind::Startup,
            ..
        }
    )));
    // Then every 12 hours from the sync that worked.
    world.run_for(mins(12 * 60 - 5));
    assert_eq!(world.calls().len(), 3);
    world.run_for(mins(10));
    assert_eq!(world.calls().len(), 4);
}

#[test]
fn the_periodic_sync_follows_its_interval() {
    let mut world = cloud_only(CloudTiming {
        startup_sync: false,
        periodic: true,
        interval_hours: 2.0,
    });
    world.run_for(mins(119));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    world.run_for(mins(2));
    assert_eq!(world.calls(), [Call::Sync]);
    world.run_for(mins(120));
    assert_eq!(world.calls(), [Call::Sync, Call::Sync]);
}

#[test]
fn differs_from_3x_a_hand_written_sync_interval_stays_in_the_panel_range() {
    // The panel allows 1 to 168 hours; 3.x ran any number written by hand
    // (0.01 hours = a sync every 36 seconds).
    let timing = CloudTiming {
        startup_sync: false,
        periodic: true,
        interval_hours: 0.01,
    };
    assert_eq!(timing.periodic_interval(), Some(mins(60)));
    let long = CloudTiming {
        interval_hours: 10_000.0,
        ..timing
    };
    assert_eq!(long.periodic_interval(), Some(mins(168 * 60)));
    let mut world = cloud_only(timing);
    world.run_for(mins(59));
    assert_eq!(world.calls(), Vec::<common::Call>::new());
}

#[test]
fn a_busy_service_delays_the_sync_by_seconds() {
    let mut world = cloud_only(CloudTiming {
        startup_sync: true,
        ..CloudTiming::default()
    });
    world.push_cloud_result(CloudOutcome::Busy);
    world.run_for(secs(1));
    world.run_for(secs(31));
    assert_eq!(world.calls(), [Call::Sync, Call::Sync]);
}

#[test]
fn a_waiting_backup_goes_before_the_cloud() {
    let mut world = cloud_world(
        &synced(5),
        CloudTiming {
            startup_sync: false,
            periodic: true,
            interval_hours: 1.0,
        },
    );
    world.write_save(&world.path("saves/a.sav"), b"x");
    world.run_for(mins(55));
    world.take_calls();
    world.write_save(&world.path("saves/a.sav"), b"y");
    // At 60 minutes both the interval and the periodic sync are due.
    world.run_for(mins(6));
    let calls = world.calls();
    let backup = calls
        .iter()
        .position(|c| matches!(c, Call::Backup(_)))
        .unwrap();
    let sync = calls.iter().position(|c| *c == Call::Sync).unwrap();
    assert!(backup < sync, "{calls:?}");
}

fn watched_world(feed: FakeFeed) -> World {
    World::build(
        |dir| {
            profiles(&[profile_json(
                "Zelda",
                &dir.join("saves"),
                r#"{"enabled": true, "mode": "interval_changed", "interval_minutes": 10}"#,
            )])
        },
        CloudTiming::default(),
        Box::new(feed),
    )
}

#[test]
fn a_trusted_folder_with_no_event_is_not_walked_again() {
    let feed = FakeFeed::new(true);
    let mut world = watched_world(feed.clone());
    let save = world.path("saves/a.sav");
    world.write_save(&save, b"x");
    world.run_for(mins(11));
    assert_eq!(world.backups_of("Zelda"), 1);
    assert_eq!(feed.watched(), [world.path("saves")]);
    // A change the events did not report is not seen: the folder is not
    // walked (this is what "trusted" means: a local disk).
    world.write_save(&save, b"not reported");
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 1);
    // With the event, the next look walks it.
    feed.change(save);
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn a_network_folder_is_walked_every_time() {
    let feed = FakeFeed::new(false);
    let mut world = watched_world(feed);
    let save = world.path("saves/a.sav");
    world.write_save(&save, b"x");
    world.run_for(mins(11));
    world.write_save(&save, b"no event from a network share");
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn lost_events_make_every_folder_walked() {
    let feed = FakeFeed::new(true);
    let mut world = watched_world(feed.clone());
    let save = world.path("saves/a.sav");
    world.write_save(&save, b"x");
    world.run_for(mins(11));
    world.write_save(&save, b"changed while the buffer overflowed");
    feed.overflow();
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn a_removed_save_folder_is_not_trusted_until_watched_again() {
    let feed = FakeFeed::new(true);
    let mut world = watched_world(feed.clone());
    let save = world.path("saves/a.sav");
    world.write_save(&save, b"x");
    world.run_for(mins(11));
    // The game deletes and recreates its folder: the watch is gone.
    feed.change(world.path("saves"));
    world.run_for(secs(1));
    world.write_save(&save, b"new folder");
    world.run_for(mins(10));
    assert_eq!(world.backups_of("Zelda"), 2);
}

#[test]
fn the_status_says_what_runs_when() {
    let mut world = World::build(
        |dir| {
            profiles(&[
                profile_json(
                    "Zelda",
                    &dir.join("zelda"),
                    r#"{"enabled": true, "mode": "interval_fixed", "interval_minutes": 90}"#,
                ),
                profile_json(
                    "Hades",
                    &dir.join("hades"),
                    r#"{"enabled": true, "mode": "process_close", "process_names": ["C:\\Games\\Hades.exe"]}"#,
                ),
            ])
        },
        CloudTiming {
            startup_sync: false,
            periodic: true,
            interval_hours: 6.0,
        },
        Box::new(NoFeed),
    );
    world.write_save(&world.path("zelda/a.sav"), b"x");
    world.processes.set(&["hades.exe"]);
    let host = std::sync::Arc::clone(&world.host);
    let view = world.scheduler.preview(host.as_ref(), &world.events);
    assert_eq!(view.profiles.len(), 2);
    let zelda = &view.profiles[0];
    assert_eq!(zelda.mode, "interval_fixed");
    assert_eq!(zelda.interval_minutes, 90);
    assert_eq!(zelda.changed, Some(true), "no backup yet");
    let start = common::start_of(&world);
    assert_eq!(
        zelda.next,
        NextRun::CheckAt {
            at: start
                .checked_add(jiff::SignedDuration::from_mins(90))
                .unwrap()
                .to_string()
        }
    );
    let hades = &view.profiles[1];
    assert_eq!(hades.process_names, ["hades.exe"]);
    assert_eq!(
        hades.next,
        NextRun::OnGameClose {
            running: Some(true)
        }
    );
    assert_eq!(view.process_list, Some(true));
    assert_eq!(view.cloud.periodic_hours, Some(6.0));
    assert!(view.cloud.next_sync.is_some());
    // The preview runs nothing.
    assert_eq!(world.calls(), Vec::<common::Call>::new());
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["profiles"][1]["next"]["kind"], "onGameClose");
}
