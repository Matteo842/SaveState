//! The Ymir handler through the engine: every trigger backs up one save of
//! the Saturn backup RAM, every restore puts back only that save. The
//! images are the synthetic ones of `rust/tests/fixtures/saturn-bup/`;
//! the 3.x results come from `cargo xtask parity-bup`.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use common::World;
use ss_archive::{BackupRequest, NoObserver, RestoreError, UnreadablePolicy, write_backup};
use ss_engine::{
    BackupOptions, ProfileError, RestoreFailure, RestoreJob, Trigger, YmirError, plan_backup,
    plan_latest_restore, plan_profile_restore, run_backup, run_restore,
};
use ss_model::{CompressionMode, EmulatorSave, FolderName, ProfileId, SaveSource};
use ss_saturn_bup::{BackupRam, BupError, SaveFile, SaveHeader};
use zip::ZipArchive;

const SAVE: &str = "NIGHTS_DATA";

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_image(name: &str) -> Vec<u8> {
    let path = workspace()
        .join("tests/fixtures/saturn-bup/rams")
        .join(format!("{name}.bin.zip"));
    let mut zip = ZipArchive::new(File::open(path).expect("test setup")).expect("test setup");
    let mut image = Vec::new();
    zip.by_index(0)
        .expect("test setup")
        .read_to_end(&mut image)
        .expect("test setup");
    image
}

fn parity(name: &str) -> serde_json::Value {
    let text = fs::read_to_string(workspace().join("tests/parity/saturn-bup").join(name))
        .expect("test setup");
    serde_json::from_str(&text).expect("test setup")
}

/// `<root>/saves/<folder>/bup-int.bin` holding the fixture image `fixture`.
fn backup_ram(world: &World, fixture: &str, folder: &str) -> PathBuf {
    let path = world.root().join("saves").join(folder).join("bup-int.bin");
    fs::create_dir_all(path.parent().expect("test setup")).expect("test setup");
    fs::write(&path, fixture_image(fixture)).expect("test setup");
    path
}

fn add_ymir_profile(world: &mut World, name: &str, backup_ram: &Path, save_id: &str) -> ProfileId {
    world.add_source(
        name,
        SaveSource::Emulator(EmulatorSave::YmirBup {
            backup_ram: backup_ram.to_path_buf(),
            save_id: save_id.to_owned(),
        }),
    )
}

fn open(path: &Path) -> BackupRam {
    BackupRam::open(fs::read(path).expect("test setup")).expect("test setup")
}

fn export(path: &Path, save_id: &str) -> SaveFile {
    open(path).export(save_id).expect("test setup")
}

/// Every save of the file, by name.
fn contents(path: &Path) -> Vec<(String, SaveFile)> {
    let ram = open(path);
    ram.saves()
        .iter()
        .map(|save| (save.name(), ram.export(&save.name()).expect("test setup")))
        .collect()
}

/// Writes the save `save_id` again with other data, as the game would.
fn play(path: &Path, save_id: &str, size: usize) {
    let mut ram = open(path);
    let mut file = ram.export(save_id).unwrap_or_else(|_| SaveFile {
        header: SaveHeader {
            filename: [0; 11],
            comment: *b"PLAYED\0\0\0\0",
            language: 1,
            date: 0,
        },
        data: Vec::new(),
    });
    file.header.filename = [0; 11];
    file.header.filename[..save_id.len()].copy_from_slice(save_id.as_bytes());
    file.header.date += 1;
    file.data = vec![0x5A; size];
    ram.import(&file, true).expect("test setup");
    fs::write(path, ram.into_image()).expect("test setup");
}

fn back_up(world: &World, ids: &[ProfileId], trigger: Trigger) -> Vec<PathBuf> {
    let plan = plan_backup(&world.ctx, ids, trigger, BackupOptions::default()).expect("test setup");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    run_backup(&world.ctx, &plan, &mut NoObserver)
        .into_iter()
        .map(|outcome| outcome.result.expect("test setup").written.path)
        .collect()
}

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

fn entry(path: &Path, name: &str) -> Vec<u8> {
    zip_entries(path)
        .into_iter()
        .find(|(entry, _)| entry == name)
        .unwrap_or_else(|| panic!("no {name} in {}", path.display()))
        .1
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(File::create(path).expect("test setup"));
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("test setup");
        zip.write_all(data).expect("test setup");
    }
    zip.finish().expect("test setup");
}

