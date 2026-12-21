//! `parity-updater`: runs the 3.x updater's pure functions
//! (`_compare_tags`, `_pick_release_asset` in `managers/update_manager.py`)
//! as a black-box oracle and saves their answers for the tests of
//! `ss-updater`:
//!
//! - `rust/tests/parity/updater/updater.json`: the order of every pair of
//!   a fixed list of tags, and the asset 3.x picks on Windows and Linux
//!   for fixed asset lists.
//!
//! No network call and no download: only the two pure functions run, in a
//! sandbox (`rust/target/updater-sandbox/`, user folders pointed there).
//! The Rust tests never run Python.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::platform::python_user_site;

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
                other => return Err(format!("unknown option for parity-updater: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_updater.py");
    let parity = workspace.join("tests").join("parity").join("updater");
    let out_file = parity.join("updater.json");
    let sandbox = workspace.join("target").join("updater-sandbox");
    // PySide6 (imported by the 3.x update manager) lives in the real user
    // site, which is not found once APPDATA points into the sandbox.
    let user_site = python_user_site(&options.python)?;

    if sandbox.exists() {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    for folder in ["localappdata", "appdata", "temp", "home"] {
        fs::create_dir_all(sandbox.join(folder)).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&parity).map_err(|e| e.to_string())?;

    let output = Command::new(&options.python)
        .arg("-B")
        .arg(&script)
        .arg(repo)
        .arg(&sandbox)
        .arg(&user_site)
        .arg(&out_file)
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
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_updater.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!("wrote {}", out_file.display());
    if !options.keep_sandbox {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    Ok(())
}
