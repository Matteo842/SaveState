//! The updater against a fake GitHub on 127.0.0.1 (`ss_updater::testing`).
//! Every program that is "replaced" is a file in a temporary folder;
//! the real GitHub is never asked (test builds refuse other addresses).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ss_updater::testing::{self, FakeGitHub, Reply, TEST_PUBLIC_KEY, TestKey};
use ss_updater::{
    CancelToken, InstallTarget, Package, Restart, UpdateError, Updater, UpdaterConfig,
    cleanup_after_update,
};

const OLD: &[u8] = b"old SaveState program";

fn config(server: &FakeGitHub, current: &str) -> UpdaterConfig {
    UpdaterConfig {
        api_base: server.api_base(),
        repo: ss_updater::GITHUB_REPO.to_owned(),
        current_version: current.to_owned(),
        public_key: Some(TEST_PUBLIC_KEY.to_owned()),
        check_authenticode: false,
    }
}

/// The package of this system and a program file for it in `dir`.
fn target(dir: &Path) -> InstallTarget {
    let (name, package) = if cfg!(windows) {
        ("SaveState.exe", Package::WindowsZip)
    } else {
        ("SaveState_v4.0.0.AppImage", Package::AppImage)
    };
    let program = dir.join(name);
    fs::write(&program, OLD).expect("old program");
    InstallTarget { program, package }
}

/// Publishes `tag` for this system with `program` inside.
fn publish(server: &FakeGitHub, tag: &str, program: &[u8]) {
    if cfg!(windows) {
        server.publish_windows(tag, program);
    } else {
        server.publish_appimage(tag, program);
    }
}

/// The release file name of this system for `tag`.
fn asset_name(tag: &str) -> String {
    let package = if cfg!(windows) {
        Package::WindowsZip
    } else {
        Package::AppImage
    };
    package.asset_name(tag)
}

/// The file contents of this system's release for `program`.
fn release_file(program: &[u8]) -> Vec<u8> {
    if cfg!(windows) {
        testing::windows_zip(program)
    } else {
        program.to_vec()
    }
}

