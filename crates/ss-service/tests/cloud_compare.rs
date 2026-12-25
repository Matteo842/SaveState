//! "Up to date", "To upload", "To download" of the Cloud panel: the numbers
//! follow every change here and in the cloud, without asking the server
//! again. A local `WebDAV` server and files made here.

mod cloud_fixture;

use std::fs;
use std::path::{Path, PathBuf};

use cloud_fixture::{Fixture, alpha_id, back_up_alpha, zips};
use serde_json::{Value, json};
use ss_cloud_testkit::WebDavServer;
use ss_service::{AppService, CloudComparedRow, CloudDirection, NoEvents};

struct Setup {
    fixture: Fixture,
    service: AppService,
    /// `None` after the server went away.
    server: Option<WebDavServer>,
    remote: tempfile::TempDir,
}

impl Setup {
    fn new(settings: &Value) -> Self {
        let remote = tempfile::tempdir().expect("temp dir");
        let server = WebDavServer::start(remote.path());
        let mut cloud = json!({"active_provider": "webdav", "webdav_url": server.url()});
        if let (Some(all), Some(more)) = (cloud.as_object_mut(), settings.as_object()) {
            all.extend(more.clone());
        }
        let fixture = Fixture::new(&cloud);
        let service = fixture.open();
        Self {
            fixture,
            service,
            server: Some(server),
            remote,
        }
    }

    fn here(&self) -> PathBuf {
        self.fixture.backups().join("Alpha")
    }

    fn there(&self) -> PathBuf {
        self.remote.path().join("SaveState_Backups/Alpha")
    }

    /// A backup of a day of December 2026, on one side.
    fn put(dir: &Path, day: u32, content: &str) {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join(name(day)), content).expect("write");
    }

    fn compared(&self) -> Option<Vec<CloudComparedRow>> {
        self.service.cloud_local().compared
    }

    /// Alpha as the list shows it: `(up to date, to upload, to download)`.
    fn alpha(&self) -> (bool, usize, usize) {
        let rows = self.compared().expect("a listing");
        let row = rows.iter().find(|r| r.folder == "Alpha").expect("Alpha");
        (row.up_to_date, row.to_upload, row.to_download)
    }

    fn sync(&self, direction: CloudDirection) -> usize {
        let folders = ["Alpha".to_owned()];
        let view = self
            .service
            .cloud_sync(direction, Some(&folders), &NoEvents)
            .expect("sync");
        assert!(view.failed.is_empty(), "{:?}", view.failed);
        view.uploaded.len() + view.downloaded.len()
    }
}

fn name(day: u32) -> String {
    format!("Backup_Alpha_202612{day:02}_100000.zip")
}

#[test]
fn the_state_follows_every_change() {
    let mut setup = Setup::new(&json!({}));
    let first = back_up_alpha(&setup.service, &setup.fixture);
    assert_eq!(setup.compared(), None, "nothing is known of the cloud");

    setup.service.cloud_folders().expect("list");
    assert_eq!(setup.alpha(), (false, 1, 0));
    // The number is what the button sends; the list knows it at once.
    assert_eq!(setup.sync(CloudDirection::Upload), 1);
    assert_eq!(setup.alpha(), (true, 0, 0));

    // A new backup, with the server gone: no request is needed.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    drop(setup.server.take());
    let second = back_up_alpha(&setup.service, &setup.fixture);
    assert_ne!(first, second);
    assert_eq!(setup.alpha(), (false, 1, 0));

    // Asked and not answered: the old listing proves nothing any more.
    setup.service.cloud_folders().unwrap_err();
    assert_eq!(setup.compared(), None);
}

#[test]
fn a_newer_backup_of_another_computer_waits_here() {
    let setup = Setup::new(&json!({}));
    let old = back_up_alpha(&setup.service, &setup.fixture);
    setup.sync(CloudDirection::Upload);
    let newer = "Backup_Alpha_20991231_100000.zip";
    fs::copy(setup.there().join(&old), setup.there().join(newer)).expect("copy");
    setup.service.cloud_folders().expect("list");
    assert_eq!(setup.alpha(), (false, 0, 1));
    assert_eq!(setup.sync(CloudDirection::Download), 1);
    assert_eq!(setup.alpha(), (true, 0, 0));
    assert_eq!(zips(&setup.here()).len(), 2);
}

