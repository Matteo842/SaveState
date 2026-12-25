//! Google Drive against the fake Google of `ss-cloud-testkit`.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

use ss_cloud_testkit::gdrive::{CLIENT_ID, CLIENT_SECRET, FakeDrive, Fault, md5_hex};

use super::*;
use crate::google::login::GoogleLogin;
use crate::google::{GoogleClient, GoogleEndpoints};
use crate::transfer::CancelToken;

const ROOT: &str = "SaveState Backups";
/// A profile name with a space, `&` and `'`: the query escaping matters.
const PROFILE: &str = "Zelda BotW & Link's";

fn setup(drive: &FakeDrive) -> GoogleSetup {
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
        retry: TEST_RETRY,
    }
}

fn provider_with(drive: &FakeDrive, chunk: u64) -> GoogleDriveProvider {
    GoogleDriveProvider::new(GoogleDriveOptions {
        setup: setup(drive),
        refresh_token: Secret::new(drive.issue_refresh_token()),
        chunk_size: Some(chunk),
    })
}

fn connected(drive: &FakeDrive) -> GoogleDriveProvider {
    let mut provider = provider_with(drive, CHUNK_UNIT);
    provider.connect().unwrap();
    provider
}

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

/// Bytes that are not all alike, so a misplaced piece shows.
fn data(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from((i * 7 + i / 251) % 256).unwrap())
        .collect()
}

fn upload(provider: &mut GoogleDriveProvider, profile: &str, name: &str, content: &[u8]) {
    provider
        .upload(
            &folder(profile),
            name,
            &mut &content[..],
            content.len() as u64,
        )
        .unwrap();
}

fn download(provider: &mut GoogleDriveProvider, profile: &str, name: &str) -> Vec<u8> {
    let listed = provider.list_folder(&folder(profile)).unwrap().unwrap();
    let file = listed.file(name).unwrap().clone();
    let mut out = Vec::new();
    provider
        .download(&folder(profile), &file, &mut out)
        .unwrap();
    out
}

fn is_zip(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

fn path(profile: &str, name: &str) -> String {
    format!("{ROOT}/{profile}/{name}")
}

#[test]
fn connect_finds_or_creates_the_root_folder_once() {
    let drive = FakeDrive::start();
    connected(&drive);
    connected(&drive);
    let roots: Vec<_> = drive
        .tree()
        .into_keys()
        .filter(|p| p == "SaveState Backups/")
        .collect();
    assert_eq!(roots.len(), 1);
    assert_eq!(connected(&drive).list().unwrap(), []);
}

#[test]
fn upload_list_download_delete() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    let content = data(600 * 1024 + 17);
    let name = "Backup_Zelda_20261201_100000.zip";
    upload(&mut provider, PROFILE, name, &content);
    assert_eq!(
        drive.tree()[&path(PROFILE, name)],
        (content.len() as u64, md5_hex(&content))
    );

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, PROFILE);
    assert_eq!(listed[0].files.len(), 1);
    assert_eq!(listed[0].files[0].size, content.len() as u64);
    assert!(listed[0].files[0].modified.is_some());

    assert_eq!(download(&mut provider, PROFILE, name), content);

    provider.delete_file(&folder(PROFILE), name).unwrap();
    assert!(matches!(
        provider.delete_file(&folder(PROFILE), name),
        Err(CloudError::NotFound(_))
    ));
    let empty = provider.list_folder(&folder(PROFILE)).unwrap().unwrap();
    assert_eq!(empty.files, []);
    provider.delete_folder(&folder(PROFILE)).unwrap();
    assert_eq!(provider.list().unwrap(), []);
    assert!(provider.list_folder(&folder(PROFILE)).unwrap().is_none());
}

#[test]
fn a_file_with_the_same_name_is_replaced_in_place() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    upload(&mut provider, "A", "Backup_A_20261201_100000.zip", b"first");
    let second = data(300 * 1024);
    upload(&mut provider, "A", "Backup_A_20261201_100000.zip", &second);
    let files: Vec<_> = drive.tree().into_keys().filter(|p| is_zip(p)).collect();
    assert_eq!(files.len(), 1, "one file, new content: {files:?}");
    assert_eq!(
        drive
            .content(&path("A", "Backup_A_20261201_100000.zip"))
            .unwrap(),
        second
    );
    assert_eq!(drive.count("PATCH /upload/drive/v3/files/"), 1);
}

