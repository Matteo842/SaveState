use std::fs;
use std::io::Cursor;

use rustls::pki_types::CertificateDer;
use ss_cloud_testkit::{FtpServer, FtpSetup};

use super::*;

fn options(port: u16) -> FtpOptions {
    FtpOptions {
        host: "127.0.0.1".to_owned(),
        port,
        username: "anonymous".to_owned(),
        password: None,
        base_path: "/".to_owned(),
        use_tls: false,
        passive: true,
        trust: Trust::System,
    }
}

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

struct Failing {
    left: usize,
}

impl Read for Failing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::Error::other("stopped"));
        }
        let n = buf.len().min(self.left);
        buf[..n].fill(7);
        self.left -= n;
        Ok(n)
    }
}

fn round_trip(provider: &mut FtpProvider, root: &std::path::Path) {
    let game = folder("Game One");
    let data = vec![3u8; 100_000];
    provider
        .upload(
            &game,
            "Backup_x.zip",
            &mut Cursor::new(&data),
            data.len() as u64,
        )
        .unwrap();
    let on_disk = root.join("Game One/Backup_x.zip");
    assert_eq!(fs::read(&on_disk).unwrap(), data);
    assert!(!root.join("Game One/Backup_x.zip.tmp").exists());
    provider
        .upload(&game, "Backup_x.zip", &mut Cursor::new(b"new"), 3)
        .unwrap();
    assert_eq!(fs::read(&on_disk).unwrap(), b"new");

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Game One");
    assert_eq!(listed[0].files[0].name, "Backup_x.zip");
    assert_eq!(listed[0].files[0].size, 3);

    let mut out = Vec::new();
    provider
        .download(&game, &listed[0].files[0], &mut out)
        .unwrap();
    assert_eq!(out, b"new");

    provider.delete_file(&game, "Backup_x.zip").unwrap();
    provider
        .upload(&game, "Backup_y.zip", &mut Cursor::new(b"y"), 1)
        .unwrap();
    provider.delete_folder(&game).unwrap();
    assert_eq!(provider.list_folder(&game).unwrap(), None);
    assert!(!root.join("Game One").exists());
    let _ = provider.quota().unwrap();
}

#[test]
fn layout_and_operations_on_a_real_server() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(dir.path(), &FtpSetup::default());
    let mut provider = FtpProvider::new(options(server.port()));
    provider.connect().unwrap();
    round_trip(&mut provider, &dir.path().join("SaveState_Backups"));
}

#[test]
fn only_passing_answers_are_asked_again() {
    assert!(passing(451) && passing(450));
    assert!(!passing(421), "the connection is closing");
    assert!(!passing(550) && !passing(250));
}

#[test]
fn a_base_path_is_created_like_3x() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(dir.path(), &FtpSetup::default());
    let mut provider = FtpProvider::new(FtpOptions {
        base_path: "/saves/pc".to_owned(),
        ..options(server.port())
    });
    provider.connect().unwrap();
    assert!(dir.path().join("saves/pc/SaveState_Backups").is_dir());
    provider
        .upload(&folder("G"), "Backup_x.zip", &mut Cursor::new(b"z"), 1)
        .unwrap();
    assert!(
        dir.path()
            .join("saves/pc/SaveState_Backups/G/Backup_x.zip")
            .is_file()
    );
}

#[test]
fn a_wrong_password_is_an_auth_error() {
    let dir = tempfile::tempdir().unwrap();
    let setup = FtpSetup {
        login: Some(("bob".into(), "right".into())),
        tls: false,
    };
    let server = FtpServer::start(dir.path(), &setup);
    let mut wrong = FtpProvider::new(FtpOptions {
        username: "bob".into(),
        password: Some(Secret::new("wrong")),
        ..options(server.port())
    });
    assert!(matches!(wrong.connect(), Err(CloudError::Auth { .. })));
    let mut right = FtpProvider::new(FtpOptions {
        username: "bob".into(),
        password: Some(Secret::new("right")),
        ..options(server.port())
    });
    right.connect().unwrap();
}

/// 3.x wrote the final name directly: an interrupted upload left a
/// truncated zip that looked like a backup.
#[test]
fn differs_from_3x_an_interrupted_upload_leaves_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(dir.path(), &FtpSetup::default());
    let mut provider = FtpProvider::new(options(server.port()));
    provider.connect().unwrap();
    let game = folder("G");
    let result = provider.upload(
        &game,
        "Backup_x.zip",
        &mut Failing { left: 100_000 },
        500_000,
    );
    assert!(result.is_err());
    assert!(!dir.path().join("SaveState_Backups/G/Backup_x.zip").exists());
    // The provider reconnects by itself.
    provider
        .upload(&game, "Backup_y.zip", &mut Cursor::new(b"ok"), 2)
        .unwrap();
    assert!(
        dir.path()
            .join("SaveState_Backups/G/Backup_y.zip")
            .is_file()
    );
}

fn tls_setup() -> FtpSetup {
    FtpSetup {
        login: None,
        tls: true,
    }
}

#[test]
fn ftps_without_a_certificate_check_works_like_3x() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(dir.path(), &tls_setup());
    let mut provider = FtpProvider::new(FtpOptions {
        use_tls: true,
        trust: Trust::Nothing,
        ..options(server.port())
    });
    provider.connect().unwrap();
    round_trip(&mut provider, &dir.path().join("SaveState_Backups"));
}

/// 3.x used `CERT_NONE` always. With "Verify SSL" on (the default for a new
/// setup) an untrusted certificate stops the connection.
#[test]
fn differs_from_3x_ftps_checks_the_certificate() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(dir.path(), &tls_setup());
    let mut provider = FtpProvider::new(FtpOptions {
        use_tls: true,
        trust: Trust::System,
        ..options(server.port())
    });
    let error = provider.connect().unwrap_err();
    assert!(matches!(error, CloudError::Certificate { .. }), "{error}");

    let certificate = CertificateDer::from(server.certificate_der().unwrap().to_vec());
    let mut trusted = FtpProvider::new(FtpOptions {
        use_tls: true,
        trust: Trust::SystemPlus(vec![certificate]),
        ..options(server.port())
    });
    trusted.connect().unwrap();
    trusted
        .upload(&folder("G"), "Backup_x.zip", &mut Cursor::new(b"z"), 1)
        .unwrap();
}

#[test]
fn an_unreachable_server_is_a_connect_error() {
    let mut provider = FtpProvider::new(options(1));
    assert!(matches!(
        provider.connect(),
        Err(CloudError::Connect { .. })
    ));
}

#[test]
fn passwords_are_not_in_the_target() {
    let provider = FtpProvider::new(FtpOptions {
        password: Some(Secret::new("hunter2")),
        ..options(21)
    });
    assert_eq!(provider.target(), "ftp://127.0.0.1:21");
}
