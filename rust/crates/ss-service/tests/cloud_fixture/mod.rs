//! A temporary sandbox with one profile and cloud settings, for the cloud
//! tests. Passwords go to an in-memory store: the system keychain is never
//! used.
#![allow(dead_code, reason = "each test file uses a part of it")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use ss_cloud::{MemorySecretStore, Secret, SecretStore};
use ss_service::{AppService, BackupChoices, NoEvents, SANDBOX_MARKER_FILE_NAME, ServiceConfig};

pub struct Fixture {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub secrets: Arc<MemorySecretStore>,
}

impl Fixture {
    /// Sandbox with the profile Alpha (one save file) and a `WebDAV`
    /// configuration pointing at `url`.
    pub fn new(cloud: &serde_json::Value) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let saves = root.join("saves/alpha");
        fs::create_dir_all(&saves).expect("mkdir");
        fs::write(saves.join("slot1.sav"), "alpha v1").expect("save");
        let config = root.join("config");
        let settings = json!({
            "backup_base_dir": root.join("backups"),
            "max_backups": 5,
            "check_free_space_enabled": false
        });
        fs::write(config.join("settings.json"), settings.to_string()).expect("settings");
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Alpha": {"paths": [saves], "backup_folder_name": "Alpha"}}
        });
        fs::write(config.join("game_save_profiles.json"), profiles.to_string()).expect("profiles");
        fs::write(config.join("cloud_settings.json"), cloud.to_string()).expect("cloud");
        Self {
            _dir: dir,
            root,
            secrets: Arc::new(MemorySecretStore::new()),
        }
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
        .with_secret_store(Arc::clone(&self.secrets) as Arc<dyn SecretStore>)
    }
}

pub fn zips(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
            })
            .collect()
    });
    names.sort();
    names
}

pub fn alpha_id(service: &AppService) -> String {
    service
        .profiles()
        .into_iter()
        .find(|row| row.name == "Alpha")
        .expect("Alpha")
        .id
}

/// One backup of Alpha; its file name.
pub fn back_up_alpha(service: &AppService, fixture: &Fixture) -> String {
    let alpha = alpha_id(service);
    service
        .backup(&[alpha], false, BackupChoices::default(), &NoEvents)
        .expect("backup");
    zips(&fixture.backups().join("Alpha")).pop().expect("zip")
}

pub fn fake_google(drive: &ss_cloud_testkit::gdrive::FakeDrive) -> ss_cloud::google::GoogleSetup {
    use ss_cloud::google::{GoogleClient, GoogleEndpoints, GoogleSetup};
    use ss_cloud_testkit::gdrive::{CLIENT_ID, CLIENT_SECRET};
    GoogleSetup {
        client: Some(GoogleClient {
            client_id: CLIENT_ID.to_owned(),
            client_secret: Secret::new(CLIENT_SECRET),
        }),
        endpoints: GoogleEndpoints {
            authorize: drive.authorize_url(),
            token: drive.token_url(),
            api: drive.url().to_owned(),
        },
        retry: ss_cloud::providers::gdrive::TEST_RETRY,
    }
}