#[test]
fn backups_made_by_3x_are_found_also_away_from_the_top() {
    let drive = FakeDrive::start();
    // The user moved the root folder into another folder.
    let other = drive.add_folder("Mine", None);
    let root = drive.add_folder(ROOT, Some(&other));
    let profile = drive.add_folder(PROFILE, Some(&root));
    drive.add_file("Backup_x_20261101_120000.zip", &profile, b"3.x zip");
    let mut provider = connected(&drive);
    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].files[0].name, "Backup_x_20261101_120000.zip");
    assert_eq!(
        download(&mut provider, PROFILE, "Backup_x_20261101_120000.zip"),
        b"3.x zip"
    );
    // No second root was made at the top.
    assert_eq!(
        drive
            .tree()
            .keys()
            .filter(|p| p.ends_with("SaveState Backups/"))
            .count(),
        1
    );
}

/// 3.x read only the first page of `files.list` (100 entries by default),
/// so past 100 backups or profiles the rest was invisible.
#[test]
fn differs_from_3x_listing_follows_every_page() {
    let drive = FakeDrive::start();
    drive.set_page_limit(2);
    let mut provider = connected(&drive);
    for profile in ["A", "B", "C"] {
        for day in 1..=5 {
            upload(
                &mut provider,
                profile,
                &format!("Backup_{profile}_202612{day:02}_100000.zip"),
                b"zip",
            );
        }
    }
    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 3);
    assert!(listed.iter().all(|f| f.files.len() == 5));
}

/// Two devices can create a folder with the same name at the same time:
/// Drive keeps both. 3.x used one at random and listed the others as
/// separate profiles; 4.0 reads them as one folder.
#[test]
fn differs_from_3x_folders_with_the_same_name_are_one() {
    let drive = FakeDrive::start();
    let root_a = drive.add_folder(ROOT, None);
    let root_b = drive.add_folder(ROOT, None);
    let first = drive.add_folder("P", Some(&root_a));
    let second = drive.add_folder("P", Some(&root_b));
    drive.add_file("Backup_P_20261201_100000.zip", &first, b"one");
    drive.add_file("Backup_P_20261202_100000.zip", &second, b"two");
    drive.add_file("Backup_P_20261202_100000.zip", &first, b"newer copy");
    let mut provider = connected(&drive);

    let listed = provider.list().unwrap();
    assert_eq!(listed.len(), 1);
    let names: Vec<_> = listed[0].files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Backup_P_20261201_100000.zip",
            "Backup_P_20261202_100000.zip"
        ]
    );
    assert_eq!(
        download(&mut provider, "P", "Backup_P_20261202_100000.zip"),
        b"newer copy"
    );

    // A new file goes into the oldest folder; a deletion removes every copy.
    upload(&mut provider, "P", "Backup_P_20261203_100000.zip", b"three");
    assert!(
        drive
            .tree()
            .contains_key(&format!("{ROOT}/P/Backup_P_20261203_100000.zip"))
    );
    provider
        .delete_file(&folder("P"), "Backup_P_20261202_100000.zip")
        .unwrap();
    assert_eq!(
        drive
            .tree()
            .keys()
            .filter(|p| p.ends_with("20261202_100000.zip"))
            .count(),
        0
    );
    provider.delete_folder(&folder("P")).unwrap();
    assert_eq!(provider.list().unwrap(), []);
}