/// Every trigger writes the 3.x layout: `<save id>.bup` at the top of the
/// zip, the same bytes 3.x writes for the same save.
#[test]
fn every_trigger_backs_up_the_save_as_3x_does() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let group = world.add_group("Saturn", &[game]);
    let bup_3x = entry(
        &workspace().join("tests/parity/saturn-bup/backup_3x.zip"),
        "NIGHTS_DATA.bup",
    );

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
        let archive = back_up(&world, &ids, trigger).remove(0);
        let entries = zip_entries(&archive);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["NIGHTS_DATA.bup", "savestate/manifest.json"],
            "{trigger:?}"
        );
        assert_eq!(entries[0].1, bup_3x, "{trigger:?}");
        let manifest: serde_json::Value = serde_json::from_slice(&entries[1].1).unwrap();
        assert_eq!(manifest["handler"], "ymir");
        assert_eq!(manifest["emulator"], "Ymir");
        assert_eq!(manifest["saturn_save_id"], SAVE);
        assert_eq!(manifest["backup_ram_path"], ram.to_string_lossy().as_ref());
    }
}

#[test]
fn a_backup_comes_back_and_only_its_save_changes() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let saved = export(&ram, SAVE);
    let archive = back_up(&world, &[game], Trigger::Button).remove(0);

    play(&ram, SAVE, 2600);
    play(&ram, "SONIC_R_01", 400);
    play(&ram, "NEW_GAME", 900);
    let others: Vec<_> = contents(&ram)
        .into_iter()
        .filter(|(name, _)| name != SAVE)
        .collect();

    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    assert!(restore.warnings.is_empty(), "{:?}", restore.warnings);
    let destinations = restore.plan.destinations();
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].path, ram);
    assert_eq!(restore.plan.files(), 1);
    assert_eq!(restore.plan.bytes(), 2000);
    let report = run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(report.restored, vec![ram.clone()]);

    assert_eq!(export(&ram, SAVE), saved);
    let now = contents(&ram);
    for other in &others {
        assert!(now.contains(other), "{} changed", other.0);
    }
    assert_eq!(now.len(), others.len() + 1);
}

/// The group restore and "restore the newest" go through the handler too.
#[test]
fn group_restore_includes_ymir_profiles() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let other = world.save("Other/save.dat", "plain");
    let files_profile = world.add_profile("Plain", vec![other]);
    let group = world.add_group("All", &[game, files_profile]);
    let saved = export(&ram, SAVE);
    back_up(&world, &[group], Trigger::Group);

    play(&ram, SAVE, 100);
    let plan = plan_latest_restore(&world.ctx, &[group]);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert_eq!(plan.restores.len(), 2);
    for restore in plan.restores {
        run_restore(restore, &mut NoObserver).unwrap();
    }
    assert_eq!(export(&ram, SAVE), saved);
}

/// The zip 3.x wrote for a Ymir profile (schema 1 manifest, no handler)
/// restores through the 4.0 handler, into another image too.
#[test]
fn a_3x_backup_restores() {
    let mut world = World::new();
    let ram = backup_ram(&world, "fragmented", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let archive = world.root().join("backup_3x.zip");
    fs::copy(
        workspace().join("tests/parity/saturn-bup/backup_3x.zip"),
        &archive,
    )
    .unwrap();
    let others = contents(&ram);

    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    run_restore(restore, &mut NoObserver).unwrap();

    let expected = SaveFile::parse(&entry(&archive, "NIGHTS_DATA.bup")).unwrap();
    assert_eq!(export(&ram, SAVE), expected);
    let now = contents(&ram);
    for other in &others {
        assert!(now.contains(other), "{} changed", other.0);
    }
}

/// `cargo xtask parity-bup` made a backup with this engine and restored it
/// with the 3.x code: 3.x takes it, and the save file in it is the one
/// 3.x itself writes.
#[test]
fn a_4x_backup_restores_in_3x() {
    let results = parity("restore_4x.json");
    assert_eq!(
        results["members"],
        serde_json::json!(["NIGHTS_DATA.bup", "savestate/manifest.json"])
    );
    for (case, outcome) in results["cases"].as_object().unwrap() {
        assert_eq!(outcome["ok"], true, "{case}");
        let listed = outcome["listing"].as_array().unwrap();
        assert!(listed.iter().any(|save| save["filename"] == SAVE), "{case}");
    }
    let parity_dir = workspace().join("tests/parity/saturn-bup");
    assert_eq!(
        entry(&parity_dir.join("backup_4x.zip"), "NIGHTS_DATA.bup"),
        entry(&parity_dir.join("backup_3x.zip"), "NIGHTS_DATA.bup")
    );
    // 3.x put back into `basic` the save it held: the same image.
    let basic = parity("bup.json")["images"]["basic"]["extract"][SAVE]["sha256"].clone();
    assert_eq!(
        results["cases"]["into-basic"]["extract"][SAVE]["sha256"],
        basic
    );
}

/// 3.x restores the first `.bup` of the zip, whatever save it holds, into
/// the profile's backup RAM. 4.0 refuses a backup of another save.
#[test]
fn differs_from_3x_a_backup_of_another_save_is_refused() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let rally = add_ymir_profile(&mut world, "Rally", &ram, "SEGARALLY_0");
    let archive = world.root().join("backup_3x.zip");
    fs::copy(
        workspace().join("tests/parity/saturn-bup/backup_3x.zip"),
        &archive,
    )
    .unwrap();
    let before = fs::read(&ram).unwrap();

    let error = plan_profile_restore(&world.ctx, rally, &archive).unwrap_err();
    assert!(
        matches!(
            &error,
            ProfileError::Ymir(YmirError::SaveMismatch { backup, profile })
                if backup == SAVE && profile == "SEGARALLY_0"
        ),
        "{error:?}"
    );
    assert_eq!(fs::read(&ram).unwrap(), before);
}

