//! The xemu handler through the engine: every trigger backs up one title of
//! the xemu disk, every restore writes back only that title. The disks are
//! the synthetic ones of `rust/tests/fixtures/xemu/` (made by the 3.x code):
//! `basic` holds Halo 2 (`4d530064`) and Mercenaries (`4c410015`);
//! `basic-newer` is the same disk after both games saved again.

mod common;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::World;
use flate2::read::GzDecoder;
use ss_archive::{NoObserver, RestoreError};
use ss_engine::{
    BackupOptions, ProfileError, Programs, RestoreFailure, RestoreJob, Trigger, XemuError,
    plan_backup, plan_latest_restore, plan_profile_restore, run_backup, run_restore, xemu_disk,
};
use ss_model::{EmulatorSave, ProfileId, SaveSource, TitleId};
use ss_xemu::fatx::Volume;
use ss_xemu::{Qcow2, xbsv};
use zip::ZipArchive;

const MERCENARIES: &str = "4c410015";
const HALO_2: &str = "4d530064";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

/// `<root>/saves/<name>` holding the fixture disk `fixture`.
fn disk(world: &World, fixture: &str, name: &str) -> PathBuf {
    let path = world.root().join("saves").join(name);
    fs::create_dir_all(path.parent().expect("test setup")).expect("test setup");
    fs::write(&path, image(fixture)).expect("test setup");
    path
}

fn image(fixture: &str) -> Vec<u8> {
    let gz = fixtures().join(format!("fixtures/xemu/{fixture}.qcow2.gz"));
    let mut image = Vec::new();
    GzDecoder::new(File::open(gz).expect("test setup"))
        .read_to_end(&mut image)
        .expect("test setup");
    image
}

fn add_xemu_profile(world: &mut World, name: &str, hdd: &Path, title_id: &str) -> ProfileId {
    world.add_source(
        name,
        SaveSource::Emulator(EmulatorSave::XemuTitle {
            hdd: hdd.to_path_buf(),
            title_id: TitleId::parse(title_id).expect("test setup"),
        }),
    )
}

/// Every file of one title on the disk: path below `UDATA/<title>` and
/// contents.
fn title_files(image: &[u8], title_id: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let prefix = format!("UDATA/{title_id}/");
    let mut device = Qcow2::open(image.to_vec()).expect("test setup");
    let volume = Volume::open_partition(&mut device, "E").expect("test setup");
    volume
        .walk(&mut device, None, "", 32, &mut |device, item| {
            if let Some(rest) = item.path.strip_prefix(&prefix)
                && !item.entry.is_directory()
            {
                files.insert(rest.to_owned(), volume.read_file(device, &item.entry)?);
            }
            Ok(())
        })
        .expect("test setup");
    files
}

/// Backs up the profiles with `trigger`; returns the archive of each.
fn back_up(world: &World, ids: &[ProfileId], trigger: Trigger) -> Vec<PathBuf> {
    let plan = plan_backup(&world.ctx, ids, trigger, BackupOptions::default()).expect("test setup");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    run_backup(&world.ctx, &plan, &mut NoObserver)
        .into_iter()
        .map(|outcome| outcome.result.expect("test setup").written.path)
        .collect()
}

/// (name, data) of every file in a zip, manifest included.
fn zip_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = ZipArchive::new(File::open(path).expect("test setup")).expect("test setup");
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).expect("test setup");
            let mut data = Vec::new();
            entry.read_to_end(&mut data).expect("test setup");
            (entry.name().expect("test setup").into_owned(), data)
        })
        .collect()
}

/// A zip written as a test fixture: `entries` in that order.
fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(File::create(path).expect("test setup"));
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("test setup");
        zip.write_all(data).expect("test setup");
    }
    zip.finish().expect("test setup");
}