/// 3.x retried a broken piece from the start of the piece (and gave up
/// after five tries); 4.0 asks Google how much arrived and sends the rest.
#[test]
fn differs_from_3x_an_interrupted_upload_resumes_where_google_stopped() {
    let drive = FakeDrive::start();
    let mut provider = provider_with(&drive, 2 * CHUNK_UNIT);
    provider.connect().unwrap();
    let content = data(5 * 256 * 1024 + 99);
    // The first piece (512 KiB) breaks after 300 KiB: Google keeps 256 KiB.
    drive.fail_next(
        "PUT /upload/drive/v3/files?",
        Fault::CutUpload { keep: 300 * 1024 },
    );
    // A later piece gets a 503.
    drive.fail_next("PUT /upload/drive/v3/files?", Fault::status(503));
    upload(&mut provider, "R", "Backup_R_20261201_100000.zip", &content);
    assert_eq!(drive.pending_faults(), 0);
    assert_eq!(
        drive
            .content(&path("R", "Backup_R_20261201_100000.zip"))
            .unwrap(),
        content
    );
    // Status questions after each failure.
    assert!(
        drive
            .log()
            .iter()
            .filter(|l| l.starts_with("PUT /upload"))
            .count()
            >= 5
    );
}

#[test]
fn an_upload_that_stops_leaves_no_file() {
    struct Failing(usize);
    impl Read for Failing {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::Error::other("cancelled"));
            }
            let n = buf.len().min(self.0);
            buf[..n].fill(1);
            self.0 -= n;
            Ok(n)
        }
    }
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    let result = provider.upload(
        &folder("S"),
        "Backup_S_20261201_100000.zip",
        &mut Failing(400 * 1024),
        1024 * 1024,
    );
    assert!(matches!(result, Err(CloudError::Io { .. })), "{result:?}");
    assert!(!drive.tree().keys().any(|p| is_zip(p)));

    // A file that got shorter while it was read.
    let result = provider.upload(
        &folder("S"),
        "Backup_S_20261202_100000.zip",
        &mut &b"short"[..],
        100,
    );
    assert!(matches!(result, Err(CloudError::Io { .. })), "{result:?}");
    assert!(!drive.tree().keys().any(|p| is_zip(p)));
}

#[test]
fn transient_answers_are_tried_again() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.fail_next(
        "POST /upload/drive/v3/files",
        Fault::Status {
            status: 429,
            reason: "rateLimitExceeded",
            retry_after: Some(0),
        },
    );
    drive.fail_next("GET /drive/v3/files?", Fault::status(500));
    drive.fail_next("POST /drive/v3/files", Fault::status(502));
    upload(&mut provider, "T", "Backup_T_20261201_100000.zip", b"zip");
    assert_eq!(drive.pending_faults(), 0);
    assert_eq!(provider.list().unwrap()[0].files.len(), 1);
}

/// 3.x retried only 408, 429 and 5xx; Google also answers rate limits
/// with `403 userRateLimitExceeded`, which is worth another try.
#[test]
fn differs_from_3x_a_rate_limit_403_is_tried_again() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.fail_next(
        "GET /drive/v3/files?",
        Fault::Status {
            status: 403,
            reason: "userRateLimitExceeded",
            retry_after: None,
        },
    );
    assert_eq!(provider.list().unwrap(), []);
    assert_eq!(drive.pending_faults(), 0);
}

#[test]
fn other_refusals_are_not_tried_again() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.fail_next(
        "POST /upload/drive/v3/files",
        Fault::Status {
            status: 403,
            reason: "storageQuotaExceeded",
            retry_after: None,
        },
    );
    let error = provider
        .upload(
            &folder("Q"),
            "Backup_Q_20261201_100000.zip",
            &mut &b"x"[..],
            1,
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("storageQuotaExceeded"),
        "{error}"
    );
    assert_eq!(drive.count("POST /upload/drive/v3/files"), 1);
}

#[test]
fn retries_give_up_in_the_end() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    for _ in 0..TEST_RETRY.attempts {
        drive.fail_next("GET /drive/v3/about", Fault::status(503));
    }
    let error = provider.quota().unwrap_err();
    assert!(error.to_string().contains("503"), "{error}");
}

#[test]
fn an_expired_access_token_is_renewed() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.expire_access_tokens();
    assert_eq!(provider.list().unwrap(), []);
    assert_eq!(drive.count("POST /token"), 2);
    // Also in the middle of an upload.
    drive.expire_access_tokens();
    drive.fail_next("PUT /upload/drive/v3/files?", Fault::status(401));
    upload(
        &mut provider,
        "E",
        "Backup_E_20261201_100000.zip",
        &data(1000),
    );
}

