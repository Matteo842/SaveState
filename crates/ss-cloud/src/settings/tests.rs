use super::*;
use crate::secrets::MemorySecretStore;

/// A `cloud_settings.json` as 3.x writes it after an FTP and a `WebDAV`
/// setup: every default key, both passwords in clear, plus a key 4.0 does
/// not know.
const FILE_3X: &str = r#"{
    "auto_sync_on_startup": true,
    "auto_sync_enabled": true,
    "auto_sync_interval_hours": 6,
    "sync_all_profiles": true,
    "bandwidth_limit_enabled": false,
    "bandwidth_limit_mbps": 10,
    "show_sync_notifications": true,
    "max_cloud_backups_enabled": true,
    "max_cloud_backups_count": 3,
    "max_cloud_storage_enabled": false,
    "max_cloud_storage_gb": 5,
    "active_provider": "ftp",
    "smb_enabled": false,
    "smb_path": "",
    "smb_use_credentials": false,
    "smb_username": "",
    "smb_auto_connect": false,
    "ftp_enabled": true,
    "ftp_host": "nas.local",
    "ftp_port": 2121,
    "ftp_username": "matteo",
    "ftp_base_path": "/backups",
    "ftp_use_tls": true,
    "ftp_passive_mode": true,
    "ftp_auto_connect": true,
    "webdav_enabled": false,
    "webdav_url": "https://cloud.example/remote.php/dav/files/m",
    "webdav_username": "m",
    "webdav_verify_ssl": true,
    "webdav_use_digest": false,
    "webdav_auto_connect": false,
    "git_enabled": false,
    "git_repo_path": "",
    "git_remote_url": "",
    "git_branch": "main",
    "git_auto_push": true,
    "git_auto_pull": true,
    "git_auto_connect": false,
    "ftp_password": "ftp-secret",
    "webdav_password": "dav-secret",
    "future_option": {"a": 1}
}"#;

fn now() -> ZonedDateTime {
    "2026-12-20T10:00:00+01:00[+01:00]".parse().unwrap()
}

#[test]
fn a_3x_file_is_read_with_its_values() {
    let loaded = read_cloud_settings(FILE_3X).unwrap();
    let s = &loaded.settings;
    assert_eq!(s.provider(), Some(ProviderKind::Ftp));
    assert_eq!(s.ftp.host, "nas.local");
    assert_eq!(s.ftp.port, 2121);
    assert!(s.ftp.use_tls);
    assert_eq!(s.ftp.verify_ssl, None);
    assert!(!s.ftp.verifies_certificate());
    assert_eq!(s.auto_sync_interval_hours, 6.0);
    assert_eq!(s.max_cloud_backups(), Some(3));
    assert_eq!(loaded.invalid.len(), 0);
    assert_eq!(loaded.clear_secrets.len(), 2);
    assert_eq!(
        s.extra.get("future_option"),
        Some(&serde_json::json!({"a": 1}))
    );
}

#[test]
fn missing_keys_take_the_3x_defaults() {
    let s = read_cloud_settings("{}").unwrap().settings;
    let mut expected = CloudSettings::default();
    // A file without the key is a 3.x file: the 3.x behaviour stays.
    expected.ftp.verify_ssl = None;
    assert_eq!(s, expected);
    assert_eq!(s.active_provider, "google_drive");
    assert_eq!(s.ftp.username, "anonymous");
    assert_eq!(s.ftp.base_path, "/");
    assert_eq!(s.git.branch, "main");
    assert!(s.webdav.verify_ssl);
    assert_eq!(s.max_cloud_backups(), None);
}

#[test]
fn unusable_values_fall_back_and_are_listed() {
    let loaded = read_cloud_settings(
        r#"{"ftp_port": 70000, "max_cloud_backups_count": -2, "ftp_host": 5,
            "auto_sync_interval_hours": "1.5", "smb_path": null}"#,
    )
    .unwrap();
    assert_eq!(loaded.settings.ftp.port, 21);
    assert_eq!(loaded.settings.max_cloud_backups_count, 5);
    assert_eq!(loaded.settings.ftp.host, "");
    assert_eq!(loaded.settings.auto_sync_interval_hours, 1.5);
    assert_eq!(loaded.settings.smb.path, "");
    assert_eq!(
        loaded.invalid,
        ["ftp_host", "ftp_port", "max_cloud_backups_count"].map(String::from)
    );
}

