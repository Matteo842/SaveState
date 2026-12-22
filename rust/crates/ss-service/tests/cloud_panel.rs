//! What the Cloud panel and its dialogs ask of the service: the forms with
//! their test, the local side of the table, several deletions in one job,
//! and the profiles of downloaded folders. Local servers only; passwords
//! stay in memory.

mod cloud_fixture;

use std::fs;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cloud_fixture::{Fixture, alpha_id, back_up_alpha, fake_google, zips};
use serde_json::json;
use ss_cloud::{ProviderKind, SecretKey, SecretStore};
use ss_cloud_testkit::gdrive::FakeDrive;
use ss_cloud_testkit::{FtpServer, FtpSetup as FtpServerSetup, WebDavServer};
use ss_service::{
    CloudDirection, CloudLinkTarget, EventSink, LoginPages, NoEvents, ProviderSetup, ServiceEvent,
};

/// A form as the page sends it.
fn form(value: &serde_json::Value) -> ProviderSetup {
    serde_json::from_value(value.clone()).expect("form")
}

fn webdav(url: &str, username: &str, password: &str) -> ProviderSetup {
    form(&json!({
        "kind": "webdav", "url": url, "username": username, "password": password,
        "verifySsl": true, "useDigest": false, "autoConnect": false
    }))
}

fn ftp(port: u16, username: &str, password: &str, tls: bool, verify: bool) -> ProviderSetup {
    form(&json!({
        "kind": "ftp", "host": "127.0.0.1", "port": port, "username": username,
        "password": password, "basePath": "/", "useTls": tls, "verifySsl": verify,
        "passiveMode": true, "autoConnect": false
    }))
}

#[derive(Default)]
struct Recorded(Mutex<Vec<ServiceEvent>>);

impl EventSink for Recorded {
    fn emit(&self, event: ServiceEvent) {
        self.0.lock().expect("events").push(event);
    }
}

#[test]
fn a_test_saves_nothing_and_a_save_keeps_the_password_out_of_the_file() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::with_login(remote.path(), "bob", "right-password");
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let file = fixture.config().join("cloud_settings.json");
    let before = fs::read_to_string(&file).expect("read");

    let wrong = webdav(server.url(), "bob", "wrong-password");
    assert_eq!(service.cloud_test(&wrong).unwrap_err().code(), "cloudAuth");
    let right = webdav(server.url(), "bob", "right-password");
    service.cloud_test(&right).expect("connects");
    assert_eq!(fs::read_to_string(&file).expect("read"), before);
    let key = SecretKey::webdav("bob", server.url());
    assert!(fixture.secrets.get(&key).expect("get").is_none());

    service.cloud_save_setup(&right).expect("save");
    let stored = fixture.secrets.get(&key).expect("get").expect("stored");
    assert_eq!(stored.expose(), "right-password");
    assert!(
        !fs::read_to_string(&file)
            .expect("read")
            .contains("right-password")
    );
    let view = service.cloud_setup().expect("view");
    assert!(view.webdav.password_saved);
    assert_eq!(view.configured, ["webdav"]);
    let json = serde_json::to_string(&view).expect("json");
    assert!(!json.contains("right-password") && !json.contains("\"password\""));
    assert!(!format!("{right:?}").contains("right-password"));

    // An empty field keeps the saved one, for the test too.
    let empty = webdav(server.url(), "bob", "");
    service.cloud_test(&empty).expect("saved password");
    service.cloud_save_setup(&empty).expect("save");
    assert!(service.cloud_setup().expect("view").webdav.password_saved);
}

#[test]
fn differs_from_3x_a_saved_password_is_not_sent_to_another_server() {
    // 3.x kept one password for each provider: after changing the address
    // in the dialog, "Test Connection" sent it to the new server.
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::with_login(remote.path(), "bob", "pw-1");
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    service
        .cloud_save_setup(&webdav(server.url(), "bob", "pw-1"))
        .expect("save");
    let other = webdav("https://other.example/dav", "bob", "");
    for result in [service.cloud_test(&other), service.cloud_save_setup(&other)] {
        assert_eq!(result.unwrap_err().code(), "cloudMissingPassword");
    }
    let view = service.cloud_setup().expect("view");
    assert_eq!(view.webdav.url, server.url(), "nothing was saved");

    // With its password the new server is saved and the old one forgotten.
    let typed = webdav("https://other.example/dav", "bob", "pw-2");
    service.cloud_save_setup(&typed).expect("save");
    let old = SecretKey::webdav("bob", server.url());
    assert!(fixture.secrets.get(&old).expect("get").is_none());
}

