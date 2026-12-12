//! Runs the real `savestate-cli` binary and checks its output.

use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_savestate-cli"))
}

#[test]
fn version_prints_package_version() {
    let output = cli().arg("--version").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("savestate-cli {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn no_arguments_prints_usage() {
    let output = cli().output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("Usage: savestate-cli"));
}

#[test]
fn unknown_argument_fails_with_exit_code_2() {
    let output = cli().arg("--does-not-exist").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("unknown argument: --does-not-exist"));
}
