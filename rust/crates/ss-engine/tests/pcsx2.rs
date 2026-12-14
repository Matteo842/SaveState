//! The PCSX2 memory card handler through the engine: every trigger backs up
//! one save folder, every restore puts back only that folder. The cards are
//! the synthetic ones of `rust/tests/fixtures/ps2mc/` (made by the 3.x code).

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use common::World;
use ss_archive::{BackupRequest, NoObserver, UnreadablePolicy, write_backup};
use ss_engine::{
    BackupOptions, ProfileError, RestoreFailure, RestoreJob, Trigger, plan_backup,
    plan_latest_restore, plan_profile_restore, run_backup, run_restore,
};
use ss_model::{CompressionMode, EmulatorSave, FolderName, ProfileId, SaveSource};
use ss_ps2mc::{CardError, MemoryCard, SaveFile, Tod};
use zip::ZipArchive;

const SAVE: &str = "BASLUS-20001SAVE";

/// `<root>/saves/<name>` holding the fixture card `fixture`.
fn card(world: &World, fixture: &str, name: &str) -> PathBuf {
    let zip_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ps2mc/cards")
        .join(format!("{fixture}.ps2.zip"));
    let mut zip = ZipArchive::new(File::open(zip_path).expect("test setup")).expect("test setup");
    let mut image = Vec::new();
    zip.by_index(0)
        .expect("test setup")
        .read_to_end(&mut image)
        .expect("test setup");
    let path = world.root().join("saves").join(name);
    fs::create_dir_all(path.parent().expect("test setup")).expect("test setup");
    fs::write(&path, image).expect("test setup");
    path
}

fn add_card_profile(world: &mut World, name: &str, card: &Path, save_dir: &str) -> ProfileId {
    world.add_source(
        name,
        SaveSource::Emulator(EmulatorSave::Pcsx2Memcard {
            card: card.to_path_buf(),
            save_dir: save_dir.to_owned(),
        }),
    )
}

fn open(card: &Path) -> MemoryCard {
    MemoryCard::open(fs::read(card).expect("test setup")).expect("test setup")
}

fn export(card: &Path, save_dir: &str) -> Vec<SaveFile> {
    open(card).export_folder(save_dir).expect("test setup")
}

/// Replaces a save folder on the card file, as a game would.
fn play(card: &Path, save_dir: &str, text: &str) {
    let mut memory_card = open(card);
    let files = [SaveFile {
        path: "PROGRESS".into(),
        data: text.as_bytes().to_vec(),
    }];
    memory_card
        .replace_folder(save_dir, &files, Tod::from_unix_seconds(1_900_000_000))
        .expect("test setup");
    fs::write(card, memory_card.into_image()).expect("test setup");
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

fn manifest(path: &Path) -> serde_json::Value {
    let (_, data) = zip_entries(path)
        .into_iter()
        .find(|(name, _)| name == "savestate/manifest.json")
        .expect("test setup");
    serde_json::from_slice(&data).expect("test setup")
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

/// 3.x saved a single folder only with the "Backup" button: Backup All,
/// groups, shortcuts, the controller and auto-backup saved the whole card
/// file. In 4.0 every trigger goes through the same handler.
#[test]
fn differs_from_3x_selective_backup_for_every_trigger() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let group = world.add_group("PS2", &[game]);
    let expected: Vec<(String, Vec<u8>)> = export(&card, SAVE)
        .into_iter()
        .map(|file| (format!("{SAVE}/{}", file.path), file.data))
        .collect();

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
        let mut entries = zip_entries(&archive);
        entries.retain(|(name, _)| name != "savestate/manifest.json");
        assert_eq!(entries, expected, "{trigger:?}");
        let manifest = manifest(&archive);
        assert_eq!(manifest["handler"], "pcsx2", "{trigger:?}");
        assert_eq!(manifest["save_dir"], SAVE, "{trigger:?}");
    }
}

