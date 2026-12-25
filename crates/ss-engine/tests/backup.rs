//! Backup through the engine: plan, checks, run, rotation.

mod common;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use common::{FakeDisk, World};
use ss_archive::{ArchiveError, NoObserver, Observer, UnreadablePolicy};
use ss_engine::{
    BackupFolderError, BackupOptions, FREE_SPACE_MARGIN, JobOutcome, MissingPaths, PlanError,
    ProfileError, Rotation, SaveHandler, Trigger, YmirError, plan_backup, run_backup,
};
use ss_model::{EmulatorKey, EmulatorSave, SaveSource, SizeLimit};
use ss_saturn_bup::BupError;
use ss_store::LockedBackups;

const ALL_TRIGGERS: [Trigger; 8] = [
    Trigger::Button,
    Trigger::BackupAll,
    Trigger::Selected,
    Trigger::Group,
    Trigger::Shortcut,
    Trigger::Controller,
    Trigger::AutoBackup,
    Trigger::Cli,
];

/// Plans with the default options and runs; panics if the plan skipped
/// anything.
fn back_up(world: &World, ids: &[ss_model::ProfileId]) -> Vec<JobOutcome> {
    let plan = plan_backup(&world.ctx, ids, Trigger::Cli, BackupOptions::default()).expect("plan");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    run_backup(&world.ctx, &plan, &mut NoObserver)
}

fn zips(names: &[String]) -> usize {
    names
        .iter()
        .filter(|name| {
            std::path::Path::new(name)
                .extension()
                .is_some_and(|extension| extension == "zip")
        })
        .count()
}

#[test]
fn differs_from_3x_every_trigger_makes_the_same_plan() {
    // 3.x had one copy of the checks per trigger, and they differed (bug 8).
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);
    let first = plan_backup(
        &world.ctx,
        &[game],
        Trigger::Button,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(first.jobs.len(), 1);
    for trigger in ALL_TRIGGERS {
        let plan = plan_backup(&world.ctx, &[game], trigger, BackupOptions::default()).unwrap();
        assert_eq!(plan.trigger, trigger);
        assert_eq!(plan.jobs, first.jobs, "{trigger:?}");
    }
}

#[test]
fn a_backup_is_written_then_old_ones_are_rotated() {
    let mut world = World::new();
    world.ctx.settings.max_backups = 2;
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);

    for round in 1..=3 {
        let outcomes = back_up(&world, &[game]);
        let done = outcomes[0].result.as_ref().unwrap();
        assert!(done.written.path.is_file());
        let Rotation::Done(report) = &done.rotation else {
            panic!("{:?}", done.rotation);
        };
        assert_eq!(report.deleted.len(), usize::from(round == 3));
    }
    assert_eq!(zips(&world.backups_of("Game")), 2);
}

#[test]
fn a_locked_backup_is_never_rotated() {
    let mut world = World::new();
    world.ctx.settings.max_backups = 1;
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);
    let first = back_up(&world, &[game])
        .remove(0)
        .result
        .unwrap()
        .written
        .path;
    world.ctx.locked = LockedBackups::Known(BTreeMap::from([("Game".to_owned(), first.clone())]));

    back_up(&world, &[game]);
    let newest = back_up(&world, &[game])
        .remove(0)
        .result
        .unwrap()
        .written
        .path;
    assert!(first.is_file(), "the locked backup is kept");
    assert!(newest.is_file());
    assert_eq!(zips(&world.backups_of("Game")), 2);
}

#[test]
fn differs_from_3x_unreadable_locks_stop_the_rotation() {
    // 3.x reads a broken locked_backups.json as "nothing locked" and can
    // delete the backup the user locked.
    let mut world = World::new();
    world.ctx.settings.max_backups = 1;
    world.ctx.locked = LockedBackups::Unreadable("not JSON".to_owned());
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);
    for _ in 0..3 {
        let done = back_up(&world, &[game]).remove(0).result.unwrap();
        assert!(matches!(done.rotation, Rotation::SkippedLocksUnreadable(_)));
    }
    assert_eq!(zips(&world.backups_of("Game")), 3);
}