/// A backup of the whole backup RAM file (a profile backed up as plain
/// files): only the save is taken out of it, the other saves stay as they
/// are now.
#[test]
fn a_whole_image_backup_restores_only_the_save() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let saved = export(&ram, SAVE);
    let now = world.ctx.clock.now();
    let folder = FolderName::from_profile_name("NiGHTS");
    let whole = write_backup(
        &BackupRequest {
            profile_name: "NiGHTS",
            folder: &folder,
            profile_dir: &world.profile_dir("NiGHTS"),
            sources: std::slice::from_ref(&ram),
            compression: CompressionMode::Standard,
            unreadable: UnreadablePolicy::Fail,
            now: &now,
        },
        &mut NoObserver,
    )
    .unwrap();

    play(&ram, SAVE, 50);
    play(&ram, "SONIC_R_01", 300);
    let sonic = export(&ram, "SONIC_R_01");
    let restore = plan_profile_restore(&world.ctx, game, &whole.path).unwrap();
    let RestoreJob::Ymir(job) = &restore.plan else {
        panic!("not a Ymir restore");
    };
    assert!(job.from_whole_image());
    run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(export(&ram, SAVE), saved);
    assert_eq!(export(&ram, "SONIC_R_01"), sonic);
}

/// No room left: refused when the restore is planned, nothing written.
#[test]
fn a_save_that_does_not_fit_is_refused_before_writing() {
    let mut world = World::new();
    let cart = world.root().join("saves/cart/bup-ext-4M.bin");
    fs::create_dir_all(cart.parent().unwrap()).unwrap();
    fs::write(&cart, fixture_image("cart-4m")).unwrap();
    let full = backup_ram(&world, "full", "Ymir");
    let huge = add_ymir_profile(&mut world, "Huge", &cart, "CART_HUGE");
    let target = add_ymir_profile(&mut world, "Target", &full, "CART_HUGE");
    let archive = back_up(&world, &[huge], Trigger::Cli).remove(0);
    let before = fs::read(&full).unwrap();

    let error = plan_profile_restore(&world.ctx, target, &archive).unwrap_err();
    assert!(
        matches!(
            &error,
            ProfileError::Ymir(YmirError::BackupRam {
                source: BupError::NoSpace { .. },
                ..
            })
        ),
        "{error:?}"
    );
    assert_eq!(fs::read(&full).unwrap(), before);
}

/// The file changed between plan and run and the save no longer fits:
/// the run fails and the file is left as it is.
#[test]
fn a_restore_that_no_longer_fits_leaves_the_file() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let archive = back_up(&world, &[game], Trigger::Cli).remove(0);
    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();

    fs::write(&ram, fixture_image("full")).unwrap();
    let before = fs::read(&ram).unwrap();
    let error = run_restore(restore, &mut NoObserver).unwrap_err();
    assert!(
        matches!(
            &error,
            RestoreFailure::Ymir(YmirError::BackupRam {
                source: BupError::NoSpace { .. },
                ..
            })
        ),
        "{error:?}"
    );
    assert_eq!(fs::read(&ram).unwrap(), before);
}