#[test]
fn a_form_without_an_address_is_refused() {
    let service = Fixture::new(&json!({})).open();
    for empty in [
        webdav("  ", "", ""),
        form(&json!({
            "kind": "smb", "path": "", "useCredentials": false, "username": "", "autoConnect": false
        })),
        form(&json!({
            "kind": "git", "repoPath": "", "remoteUrl": "", "branch": "", "autoPush": true,
            "autoPull": true, "autoConnect": false
        })),
    ] {
        let error = service.cloud_save_setup(&empty).unwrap_err();
        assert_eq!(error.code(), "cloudNotConfigured");
    }
}

#[test]
fn an_address_with_credentials_is_hidden_and_kept() {
    let fixture = Fixture::new(&json!({
        "git_repo_path": "C:/repo", "git_remote_url": "https://bob:tok@git.example/r.git"
    }));
    let service = fixture.open();
    let mut git = service.cloud_setup().expect("view").git;
    assert_eq!(git.remote_url, "https://***@git.example/r.git");
    git.auto_push = false;
    service
        .cloud_save_setup(&ProviderSetup::Git(git))
        .expect("save");
    let text = fs::read_to_string(fixture.config().join("cloud_settings.json")).expect("read");
    assert!(text.contains("https://bob:tok@git.example/r.git"));
    assert!(text.contains("\"git_auto_push\": false"));
}

#[test]
fn the_ftp_certificate_is_checked_for_new_setups_only() {
    let verify = |cloud: &serde_json::Value| {
        Fixture::new(cloud)
            .open()
            .cloud_setup()
            .expect("view")
            .ftp
            .verify_ssl
    };
    // A 3.x file that uses FTP goes on as before.
    assert!(!verify(&json!({"ftp_host": "nas"})));
    // FTP never set up, in a 3.x file or without one.
    assert!(verify(&json!({"active_provider": "webdav"})));
    assert!(verify(&json!({"ftp_host": "nas", "ftp_verify_ssl": true})));
}

#[test]
fn ftp_says_what_is_wrong() {
    let remote = tempfile::tempdir().expect("temp dir");
    let login = Some(("bob".to_owned(), "pw".to_owned()));
    let server = FtpServer::start(remote.path(), &FtpServerSetup { login, tls: true });
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let code = |setup: &ProviderSetup| service.cloud_test(setup).unwrap_err().code();
    let port = server.port();
    assert_eq!(code(&ftp(port, "bob", "no", true, false)), "cloudAuth");
    assert_eq!(
        code(&ftp(port, "bob", "pw", true, true)),
        "cloudCertificate"
    );
    assert_eq!(
        code(&ftp(port, "bob", "", true, false)),
        "cloudMissingPassword"
    );
    service
        .cloud_test(&ftp(port, "bob", "pw", true, false))
        .expect("connects");
    // Nothing listens on this port.
    let free = TcpListener::bind("127.0.0.1:0").expect("bind");
    let closed = free.local_addr().expect("address").port();
    drop(free);
    assert_eq!(code(&ftp(closed, "", "", false, true)), "cloudConnect");
}