#[test]
fn the_plan_counts_the_files_of_the_save_folder() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    let files = export(&card, SAVE);
    assert_eq!(plan.jobs[0].files, files.len());
    assert_eq!(
        plan.bytes(),
        files.iter().map(|file| file.data.len() as u64).sum::<u64>()
    );
}

#[test]
fn a_backup_comes_back_into_the_card_and_only_its_folder_changes() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let saved = export(&card, SAVE);
    let archive = back_up(&world, &[game], Trigger::Button).remove(0);

    play(&card, SAVE, "lost progress");
    play(&card, "BISLPS-25003", "another game, played later");
    let other = export(&card, "BISLPS-25003");

    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();
    let destinations = restore.plan.destinations();
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].path, card);
    assert!(destinations[0].replaced);
    assert_eq!(restore.plan.files(), saved.len());
    let report = run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(report.restored, vec![card.clone()]);

    assert_eq!(export(&card, SAVE), saved);
    assert_eq!(export(&card, "BISLPS-25003"), other);
    assert_eq!(open(&card).save_folders().unwrap().len(), 7);
}

/// The 3.x group restore skipped PCSX2 profiles that save one folder.
#[test]
fn differs_from_3x_group_restore_includes_memory_card_profiles() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let other = world.save("Other/save.dat", "plain");
    let files_profile = world.add_profile("Plain", vec![other]);
    let group = world.add_group("All", &[game, files_profile]);
    let saved = export(&card, SAVE);
    back_up(&world, &[group], Trigger::Group);

    play(&card, SAVE, "lost progress");
    let plan = plan_latest_restore(&world.ctx, &[group]);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert_eq!(plan.restores.len(), 2);
    for restore in plan.restores {
        run_restore(restore, &mut NoObserver).unwrap();
    }
    assert_eq!(export(&card, SAVE), saved);
}

/// 3.x backups made by Backup All (and groups, shortcuts, auto-backup)
/// hold the whole card. The 3.x restore of a one-folder profile cannot
/// use them. 4.0 takes the save folder out of that card and leaves the
/// other saves on the card as they are now.
#[test]
fn differs_from_3x_a_whole_card_backup_restores_only_the_save() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let saved = export(&card, SAVE);
    // What 3.x Backup All wrote: the card file itself, as a plain file.
    let now = world.ctx.clock.now();
    let folder = FolderName::from_profile_name("Card Game");
    let whole = write_backup(
        &BackupRequest {
            profile_name: "Card Game",
            folder: &folder,
            profile_dir: &world.profile_dir("Card Game"),
            sources: std::slice::from_ref(&card),
            compression: CompressionMode::Standard,
            unreadable: UnreadablePolicy::Fail,
            now: &now,
        },
        &mut NoObserver,
    )
    .unwrap();
    // As 3.x: `<folder of the card>/<card>`.
    assert_eq!(zip_entries(&whole.path)[0].0, "saves/Mcd001.ps2");

    play(&card, SAVE, "lost progress");
    play(&card, "BADICON", "played after the backup");
    let other = export(&card, "BADICON");
    let restore = plan_profile_restore(&world.ctx, game, &whole.path).unwrap();
    let RestoreJob::Pcsx2(job) = &restore.plan else {
        panic!("not a memory card restore");
    };
    assert!(job.from_whole_card());
    run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(export(&card, SAVE), saved);
    assert_eq!(export(&card, "BADICON"), other);
}