#[test]
fn backup_problems_are_reported() {
    let mut world = World::new();
    let ram = backup_ram(&world, "crosslinked", "Ymir");
    let missing = add_ymir_profile(&mut world, "Missing", &ram, "NOT_THERE");
    let damaged = add_ymir_profile(&mut world, "Damaged", &ram, "CROSS_A");
    let nowhere = world.root().join("nope.bin");
    let no_file = add_ymir_profile(&mut world, "No file", &nowhere, SAVE);
    let fine = add_ymir_profile(&mut world, "Fine", &ram, "CLEAN_C");
    let plan = plan_backup(
        &world.ctx,
        &[missing, damaged, no_file, fine],
        Trigger::BackupAll,
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.jobs.len(), 1);
    assert_eq!(plan.jobs[0].profile_name, "Fine");
    let problems: Vec<&ProfileError> = plan.skipped.iter().map(|s| &s.problem).collect();
    assert!(matches!(
        problems[0],
        ProfileError::Ymir(YmirError::BackupRam {
            source: BupError::SaveNotFound(_),
            ..
        })
    ));
    assert!(matches!(
        problems[1],
        ProfileError::Ymir(YmirError::BackupRam {
            source: BupError::Damaged(_),
            ..
        })
    ));
    assert!(matches!(problems[2], ProfileError::PathsMissing(_)));

    // The restore of the clean save is refused too: the file has damaged
    // saves, and writing into it could hit their blocks.
    let archive = back_up(&world, &[fine], Trigger::Cli).remove(0);
    let error = plan_profile_restore(&world.ctx, fine, &archive).unwrap_err();
    assert!(matches!(
        error,
        ProfileError::Ymir(YmirError::BackupRam {
            source: BupError::Damaged(_),
            ..
        })
    ));
}

#[test]
fn damaged_or_foreign_backups_are_refused() {
    let mut world = World::new();
    let ram = backup_ram(&world, "basic", "Ymir");
    let game = add_ymir_profile(&mut world, "NiGHTS", &ram, SAVE);
    let good = back_up(&world, &[game], Trigger::Cli).remove(0);
    let bup = entry(&good, "NIGHTS_DATA.bup");
    let manifest = entry(&good, "savestate/manifest.json");
    let dir = world.root().join("zips");
    fs::create_dir_all(&dir).unwrap();

    // The .bup no longer matches the checksum of the 4.0 manifest.
    let mut changed = bup.clone();
    changed[0x50] ^= 1;
    let zip = dir.join("changed.zip");
    write_zip(
        &zip,
        &[
            ("NIGHTS_DATA.bup", &changed),
            ("savestate/manifest.json", &manifest),
        ],
    );
    let error = plan_profile_restore(&world.ctx, game, &zip).unwrap_err();
    assert!(
        matches!(error, ProfileError::Restore(RestoreError::Damaged { .. })),
        "{error:?}"
    );

    // A .bup cut short (no manifest, as an old 3.x zip).
    let zip = dir.join("short.zip");
    write_zip(&zip, &[("NIGHTS_DATA.bup", &bup[..bup.len() - 10])]);
    let error = plan_profile_restore(&world.ctx, game, &zip).unwrap_err();
    assert!(
        matches!(
            error,
            ProfileError::Ymir(YmirError::Backup {
                source: BupError::Truncated { .. },
                ..
            })
        ),
        "{error:?}"
    );

    // Nothing that is a save.
    let zip = dir.join("other.zip");
    write_zip(&zip, &[("readme.txt", b"hello")]);
    let error = plan_profile_restore(&world.ctx, game, &zip).unwrap_err();
    assert!(
        matches!(error, ProfileError::Restore(RestoreError::NothingFor(_))),
        "{error:?}"
    );

    // Made by another handler.
    let zip = dir.join("pcsx2.zip");
    write_zip(
        &zip,
        &[
            ("NIGHTS_DATA.bup", &bup),
            (
                "savestate/manifest.json",
                br#"{"schema": 2, "handler": "pcsx2"}"#,
            ),
        ],
    );
    let error = plan_profile_restore(&world.ctx, game, &zip).unwrap_err();
    assert!(
        matches!(
            error,
            ProfileError::Restore(RestoreError::UnsupportedHandler(_))
        ),
        "{error:?}"
    );
}
