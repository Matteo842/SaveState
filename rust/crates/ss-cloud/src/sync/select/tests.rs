use std::path::PathBuf;

use ss_model::{Overrides, Profile, ProfileId, ProfileKind, SaveProfile, SaveSource};

use super::*;

fn profile(name: &str, folder: &str) -> Profile {
    Profile {
        id: ProfileId::from_name(name, 0),
        name: name.to_owned(),
        kind: ProfileKind::Saves(SaveProfile {
            backup_folder: FolderName::from_stored(folder).unwrap(),
            source: SaveSource::Files {
                paths: vec![PathBuf::from("saves")],
            },
            overrides: Overrides::default(),
            auto_backup: None,
        }),
        extra: serde_json::Map::new(),
    }
}

fn remote(name: &str) -> RemoteFolder {
    RemoteFolder {
        name: name.to_owned(),
        files: Vec::new(),
    }
}

fn names(folders: &[(FolderName, String)]) -> Vec<&str> {
    folders.iter().map(|(_, name)| name.as_str()).collect()
}

fn two_profiles() -> ProfileSet {
    ProfileSet {
        profiles: vec![profile("In Cloud", "In Cloud"), profile("Local", "Local")],
        ..ProfileSet::default()
    }
}

#[test]
fn sync_all_takes_every_profile() {
    let folders = sync_folders(&two_profiles(), &[remote("In Cloud")], SyncSelection::All);
    assert_eq!(names(&folders), ["In Cloud", "Local"]);
}

#[test]
fn a_folder_shared_by_two_profiles_is_synced_once() {
    let profiles = ProfileSet {
        profiles: vec![profile("A", "Same"), profile("B", "Same")],
        ..ProfileSet::default()
    };
    let folders = sync_folders(&profiles, &[], SyncSelection::All);
    assert_eq!(names(&folders), ["A"]);
}

/// 3.x had the same code in both branches of the "Sync all profiles" `if`
/// (bug 22, `cloud_panel.py:4746-4749`): unticked still synced every
/// profile. Matteo's choice (option a): unticked = only the profiles that
/// already have a folder in the cloud.
#[test]
fn differs_from_3x_sync_all_unticked_keeps_to_profiles_in_the_cloud() {
    let folders = sync_folders(
        &two_profiles(),
        &[remote("In Cloud")],
        SyncSelection::from_setting(false),
    );
    assert_eq!(names(&folders), ["In Cloud"]);
    let none = sync_folders(&two_profiles(), &[], SyncSelection::from_setting(false));
    assert_eq!(none.len(), 0);
}