/// 3.x logged a generic error and showed "not connected"; 4.0 says the
/// sign-in must be done again.
#[test]
fn differs_from_3x_a_revoked_sign_in_asks_for_a_new_one() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.revoke_refresh_tokens();
    drive.expire_access_tokens();
    let error = provider.list().unwrap_err();
    assert!(
        matches!(error, CloudError::LoginNeeded(ProviderKind::GoogleDrive)),
        "{error:?}"
    );
    assert_eq!(error.code(), "cloudLoginNeeded");
    let mut fresh = GoogleDriveProvider::new(GoogleDriveOptions {
        setup: setup(&drive),
        refresh_token: Secret::new("never-issued"),
        chunk_size: None,
    });
    assert!(matches!(
        fresh.connect(),
        Err(CloudError::LoginNeeded(ProviderKind::GoogleDrive))
    ));
}

/// 3.x downloaded in pieces and started a broken piece again; 4.0 resumes
/// with `Range` from the last byte it has.
#[test]
fn differs_from_3x_an_interrupted_download_resumes() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    let content = data(700 * 1024);
    upload(&mut provider, "D", "Backup_D_20261201_100000.zip", &content);
    drive.fail_next("alt=media", Fault::CutDownload { after: 100 * 1024 });
    drive.fail_next("alt=media", Fault::status(503));
    assert_eq!(
        download(&mut provider, "D", "Backup_D_20261201_100000.zip"),
        content
    );
    assert_eq!(drive.count("alt=media"), 3);
}

#[test]
fn a_damaged_download_is_refused() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    upload(
        &mut provider,
        "D",
        "Backup_D_20261201_100000.zip",
        b"backup",
    );
    drive.fail_next("alt=media", Fault::DamagedDownload);
    let listed = provider.list_folder(&folder("D")).unwrap().unwrap();
    let mut out = Vec::new();
    let error = provider
        .download(&folder("D"), &listed.files[0], &mut out)
        .unwrap_err();
    assert!(
        matches!(error, CloudError::DamagedDownload { .. }),
        "{error:?}"
    );
}

#[test]
fn quota_comes_from_about() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.set_quota(Some(15 << 30), 5 << 30);
    assert_eq!(
        provider.quota().unwrap(),
        Some(Quota {
            total: Some(15 << 30),
            used: Some(5 << 30),
            free: Some(10 << 30),
            app_usage: None,
        })
    );
}

/// 3.x turned a missing limit into `total = 0, free = 0`.
#[test]
fn differs_from_3x_an_unlimited_account_has_no_total() {
    let drive = FakeDrive::start();
    let mut provider = connected(&drive);
    drive.set_quota(None, 123);
    let quota = provider.quota().unwrap().unwrap();
    assert_eq!(quota.total, None);
    assert_eq!(quota.free, None);
    assert_eq!(quota.used, Some(123));
}

#[test]
fn chunk_sizes_follow_the_3x_rule() {
    assert_eq!(chunk_for(1000, None), 1024 * 1024);
    assert_eq!(chunk_for(100 << 20, None), 5 << 20);
    assert_eq!(chunk_for(1 << 30, None), 8 << 20);
    assert_eq!(chunk_for(0, Some(1)), CHUNK_UNIT);
    assert_eq!(chunk_for(0, Some(CHUNK_UNIT + 1)), 2 * CHUNK_UNIT);
}

#[test]
fn query_literals_are_escaped() {
    assert_eq!(quoted("Link's \\ x"), "'Link\\'s \\\\ x'");
}

// ---- Sign-in ----