#[test]
fn a_group_backs_up_each_member_once_in_its_own_folder() {
    let mut world = World::new();
    let one = world.save("One/save.dat", "one");
    let two = world.save("Two/save.dat", "two");
    let first = world.add_profile("First", vec![one]);
    let second = world.add_profile("Second", vec![two]);
    let group = world.add_group("Both", &[first, second]);

    // The group and one of its members chosen together: still one backup each.
    let plan = plan_backup(
        &world.ctx,
        &[group, first],
        Trigger::Group,
        BackupOptions::default(),
    )
    .unwrap();
    let names: Vec<&str> = plan
        .jobs
        .iter()
        .map(|job| job.profile_name.as_str())
        .collect();
    assert_eq!(names, ["First", "Second"]);
    let outcomes = run_backup(&world.ctx, &plan, &mut NoObserver);
    assert!(outcomes.iter().all(|outcome| outcome.result.is_ok()));
    assert_eq!(zips(&world.backups_of("First")), 1);
    assert_eq!(zips(&world.backups_of("Second")), 1);
    assert_eq!(world.backups_of("Both"), Vec::<String>::new());
}

#[test]
fn unknown_ids_nested_and_empty_groups_are_skipped() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let empty = world.add_group("Empty", &[]);
    let inner = world.add_group("Inner", &[game]);
    let unknown = ss_model::ProfileId::random();
    let outer = world.add_group("Outer", &[inner, unknown]);

    let plan = plan_backup(
        &world.ctx,
        &[empty, outer],
        Trigger::BackupAll,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs, Vec::new());
    let problems: Vec<String> = plan
        .skipped
        .iter()
        .map(|skipped| format!("{:?}", skipped.problem))
        .collect();
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(matches!(plan.skipped[0].problem, ProfileError::EmptyGroup));
    assert!(matches!(plan.skipped[1].problem, ProfileError::NestedGroup));
    assert!(matches!(plan.skipped[2].problem, ProfileError::UnknownProfile(id) if id == unknown));
    assert_eq!(plan.skipped[2].profile_name, None);
}

#[test]
fn nothing_chosen_or_a_relative_backup_folder_stops_the_plan() {
    let mut world = World::new();
    assert!(matches!(
        plan_backup(&world.ctx, &[], Trigger::Cli, BackupOptions::default()),
        Err(PlanError::NoProfiles)
    ));
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    world.ctx.settings.backup_base_dir = PathBuf::from("backups");
    assert!(matches!(
        plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()),
        Err(PlanError::BackupFolder(BackupFolderError::NotAbsolute(_)))
    ));
}

#[test]
fn differs_from_3x_a_missing_path_stops_the_backup_unless_skipped() {
    // The 3.x "Backup" button drops missing paths without asking; the
    // backup then counts in the rotation without part of the saves.
    let mut world = World::new();
    let present = world.save("Game/save.dat", "progress");
    let missing = world.root().join("saves").join("Gone");
    let game = world.add_profile("Game", vec![present.clone(), missing.clone()]);

    let plan = plan_backup(
        &world.ctx,
        &[game],
        Trigger::Button,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs, Vec::new());
    assert!(
        matches!(&plan.skipped[0].problem, ProfileError::PathsMissing(paths) if *paths == [missing.clone()])
    );

    let skip = BackupOptions {
        missing_paths: MissingPaths::Skip,
        ..BackupOptions::default()
    };
    let plan = plan_backup(&world.ctx, &[game], Trigger::Button, skip).unwrap();
    let job = &plan.jobs[0];
    assert_eq!(job.missing, std::slice::from_ref(&missing));
    assert_eq!(
        job.handler,
        SaveHandler::Generic {
            paths: vec![present]
        }
    );

    // With every path missing there is nothing to back up, even when skipping.
    let gone = world.add_profile("Gone", vec![missing]);
    let plan = plan_backup(&world.ctx, &[gone], Trigger::Button, skip).unwrap();
    assert!(matches!(
        plan.skipped[0].problem,
        ProfileError::PathsMissing(_)
    ));
}

