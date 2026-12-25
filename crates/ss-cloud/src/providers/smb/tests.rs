use std::fs;
use std::io::Cursor;

use super::*;

#[allow(clippy::unnecessary_wraps)] // reads like the expected values
fn share(server: &str, share: &str, subpath: &str) -> Option<SharePath> {
    Some(SharePath {
        server: server.to_owned(),
        share: share.to_owned(),
        subpath: subpath.to_owned(),
    })
}

#[test]
fn share_paths_are_parsed_like_3x() {
    let cases = [
        ("smb://nas/backups", share("nas", "backups", "")),
        ("SMB://nas/backups/", share("nas", "backups", "")),
        (
            "smb://bob@nas:445/backups/a/b/",
            share("nas", "backups", "a/b"),
        ),
        ("smb://nas:x/backups", None),
        ("smb://nas", None),
        (r"\\nas\backups", share("nas", "backups", "")),
        (
            r"\\nas\backups\games\saves",
            share("nas", "backups", "games/saves"),
        ),
        ("//nas/backups/games", share("nas", "backups", "games")),
        (r"\\\nas\backups", share("nas", "backups", "")),
        (r"\\nas", None),
        ("/mnt/nas/backups", None),
        (r"Z:\backups", None),
        ("  ", None),
    ];
    for (raw, expected) in cases {
        assert_eq!(parse_share_path(raw), expected, "{raw}");
    }
}

#[test]
fn unc_paths_use_backslashes() {
    let path = parse_share_path("smb://nas/backups/games/saves").unwrap();
    assert_eq!(to_windows_unc(&path), r"\\nas\backups\games\saves");
    let path = parse_share_path("//nas/backups").unwrap();
    assert_eq!(to_windows_unc(&path), r"\\nas\backups");
}

#[test]
fn domains_are_split_from_the_user_name() {
    assert_eq!(split_domain(r"HOME\bob"), ("bob".into(), "HOME".into()));
    assert_eq!(split_domain("bob@home"), ("bob".into(), "home".into()));
    assert_eq!(split_domain("bob"), ("bob".into(), String::new()));
}

/// GVFS names contain `:`, which Windows does not allow in a file name.
#[cfg(unix)]
#[test]
fn gvfs_mounts_match_server_and_share_exactly() {
    let root = tempfile::tempdir().unwrap();
    for name in [
        "smb-share:server=nas2,share=backups",
        "smb-share:server=nas,share=backups,user=bob",
        "sftp:host=nas",
    ] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    let found = find_gvfs_mount(root.path(), "NAS", "Backups").unwrap();
    assert!(found.ends_with("smb-share:server=nas,share=backups,user=bob"));
    assert_eq!(find_gvfs_mount(root.path(), "na", "backups"), None);
    assert_eq!(find_gvfs_mount(root.path(), "nas", "other"), None);
}

#[test]
fn gio_messages_are_mapped() {
    assert!(gio_result("smb://nas/a", "Location is already mounted").is_ok());
    assert!(matches!(
        gio_result("smb://nas/a", "Failed to mount: Permission denied"),
        Err(CloudError::Auth { .. })
    ));
    assert!(matches!(
        gio_result("smb://nas/a", "Failed to resolve hostname"),
        Err(CloudError::Connect { .. })
    ));
}

#[test]
fn a_local_folder_works_as_a_share() {
    let base = tempfile::tempdir().unwrap();
    let mut provider = SmbProvider::new(&base.path().display().to_string(), None);
    provider.connect().unwrap();
    let root = base.path().join("SaveState Backups");
    assert!(root.is_dir(), "3.x root folder name, with a space");

    let folder = FolderName::from_stored("Game One").unwrap();
    let data = b"zip bytes".to_vec();
    provider
        .upload(&folder, "Backup_x.zip", &mut Cursor::new(&data), 9)
        .unwrap();
    assert_eq!(fs::read(root.join("Game One/Backup_x.zip")).unwrap(), data);
    assert!(!root.join("Game One/Backup_x.zip.tmp").exists());

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Game One");
    assert_eq!(listed[0].files[0].size, 9);
    assert!(listed[0].files[0].modified.is_some());

    let mut out = Vec::new();
    let file = listed[0].files[0].clone();
    provider.download(&folder, &file, &mut out).unwrap();
    assert_eq!(out, data);

    let quota = provider.quota().unwrap().unwrap();
    assert_eq!(quota.app_usage, Some(9));
    assert!(quota.total.is_some());

    provider.delete_file(&folder, "Backup_x.zip").unwrap();
    let left = provider.list_folder(&folder).unwrap().unwrap();
    assert_eq!(left.files.len(), 0);
    provider.delete_folder(&folder).unwrap();
    assert_eq!(provider.list_folder(&folder).unwrap(), None);
    assert!(matches!(
        provider.delete_folder(&folder),
        Err(CloudError::NotFound(_))
    ));
}

#[test]
fn a_missing_folder_does_not_connect() {
    let base = tempfile::tempdir().unwrap();
    let missing = base.path().join("missing");
    let mut provider = SmbProvider::new(&missing.display().to_string(), None);
    assert!(matches!(
        provider.connect(),
        Err(CloudError::Connect { .. })
    ));
    assert!(!missing.exists());
}

/// A real share through GVFS: only where `SS_CLOUD_TEST_GVFS_SHARE` names
/// one (`smb://server/share`), never by default.
#[cfg(unix)]
#[test]
fn a_gvfs_share_when_one_is_given() {
    let Ok(uri) = std::env::var("SS_CLOUD_TEST_GVFS_SHARE") else {
        eprintln!("skipped: SS_CLOUD_TEST_GVFS_SHARE is not set");
        return;
    };
    let credentials = std::env::var("SS_CLOUD_TEST_GVFS_USER")
        .ok()
        .map(|username| SmbCredentials {
            username,
            password: std::env::var("SS_CLOUD_TEST_GVFS_PASSWORD")
                .ok()
                .map(Secret::new),
        });
    let mut provider = SmbProvider::new(&uri, credentials);
    provider.connect().unwrap();
    provider.list().unwrap();
}

#[test]
fn credentials_never_reach_the_target_text() {
    let provider = SmbProvider::new(
        "smb://nas/backups",
        Some(SmbCredentials {
            username: "bob".into(),
            password: Some(Secret::new("hunter2")),
        }),
    );
    assert!(!provider.target().contains("hunter2"));
}
