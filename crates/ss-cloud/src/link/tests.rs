use super::*;

struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
    save: PathBuf,
    profiles: ProfileSet,
}

fn profile(name: &str, folder: &str, paths: Vec<PathBuf>) -> Profile {
    Profile {
        id: ProfileId::from_name(name, 0),
        name: name.to_owned(),
        kind: ProfileKind::Saves(SaveProfile {
            backup_folder: FolderName::from_stored(folder).unwrap(),
            source: SaveSource::Files { paths },
            overrides: Overrides::default(),
            auto_backup: None,
        }),
        extra: serde_json::Map::new(),
    }
}

/// A backup folder with a downloaded `Cloud Game` folder, a save folder
/// outside it, and one profile `Local` with an empty backup folder.
fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("backups");
    let save = dir.path().join("saves").join("game");
    fs::create_dir_all(root.join("Cloud Game")).unwrap();
    fs::write(
        root.join("Cloud Game")
            .join("Backup_Cloud Game_20261201_100000.zip"),
        b"zip",
    )
    .unwrap();
    fs::create_dir_all(&save).unwrap();
    let profiles = ProfileSet {
        profiles: vec![profile("Local", "Local", vec![save.clone()])],
        ..ProfileSet::default()
    };
    World {
        _dir: dir,
        root,
        save,
        profiles,
    }
}

fn request(target: LinkTarget, save_paths: Option<Vec<PathBuf>>) -> LinkRequest {
    LinkRequest {
        folder: FolderName::from_stored("Cloud Game").unwrap(),
        target,
        save_paths,
    }
}

#[test]
fn an_existing_profile_takes_the_folder_and_keeps_its_paths() {
    let w = world();
    let id = w.profiles.profiles[0].id;
    let updated = link_profile(
        &w.profiles,
        &w.root,
        &request(LinkTarget::Existing(id), None),
    )
    .unwrap();
    let saves = updated.profiles[0].as_saves().unwrap();
    assert_eq!(saves.backup_folder.as_str(), "Cloud Game");
    assert_eq!(saves.source.paths(), [&w.save]);
    assert_eq!(
        w.profiles.profiles[0]
            .as_saves()
            .unwrap()
            .backup_folder
            .as_str(),
        "Local"
    );
}

#[test]
fn a_new_profile_needs_a_name_and_a_valid_path() {
    let w = world();
    let new = |name: &str| LinkTarget::New {
        name: name.to_owned(),
    };
    let updated = link_profile(
        &w.profiles,
        &w.root,
        &request(new(" Cloud Game "), Some(vec![w.save.clone()])),
    )
    .unwrap();
    assert_eq!(updated.profiles[1].name, "Cloud Game");

    assert_eq!(
        link_profile(
            &w.profiles,
            &w.root,
            &request(new("  "), Some(vec![w.save.clone()]))
        ),
        Err(LinkError::EmptyName)
    );
    assert_eq!(
        link_profile(
            &w.profiles,
            &w.root,
            &request(new("local"), Some(vec![w.save.clone()]))
        ),
        Err(LinkError::NameTaken("local".into()))
    );
    assert_eq!(
        link_profile(&w.profiles, &w.root, &request(new("X"), None)),
        Err(LinkError::NoSavePath)
    );
    // A save path inside the backup folder, the backup folder itself, or a
    // folder that contains it.
    for bad in [
        w.root.join("Cloud Game"),
        w.root.clone(),
        w.root.parent().unwrap().to_path_buf(),
    ] {
        assert!(matches!(
            link_profile(&w.profiles, &w.root, &request(new("X"), Some(vec![bad]))),
            Err(LinkError::InvalidSavePath(_))
        ));
    }
}

#[test]
fn refusals_like_3x() {
    let mut w = world();
    // The folder has no backup.
    fs::create_dir_all(w.root.join("Empty")).unwrap();
    let id = w.profiles.profiles[0].id;
    let mut empty = request(LinkTarget::Existing(id), None);
    empty.folder = FolderName::from_stored("Empty").unwrap();
    assert_eq!(
        link_profile(&w.profiles, &w.root, &empty),
        Err(LinkError::NoBackups)
    );

    // The old folder of the profile already has backups.
    fs::create_dir_all(w.root.join("Local")).unwrap();
    fs::write(w.root.join("Local").join("x.zip"), b"").unwrap();
    assert_eq!(
        link_profile(
            &w.profiles,
            &w.root,
            &request(LinkTarget::Existing(id), None)
        ),
        Err(LinkError::OldFolderHasBackups {
            profile: "Local".into(),
            folder: "Local".into()
        })
    );

    // Another profile already uses the folder (case does not matter).
    w.profiles
        .profiles
        .push(profile("Other", "cloud game", vec![w.save.clone()]));
    fs::remove_file(w.root.join("Local").join("x.zip")).unwrap();
    assert_eq!(
        link_profile(
            &w.profiles,
            &w.root,
            &request(LinkTarget::Existing(id), None)
        ),
        Err(LinkError::FolderInUse("Other".into()))
    );
}

#[test]
fn differs_from_3x_the_number_of_paths_decides() {
    let w = world();
    let p = &w.profiles.profiles[0];
    let one = parse_manifest(r#"{"schema": 1, "paths": ["a"], "multiple_paths": true}"#).unwrap();
    assert!(profile_matches_manifest(p, Some(&one)));
}

#[test]
fn manifest_shape() {
    let w = world();
    let p = &w.profiles.profiles[0];
    assert!(profile_matches_manifest(p, None));
    let mut manifest = parse_manifest(r#"{"schema": 1, "paths": ["a"]}"#).unwrap();
    assert!(profile_matches_manifest(p, Some(&manifest)));
    manifest.paths.push("b".into());
    assert!(!profile_matches_manifest(p, Some(&manifest)));
    assert!(profile_has_local_save_paths(p, &w.root));
}
