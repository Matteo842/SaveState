//! `parity-ps2mc`: runs the 3.x PS2 memory card code (mymc+) as a black-box
//! oracle and saves what it does, for the tests of `ss-ps2mc` and of the
//! PCSX2 handler in `ss-engine`:
//!
//! - `rust/tests/fixtures/ps2mc/cards/*.ps2.zip`: synthetic memory cards with
//!   fake saves, built by mymc+;
//! - `rust/tests/fixtures/ps2mc/sources/*.zip`: the save folders the restore
//!   cases put back into a card;
//! - `rust/tests/parity/ps2mc/ps2mc.json`: the 3.x listing and extraction of
//!   every card, and the SHA-256 of every card after a 3.x restore;
//! - `rust/target/ps2mc-oracle/*.ps2` (not committed): the cards after each
//!   3.x restore, to compare bytes by hand when a test fails.
//!
//! Python writes only inside its sandbox (`rust/target/ps2mc-sandbox/`, user
//! folders pointed there) and the output folders above; the script checks
//! both before writing. The Rust tests never run Python.

use std::fs;
use std::path::Path;
use std::process::Command;

pub struct Options {
    python: String,
    keep_sandbox: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            python: "python".to_owned(),
            keep_sandbox: false,
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--python" => {
                    options
                        .python
                        .clone_from(args.next().ok_or("--python needs a value")?);
                }
                "--keep-sandbox" => options.keep_sandbox = true,
                other => return Err(format!("unknown option for parity-ps2mc: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_ps2mc.py");
    let fixtures = workspace.join("tests").join("fixtures").join("ps2mc");
    let parity = workspace.join("tests").join("parity").join("ps2mc");
    let debug = workspace.join("target").join("ps2mc-oracle");
    let sandbox = workspace.join("target").join("ps2mc-sandbox");

    for folder in [&sandbox, &debug] {
        if folder.exists() {
            fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
    }
    for folder in [
        "localappdata",
        "appdata",
        "temp",
        "home",
        "xdg-data",
        "xdg-config",
    ] {
        fs::create_dir_all(sandbox.join(folder)).map_err(|e| e.to_string())?;
    }

    let output = Command::new(&options.python)
        .arg("-B")
        .arg(&script)
        .arg(repo)
        .arg(&sandbox)
        .arg(&fixtures)
        .arg(&parity)
        .arg(&debug)
        .current_dir(&sandbox)
        .env_remove("PYTHONPATH")
        .env("PYTHONUTF8", "1")
        .env("LOCALAPPDATA", sandbox.join("localappdata"))
        .env("APPDATA", sandbox.join("appdata"))
        .env("TEMP", sandbox.join("temp"))
        .env("TMP", sandbox.join("temp"))
        .env("TMPDIR", sandbox.join("temp"))
        .env("HOME", sandbox.join("home"))
        .env("USERPROFILE", sandbox.join("home"))
        .env("XDG_DATA_HOME", sandbox.join("xdg-data"))
        .env("XDG_CONFIG_HOME", sandbox.join("xdg-config"))
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_ps2mc.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!("wrote {}", parity.join("ps2mc.json").display());
    println!("wrote {}", fixtures.display());
    println!("cards after each 3.x restore: {}", debug.display());
    if !options.keep_sandbox {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    Ok(())
}
