//! Restore of a zip that belongs to no profile, from its manifest.

mod common;

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use common::{World, tree};
use serde_json::json;
use ss_archive::NoObserver;
use ss_engine::{
    BackupOptions, LooseArchiveError, ProfileError, Trigger, plan_backup, plan_loose_restore,
    run_backup, run_restore,
};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// A zip with `savestate/manifest.json` = `manifest` (when given) and one
/// file per `(name, text)`.
fn zip_with(path: &Path, manifest: Option<&serde_json::Value>, files: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(path).expect("test zip"));
    let options = SimpleFileOptions::default();
    for (name, text) in files {
        zip.start_file(*name, options).expect("test zip");
        zip.write_all(text.as_bytes()).expect("test zip");
    }
    if let Some(manifest) = manifest {
        zip.start_file("savestate/manifest.json", options)
            .expect("test zip");
        zip.write_all(manifest.to_string().as_bytes())
            .expect("test zip");
    }
    zip.finish().expect("test zip");
}

fn other_platform() -> &'static str {
    if cfg!(windows) { "Linux" } else { "Windows" }
}

fn this_platform() -> &'static str {
    ss_archive::current_platform()
}

#[test]
fn a_loose_zip_goes_back_to_the_paths_in_its_manifest() {
    let mut world = World::new();
    world.save("Game/slot1.sav", "level 3");
    let folder = world.root().join("saves").join("Game");
    let game = world.add_profile("Game", vec![folder.clone()]);
    let plan = plan_backup(&world.ctx, &[game], Trigger::Cli, BackupOptions::default()).unwrap();
    let archive = run_backup(&world.ctx, &plan, &mut NoObserver)
        .remove(0)
        .result
        .unwrap()
        .written
        .path;
    let saved = tree(&folder);
    // The profile is gone (a new PC, a deleted profile): only the zip is left.
    world.ctx.profiles.profiles.clear();
    world.save("Game/slot1.sav", "level 1");

    let restore = plan_loose_restore(&world.ctx, &archive).unwrap();
    assert_eq!(restore.profile_id, None);
    assert_eq!(restore.profile_name, "Game");
    assert_eq!(
        restore
            .plan
            .destinations()
            .into_iter()
            .map(|d| d.path)
            .collect::<Vec<_>>(),
        std::slice::from_ref(&folder)
    );
    run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(tree(&folder), saved);
}

#[test]
fn a_3x_manifest_is_enough() {
    // 3.x writes `profile_name`, `created_at`, `paths`, `platform`; the
    // folder is stored under its own name.
    let world = World::new();
    let folder = world.root().join("saves").join("Old Game");
    fs::create_dir_all(&folder).unwrap();
    let archive = world.root().join("Backup_Old Game_20250101_100000.zip");
    let manifest = json!({
        "profile_name": "Old Game",
        "created_at": "2025-01-01T10:00:00",
        "paths": [folder],
        "multiple_paths": false,
        "platform": this_platform(),
    });
    zip_with(
        &archive,
        Some(&manifest),
        &[("Old Game/save.dat", "from 3.x")],
    );

    let restore = plan_loose_restore(&world.ctx, &archive).unwrap();
    assert_eq!(restore.profile_name, "Old Game");
    run_restore(restore, &mut NoObserver).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join("save.dat")).unwrap(),
        "from 3.x"
    );
}

fn refused(world: &World, manifest: Option<&serde_json::Value>) -> ProfileError {
    let archive = world.root().join("loose.zip");
    zip_with(&archive, manifest, &[("Game/save.dat", "x")]);
    plan_loose_restore(&world.ctx, &archive).expect_err("refused")
}

#[test]
fn a_zip_without_manifest_or_paths_needs_a_profile() {
    let world = World::new();
    assert!(matches!(
        refused(&world, None),
        ProfileError::LooseArchive(LooseArchiveError::NoManifest)
    ));
    let no_paths =
        json!({ "profile_name": "Game", "created_at": "x", "platform": this_platform() });
    assert!(matches!(
        refused(&world, Some(&no_paths)),
        ProfileError::LooseArchive(LooseArchiveError::NoPaths)
    ));
}

#[test]
fn differs_from_3x_a_zip_from_another_system_is_refused() {
    // 3.x restored the Linux paths of the manifest on Windows as they were:
    // `/home/me/Game` is not a full path there, so the files went below the
    // current folder. 4.0 refuses before writing anything.
    let world = World::new();
    let manifest = json!({
        "profile_name": "Game",
        "paths": ["/home/me/.local/share/Game"],
        "platform": other_platform(),
    });
    assert!(matches!(
        refused(&world, Some(&manifest)),
        ProfileError::LooseArchive(LooseArchiveError::OtherSystem(_))
    ));
    // No `platform`, and a path that is not full here: refused as well.
    let relative = json!({ "profile_name": "Game", "paths": ["Game"] });
    assert!(matches!(
        refused(&world, Some(&relative)),
        ProfileError::LooseArchive(LooseArchiveError::OtherSystem(_))
    ));
}

#[test]
fn differs_from_3x_an_emulator_backup_needs_its_profile() {
    // 3.x restored any zip with the generic code; an emulator backup holds
    // one save of a memory card, disk or backup RAM, and only its profile
    // knows which file it goes into.
    let world = World::new();
    let card: PathBuf = world.root().join("saves").join("Mcd001.ps2");
    let manifest = json!({
        "profile_name": "PCSX2 - Game",
        "paths": [card],
        "platform": this_platform(),
        "handler": "pcsx2",
    });
    assert!(matches!(
        refused(&world, Some(&manifest)),
        ProfileError::LooseArchive(LooseArchiveError::EmulatorBackup(handler)) if handler == "pcsx2"
    ));
}

#[test]
fn a_destination_in_the_backup_folder_is_refused() {
    let world = World::new();
    let inside = world.root().join("backups").join("Game");
    let manifest = json!({
        "profile_name": "Game",
        "paths": [inside],
        "platform": this_platform(),
    });
    assert!(matches!(
        refused(&world, Some(&manifest)),
        ProfileError::InsideBackupFolder { .. }
    ));
}