#[test]
fn a_deletion_from_the_cloud_is_seen_at_once() {
    let setup = Setup::new(&json!({}));
    Setup::put(&setup.here(), 1, "one");
    setup.service.cloud_folders().expect("list");
    setup.sync(CloudDirection::Upload);
    assert_eq!(setup.alpha(), (true, 0, 0));
    let folders = ["Alpha".to_owned()];
    setup
        .service
        .cloud_delete_folders(&folders, &NoEvents)
        .expect("delete");
    assert_eq!(setup.alpha(), (false, 1, 0));

    // One that fails: what is left there is not known.
    setup.sync(CloudDirection::Upload);
    let missing = ["Missing".to_owned()];
    let view = setup
        .service
        .cloud_delete_folders(&missing, &NoEvents)
        .expect("delete");
    assert_eq!(view.failed.len(), 1);
    assert_eq!(setup.compared(), None);
}

#[test]
fn the_cloud_limit_is_the_one_saved_now() {
    let setup = Setup::new(&json!({}));
    for day in 1..=4 {
        Setup::put(&setup.here(), day, "same");
    }
    Setup::put(&setup.there(), 4, "same");
    setup.service.cloud_folders().expect("list");
    assert_eq!(setup.alpha(), (false, 3, 0));

    let mut sync = setup.service.cloud_setup().expect("view").sync;
    sync.max_cloud_backups_enabled = true;
    sync.max_cloud_backups_count = 1;
    setup.service.cloud_save_sync(&sync).expect("save");
    assert_eq!(setup.alpha(), (true, 0, 0));
    assert_eq!(setup.sync(CloudDirection::Upload), 0);
}

#[test]
fn a_locked_backup_goes_up_with_the_cloud_limit() {
    let setup = Setup::new(&json!({
        "max_cloud_backups_enabled": true, "max_cloud_backups_count": 2
    }));
    let zip = back_up_alpha(&setup.service, &setup.fixture);
    let alpha = alpha_id(&setup.service);
    setup
        .service
        .set_lock(&alpha, Some(&setup.here().join(&zip)))
        .expect("lock");
    Setup::put(&setup.there(), 1, "old");
    Setup::put(&setup.there(), 2, "old");
    setup.service.cloud_folders().expect("list");
    assert_eq!(setup.alpha(), (false, 1, 0));
    assert_eq!(setup.sync(CloudDirection::Upload), 1);
    assert!(setup.there().join(&zip).is_file(), "it is in the cloud");
    // It does not count: the two old ones stay.
    assert_eq!(zips(&setup.there()).len(), 3);
    assert_eq!(setup.alpha(), (true, 0, 0));
}

#[test]
fn another_size_and_what_is_only_there() {
    let setup = Setup::new(&json!({}));
    Setup::put(&setup.here(), 1, "whole");
    Setup::put(&setup.there(), 1, "cut");
    let far = setup.remote.path().join("SaveState_Backups/Far");
    Setup::put(&far, 2, "far");
    fs::create_dir_all(setup.fixture.backups().join("Empty")).expect("mkdir");
    setup.service.cloud_folders().expect("list");
    let rows = setup.compared().expect("a listing");
    let short: Vec<_> = rows
        .iter()
        .map(|r| (r.folder.as_str(), r.to_upload, r.to_download, r.different))
        .collect();
    assert_eq!(short, [("Alpha", 1, 0, 1), ("Far", 0, 1, 0)]);
    assert!(rows.iter().all(|r| !r.up_to_date));
    assert_eq!(setup.sync(CloudDirection::Upload), 1);
    assert_eq!(setup.alpha(), (true, 0, 0));
}