/// Bytes that do not compress (so a zip of them stays as big).
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_u32;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The names, once only one is left or after five seconds. When a program
/// that just ran is deleted, another one (an antivirus, for example) may
/// put an empty `SAVESTATE.EXE.FAILED.tmp` there for some milliseconds. A
/// file the updater forgets never goes away, so the test still sees it.
fn names_once_quiet(dir: &Path) -> Vec<String> {
    let begin = std::time::Instant::now();
    loop {
        let names = names_in(dir);
        if names.len() <= 1 || begin.elapsed() > Duration::from_secs(5) {
            return names;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The old program is untouched and nothing was left next to it.
fn assert_untouched(target: &InstallTarget) {
    assert_eq!(fs::read(&target.program).expect("program"), OLD);
    let dir = target.program.parent().expect("dir");
    let name = target
        .program
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(names_in(dir), [name]);
}

fn prepare_error(server: &FakeGitHub, target: &InstallTarget) -> UpdateError {
    let updater = Updater::new(config(server, "4.0.0"));
    let outcome = updater.check().expect("check");
    updater
        .prepare(&outcome.latest, target, &mut |_| {}, &CancelToken::new())
        .expect_err("prepare must fail")
}

#[test]
fn a_newer_release_is_offered() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let outcome = Updater::new(config(&server, "4.0.0"))
        .check()
        .expect("check");
    assert!(outcome.newer);
    assert_eq!(outcome.latest.tag_name, "v4.1");
    assert_eq!(outcome.current, "4.0.0");
    assert_eq!(server.requests(), [FakeGitHub::latest_path()]);
}

#[test]
fn older_or_equal_releases_are_not_offered() {
    let server = FakeGitHub::start();
    for (latest, current) in [
        ("v4.0", "4.0.0"),
        ("v4.0.0", "4.0.0"),
        ("v3.4", "4.0.0"),
        ("v4.0.0", "4.0.1"),
        ("v4.0b", "4.0.1"),
    ] {
        publish(&server, latest, b"x");
        let outcome = Updater::new(config(&server, current))
            .check()
            .expect("check");
        assert!(!outcome.newer, "{latest} vs {current}");
    }
}

#[test]
fn a_beta_user_is_offered_the_stable_release() {
    let server = FakeGitHub::start();
    publish(&server, "v4.0.0", b"x");
    let outcome = Updater::new(config(&server, "4.0.0-beta.2"))
        .check()
        .expect("check");
    assert!(outcome.newer);
}

#[test]
fn pre_releases_are_ignored() {
    let server = FakeGitHub::start();
    // Marked as pre-release (releases/latest should never give one).
    server.publish("v9.0", true, &[]);
    assert!(
        !Updater::new(config(&server, "4.0.0"))
            .check()
            .expect("check")
            .newer
    );
    // A pre-release tag on a release not marked as one.
    server.publish("v9.0.0-beta.1", false, &[]);
    assert!(
        !Updater::new(config(&server, "4.0.0"))
            .check()
            .expect("check")
            .newer
    );
}

#[test]
fn no_release_rate_limit_and_bad_tags_are_errors() {
    let server = FakeGitHub::start();
    let updater = Updater::new(config(&server, "4.0.0"));
    assert!(matches!(updater.check(), Err(UpdateError::NoRelease)));
    server.serve(&FakeGitHub::latest_path(), Reply::status(403));
    assert!(matches!(updater.check(), Err(UpdateError::RateLimited)));
    server.serve(&FakeGitHub::latest_path(), Reply::status(500));
    assert!(matches!(
        updater.check(),
        Err(UpdateError::Status { status: 500, .. })
    ));
    server.serve(&FakeGitHub::latest_path(), Reply::ok("not json"));
    assert!(matches!(updater.check(), Err(UpdateError::BadAnswer(_))));
    server.publish("#42", false, &[]);
    assert!(matches!(
        updater.check(),
        Err(UpdateError::UnknownVersion(_))
    ));
}

#[test]
fn differs_from_3x_a_tag_that_is_not_a_version_is_not_offered() {
    // 3.x: "could not parse tags ... falling back to 'different means update'".
    let server = FakeGitHub::start();
    server.publish("...", false, &[]);
    assert!(matches!(
        Updater::new(config(&server, "4.0.0")).check(),
        Err(UpdateError::UnknownVersion(tag)) if tag == "..."
    ));
}

#[test]
fn a_verified_update_replaces_the_program() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new SaveState program");
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let updater = Updater::new(config(&server, "4.0.0"));
    let outcome = updater.check().expect("check");
    let mut seen = Vec::new();
    let prepared = updater
        .prepare(
            &outcome.latest,
            &target,
            &mut |p| seen.push(p),
            &CancelToken::new(),
        )
        .expect("prepare");
    assert_eq!(prepared.tag(), "v4.1");
    // Staged next to the program, the program itself untouched.
    assert_eq!(prepared.staged_path().parent(), target.program.parent());
    assert_eq!(fs::read(&target.program).expect("program"), OLD);
    let last = seen.last().expect("progress");
    assert_eq!(last.done, last.total);
    assert!(last.total > 0);

    let swapped = updater.install(prepared, &Restart::No).expect("install");
    assert_eq!(
        fs::read(&target.program).expect("new"),
        b"new SaveState program"
    );
    assert_eq!(fs::read(&swapped.backup).expect("old kept"), OLD);
    assert_eq!(
        cleanup_after_update(&target.program, Duration::ZERO),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        names_in(dir.path()),
        [target
            .program
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned()]
    );
}

#[test]
fn a_missing_file_is_reported_before_any_download() {
    let server = FakeGitHub::start();
    server.publish(
        "v4.1",
        false,
        &[("SaveState_v4.1_Linux.tar.xz", b"x".to_vec())],
    );
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(matches!(error, UpdateError::Asset(_)), "{error}");
    assert_eq!(error.code(), "updateNoAsset");
    assert_eq!(server.requests(), [FakeGitHub::latest_path()]);
    assert_untouched(&target);
}

#[test]
fn an_unsigned_file_is_never_downloaded() {
    let server = FakeGitHub::start();
    let name = asset_name("v4.1");
    server.publish("v4.1", false, &[(&name, release_file(b"new"))]);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert_eq!(error.code(), "updateUnsigned", "{error}");
    assert_eq!(server.requests(), [FakeGitHub::latest_path()]);
    assert_untouched(&target);
}

/// Publishes the file for `program` with `signature` as its `.minisig`.
fn publish_with_signature(server: &FakeGitHub, program: &[u8], signature: String) {
    let name = asset_name("v4.1");
    server.publish(
        "v4.1",
        false,
        &[
            (&name, release_file(program)),
            (&format!("{name}.minisig"), signature.into_bytes()),
        ],
    );
}

#[test]
fn a_bad_signature_changes_nothing() {
    let server = FakeGitHub::start();
    let name = asset_name("v4.1");
    // Signed: another file.
    let signature = testing::sign(&release_file(b"the real one"), &name);
    publish_with_signature(&server, b"something else", signature);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(matches!(error, UpdateError::BadSignature { .. }), "{error}");
    assert_untouched(&target);
}

#[test]
fn a_signature_by_another_key_changes_nothing() {
    let server = FakeGitHub::start();
    let name = asset_name("v4.1");
    let file = release_file(b"new");
    let signature = testing::sign_with(TestKey::Other, &file, &format!("timestamp:0\tfile:{name}"));
    publish_with_signature(&server, b"new", signature);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(matches!(error, UpdateError::BadSignature { .. }), "{error}");
    assert_untouched(&target);
}

#[test]
fn a_signature_for_another_file_name_changes_nothing() {
    // A valid signature of an older release served under the new name.
    let server = FakeGitHub::start();
    let file = release_file(b"old release");
    let signature = testing::sign(&file, &asset_name("v4.0"));
    publish_with_signature(&server, b"old release", signature);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(matches!(error, UpdateError::WrongFile { .. }), "{error}");
    // No file name in the trusted comment at all.
    let signature = testing::sign_with(TestKey::Test, &file, "timestamp:0");
    publish_with_signature(&server, b"old release", signature);
    assert!(matches!(
        prepare_error(&server, &target),
        UpdateError::WrongFile { .. }
    ));
    assert_untouched(&target);
}

#[test]
fn a_garbled_signature_file_changes_nothing() {
    let server = FakeGitHub::start();
    publish_with_signature(&server, b"new", "not a minisign signature".to_owned());
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    assert!(matches!(
        prepare_error(&server, &target),
        UpdateError::BadSignature { .. }
    ));
    assert_untouched(&target);
}

#[test]
fn a_cut_download_changes_nothing() {
    let server = FakeGitHub::start();
    let program = noise(300_000);
    publish(&server, "v4.1", &program);
    let name = asset_name("v4.1");
    let mut reply = Reply::ok(release_file(&program));
    reply.cut_after = Some(100_000);
    server.serve(&format!("/download/v4.1/{name}"), reply);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(
        matches!(
            error,
            UpdateError::Network { .. } | UpdateError::SizeMismatch { .. }
        ),
        "{error}"
    );
    assert_untouched(&target);
}

#[test]
fn a_file_of_another_size_changes_nothing() {
    // GitHub's size says one thing, the server sends a shorter file whole.
    let server = FakeGitHub::start();
    publish(&server, "v4.1", &vec![7u8; 50_000]);
    let name = asset_name("v4.1");
    server.serve(
        &format!("/download/v4.1/{name}"),
        Reply::ok(b"short".to_vec()),
    );
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let error = prepare_error(&server, &target);
    assert!(matches!(error, UpdateError::SizeMismatch { .. }), "{error}");
    assert_untouched(&target);
}

#[test]
fn cancel_stops_the_download_and_changes_nothing() {
    let server = FakeGitHub::start();
    let big = noise(2_000_000);
    publish(&server, "v4.1", &big);
    let name = asset_name("v4.1");
    let mut reply = Reply::ok(release_file(&big));
    reply.slow = true;
    server.serve(&format!("/download/v4.1/{name}"), reply);
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let updater = Updater::new(config(&server, "4.0.0"));
    let outcome = updater.check().expect("check");
    let cancel = CancelToken::new();
    let error = updater
        .prepare(
            &outcome.latest,
            &target,
            &mut |progress| {
                if progress.done > 0 {
                    cancel.cancel();
                }
            },
            &cancel,
        )
        .expect_err("cancelled");
    assert!(matches!(error, UpdateError::Cancelled), "{error}");
    assert_untouched(&target);
}

#[test]
fn a_build_without_key_downloads_nothing() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"new");
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let mut config = config(&server, "4.0.0");
    config.public_key = None;
    let updater = Updater::new(config);
    let outcome = updater.check().expect("the check still works");
    let error = updater
        .prepare(&outcome.latest, &target, &mut |_| {}, &CancelToken::new())
        .expect_err("no key");
    assert!(matches!(error, UpdateError::NoPublicKey));
    assert_eq!(error.code(), "updateNoKey");
    assert!(error.to_string().contains("SAVESTATE_MINISIGN_PUBLIC_KEY"));
    assert_eq!(server.requests(), [FakeGitHub::latest_path()]);
    assert_untouched(&target);
}

