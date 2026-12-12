//! Restore through the engine: listing, checks on the profile's paths,
//! group restore of the newest backups.

mod common;

use std::collections::BTreeMap;
use std::fs;

use common::{World, tree};
use ss_archive::{NoObserver, RestoreError};
use ss_engine::{
    BackupOptions, ProfileError, RestoreWarning, Trigger, list_profile_backups, plan_backup,
    plan_latest_restore, plan_profile_restore, run_backup, run_restore,
};
use ss_model::ProfileId;
use ss_store::LockedBackups;

/// Backs up the profiles and returns the path of each new archive.
fn back_up(world: &World, ids: &[ProfileId]) -> Vec<std::path::PathBuf> {
    let plan = plan_backup(&world.ctx, ids, Trigger::Cli, BackupOptions::default()).expect("plan");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    run_backup(&world.ctx, &plan, &mut NoObserver)
        .into_iter()
        .map(|outcome| outcome.result.expect("backup").written.path)
        .collect()
}

#[test]
fn a_backup_comes_back_into_the_profile_paths() {
    let mut world = World::new();
    world.save("Game/slot1.sav", "level 3");
    world.save("Game/config/options.ini", "volume=7");
    let folder = world.root().join("saves").join("Game");
    let game = world.add_profile("Game", vec![folder.clone()]);
    let archive = back_up(&world, &[game]).remove(0);
    let saved = tree(&folder);

    world.save("Game/slot1.sav", "level 1, lost progress");
    world.save("Game/new.tmp", "made after the backup");
    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    assert_eq!(restore.warnings, Vec::new());
    let report = run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(report.restored, std::slice::from_ref(&folder));
    assert_eq!(tree(&folder), saved);
}

#[test]
fn the_list_is_newest_first_and_shows_the_locked_backup() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let first = back_up(&world, &[game]).remove(0);
    let second = back_up(&world, &[game]).remove(0);
    world.ctx.locked = LockedBackups::Known(BTreeMap::from([("Game".to_owned(), first.clone())]));

    let listed = list_profile_backups(&world.ctx, game).unwrap();
    let found: Vec<(&std::path::Path, bool)> = listed
        .iter()
        .map(|backup| (backup.file.path.as_path(), backup.locked))
        .collect();
    assert_eq!(found, [(second.as_path(), false), (first.as_path(), true)]);
}

#[test]
fn a_backup_made_by_another_profile_gives_a_warning() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let old = world.add_profile("Old name", vec![save.clone()]);
    let archive = back_up(&world, &[old]).remove(0);
    let new = world.add_profile("New name", vec![save]);

    let restore = plan_profile_restore(&world.ctx, new, &archive).unwrap();
    assert_eq!(
        restore.warnings,
        [RestoreWarning::OtherProfile {
            archive_profile: "Old name".to_owned()
        }]
    );
}

#[test]
fn a_restore_that_would_replace_the_backups_is_refused() {
    // Replacing a folder that holds the backup folder would delete every
    // backup with the old saves.
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let archive = back_up(&world, &[game]).remove(0);
    let everything = world.root().to_path_buf();
    let careless = world.add_profile("Careless", vec![everything]);
    let inside = world.root().join("backups").join("Game");
    let inside = world.add_profile("Inside", vec![inside]);

    assert!(matches!(
        plan_profile_restore(&world.ctx, careless, &archive),
        Err(ProfileError::ContainsBackupFolder { .. })
    ));
    assert!(matches!(
        plan_profile_restore(&world.ctx, inside, &archive),
        Err(ProfileError::InsideBackupFolder { .. })
    ));
    assert!(archive.is_file());
}

#[test]
fn the_archive_checks_still_apply() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let not_a_zip = world.root().join("notes.zip");
    fs::write(&not_a_zip, "not a zip").unwrap();
    assert!(matches!(
        plan_profile_restore(&world.ctx, game, &not_a_zip),
        Err(ProfileError::Restore(RestoreError::NotAZip { .. }))
    ));
}

#[test]
fn a_group_restores_the_newest_backup_of_each_member() {
    let mut world = World::new();
    let one = world.save("One/save.dat", "one, first");
    let two = world.save("Two/save.dat", "two, first");
    let first = world.add_profile("First", vec![one.clone()]);
    let second = world.add_profile("Second", vec![two.clone()]);
    let empty = world.add_profile("Never backed up", vec![one.clone()]);
    let group = world.add_group("All", &[first, second, empty]);
    back_up(&world, &[first, second]);
    fs::write(&one, "one, newest").unwrap();
    fs::write(&two, "two, newest").unwrap();
    let newest = back_up(&world, &[first, second]);

    fs::write(&one, "one, lost").unwrap();
    fs::write(&two, "two, lost").unwrap();
    let plan = plan_latest_restore(&world.ctx, &[group]);
    let archives: Vec<&std::path::Path> = plan
        .restores
        .iter()
        .map(|restore| restore.plan.archive_path())
        .collect();
    assert_eq!(archives, [newest[0].as_path(), newest[1].as_path()]);
    assert_eq!(plan.skipped.len(), 1);
    assert!(matches!(plan.skipped[0].problem, ProfileError::NoBackup));

    for restore in plan.restores {
        run_restore(restore, &mut NoObserver).unwrap();
    }
    assert_eq!(fs::read_to_string(&one).unwrap(), "one, newest");
    assert_eq!(fs::read_to_string(&two).unwrap(), "two, newest");
}

#[test]
fn one_archive_cannot_be_restored_into_a_group() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let group = world.add_group("Group", &[game]);
    let archive = back_up(&world, &[game]).remove(0);
    assert!(matches!(
        plan_profile_restore(&world.ctx, group, &archive),
        Err(ProfileError::IsAGroup)
    ));
    assert!(matches!(
        list_profile_backups(&world.ctx, ProfileId::random()),
        Err(ProfileError::UnknownProfile(_))
    ));
}