/// Every trigger writes the 3.x layout: the title as `xemu_save.bin`
/// (XBSV) with its sidecar `xemu_save.json`, never the whole disk, and the
/// disk is only read.
#[test]
fn every_trigger_backs_up_only_the_title() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let group = world.add_group("Xbox", &[game]);
    let before = fs::read(&hdd).unwrap();

    for trigger in [
        Trigger::Button,
        Trigger::BackupAll,
        Trigger::Selected,
        Trigger::Group,
        Trigger::Shortcut,
        Trigger::Controller,
        Trigger::AutoBackup,
        Trigger::Cli,
    ] {
        let ids = if trigger == Trigger::Group {
            [group]
        } else {
            [game]
        };
        let [archive] = back_up(&world, &ids, trigger).try_into().unwrap();
        let entries = zip_entries(&archive);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["xemu_save.bin", "xemu_save.json", "savestate/manifest.json"],
            "{trigger:?}"
        );

        let backup = xbsv::load(&entries[0].1, Some(&entries[1].1), None).unwrap();
        assert_eq!(backup.title_id, MERCENARIES);
        let sidecar: serde_json::Value = serde_json::from_slice(&entries[1].1).unwrap();
        assert_eq!(sidecar["bin_file"], "xemu_save.bin");
        assert_eq!(sidecar["title_id"], MERCENARIES);
        // The hash of the whole disk, as 3.x writes it.
        assert_eq!(sidecar["source_sha256"], xbsv::sha256_hex(&before));

        let manifest: serde_json::Value = serde_json::from_slice(&entries[2].1).unwrap();
        assert_eq!(manifest["schema"], 2);
        assert_eq!(manifest["handler"], "xemu");
        assert_eq!(manifest["emulator"], "xemu");
        assert_eq!(manifest["format"], "XBSV");
        assert_eq!(manifest["title_id"], MERCENARIES);
        assert_eq!(manifest["hdd_path"], hdd.to_string_lossy().as_ref());
        assert_eq!(manifest["xbsv_version"], 7);
        // The same count as the 3.x backup of this title.
        assert_eq!(manifest["data_clusters"], 21);
        assert_eq!(manifest["sources"], serde_json::json!([]));
        let listed: Vec<&str> = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["path"].as_str().unwrap())
            .collect();
        assert_eq!(listed, ["xemu_save.bin", "xemu_save.json"]);
    }
    assert_eq!(fs::read(&hdd).unwrap(), before, "a backup only reads");
}

/// The plan counts the title's files (not the disk), and the size checked
/// against the limit is what goes into the zip: the XBSV file and its
/// sidecar. (3.x skipped the limit for xemu: it measured the whole disk.)
#[test]
fn the_plan_measures_the_title() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let plan = plan_backup(
        &world.ctx,
        &[game],
        Trigger::Button,
        BackupOptions::default(),
    )
    .unwrap();
    let job = &plan.jobs[0];
    let files = title_files(&image("basic"), MERCENARIES);
    assert_eq!(job.files, files.len());
    let planned = job.bytes;

    let [outcome] = run_backup(&world.ctx, &plan, &mut NoObserver)
        .try_into()
        .unwrap();
    let written = outcome.result.unwrap().written;
    assert_eq!(written.bytes, planned);
    let stored: u64 = zip_entries(&written.path)
        .iter()
        .filter(|(name, _)| !name.starts_with("savestate/"))
        .map(|(_, data)| data.len() as u64)
        .sum();
    assert_eq!(stored, planned);
}

#[test]
fn a_title_not_on_the_disk_is_not_backed_up() {
    let mut world = World::new();
    let hdd = disk(&world, "halo-only", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let plan = plan_backup(
        &world.ctx,
        &[game],
        Trigger::Button,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs.len(), 0);
    let [skipped] = plan.skipped.try_into().unwrap();
    assert!(
        matches!(skipped.problem, ProfileError::Xemu(XemuError::Disk { .. })),
        "{:?}",
        skipped.problem
    );
}

#[test]
fn a_missing_disk_is_reported() {
    let mut world = World::new();
    let hdd = world.root().join("saves/xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let plan = plan_backup(
        &world.ctx,
        &[game],
        Trigger::Button,
        BackupOptions::default(),
    )
    .unwrap();
    let [skipped] = plan.skipped.try_into().unwrap();
    assert!(
        matches!(&skipped.problem, ProfileError::PathsMissing(paths) if *paths == [hdd.clone()]),
        "{:?}",
        skipped.problem
    );
}

/// Back up, play on, restore: the title is as it was at the backup and the
/// other game on the disk keeps its newer saves.
#[test]
fn a_restore_puts_back_only_the_title() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    back_up(&world, &[game], Trigger::Button);

    let newer = image("basic-newer");
    fs::write(&hdd, &newer).unwrap();
    let old_title = title_files(&image("basic"), MERCENARIES);
    assert_ne!(title_files(&newer, MERCENARIES), old_title);

    let plan = plan_latest_restore(&world.ctx, &[game]);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    let [restore] = plan.restores.try_into().unwrap();
    assert!(matches!(restore.plan, RestoreJob::Xemu(_)));
    let destinations = restore.plan.destinations();
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].path, hdd);
    assert_eq!(destinations[0].files, old_title.len());
    assert_eq!(
        destinations[0].bytes,
        old_title
            .values()
            .map(|data| data.len() as u64)
            .sum::<u64>()
    );

    let report = run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(report.restored, std::slice::from_ref(&hdd));
    let after = fs::read(&hdd).unwrap();
    assert_eq!(title_files(&after, MERCENARIES), old_title);
    assert_eq!(
        title_files(&after, HALO_2),
        title_files(&newer, HALO_2),
        "the other game is not touched"
    );
}

