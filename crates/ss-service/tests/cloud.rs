//! The cloud commands on a temporary sandbox and a local `WebDAV` server.
//! Passwords go to an in-memory store: the system keychain is never used.

mod cloud_fixture;

use std::fs;

use cloud_fixture::{Fixture, alpha_id, fake_google, zips};
use serde_json::json;
use ss_cloud::{ProviderKind, Secret, SecretKey, SecretStore};
use ss_cloud_testkit::WebDavServer;
use ss_service::{BackupChoices, CloudDirection, CloudLinkTarget, NoEvents, ServiceError};

#[test]
fn upload_list_download_delete_through_webdav() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let fixture = Fixture::new(&json!({
        "active_provider": "webdav",
        "webdav_url": server.url(),
        "max_cloud_backups_enabled": true,
        "max_cloud_backups_count": 1
    }));
    let service = fixture.open();
    let alpha = alpha_id(&service);
    for _ in 0..2 {
        service
            .backup(
                std::slice::from_ref(&alpha),
                false,
                BackupChoices::default(),
                &NoEvents,
            )
            .expect("backup");
        // Backup names carry the time to the second.
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    let local = zips(&fixture.backups().join("Alpha"));
    assert_eq!(local.len(), 2);

    let report = service
        .cloud_sync(CloudDirection::Upload, None, &NoEvents)
        .expect("upload");
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    // Only one kept in the cloud: the newest (the older is not even sent).
    let in_cloud = zips(&remote.path().join("SaveState_Backups/Alpha"));
    assert_eq!(in_cloud, [local[1].clone()]);

    let folders = service.cloud_folders().expect("list");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "Alpha");
    assert_eq!(folders[0].profile.as_deref(), Some("Alpha"));
    assert_eq!(folders[0].backups, 1);

    fs::remove_dir_all(fixture.backups().join("Alpha")).expect("remove");
    let report = service
        .cloud_sync(CloudDirection::Download, None, &NoEvents)
        .expect("download");
    assert_eq!(report.downloaded.len(), 1);
    assert_eq!(zips(&fixture.backups().join("Alpha")), [local[1].clone()]);

    service.cloud_delete_folder("Alpha").expect("delete");
    assert_eq!(
        service.cloud_folders().expect("list"),
        [] as [ss_service::CloudFolderRow; 0]
    );
}

#[test]
fn clear_passwords_move_to_the_secret_store() {
    let fixture = Fixture::new(&json!({
        "active_provider": "webdav",
        "webdav_url": "https://nas.example/dav",
        "webdav_username": "bob",
        "webdav_password": "hunter2"
    }));
    let service = fixture.open();
    let status = service.cloud_status().expect("status");
    assert_eq!(status.migrated_passwords, ["webdav_password"]);
    assert!(status.passwords.contains(&("webdav".to_owned(), true)));
    let text = fs::read_to_string(fixture.config().join("cloud_settings.json")).expect("read");
    assert!(!text.contains("hunter2"));
    let key = SecretKey::webdav("bob", "https://nas.example/dav");
    assert_eq!(
        fixture
            .secrets
            .get(&key)
            .expect("get")
            .expect("stored")
            .expose(),
        "hunter2"
    );
    // The view never carries a password.
    assert!(!format!("{status:?}").contains("hunter2"));
}

#[test]
fn settings_and_password_are_saved_apart() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    service
        .update_cloud_settings(|s| {
            s.active_provider = "ftp".into();
            s.ftp.host = "nas".into();
            s.ftp.username = "bob".into();
        })
        .expect("update");
    service
        .set_cloud_password(ProviderKind::Ftp, Some(&Secret::new("pw")))
        .expect("password");
    let status = service.cloud_status().expect("status");
    assert!(status.configured);
    assert!(status.passwords.contains(&("ftp".to_owned(), true)));
    let text = fs::read_to_string(fixture.config().join("cloud_settings.json")).expect("read");
    assert!(text.contains("\"ftp_host\": \"nas\""));
    assert!(!text.contains("pw\""));
    let mirror = fixture.backups().join(".savestate/cloud_settings.json");
    assert_eq!(fs::read_to_string(mirror).expect("mirror"), text);
}

#[test]
fn differs_from_3x_online_sync_needs_settings_not_a_connection() {
    // 3.x allowed "Sync backups online" only with an open connection and
    // the internet reachable: never offline, never with only a home NAS.
    let state = |cloud: &serde_json::Value| {
        let view = Fixture::new(cloud).open().online_sync().expect("view");
        (view.available, view.code)
    };
    assert!(!state(&json!({})).0);
    let empty = json!({"active_provider": "webdav"});
    assert_eq!(state(&empty), (false, Some("cloudNotConfigured")));
    let unknown = json!({"active_provider": "floppy"});
    assert_eq!(state(&unknown), (false, Some("cloudNotConfigured")));
    // Nothing listens there: the upload itself tries again later.
    let nas = json!({"active_provider": "webdav", "webdav_url": "http://127.0.0.1:9/dav"});
    assert_eq!(state(&nas), (true, None));
    let no_password = json!({"active_provider": "ftp", "ftp_host": "nas", "ftp_username": "bob"});
    assert_eq!(state(&no_password), (false, Some("cloudMissingPassword")));

    // A 3.x password still in clear counts, and the file is not changed.
    let old = json!({
        "active_provider": "ftp", "ftp_host": "nas", "ftp_username": "bob", "ftp_password": "pw"
    });
    let fixture = Fixture::new(&old);
    assert!(fixture.open().online_sync().expect("view").available);
    let file = fixture.config().join("cloud_settings.json");
    assert_eq!(fs::read_to_string(file).expect("read"), old.to_string());
}