#[test]
fn a_save_path_inside_the_backup_folder_is_refused() {
    let mut world = World::new();
    let inside = world.root().join("backups").join("Other").join("save.dat");
    fs::create_dir_all(inside.parent().unwrap()).unwrap();
    fs::write(&inside, "x").unwrap();
    let game = world.add_profile("Game", vec![inside]);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    assert!(matches!(
        plan.skipped[0].problem,
        ProfileError::InsideBackupFolder { .. }
    ));
}

#[test]
fn differs_from_3x_a_save_path_that_holds_the_backup_folder_is_refused() {
    // 3.x does not check this: every backup would contain the older ones.
    let mut world = World::new();
    world.save("Game/save.dat", "progress");
    fs::create_dir_all(world.root().join("backups")).unwrap();
    let root = world.root().to_path_buf();
    let game = world.add_profile("Game", vec![root]);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    assert!(matches!(
        plan.skipped[0].problem,
        ProfileError::ContainsBackupFolder { .. }
    ));
}

#[test]
fn differs_from_3x_a_sibling_with_a_longer_name_is_not_inside_the_backup_folder() {
    // 3.x compares text: `...\Backup2\save.dat` starts with `...\Backup`.
    let mut world = World::new();
    world.ctx.settings.backup_base_dir = world.root().join("Backup");
    let sibling = world.root().join("Backup2").join("save.dat");
    fs::create_dir_all(sibling.parent().unwrap()).unwrap();
    fs::write(&sibling, "x").unwrap();
    let game = world.add_profile("Game", vec![sibling]);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert_eq!(plan.jobs.len(), 1);
}

#[test]
fn the_size_limit_counts_megabytes_as_3x() {
    let mut world = World::new();
    world.ctx.settings.max_source_size = SizeLimit::Megabytes(1);
    let exact = world.save("Exact/save.dat", &"x".repeat(1024 * 1024));
    let over = world.save("Over/save.dat", &"x".repeat(1024 * 1024 + 1));
    let exact = world.add_profile("Exact", vec![exact]);
    let over = world.add_profile("Over", vec![over]);

    let plan = plan_backup(
        &world.ctx,
        &[exact, over],
        Trigger::Cli,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs.len(), 1);
    assert_eq!(plan.jobs[0].bytes, 1024 * 1024);
    assert!(matches!(
        plan.skipped[0].problem,
        ProfileError::TooBig {
            bytes: 1_048_577,
            limit: 1_048_576
        }
    ));

    world.ctx.settings.max_source_size = SizeLimit::Unlimited;
    let plan = plan_backup(&world.ctx, &[over], Trigger::Cli, BackupOptions::default()).unwrap();
    assert_eq!(plan.jobs.len(), 1);
}

#[test]
fn free_space_must_cover_the_saves_plus_two_gigabytes() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "12345");
    let game = world.add_profile("Game", vec![save]);
    let plan = |world: &World| {
        plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap()
    };

    world.ctx.disk = Box::new(FakeDisk(Some(5 + FREE_SPACE_MARGIN)));
    assert_eq!(plan(&world).jobs.len(), 1);

    world.ctx.disk = Box::new(FakeDisk(Some(4 + FREE_SPACE_MARGIN)));
    let refused = plan(&world);
    let ProfileError::NotEnoughSpace {
        folder,
        available,
        needed,
    } = &refused.skipped[0].problem
    else {
        panic!("{:?}", refused.skipped);
    };
    // The backup folder does not exist yet: the space of its parent counts.
    assert_eq!(folder, world.root());
    assert_eq!(
        (*available, *needed),
        (4 + FREE_SPACE_MARGIN, 5 + FREE_SPACE_MARGIN)
    );

    world.ctx.disk = Box::new(FakeDisk(None));
    assert!(matches!(
        plan(&world).skipped[0].problem,
        ProfileError::SpaceUnknown { .. }
    ));

    world.ctx.settings.check_free_space = false;
    assert_eq!(plan(&world).jobs.len(), 1);
}