/// A backup made by 3.x restores through the 4.0 handler.
#[test]
fn a_3x_backup_restores() {
    let mut world = World::new();
    let hdd = disk(&world, "basic-newer", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let archive = world.root().join("Mercenaries_3x.zip");
    fs::copy(fixtures().join("parity/xemu/backup_3x.zip"), &archive).unwrap();

    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    assert!(restore.warnings.is_empty(), "{:?}", restore.warnings);
    run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(
        title_files(&fs::read(&hdd).unwrap(), MERCENARIES),
        title_files(&image("basic"), MERCENARIES)
    );
}

#[test]
fn a_backup_of_another_title_is_refused() {
    let mut world = World::new();
    let hdd = disk(&world, "basic-newer", "xbox_hdd.qcow2");
    let halo = add_xemu_profile(&mut world, "Halo 2", &hdd, HALO_2);
    let archive = world.root().join("Mercenaries_3x.zip");
    fs::copy(fixtures().join("parity/xemu/backup_3x.zip"), &archive).unwrap();
    let before = fs::read(&hdd).unwrap();

    let error = plan_profile_restore(&world.ctx, halo, &archive).unwrap_err();
    assert!(
        matches!(
            &error,
            ProfileError::Xemu(XemuError::TitleMismatch { backup, profile })
                if backup == MERCENARIES && profile == HALO_2
        ),
        "{error:?}"
    );
    assert_eq!(fs::read(&hdd).unwrap(), before);
}

/// The members are found as 3.x finds them; a zip without any `.bin` is
/// not an xemu backup, and a zip of another handler is refused.
#[test]
fn foreign_backups_are_refused() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);

    let plain = world.root().join("plain.zip");
    write_zip(&plain, &[("saves/slot1.sav", b"data")]);
    let error = plan_profile_restore(&world.ctx, game, &plain).unwrap_err();
    assert!(
        matches!(&error, ProfileError::Restore(RestoreError::NothingFor(path)) if *path == hdd),
        "{error:?}"
    );

    let pcsx2 = world.root().join("pcsx2.zip");
    let manifest = br#"{"schema": 2, "handler": "pcsx2", "files": []}"#;
    write_zip(
        &pcsx2,
        &[
            ("BASLUS-20001SAVE/save.bin", b"data"),
            ("savestate/manifest.json", manifest),
        ],
    );
    let error = plan_profile_restore(&world.ctx, game, &pcsx2).unwrap_err();
    assert!(
        matches!(&error, ProfileError::Restore(RestoreError::UnsupportedHandler(name)) if name == "pcsx2"),
        "{error:?}"
    );

    let garbage = world.root().join("garbage.zip");
    write_zip(&garbage, &[("game/save.bin", b"not an XBSV file")]);
    let error = plan_profile_restore(&world.ctx, game, &garbage).unwrap_err();
    assert!(
        matches!(error, ProfileError::Xemu(XemuError::Backup { .. })),
        "{error:?}"
    );
}

/// A 4.0 backup whose XBSV file no longer matches the manifest checksum.
#[test]
fn a_damaged_backup_is_refused() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let [archive] = back_up(&world, &[game], Trigger::Button)
        .try_into()
        .unwrap();

    let mut entries = zip_entries(&archive);
    let last = entries[0].1.len() - 1;
    entries[0].1[last] ^= 0xFF;
    let borrowed: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    write_zip(&archive, &borrowed);

    let error = plan_profile_restore(&world.ctx, game, &archive).unwrap_err();
    assert!(
        matches!(&error, ProfileError::Restore(RestoreError::Damaged { entry, .. }) if entry == "xemu_save.bin"),
        "{error:?}"
    );
}

#[test]
fn a_restore_needs_the_disk_writable() {
    let mut world = World::new();
    let hdd = disk(&world, "basic-newer", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let archive = world.root().join("Mercenaries_3x.zip");
    fs::copy(fixtures().join("parity/xemu/backup_3x.zip"), &archive).unwrap();

    let mut permissions = fs::metadata(&hdd).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&hdd, permissions.clone()).unwrap();
    let error = plan_profile_restore(&world.ctx, game, &archive).unwrap_err();
    #[allow(clippy::permissions_set_readonly_false)] // Lets the temp dir go.
    permissions.set_readonly(false);
    fs::set_permissions(&hdd, permissions).unwrap();
    assert!(
        matches!(&error, ProfileError::Xemu(XemuError::Disk { source, .. })
            if source.to_string().starts_with("HDD not writable")),
        "{error:?}"
    );

    fs::remove_file(&hdd).unwrap();
    let error = plan_profile_restore(&world.ctx, game, &archive).unwrap_err();
    assert!(
        matches!(&error, ProfileError::PathsMissing(paths) if *paths == [hdd.clone()]),
        "{error:?}"
    );
}