#[test]
fn differs_from_3x_a_test_does_not_wait_a_minute_for_a_silent_server() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    // Takes the connection and never says a word: the FTP client itself
    // waits 60 seconds for the greeting.
    let silent = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = silent.local_addr().expect("address").port();
    let start = Instant::now();
    let error = service
        .cloud_test_within(
            &ftp(port, "bob", "pw", false, true),
            Duration::from_millis(300),
        )
        .unwrap_err();
    assert_eq!(error.code(), "cloudConnect");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_network_folder_forgets_its_password_with_the_box() {
    let fixture = Fixture::new(&json!({}));
    let share = fixture.root.join("nas");
    fs::create_dir_all(&share).expect("mkdir");
    let service = fixture.open();
    let smb = |credentials: bool, password: &str| {
        form(&json!({
            "kind": "smb", "path": share, "useCredentials": credentials, "username": "bob",
            "password": password, "autoConnect": true
        }))
    };
    service.cloud_save_setup(&smb(true, "pw")).expect("save");
    assert!(service.cloud_setup().expect("view").smb.password_saved);
    service.cloud_save_setup(&smb(false, "")).expect("save");
    let view = service.cloud_setup().expect("view");
    assert!(!view.smb.password_saved);
    assert!(!view.connect_at_start, "Google Drive is still active");
    service
        .cloud_set_provider(ProviderKind::Smb)
        .expect("provider");
    assert!(service.cloud_setup().expect("view").connect_at_start);
    service.cloud_test(&smb(false, "")).expect("connects");

    // Outside the sandbox nothing is even created.
    let outside = tempfile::tempdir().expect("temp dir");
    let form = form(&json!({
        "kind": "smb", "path": outside.path(), "useCredentials": false, "username": "",
        "autoConnect": false
    }));
    assert_eq!(
        service.cloud_test(&form).unwrap_err().code(),
        "outsideSandbox"
    );
}

#[test]
fn sync_settings_are_saved_whole_and_checked() {
    let fixture = Fixture::new(&json!({"sync_all_profiles": true, "my_key": 1}));
    let service = fixture.open();
    let mut sync = service.cloud_setup().expect("view").sync;
    assert!(service.cloud_notifications());
    sync.auto_sync_enabled = true;
    sync.auto_sync_interval_hours = 6.0;
    sync.sync_all_profiles = false;
    sync.max_cloud_storage_enabled = true;
    sync.max_cloud_storage_gb = 3.0;
    sync.show_sync_notifications = false;
    service.cloud_save_sync(&sync).expect("save");
    assert_eq!(service.cloud_setup().expect("view").sync, sync);
    assert!(!service.cloud_notifications());
    // The periodic sync keeps SaveState in the tray at once.
    assert!(service.background().keeps_running());
    let text = fs::read_to_string(fixture.config().join("cloud_settings.json")).expect("read");
    assert!(text.contains("\"auto_sync_interval_hours\": 6"));
    assert!(text.contains("\"my_key\": 1"));
    sync.auto_sync_interval_hours = 0.0;
    assert_eq!(
        service.cloud_save_sync(&sync).unwrap_err().code(),
        "invalidValue"
    );
}

#[test]
fn the_table_has_every_folder_and_every_profile() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let zip = back_up_alpha(&service, &fixture);
    service
        .set_favorite(&alpha_id(&service), true)
        .expect("favorite");
    // From another computer: no profile here.
    let other = fixture.backups().join("Other Game");
    fs::create_dir_all(&other).expect("mkdir");
    fs::copy(fixture.backups().join("Alpha").join(&zip), other.join(&zip)).expect("copy");
    fs::write(other.join("readme.txt"), "x").expect("write");
    fs::create_dir_all(fixture.backups().join("Empty")).expect("mkdir");

    let view = service.cloud_local();
    let rows: Vec<_> = view
        .folders
        .iter()
        .map(|row| (row.folder.as_str(), row.backups, row.needs_setup))
        .collect();
    assert_eq!(
        rows,
        [
            ("Alpha", 1, false),
            ("Empty", 0, false),
            ("Other Game", 1, true)
        ]
    );
    assert_eq!(view.profiles.len(), 1);
    assert_eq!(view.profiles[0].name, "Alpha");
    assert_eq!(view.profiles[0].folders, ["Alpha"]);
    assert!(view.profiles[0].favorite);

    // The saves are gone from this computer: the folder needs a path again.
    fs::remove_dir_all(fixture.root.join("saves/alpha")).expect("remove");
    assert!(service.cloud_local().folders[0].needs_setup);
}