#[test]
fn test_builds_refuse_addresses_outside_this_computer() {
    let mut config = config(&FakeGitHub::start(), "4.0.0");
    config.api_base = ss_updater::GITHUB_API.to_owned();
    let error = Updater::new(config).check().expect_err("refused");
    assert!(matches!(error, UpdateError::RefusedAddress(_)), "{error}");
}

#[cfg(windows)]
#[test]
fn windows_an_update_without_authenticode_changes_nothing() {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", b"MZ unsigned program");
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let mut config = config(&server, "4.0.0");
    config.check_authenticode = true;
    let updater = Updater::new(config);
    let outcome = updater.check().expect("check");
    let error = updater
        .prepare(&outcome.latest, &target, &mut |_| {}, &CancelToken::new())
        .expect_err("unsigned");
    assert!(matches!(error, UpdateError::Authenticode { .. }), "{error}");
    assert_untouched(&target);
}

// --- Restart: the fake app plays the new SaveState ---

fn fake_app() -> Vec<u8> {
    fs::read(env!("CARGO_BIN_EXE_ss-updater-fake-app")).expect("fake app")
}

fn install_fake_app(
    mode: &str,
    timeout: Duration,
) -> (
    tempfile::TempDir,
    PathBuf,
    Result<ss_updater::Swapped, UpdateError>,
) {
    let server = FakeGitHub::start();
    publish(&server, "v4.1", &fake_app());
    let dir = tempfile::tempdir().expect("dir");
    let target = target(dir.path());
    let updater = Updater::new(config(&server, "4.0.0"));
    let outcome = updater.check().expect("check");
    let prepared = updater
        .prepare(&outcome.latest, &target, &mut |_| {}, &CancelToken::new())
        .expect("prepare");
    let restart = Restart::AndConfirm {
        args: vec![OsString::from(mode)],
        timeout,
    };
    let result = updater.install(prepared, &restart);
    (dir, target.program, result)
}

#[test]
fn the_new_program_confirms_its_start() {
    let (dir, program, result) = install_fake_app("ok", Duration::from_secs(30));
    let swapped = result.expect("installed");
    assert_eq!(fs::read(&program).expect("new"), fake_app());
    assert_eq!(fs::read(&swapped.backup).expect("old"), OLD);
    drop(dir);
}

#[test]
fn a_new_program_that_exits_is_rolled_back() {
    let (dir, program, result) = install_fake_app("fail", Duration::from_secs(30));
    let error = result.expect_err("rolled back");
    assert!(matches!(error, UpdateError::DidNotStart(_)), "{error}");
    assert_eq!(fs::read(&program).expect("old back"), OLD);
    let name = program
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(names_once_quiet(dir.path()), [name]);
}

#[test]
fn a_new_program_that_never_answers_is_rolled_back() {
    let (dir, program, result) = install_fake_app("hang", Duration::from_secs(2));
    let error = result.expect_err("rolled back");
    assert!(matches!(error, UpdateError::DidNotStart(_)), "{error}");
    assert_eq!(fs::read(&program).expect("old back"), OLD);
    drop(dir);
}