/// Plain emulator saves use the Generic handler; a Ymir profile uses its
/// own, which reads the file as a Saturn backup RAM (`tests/ymir.rs`).
#[test]
fn emulator_profiles_use_their_handler() {
    let mut world = World::new();
    let save = world.save("Emu/save.srm", "progress");
    let snes = world.add_source(
        "Plain",
        SaveSource::Emulator(EmulatorSave::Plain {
            emulator: EmulatorKey::new("snes9x"),
            paths: vec![save.clone()],
        }),
    );
    let saturn = world.add_source(
        "Saturn",
        SaveSource::Emulator(EmulatorSave::YmirBup {
            backup_ram: save,
            save_id: "GAME_01".to_owned(),
        }),
    );
    let plan = plan_backup(
        &world.ctx,
        &[snes, saturn],
        Trigger::Cli,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs[0].profile_name, "Plain");
    assert!(matches!(
        &plan.skipped[0].problem,
        ProfileError::Ymir(YmirError::BackupRam {
            source: BupError::UnknownSize(8),
            ..
        })
    ));
}

/// Cancelled as soon as `cancelled()` says so.
struct CancelWhen<F: Fn() -> bool>(F);

impl<F: Fn() -> bool> Observer for CancelWhen<F> {
    fn is_cancelled(&self) -> bool {
        (self.0)()
    }
}

#[test]
fn a_cancel_stops_the_plan_and_deletes_no_old_backup() {
    let mut world = World::new();
    world.ctx.settings.max_backups = 1;
    let one = world.save("One/save.dat", "one");
    let two = world.save("Two/save.dat", "two");
    let first = world.add_profile("First", vec![one]);
    let second = world.add_profile("Second", vec![two]);
    back_up(&world, &[second]);
    let before = world.backups_of("Second");

    let plan = plan_backup(
        &world.ctx,
        &[first, second],
        Trigger::Cli,
        BackupOptions::default(),
    )
    .unwrap();
    // The user presses Cancel right after the first backup is finished.
    let mut observer = CancelWhen(|| zips(&world.backups_of("First")) == 1);
    let outcomes = run_backup(&world.ctx, &plan, &mut observer);
    assert!(outcomes[0].result.is_ok());
    assert!(matches!(outcomes[1].result, Err(ArchiveError::Cancelled)));
    assert_eq!(
        world.backups_of("Second"),
        before,
        "no new file, nothing rotated"
    );

    // Cancelled from the start: nothing at all is written.
    let outcomes = run_backup(&world.ctx, &plan, &mut CancelWhen(|| true));
    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome.result, Err(ArchiveError::Cancelled)))
    );
    assert_eq!(world.backups_of("Second"), before);
    assert_eq!(zips(&world.backups_of("First")), 1);
}

#[test]
fn progress_counts_the_whole_plan() {
    struct Record(Vec<(u64, u64)>);
    impl Observer for Record {
        fn progress(&mut self, done: u64, total: u64) {
            self.0.push((done, total));
        }
    }
    let mut world = World::new();
    let one = world.save("One/save.dat", "12345");
    let two = world.save("Two/save.dat", "123");
    let first = world.add_profile("First", vec![one]);
    let second = world.add_profile("Second", vec![two]);
    let plan = plan_backup(
        &world.ctx,
        &[first, second],
        Trigger::Cli,
        BackupOptions::default(),
    )
    .unwrap();

    let mut record = Record(Vec::new());
    run_backup(&world.ctx, &plan, &mut record);
    assert_eq!(plan.bytes(), 8);
    assert!(record.0.iter().all(|&(_, total)| total == 8));
    assert_eq!(record.0.last(), Some(&(8, 8)));
    assert!(record.0.windows(2).all(|pair| pair[0].0 <= pair[1].0));
}

#[test]
fn one_failing_backup_does_not_stop_the_others() {
    let mut world = World::new();
    let locked = world.save("Locked/save.dat", "in use");
    let fine = world.save("Fine/save.dat", "ok");
    let first = world.add_profile("Locked", vec![locked.clone()]);
    let second = world.add_profile("Fine", vec![fine]);
    let plan = plan_backup(
        &world.ctx,
        &[first, second],
        Trigger::BackupAll,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.unreadable_files, UnreadablePolicy::Fail);

    let _game = LockedSave::new(&locked);
    let outcomes = run_backup(&world.ctx, &plan, &mut NoObserver);
    assert!(matches!(
        outcomes[0].result,
        Err(ArchiveError::Unreadable(_))
    ));
    assert!(outcomes[1].result.is_ok());
    assert_eq!(zips(&world.backups_of("Locked")), 0);
}