#[test]
fn several_folders_are_deleted_in_one_job() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let root = remote.path().join("SaveState_Backups");
    for name in ["One", "Two", "Three"] {
        fs::create_dir_all(root.join(name)).expect("mkdir");
        fs::write(root.join(name).join("Backup_x.zip"), "zip").expect("write");
    }
    let fixture = Fixture::new(&json!({"active_provider": "webdav", "webdav_url": server.url()}));
    let service = fixture.open();
    let sink = Recorded::default();
    let folders = ["One", "Missing", "Two"].map(str::to_owned);
    let view = service
        .cloud_delete_folders(&folders, &sink)
        .expect("delete");
    assert_eq!(view.deleted, ["One", "Two"]);
    assert_eq!(view.failed.len(), 1);
    assert_eq!(view.failed[0].folder, "Missing");
    assert!(!view.cancelled);
    assert!(!root.join("One").exists() && root.join("Three").exists());
    let events = sink.0.into_inner().expect("events");
    assert!(matches!(
        events.first(),
        Some(ServiceEvent::JobStarted { .. })
    ));
    assert!(matches!(
        events.last(),
        Some(ServiceEvent::JobFinished { .. })
    ));

    let storage = service.cloud_storage().expect("storage");
    assert_eq!(storage.app_usage, 3);
}

/// Cancels as soon as the job has started.
struct CancelAtStart(Arc<ss_service::AppService>);

impl EventSink for CancelAtStart {
    fn emit(&self, event: ServiceEvent) {
        if matches!(event, ServiceEvent::JobStarted { .. }) {
            self.0.cancel();
        }
    }
}

#[test]
fn a_cancelled_deletion_and_upload_leave_the_rest() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let kept = remote.path().join("SaveState_Backups/Kept");
    fs::create_dir_all(&kept).expect("mkdir");
    let fixture = Fixture::new(&json!({"active_provider": "webdav", "webdav_url": server.url()}));
    let service = Arc::new(fixture.open());
    back_up_alpha(&service, &fixture);
    let sink = CancelAtStart(Arc::clone(&service));
    let view = service
        .cloud_delete_folders(&["Kept".to_owned()], &sink)
        .expect("delete");
    assert!(view.cancelled && view.deleted.is_empty() && kept.exists());
    let view = service
        .cloud_sync(CloudDirection::Upload, None, &sink)
        .expect("upload");
    assert!(view.cancelled && view.uploaded.is_empty());
    assert!(!service.is_busy());
}

#[test]
fn downloaded_folders_find_their_profile() {
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open();
    let zip = back_up_alpha(&service, &fixture);
    let copy_to = |folder: &str| {
        let to = fixture.backups().join(folder);
        fs::create_dir_all(&to).expect("mkdir");
        fs::copy(fixture.backups().join("Alpha").join(&zip), to.join(&zip)).expect("copy");
    };
    // Ready: nothing to do and nothing to tell.
    let view = service.cloud_auto_link(&["Alpha".to_owned()]);
    assert_eq!(view, ss_service::CloudAutoLinkView::default());

    // The backup says "Alpha", but Alpha has its own backups elsewhere.
    copy_to("Alpha from another PC");
    let folders = [
        "Alpha from another PC".to_owned(),
        "Nothing here".to_owned(),
    ];
    let view = service.cloud_auto_link(&folders);
    assert_eq!(view.linked, [""; 0]);
    assert_eq!(view.needs_setup, folders);
    let info = service.cloud_link_info(&folders[0]).expect("info");
    assert_eq!(info.suggested_name, "Alpha");
    assert_eq!(info.paths.len(), 1);
    assert!(!info.special);
    assert_eq!(info.preferred.as_deref(), Some(alpha_id(&service).as_str()));
    let error = service
        .cloud_link(
            &folders[0],
            &CloudLinkTarget::Existing(alpha_id(&service)),
            None,
        )
        .unwrap_err()
        .view();
    assert_eq!(error.code, "linkOldFolderHasBackups");
    assert_eq!(error.details, ["Alpha", "Alpha"]);

    // Without a profile of that name, the save path of the backup is used:
    // it exists on this computer and the system is the same.
    service
        .delete_profile(&alpha_id(&service))
        .expect("delete profile");
    let view = service.cloud_auto_link(&["Alpha from another PC".to_owned()]);
    assert_eq!(view.linked, ["Alpha"]);
    let rows = service.cloud_local();
    assert_eq!(rows.profiles[0].folders, ["Alpha from another PC"]);
}

