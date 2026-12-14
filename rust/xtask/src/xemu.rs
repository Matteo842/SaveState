//! `parity-xemu`: runs the 3.x xemu code (`emulator_utils/xemu_lab`) as a
//! black-box oracle and saves what it does, for the tests of `ss-xemu` and
//! of the xemu handler in `ss-engine`:
//!
//! - `rust/tests/fixtures/xemu/*.qcow2.gz`: synthetic xemu disks (QCOW2 with
//!   a FATX E partition and fake saves), built by the script's own writer;
//! - `rust/tests/parity/xemu/xemu.json`: the 3.x title list and files of
//!   every disk, its backups (XBSV SHA-256 and sidecar) and its restores
//!   (report or error, SHA-256 of the disk after);
//! - `rust/tests/parity/xemu/backup_3x.zip`: a 3.x SaveState zip of an xemu
//!   title;
//! - `rust/target/xemu-oracle/` (not committed): the 3.x XBSV files and the
//!   disks after each restore, to compare bytes by hand when a test fails.
//!
//! Python writes only inside its sandbox (`rust/target/xemu-sandbox/`, user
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
                other => return Err(format!("unknown option for parity-xemu: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_xemu.py");
    let fixtures = workspace.join("tests").join("fixtures").join("xemu");
    let parity = workspace.join("tests").join("parity").join("xemu");
    let debug = workspace.join("target").join("xemu-oracle");
    let sandbox = workspace.join("target").join("xemu-sandbox");

    // Third-party packages (PySide6 for the 3.x zip) live in the real user
    // site, which is not found once APPDATA points into the sandbox.
    let user_site = python_user_site(&options.python)?;
    for folder in [&sandbox, &debug, &fixtures] {
        if folder.exists() {
            fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
    }
    for folder in [
        "config",
        "backups",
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
        .arg(&user_site)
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
            "parity_xemu.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!("wrote {}", parity.join("xemu.json").display());
    println!("wrote {}", parity.join("backup_3x.zip").display());
    println!("wrote {}", fixtures.display());
    println!(
        "3.x XBSV files and disks after each restore: {}",
        debug.display()
    );
    if !options.keep_sandbox {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    Ok(())
}

/// The user site-packages of the real Python, asked before the user
/// folders are redirected.
fn python_user_site(python: &str) -> Result<String, String> {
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
