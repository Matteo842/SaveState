//! `parity-platform`: runs the 3.x shortcut, launcher script and autostart
//! code (`common/shortcut_utils.py`, `common/autostart_utils.py`) as a
//! black-box oracle and saves the text it writes, for the tests of
//! `ss-platform`:
//!
//! - `rust/tests/parity/platform/platform.json`: shortcut file names, the
//!   Playnite line, the Heroic `.bat`/`.sh` files, the Linux desktop
//!   shortcut and the autostart entry, for fixed program paths and names.
//!
//! Python writes only inside its sandbox (`rust/target/platform-sandbox/`,
//! user folders pointed there) and the output file; the script checks both.
//! The real desktop, registry and autostart folder are never touched. The
//! Rust tests never run Python.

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
                other => return Err(format!("unknown option for parity-platform: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_platform.py");
    let parity = workspace.join("tests").join("parity").join("platform");
    let out_file = parity.join("platform.json");
    let sandbox = workspace.join("target").join("platform-sandbox");
    // PySide6 (imported by the 3.x update manager) lives in the real user
    // site, which is not found once APPDATA points into the sandbox.
    let user_site = python_user_site(&options.python)?;

    if sandbox.exists() {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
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
        .env("XDG_DATA_HOME", sandbox.join("xdg-data"))
        .env("XDG_CONFIG_HOME", sandbox.join("xdg-config"))
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_platform.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!("wrote {}", out_file.display());
    if !options.keep_sandbox {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    Ok(())
}

pub(crate) fn python_user_site(python: &str) -> Result<String, String> {
    let output = Command::new(python)
        .args(["-c", "import site; print(site.getusersitepackages())"])
        .output()
        .map_err(|e| format!("cannot start {python}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{python} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
