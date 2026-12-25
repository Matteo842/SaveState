use std::fs;
use std::io::Cursor;

use ss_cloud_testkit::WebDavServer;

use super::*;

fn options(url: &str) -> WebDavOptions {
    WebDavOptions {
        url: url.to_owned(),
        username: String::new(),
        password: None,
        use_digest: false,
        trust: Trust::System,
    }
}

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

/// Gives `limit` bytes, then fails (a cancel or a broken disk).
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

#[test]
fn layout_and_operations_on_a_real_server() {
    let dir = tempfile::tempdir().unwrap();
    let server = WebDavServer::start(dir.path());
    // A trailing slash in the setting changes nothing (3.x `rstrip('/')`).
    let mut provider = WebDavProvider::new(options(&format!("{}/", server.url())));
    provider.connect().unwrap();
    let root = dir.path().join("SaveState_Backups");
    assert!(root.is_dir());

    let game = folder("Game One & Co");
    let data = vec![1u8; 70_000];
    provider
        .upload(
            &game,
            "Backup_x.zip",
            &mut Cursor::new(&data),
            data.len() as u64,
        )
        .unwrap();
    let on_disk = root.join("Game One & Co").join("Backup_x.zip");
    assert_eq!(fs::read(&on_disk).unwrap(), data);
    assert!(!root.join("Game One & Co/Backup_x.zip.tmp").exists());

    // Replacing an existing file.
    provider
        .upload(&game, "Backup_x.zip", &mut Cursor::new(b"new"), 3)
        .unwrap();
    assert_eq!(fs::read(&on_disk).unwrap(), b"new");

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Game One & Co");
    assert_eq!(listed[0].files.len(), 1);
    assert_eq!(listed[0].files[0].name, "Backup_x.zip");
    assert_eq!(listed[0].files[0].size, 3);
    assert!(listed[0].files[0].modified.is_some());

    let mut out = Vec::new();
    provider
        .download(&game, &listed[0].files[0], &mut out)
        .unwrap();
    assert_eq!(out, b"new");

    provider.delete_file(&game, "Backup_x.zip").unwrap();
    assert!(matches!(
        provider.delete_file(&game, "Backup_x.zip"),
        Err(CloudError::NotFound(_))
    ));
    provider.delete_folder(&game).unwrap();
    assert_eq!(provider.list_folder(&game).unwrap(), None);
    let _ = provider.quota().unwrap();
}

/// 3.x skipped every entry whose href ended with the folder's own name, so
/// a profile folder named like the root folder was never listed.
#[test]
fn differs_from_3x_a_folder_named_like_its_parent_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let server = WebDavServer::start(dir.path());
    fs::create_dir_all(dir.path().join("SaveState_Backups/SaveState_Backups")).unwrap();
    let mut provider = WebDavProvider::new(options(server.url()));
    provider.connect().unwrap();
    let names: Vec<String> = provider
        .list()
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["SaveState_Backups"]);
}

/// 3.x wrote the final name directly: an interrupted upload left a
/// truncated zip that looked like a backup.
#[test]
fn differs_from_3x_an_interrupted_upload_leaves_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let server = WebDavServer::start(dir.path());
    let mut provider = WebDavProvider::new(options(server.url()));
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
    // The session still works.
    provider
        .upload(&game, "Backup_y.zip", &mut Cursor::new(b"ok"), 2)
        .unwrap();
}

#[test]
fn a_wrong_password_is_an_auth_error() {
    let dir = tempfile::tempdir().unwrap();
    let server = WebDavServer::with_login(dir.path(), "bob", "right");
    let mut wrong = WebDavProvider::new(WebDavOptions {
        username: "bob".into(),
        password: Some(Secret::new("wrong")),
        ..options(server.url())
    });
    assert!(matches!(wrong.connect(), Err(CloudError::Auth { .. })));
    let mut none = WebDavProvider::new(options(server.url()));
    assert!(matches!(none.connect(), Err(CloudError::Auth { .. })));
    let mut right = WebDavProvider::new(WebDavOptions {
        username: "bob".into(),
        password: Some(Secret::new("right")),
        ..options(server.url())
    });
    right.connect().unwrap();
    right
        .upload(&folder("G"), "Backup_x.zip", &mut Cursor::new(b"z"), 1)
        .unwrap();
}

/// With "Use Digest" ticked 3.x sent only Digest, so a server that asks
/// for Basic refused every request. Here the server's challenge decides;
/// the box only keeps the password from being sent before it is asked.
#[test]
fn differs_from_3x_auth_follows_the_server_challenge() {
    let dir = tempfile::tempdir().unwrap();
    let server = WebDavServer::with_login(dir.path(), "bob", "right");
    let mut provider = WebDavProvider::new(WebDavOptions {
        username: "bob".into(),
        password: Some(Secret::new("right")),
        use_digest: true,
        ..options(server.url())
    });
    provider.connect().unwrap();
    provider
        .upload(&folder("G"), "Backup_x.zip", &mut Cursor::new(b"z"), 1)
        .unwrap();
}

#[test]
fn an_unreachable_server_is_a_connect_error() {
    let mut provider = WebDavProvider::new(options("http://127.0.0.1:1"));
    assert!(matches!(
        provider.connect(),
        Err(CloudError::Connect { .. })
    ));
}

#[test]
fn multistatus_answers_are_read_like_a_client() {
    let xml = br#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:x="urn:other">
 <d:response>
  <d:href>https://cloud.example/dav/SaveState_Backups/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>
   <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/dav/SaveState_Backups/A%20%26%20B/Backup_1.zip</d:href>
  <d:propstat><d:prop>
    <d:getcontentlength>42</d:getcontentlength>
    <d:getlastmodified>Sun, 06 Nov 1994 08:49:37 GMT</d:getlastmodified>
    <x:getcontentlength>999</x:getcontentlength>
   </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><d:quota-used-bytes>5</d:quota-used-bytes></d:prop>
   <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <D:response xmlns:D="DAV:"><D:href>/dav/a&amp;b</D:href></D:response>
</d:multistatus>"#;
    let entries = parse_multistatus(xml).unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries[0].collection);
    assert_eq!(entries[1].size, Some(42), "only DAV: properties count");
    assert_eq!(
        entries[1].modified,
        Some("1994-11-06T08:49:37Z".parse().unwrap())
    );
    assert_eq!(entries[1].quota_used, None, "a 404 propstat is not a value");
    assert_eq!(
        last_segment(&entries[1].href).as_deref(),
        Some("Backup_1.zip")
    );
    assert_eq!(entries[2].href, "/dav/a&b");
    assert_eq!(
        decoded_path(&entries[0].href),
        decoded_path("http://other:8080/dav/SaveState_Backups")
    );
    assert_eq!(
        last_segment("/dav/SaveState_Backups/A%20%26%20B/").as_deref(),
        Some("A & B")
    );
}

#[test]
fn names_are_encoded_like_python_quote() {
    let provider = WebDavProvider::new(options("https://nas/dav"));
    assert_eq!(
        provider.file_url("Zelda: BotW", "Backup_a b.zip"),
        "https://nas/dav/SaveState_Backups/Zelda%3A%20BotW/Backup_a%20b.zip"
    );
    assert_eq!(
        request_target("https://nas/dav/a%20b/?x=1"),
        "/dav/a%20b/?x=1"
    );
}