#[test]
fn writing_keeps_order_and_unknown_keys_and_drops_passwords() {
    let loaded = read_cloud_settings(FILE_3X).unwrap();
    let text = write_cloud_settings(&loaded.settings);
    assert!(!text.contains("ftp_password"));
    assert!(!text.contains("secret"));
    assert!(text.contains("    \"future_option\": {"), "{text}");
    // Same keys in the same order, minus the two passwords, plus the one
    // the 3.x settings panel adds.
    let keys = |t: &str| -> Vec<String> {
        let Value::Object(map) = serde_json::from_str(t).unwrap() else {
            panic!()
        };
        map.keys().cloned().collect()
    };
    let mut expected = keys(FILE_3X);
    expected.retain(|k| !k.ends_with("_password"));
    expected.push("auto_connect_on_startup".to_owned());
    // New in 4.1: 3.x keeps the keys it does not know.
    expected.extend(
        [
            "romm_url",
            "romm_verify_ssl",
            "romm_auto_connect",
            "romm_links",
        ]
        .map(String::from),
    );
    assert_eq!(keys(&text), expected);
    let again = read_cloud_settings(&text).unwrap().settings;
    assert_eq!(write_cloud_settings(&again), text);
}

#[test]
fn romm_links_are_read_and_a_game_belongs_to_one_folder() {
    let text = r#"{"romm_url": "http://nas:8080", "romm_token": "by hand",
        "romm_links": {"Alpha": 7, "Beta": 7, "Gamma": "9", "Delta": 0, "Neon": 12}}"#;
    let loaded = read_cloud_settings(text).unwrap();
    let links: Vec<(&str, u64)> = loaded
        .settings
        .romm
        .links
        .iter()
        .map(|(folder, id)| (folder.as_str(), *id))
        .collect();
    assert_eq!(links, [("Alpha", 7), ("Neon", 12)]);
    assert_eq!(loaded.invalid, ["romm_links"]);
    // A token typed in the file goes to the keychain, not back into it.
    assert_eq!(loaded.clear_secrets.len(), 1);
    let written = write_cloud_settings(&loaded.settings);
    assert!(!written.contains("by hand"));
    let again = read_cloud_settings(&written).unwrap();
    assert_eq!(again.settings.romm, loaded.settings.romm);
    assert_eq!(again.invalid, Vec::<String>::new());
}

#[test]
fn romm_links_belong_to_their_server() {
    let at = |url: &str| RommSettings {
        url: url.to_owned(),
        links: [("Alpha".to_owned(), 7)].into(),
        ..CloudSettings::default().romm
    };
    let kept = |from: &str, to: &str| {
        let mut new = at(to);
        new.drop_foreign_links(&at(from));
        !new.links.is_empty()
    };
    assert!(kept("http://nas:8080", "https://NAS/"));
    assert!(kept("http://[::1]:8080/", "http://[::1]"));
    assert!(kept("https://u:p@romm.example", "https://romm.example/app"));
    assert!(!kept("http://nas:8080", "http://nas2:8080"));
    assert!(!kept("http://[::1]:8080", "http://[::2]:8080"));
    // New links for the new server, given together with it.
    let mut new = at("http://other");
    new.links.insert("Beta".to_owned(), 9);
    new.drop_foreign_links(&at("http://nas"));
    assert_eq!(new.links.len(), 2);
}

#[test]
fn ftp_verify_ssl_is_written_only_once_chosen() {
    let mut s = CloudSettings::default();
    s.ftp.verify_ssl = None;
    assert!(!write_cloud_settings(&s).contains("ftp_verify_ssl"));
    s.ftp.verify_ssl = Some(true);
    let text = write_cloud_settings(&s);
    assert!(text.contains("\"ftp_verify_ssl\": true"));
    assert_eq!(
        read_cloud_settings(&text).unwrap().settings.ftp.verify_ssl,
        Some(true)
    );
}