#[test]
fn the_browser_pages_speak_the_language_of_the_user() {
    use std::io::{Read, Write};
    let drive = FakeDrive::start();
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open().with_google_setup(fake_google(&drive));
    let mut pages = LoginPages::default();
    pages.successful.title = "Autorizzazione riuscita".to_owned();
    pages.successful.text = "Torna a <SaveState>".to_owned();
    let page = Arc::new(Mutex::new(String::new()));
    let seen = Arc::clone(&page);
    let mut browser = None;
    service
        .cloud_google_login_with(
            pages,
            &mut |url, _| {
                let back = drive.authorize(url).expect("consent");
                let seen = Arc::clone(&seen);
                browser = Some(std::thread::spawn(move || {
                    let rest = back.strip_prefix("http://").expect("loopback");
                    let (host, query) = rest.split_once('/').expect("path");
                    let mut stream = std::net::TcpStream::connect(host).expect("connect");
                    write!(stream, "GET /{query} HTTP/1.1\r\nHost: {host}\r\n\r\n").expect("send");
                    stream
                        .read_to_string(&mut seen.lock().expect("page"))
                        .expect("read");
                }));
            },
            Duration::from_secs(10),
        )
        .expect("login");
    browser.expect("browser").join().expect("browser");
    let page = page.lock().expect("page");
    assert!(page.contains("<h1>Autorizzazione riuscita</h1>"), "{page}");
    assert!(page.contains("Torna a &lt;SaveState&gt;"));
}

#[test]
fn a_refused_or_forgotten_sign_in_has_its_own_code() {
    let drive = FakeDrive::start();
    let fixture = Fixture::new(&json!({}));
    let service = fixture.open().with_google_setup(fake_google(&drive));
    let error = service
        .cloud_google_login(
            &mut |url, paste| paste.submit(&FakeDrive::deny(url)).expect("paste"),
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert_eq!(error.code(), "cloudLoginDenied");
    let error = service
        .cloud_google_login(&mut |_, _| {}, Duration::from_millis(100))
        .unwrap_err();
    assert_eq!(error.code(), "cloudLoginTimedOut");
    assert!(!service.is_busy());
}

#[test]
fn a_sandbox_can_have_a_google_of_its_own_on_this_computer_only() {
    let drive = FakeDrive::start();
    let fixture = Fixture::new(&json!({}));
    let write = |api: &str| {
        let file = json!({
            "client_id": ss_cloud_testkit::gdrive::CLIENT_ID,
            "client_secret": ss_cloud_testkit::gdrive::CLIENT_SECRET,
            "authorize": drive.authorize_url(), "token": drive.token_url(), "api": api
        });
        fs::write(fixture.root.join("google-test.json"), file.to_string()).expect("write");
    };
    write("https://www.googleapis.com");
    let mut address = String::new();
    // Not this file, then: the real one, or none in this build.
    let _ = fixture.open().cloud_google_login(
        &mut |url, _| url.clone_into(&mut address),
        Duration::from_millis(1),
    );
    assert!(!address.starts_with(drive.url()));
    write(drive.url());
    let view = fixture.open().cloud_setup().expect("view");
    assert!(view.google_available && !view.google_signed_in);
}

#[test]
fn a_second_profile_folder_does_not_hide_the_files_of_the_first() {
    // The upload of the menu names the folders of the selected profiles.
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let fixture = Fixture::new(&json!({"active_provider": "webdav", "webdav_url": server.url()}));
    let service = fixture.open();
    let zip = back_up_alpha(&service, &fixture);
    let view = service
        .cloud_sync(
            CloudDirection::Upload,
            Some(&["Alpha".to_owned()]),
            &NoEvents,
        )
        .expect("upload");
    assert_eq!(view.uploaded, [format!("Alpha/{zip}")]);
    assert_eq!(zips(&remote.path().join("SaveState_Backups/Alpha")), [zip]);
}