/// A 3.x selective backup: the folder at the top of the zip, a schema 1
/// manifest without handler. Also a folder with another name (the only
/// folder of the backup), as the 3.x restore dialog accepts.
#[test]
fn backups_made_by_3x_restore() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let backups = world.root().join("backups");
    fs::create_dir_all(&backups).unwrap();
    let manifest = br#"{"schema": 1, "profile_name": "Card Game", "paths": ["C:\\Temp\\tmp1\\BASLUS-20001SAVE"]}"#;

    for (zip_name, folder) in [("same.zip", SAVE), ("other.zip", "SLUS-OLDNAME")] {
        let data = format!("restored from {zip_name}");
        let entry = format!("{folder}/DATA");
        let zip = backups.join(zip_name);
        write_zip(
            &zip,
            &[
                (entry.as_str(), data.as_bytes()),
                ("savestate/manifest.json", manifest),
            ],
        );
        let restore = plan_profile_restore(&world.ctx, game, &zip).unwrap();
        assert!(restore.warnings.is_empty(), "{:?}", restore.warnings);
        run_restore(restore, &mut NoObserver).unwrap();
        let files = export(&card, SAVE);
        assert_eq!(files.len(), 1, "{zip_name}");
        assert_eq!(files[0].data, data.as_bytes(), "{zip_name}");
    }
}

/// 3.x writes as much as fits and says the restore worked; 4.0 checks the
/// room on the card before asking, and writes nothing.
#[test]
fn differs_from_3x_a_save_that_does_not_fit_is_refused_before_writing() {
    let mut world = World::new();
    let basic = card(&world, "basic", "Mcd001.ps2");
    let full = card(&world, "full", "Mcd002.ps2");
    let big = add_card_profile(&mut world, "Big", &basic, "BISLPS-25003");
    let target = add_card_profile(&mut world, "Target", &full, "NEWSAVE");
    let archive = back_up(&world, &[big], Trigger::Cli).remove(0);
    let before = fs::read(&full).unwrap();

    let error = plan_profile_restore(&world.ctx, target, &archive).unwrap_err();
    assert!(
        matches!(
            error,
            ProfileError::Card {
                source: CardError::Full,
                ..
            }
        ),
        "{error}"
    );
    assert!(fs::read(&full).unwrap() == before);
}

#[test]
fn a_card_damaged_after_the_plan_is_left_as_it_is() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let game = add_card_profile(&mut world, "Card Game", &card, SAVE);
    let archive = back_up(&world, &[game], Trigger::Cli).remove(0);
    let restore = plan_profile_restore(&world.ctx, game, &archive).unwrap();

    let mut image = fs::read(&card).unwrap();
    image.truncate(100_000);
    fs::write(&card, &image).unwrap();
    let error = run_restore(restore, &mut NoObserver).unwrap_err();
    assert!(matches!(error, RestoreFailure::Card { .. }), "{error}");
    assert!(fs::read(&card).unwrap() == image);
}

#[test]
fn a_missing_card_or_save_folder_skips_the_profile() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let gone = world.root().join("saves").join("Mcd009.ps2");
    let no_card = add_card_profile(&mut world, "No Card", &gone, SAVE);
    let no_save = add_card_profile(&mut world, "No Save", &card, "BASLUS-99999");
    let plan = plan_backup(
        &world.ctx,
        &[no_card, no_save],
        Trigger::BackupAll,
        BackupOptions::default(),
    )
    .unwrap();
    assert!(plan.jobs.is_empty(), "{:?}", plan.jobs);
    assert!(matches!(
        &plan.skipped[0].problem,
        ProfileError::PathsMissing(paths) if *paths == [gone]
    ));
    assert!(matches!(
        &plan.skipped[1].problem,
        ProfileError::Card {
            source: CardError::FolderNotFound(name),
            ..
        } if name == "BASLUS-99999"
    ));
}

#[test]
fn a_card_inside_the_backup_folder_is_refused() {
    let mut world = World::new();
    let card = card(&world, "basic", "Mcd001.ps2");
    let inside = world.root().join("backups").join("Mcd001.ps2");
    fs::create_dir_all(inside.parent().unwrap()).unwrap();
    fs::copy(&card, &inside).unwrap();
    let game = add_card_profile(&mut world, "Card Game", &inside, SAVE);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    assert!(matches!(
        plan.skipped[0].problem,
        ProfileError::InsideBackupFolder { .. }
    ));
}