#[test]
fn temporary_files_left_by_a_crash_are_removed_after_a_backup() {
    let mut world = World::new();
    let save = world.save("Game/save.dat", "progress");
    let game = world.add_profile("Game", vec![save]);
    let dir = world.profile_dir("Game");
    fs::create_dir_all(&dir).unwrap();
    let stale = dir.join("Backup_Game_20261201_100000.zip.tmp");
    let file = File::create(&stale).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_hours(2))
        .unwrap();
    drop(file);

    let done = back_up(&world, &[game]).remove(0).result.unwrap();
    assert_eq!(done.stale_removed, std::slice::from_ref(&stale));
    assert!(!stale.exists());
}

/// A clock that never moves: every backup happens in the same second.
struct StoppedClock;

impl ss_engine::Clock for StoppedClock {
    fn now(&self) -> jiff::ZonedDateTime {
        "2026-12-12T17:05:50+01:00[+01:00]".parse().expect("time")
    }
}

/// The text of `save.dat` inside a backup.
fn saved_text(zip_path: &std::path::Path) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(File::open(zip_path).expect("open zip")).expect("zip");
    let mut text = String::new();
    zip.by_name("Game/save.dat")
        .expect("entry")
        .read_to_string(&mut text)
        .expect("read");
    text
}

/// 3.x names a backup by the second (`core_logic.py:1742`) and opens it with
/// `zipfile.ZipFile(archive_path, 'w')`: a second backup in the same second
/// replaced the first one. 4.0 moves the name to the next free second, so
/// both are kept and the name format stays the 3.x one.
#[test]
fn differs_from_3x_backups_in_the_same_second_are_all_kept() {
    let mut world = World::new();
    world.ctx = world.ctx.with_clock(StoppedClock);
    let save = world.save("Game/save.dat", "first");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);

    let mut written = Vec::new();
    for text in ["first", "second", "third"] {
        fs::write(&save, text).unwrap();
        let done = back_up(&world, &[game]).remove(0).result.expect("backup");
        written.push(done.written.path);
    }

    assert_eq!(
        world.backups_of("Game"),
        [
            "Backup_Game_20261212_170550.zip",
            "Backup_Game_20261212_170551.zip",
            "Backup_Game_20261212_170552.zip",
        ]
    );
    let texts: Vec<String> = written.iter().map(|path| saved_text(path)).collect();
    assert_eq!(texts, ["first", "second", "third"]);
}

/// A backup still being written (`.zip.tmp`) holds its name too.
#[test]
fn a_backup_being_written_holds_its_second() {
    let mut world = World::new();
    world.ctx = world.ctx.with_clock(StoppedClock);
    let save = world.save("Game/save.dat", "first");
    let game = world.add_profile("Game", vec![save.parent().unwrap().to_path_buf()]);
    let dir = world.profile_dir("Game");
    fs::create_dir_all(&dir).unwrap();
    let writing = dir.join("Backup_Game_20261212_170550.zip.tmp");
    fs::write(&writing, "").unwrap();

    let done = back_up(&world, &[game]).remove(0).result.expect("backup");

    assert_eq!(
        done.written.path.file_name().unwrap(),
        "Backup_Game_20261212_170551.zip"
    );
    assert!(writing.exists(), "a fresh .tmp is not removed");
}

/// Keeps a save impossible to read while it lives, like a game that holds
/// its file open (no sharing on Windows, no permissions on Linux).
struct LockedSave {
    path: PathBuf,
    #[cfg(windows)]
    _handle: File,
}

impl LockedSave {
    fn new(path: &std::path::Path) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let handle = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(path)
                .expect("lock file");
            Self {
                path: path.to_path_buf(),
                _handle: handle,
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod");
            Self {
                path: path.to_path_buf(),
            }
        }
    }
}

impl Drop for LockedSave {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o644));
        }
        #[cfg(windows)]
        let _ = &self.path;
    }
}