/// 3.x writes the FTP and `WebDAV` passwords in clear into the file and into
/// the mirror in the backup folder (analysis, security 2). The first 4.0
/// opening moves them to the keychain and removes them from both files,
/// after a copy of the 3.x files in `backup-v3/`.
#[test]
fn differs_from_3x_passwords_move_to_the_keychain() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let mirror = dir.path().join("backups").join(".savestate");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&mirror).unwrap();
    fs::write(config.join(CLOUD_SETTINGS_FILE_NAME), FILE_3X).unwrap();
    fs::write(mirror.join(CLOUD_SETTINGS_FILE_NAME), FILE_3X).unwrap();
    let store = MemorySecretStore::new();

    let opened = open_cloud_settings(&config, Some(&mirror), &store, &now()).unwrap();
    let migration = opened.migration.expect("migrated");
    assert_eq!(
        migration.moved,
        [SecretKind::FtpPassword, SecretKind::WebDavPassword]
    );
    assert_eq!(migration.not_saved.len(), 0);
    assert!(migration.mirror_cleaned);
    let copy = migration.backup_v3.expect("backup-v3 copy");
    assert_eq!(
        fs::read_to_string(copy.join(CLOUD_SETTINGS_FILE_NAME)).unwrap(),
        FILE_3X,
        "the 3.x file is kept as it was, to go back to 3.x"
    );

    for file in [
        config.join(CLOUD_SETTINGS_FILE_NAME),
        mirror.join(CLOUD_SETTINGS_FILE_NAME),
    ] {
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("secret"), "{}", file.display());
        assert!(text.contains("nas.local"));
    }
    let s = &opened.settings;
    assert_eq!(
        store
            .get(&s.secret_key(ProviderKind::Ftp).unwrap())
            .unwrap(),
        Some(Secret::new("ftp-secret"))
    );
    assert_eq!(
        store
            .get(&s.secret_key(ProviderKind::WebDav).unwrap())
            .unwrap(),
        Some(Secret::new("dav-secret"))
    );

    // Second opening: nothing left to move, no new copy.
    let again = open_cloud_settings(&config, Some(&mirror), &store, &now()).unwrap();
    assert!(again.migration.is_none());
    assert_eq!(
        fs::read_dir(config.join(BACKUP_V3_DIR_NAME))
            .unwrap()
            .count(),
        1
    );
}

struct NoKeychain;
impl SecretStore for NoKeychain {
    fn get(&self, _: &SecretKey) -> Result<Option<Secret>, SecretError> {
        Err(SecretError::Unavailable("test".into()))
    }
    fn set(&self, _: &SecretKey, _: &Secret) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("test".into()))
    }
    fn delete(&self, _: &SecretKey) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("test".into()))
    }
}

/// Without a keychain the passwords are still removed from the file (never
/// kept in clear, `02-architettura-rust.md` §9): the user types them again.
#[test]
fn without_keychain_passwords_are_removed_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(CLOUD_SETTINGS_FILE_NAME), FILE_3X).unwrap();
    let opened = open_cloud_settings(dir.path(), None, &NoKeychain, &now()).unwrap();
    let migration = opened.migration.unwrap();
    assert_eq!(migration.moved.len(), 0);
    assert_eq!(migration.not_saved.len(), 2);
    let text = fs::read_to_string(dir.path().join(CLOUD_SETTINGS_FILE_NAME)).unwrap();
    assert!(!text.contains("secret"));
}

#[test]
fn a_broken_file_is_copied_aside_and_defaults_are_used() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(CLOUD_SETTINGS_FILE_NAME), "{ broken").unwrap();
    let store = MemorySecretStore::new();
    let opened = open_cloud_settings(dir.path(), None, &store, &now()).unwrap();
    assert_eq!(opened.settings, CloudSettings::default());
    let copy = opened.corrupt_copy.expect("copy");
    assert_eq!(fs::read_to_string(copy).unwrap(), "{ broken");
}

#[test]
fn save_writes_main_file_and_mirror_with_one_backup_v3_copy() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let mirror = dir.path().join("mirror");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join(CLOUD_SETTINGS_FILE_NAME), "{}").unwrap();
    let s = CloudSettings {
        active_provider: "webdav".to_owned(),
        ..CloudSettings::default()
    };
    let first = save_cloud_settings(&config, Some(&mirror), &s, &now()).unwrap();
    assert!(first.backup_v3.is_some());
    assert!(first.mirror_error.is_none());
    let second = save_cloud_settings(&config, Some(&mirror), &s, &now()).unwrap();
    assert!(second.backup_v3.is_none());
    assert_eq!(
        fs::read_to_string(config.join(CLOUD_SETTINGS_FILE_NAME)).unwrap(),
        fs::read_to_string(mirror.join(CLOUD_SETTINGS_FILE_NAME)).unwrap()
    );
    // Portable: the mirror folder is the configuration folder, one file only.
    save_cloud_settings(&config, Some(&config), &s, &now()).unwrap();
}

/// 3.x never checked the FTPS certificate (`ftp_provider.py:146`,
/// `CERT_NONE`). 4.0 keeps that for a 3.x file (no `ftp_verify_ssl` key) and
/// checks it in a new setup.
#[test]
fn differs_from_3x_a_new_setup_checks_the_ftps_certificate() {
    assert!(CloudSettings::default().ftp.verifies_certificate());
    let s = read_cloud_settings(FILE_3X).unwrap().settings;
    assert!(!s.ftp.verifies_certificate());
}