/// What a browser does with the address Google sends it back to.
fn browser_get(url: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, target) = rest.split_at(rest.find('/').unwrap());
    let mut stream = TcpStream::connect(host).unwrap();
    write!(stream, "GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

#[test]
fn sign_in_through_the_browser() {
    let drive = FakeDrive::start();
    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    let url = login.auth_url().to_owned();
    assert!(url.starts_with(&drive.authorize_url()));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("access_type=offline"));
    let back = drive.authorize(&url).unwrap();
    let base = login.redirect_uri().to_owned();
    let browser = thread::spawn(move || {
        let favicon = browser_get(&format!("{base}favicon.ico"));
        let stray = browser_get(&base);
        let wrong = browser_get(&back.replace("state=", "state=x"));
        let good = browser_get(&back);
        (favicon, stray, wrong, good)
    });
    let tokens = login
        .wait(&CancelToken::new(), Duration::from_secs(10))
        .unwrap();
    let (favicon, stray, wrong, good) = browser.join().unwrap();
    assert!(favicon.starts_with("HTTP/1.1 204"));
    assert!(stray.starts_with("HTTP/1.1 400") && stray.contains("pending"));
    assert!(wrong.starts_with("HTTP/1.1 400") && wrong.contains("another sign-in"));
    assert!(good.starts_with("HTTP/1.1 200") && good.contains("successful"));
    // The token works.
    let mut provider = GoogleDriveProvider::new(GoogleDriveOptions {
        setup: setup(&drive),
        refresh_token: tokens.refresh_token,
        chunk_size: None,
    });
    provider.connect().unwrap();
}

#[test]
fn sign_in_with_a_pasted_address() {
    let drive = FakeDrive::start();
    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    let back = drive.authorize(login.auth_url()).unwrap();
    let paste = login.paste_handle();
    assert!(paste.submit("http://127.0.0.1:1/?code=1&state=x").is_err());
    paste.submit(&back).unwrap();
    let tokens = login
        .wait(&CancelToken::new(), Duration::from_secs(10))
        .unwrap();
    assert!(!tokens.refresh_token.is_empty());
    assert_eq!(
        paste.submit(&back),
        Err(crate::google::login::PasteError::NotWaiting)
    );
}

#[test]
fn sign_in_refused_cancelled_or_timed_out() {
    let drive = FakeDrive::start();
    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    login
        .paste_handle()
        .submit(&FakeDrive::deny(login.auth_url()))
        .unwrap();
    let error = login
        .wait(&CancelToken::new(), Duration::from_secs(10))
        .unwrap_err();
    assert!(error.to_string().contains("access_denied"), "{error}");

    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    let cancel = CancelToken::new();
    cancel.cancel();
    assert!(matches!(
        login.wait(&cancel, Duration::from_secs(10)),
        Err(CloudError::Cancelled)
    ));

    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    let error = login
        .wait(&CancelToken::new(), Duration::from_millis(100))
        .unwrap_err();
    assert!(error.to_string().contains("timed out"), "{error}");
}

/// Google lets the user untick single permissions on the consent page.
/// 3.x accepted such a sign-in and failed later on the first request;
/// 4.0 says so right away.
#[test]
fn differs_from_3x_a_sign_in_without_drive_access_fails() {
    let drive = FakeDrive::start();
    drive.set_granted_scope("openid");
    let login = GoogleLogin::start(&setup(&drive)).unwrap();
    let back = drive.authorize(login.auth_url()).unwrap();
    login.paste_handle().submit(&back).unwrap();
    let error = login
        .wait(&CancelToken::new(), Duration::from_secs(10))
        .unwrap_err();
    assert!(error.to_string().contains("not allowed"), "{error}");
}

/// The code alone is not enough: the fake checks the PKCE verifier (and
/// the redirect address) like Google, so a code taken by another program
/// is useless without the verifier only this attempt knows.
#[test]
fn differs_from_3x_the_sign_in_uses_pkce() {
    let drive = FakeDrive::start();
    let one = GoogleLogin::start(&setup(&drive)).unwrap();
    let two = GoogleLogin::start(&setup(&drive)).unwrap();
    // A code issued for attempt one, presented by attempt two (with the
    // right state for two): Google refuses it.
    let code_for_one = drive.authorize(one.auth_url()).unwrap();
    let code = code_for_one
        .split(['?', '&'])
        .find_map(|p| p.strip_prefix("code="))
        .unwrap()
        .to_owned();
    let state_two = two
        .auth_url()
        .split(['?', '&'])
        .find_map(|p| p.strip_prefix("state="))
        .unwrap()
        .to_owned();
    two.paste_handle()
        .submit(&format!(
            "{}?code={code}&state={state_two}",
            two.redirect_uri()
        ))
        .unwrap();
    let error = two
        .wait(&CancelToken::new(), Duration::from_secs(10))
        .unwrap_err();
    assert!(matches!(error, CloudError::LoginFailed(_)), "{error:?}");
}
