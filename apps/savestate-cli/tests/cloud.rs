//! `savestate-cli cloud ...` on a temporary sandbox and a local `WebDAV`
//! server that asks for a password. `--sandbox` keeps the password in
//! memory for the run: the system keychain is never touched, so each run
//! that needs it reads it again from stdin.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::json;
use ss_cloud_testkit::WebDavServer;
use ss_service::SANDBOX_MARKER_FILE_NAME;

fn run(root: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
        .arg("--config-dir")
        .arg(root.join("config"))
        .arg("--sandbox")
        .arg(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("savestate-cli");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("output")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn configure_without_the_password_on_the_command_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    fs::create_dir_all(root.join("config")).expect("mkdir");
    fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
    let settings = json!({
        "backup_base_dir": root.join("backups"),
        "check_free_space_enabled": false
    });
    fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::with_login(remote.path(), "bob", "s3cret word");

    let url = format!("webdav_url={}", server.url());
    let output = run(
        root,
        &[
            "cloud",
            "configure",
            "webdav",
            "--set",
            &url,
            "--set",
            "webdav_username=bob",
            "--password-stdin",
        ],
        "s3cret word\n",
    );
    assert!(output.status.success(), "{}", text(&output));
    let saved = fs::read_to_string(root.join("config/cloud_settings.json")).expect("saved");
    assert!(saved.contains("\"active_provider\": \"webdav\""));
    assert!(!saved.contains("s3cret"), "no password in the file");
    assert!(
        !text(&output).contains("s3cret"),
        "no password in the output"
    );

    // A new run: the sandbox kept the password in memory only.
    let output = run(root, &["cloud", "list"], "");
    assert!(!output.status.success());
    assert!(
        text(&output).contains("cloudMissingPassword"),
        "{}",
        text(&output)
    );

    let output = run(root, &["cloud", "status"], "");
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("Provider: webdav"));

    let output = run(root, &["cloud", "delete", "Nothing"], "");
    assert!(output.status.success());
    assert!(text(&output).contains("Nothing was changed"));
}

/// A developer build has no Google client compiled in: Google Drive says so
/// clearly instead of failing somewhere later. (Skipped in a build made with
/// `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON`, where a real sign-in would start.)
#[test]
fn google_drive_without_client_in_the_build() {
    if option_env!("SAVESTATE_GOOGLE_CLIENT_SECRET_JSON").is_some() {
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    fs::create_dir_all(root.join("config")).expect("mkdir");
    fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
    let settings = json!({
        "backup_base_dir": root.join("backups"),
        "check_free_space_enabled": false
    });
    fs::write(root.join("config/settings.json"), settings.to_string()).expect("settings");
    fs::write(
        root.join("config/cloud_settings.json"),
        json!({"active_provider": "google_drive"}).to_string(),
    )
    .expect("cloud settings");

    let output = run(root, &["cloud", "status"], "");
    let shown = text(&output);
    assert!(shown.contains("not available in this build"), "{shown}");

    let output = run(
        root,
        &["cloud", "configure", "google-drive", "--no-browser"],
        "",
    );
    assert!(!output.status.success());
    let shown = text(&output);
    assert!(shown.contains("no Google client ID"), "{shown}");
    assert!(shown.contains("cloudNoGoogleClient"), "{shown}");

    // Nothing was ever signed in: logging out is not an error.
    let output = run(root, &["cloud", "logout"], "");
    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    assert!(
        shown.contains("No Google Drive sign-in was stored"),
        "{shown}"
    );
}