#[test]
fn a_git_repository_outside_the_sandbox_is_refused() {
    let outside = tempfile::tempdir().expect("temp dir");
    let fixture = Fixture::new(&json!({
        "active_provider": "git",
        "git_repo_path": outside.path().join("repo")
    }));
    let service = fixture.open();
    let error = service.cloud_folders().unwrap_err();
    assert!(
        matches!(error, ServiceError::OutsideSandbox { .. }),
        "{error}"
    );
    assert!(!outside.path().join("repo").exists());
}

#[test]
fn a_downloaded_folder_becomes_a_new_profile() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let fixture = Fixture::new(&json!({
        "active_provider": "webdav",
        "webdav_url": server.url()
    }));
    let service = fixture.open();
    let alpha = alpha_id(&service);
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    // The backup of another computer: same zip, folder Delta.
    let zip = zips(&fixture.backups().join("Alpha")).remove(0);
    let delta = remote.path().join("SaveState_Backups/Delta");
    fs::create_dir_all(&delta).expect("mkdir");
    fs::copy(fixture.backups().join("Alpha").join(&zip), delta.join(&zip)).expect("copy");

    let report = service
        .cloud_sync(
            CloudDirection::Download,
            Some(&["Delta".to_owned()]),
            &NoEvents,
        )
        .expect("download");
    assert_eq!(report.downloaded, [format!("Delta/{zip}")]);

    let saves = fixture.root.join("saves/delta");
    fs::create_dir_all(&saves).expect("mkdir");
    let id = service
        .cloud_link(
            "Delta",
            &CloudLinkTarget::New("Delta".into()),
            Some(vec![saves]),
        )
        .expect("link");
    let row = service
        .profiles()
        .into_iter()
        .find(|row| row.name == "Delta")
        .expect("Delta profile");
    assert_eq!(row.id, id);
    // Alpha's folder is taken.
    let error = service
        .cloud_link("Alpha", &CloudLinkTarget::New("Other".into()), None)
        .unwrap_err();
    assert!(matches!(error, ServiceError::CloudLink(_)), "{error}");
}

/// A 3.x configuration with Google Drive active: 4.0 never reads the 3.x
/// token, so it reports "sign in first"; after the sign-in, Drive works
/// like the other providers.
#[test]
fn google_drive_asks_for_a_sign_in_once_then_syncs() {
    use ss_cloud_testkit::gdrive::{CLIENT_ID, FakeDrive};
    let drive = FakeDrive::start();
    let fixture = Fixture::new(&json!({"active_provider": "google_drive"}));
    // A 3.x token file next to the configuration is ignored.
    fs::write(
        fixture.config().join("google_drive_token.pickle"),
        b"\x80\x04not for 4.0",
    )
    .expect("pickle");
    let service = fixture.open().with_google_setup(fake_google(&drive));

    let status = service.cloud_status().expect("status");
    assert!(status.google_drive_available);
    assert!(!status.google_drive_signed_in);
    assert!(!status.configured);
    let error = service.cloud_folders().unwrap_err();
    assert_eq!(error.code(), "cloudLoginNeeded");

    let status = service
        .cloud_google_login(
            &mut |url, paste| {
                let back = drive.authorize(url).expect("consent");
                paste.submit(&back).expect("paste");
            },
            std::time::Duration::from_secs(10),
        )
        .expect("login");
    assert!(status.google_drive_signed_in);
    assert!(status.configured);
    assert_eq!(status.active_provider, "google_drive");
    // The token is in the secret store, not in any file.
    let key = SecretKey::google_drive(CLIENT_ID);
    let token = fixture.secrets.get(&key).expect("get").expect("stored");
    for file in ["cloud_settings.json", "settings.json"] {
        let text = fs::read_to_string(fixture.config().join(file)).expect("read");
        assert!(!text.contains(token.expose()));
    }

    let alpha = alpha_id(&service);
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    let local = zips(&fixture.backups().join("Alpha"));
    let report = service
        .cloud_sync(CloudDirection::Upload, None, &NoEvents)
        .expect("upload");
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(
        drive
            .tree()
            .contains_key(&format!("SaveState Backups/Alpha/{}", local[0]))
    );
    let folders = service.cloud_folders().expect("list");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].profile.as_deref(), Some("Alpha"));

    fs::remove_dir_all(fixture.backups().join("Alpha")).expect("remove");
    let report = service
        .cloud_sync(CloudDirection::Download, None, &NoEvents)
        .expect("download");
    assert_eq!(report.downloaded.len(), 1);
    assert_eq!(zips(&fixture.backups().join("Alpha")), local);

    assert!(service.cloud_google_logout().expect("logout"));
    assert!(!service.cloud_google_logout().expect("logout"));
    assert!(
        !service
            .cloud_status()
            .expect("status")
            .google_drive_signed_in
    );
}

#[test]
fn a_build_without_google_client_says_so() {
    let fixture = Fixture::new(&json!({"active_provider": "google_drive"}));
    let service = fixture
        .open()
        .with_google_setup(ss_cloud::google::GoogleSetup {
            client: None,
            ..ss_cloud::google::GoogleSetup::default()
        });
    let status = service.cloud_status().expect("status");
    assert!(!status.google_drive_available);
    assert_eq!(
        service.cloud_folders().unwrap_err().code(),
        "cloudNoGoogleClient"
    );
}