/// The disk changed between the plan and the restore and the write is
/// refused: the disk stays as it was.
#[test]
fn a_failed_restore_leaves_the_disk_as_it_was() {
    let mut world = World::new();
    let hdd = disk(&world, "basic-newer", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let archive = world.root().join("Mercenaries_3x.zip");
    fs::copy(fixtures().join("parity/xemu/backup_3x.zip"), &archive).unwrap();
    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();

    // xemu was started and stopped badly: the image is marked dirty.
    let dirty = image("dirty");
    fs::write(&hdd, &dirty).unwrap();
    let error = run_restore(restore, &mut NoObserver).unwrap_err();
    assert!(
        matches!(&error, RestoreFailure::Xemu(XemuError::Disk { source, .. })
            if source.to_string().contains("dirty bit")),
        "{error:?}"
    );
    assert_eq!(fs::read(&hdd).unwrap(), dirty);
}

/// A computer where the named program runs, or not.
#[derive(Debug, Default)]
struct FakePrograms {
    xemu: AtomicBool,
}

impl Programs for FakePrograms {
    fn any_running(&self, names: &[&str]) -> bool {
        assert!(names.contains(&"xemu") && names.contains(&"xemu.exe"));
        self.xemu.load(Ordering::Relaxed)
    }
}

/// xemu writes its own copy of the disk when it closes: a restore made
/// under it would be lost or would break the disk.
#[test]
fn a_running_xemu_refuses_the_restore_up_to_the_last_moment() {
    let mut world = World::new();
    let programs = Arc::new(FakePrograms::default());
    world.ctx.programs = programs.clone();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let archive = back_up(&world, &[game], Trigger::Button).remove(0);
    let newer = image("basic-newer");
    fs::write(&hdd, &newer).unwrap();

    // Opened between the check and the write.
    let plan = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    programs.xemu.store(true, Ordering::Relaxed);
    let error = run_restore(plan, &mut NoObserver).unwrap_err();
    assert!(
        matches!(&error, RestoreFailure::Xemu(XemuError::Running)),
        "{error:?}"
    );
    let error = plan_profile_restore(&world.ctx, game, &archive).unwrap_err();
    assert!(
        matches!(&error, ProfileError::Xemu(XemuError::Running)),
        "{error:?}"
    );
    assert_eq!(fs::read(&hdd).unwrap(), newer, "nothing was written");
}

/// 3.x refused the backup too. A backup only reads the disk, and the
/// automatic one must also work while the user plays.
#[test]
fn differs_from_3x_a_running_xemu_does_not_stop_the_backup() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let programs = Arc::new(FakePrograms::default());
    programs.xemu.store(true, Ordering::Relaxed);
    world.ctx.programs = programs;
    assert_eq!(back_up(&world, &[game], Trigger::Button).len(), 1);
}

/// What the restore window says before the user confirms.
#[test]
fn the_disk_is_checked_without_a_backup() {
    let mut world = World::new();
    let hdd = disk(&world, "basic", "xbox_hdd.qcow2");
    let game = add_xemu_profile(&mut world, "Mercenaries", &hdd, MERCENARIES);
    let before = fs::read(&hdd).unwrap();
    let checked = xemu_disk(&world.ctx, game).unwrap();
    assert_eq!(checked.path, hdd);
    assert!(checked.problem.is_none(), "{:?}", checked.problem);
    assert_eq!(fs::read(&hdd).unwrap(), before, "only looked at");

    // Cut short: the header is there, the partition is not.
    fs::write(&hdd, &before[..before.len() / 8]).unwrap();
    let problem = xemu_disk(&world.ctx, game).unwrap().problem;
    assert!(
        matches!(&problem, Some(ProfileError::Xemu(XemuError::Disk { .. }))),
        "{problem:?}"
    );
    fs::remove_file(&hdd).unwrap();
    let problem = xemu_disk(&world.ctx, game).unwrap().problem;
    assert!(
        matches!(&problem, Some(ProfileError::PathsMissing(paths)) if *paths == [hdd]),
        "{problem:?}"
    );
}
