//! `parity-bup`: runs the 3.x Saturn backup RAM code
//! (`emulator_utils/ymir_manager.py`) as a black-box oracle and saves what
//! it does, for the tests of `ss-saturn-bup` and of the Ymir handler in
//! `ss-engine`:
//!
//! - `rust/tests/fixtures/saturn-bup/rams/*.bin.zip`: synthetic backup RAM
//!   images (internal, cartridges, interleaved, damaged) with fake saves,
//!   built by the script's own writer (a port of Ymir's);
//! - `rust/tests/fixtures/saturn-bup/bups/*.bup`: the saves the restore
//!   cases import;
//! - `rust/tests/parity/saturn-bup/bup.json`: the 3.x listing and `.bup`
//!   of every save, and the image after every 3.x import;
//! - `rust/tests/parity/saturn-bup/backup_3x.zip`: a 3.x SaveState zip of
//!   a Ymir profile;
//! - `rust/tests/parity/saturn-bup/backup_4x.zip` and `restore_4x.json`: a
//!   backup made by the 4.0 engine here, and what the 3.x restore does
//!   with it;
//! - `rust/target/bup-oracle/` (not committed): the images after each 3.x
//!   import, to compare bytes by hand when a test fails.
//!
//! Python writes only inside its sandbox (`rust/target/bup-sandbox/`, user
//! folders pointed there) and the output folders above; the script checks
//! both before writing. The Rust tests never run Python.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use jiff::ZonedDateTime;
use ss_archive::NoObserver;
use ss_engine::{AppContext, BackupOptions, Clock, Trigger, plan_backup, run_backup};
use ss_model::{
    EmulatorSave, FolderName, Overrides, Profile, ProfileId, ProfileKind, ProfileSet, SaveProfile,
    SaveSource, Settings,
};
use ss_store::LockedBackups;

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
                other => return Err(format!("unknown option for parity-bup: {other}")),
            }
        }
        Ok(options)
    }
}

struct Folders {
    repo: PathBuf,
    script: PathBuf,
    fixtures: PathBuf,
    parity: PathBuf,
    debug: PathBuf,
    sandbox: PathBuf,
    user_site: String,
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let folders = Folders {
        repo: workspace
            .parent()
            .ok_or("rust/ has no parent folder")?
            .to_path_buf(),
        script: xtask.join("python").join("parity_bup.py"),
        fixtures: workspace.join("tests").join("fixtures").join("saturn-bup"),
        parity: workspace.join("tests").join("parity").join("saturn-bup"),
        debug: workspace.join("target").join("bup-oracle"),
        sandbox: workspace.join("target").join("bup-sandbox"),
        // Third-party packages (PySide6 for the 3.x zip) live in the real
        // user site, which is not found once APPDATA points into the sandbox.
        user_site: python_user_site(&options.python)?,
    };
    for folder in [&folders.sandbox, &folders.debug, &folders.fixtures] {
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
        fs::create_dir_all(folders.sandbox.join(folder)).map_err(|e| e.to_string())?;
    }

    python(options, &folders, "oracle", &[])?;
    let zip_4x = backup_4x(&folders)?;
    python(options, &folders, "restore-4x", &[zip_4x.as_os_str()])?;

    println!("wrote {}", folders.parity.display());
    println!("wrote {}", folders.fixtures.display());
    println!("images after each 3.x import: {}", folders.debug.display());
    if !options.keep_sandbox {
        fs::remove_dir_all(&folders.sandbox)
            .map_err(|e| format!("{}: {e}", folders.sandbox.display()))?;
    }
    Ok(())
}

fn python(
    options: &Options,
    folders: &Folders,
    mode: &str,
    extra: &[&std::ffi::OsStr],
) -> Result<(), String> {
    let sandbox = &folders.sandbox;
    let output = Command::new(&options.python)
        .arg("-B")
        .arg(&folders.script)
        .arg(mode)
        .arg(&folders.repo)
        .arg(sandbox)
        .arg(&folders.user_site)
        .arg(&folders.fixtures)
        .arg(&folders.parity)
        .arg(&folders.debug)
        .args(extra)
        .current_dir(sandbox)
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
            "parity_bup.py {mode} failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

/// The fixed time of the 4.0 backup.
struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> ZonedDateTime {
        "2026-12-20T11:30:00+01:00[+01:00]"
            .parse()
            .expect("a valid time")
    }
}

/// A backup of `NIGHTS_DATA` from the `basic` image, made by the 4.0
/// engine inside the sandbox. Returns the zip.
fn backup_4x(folders: &Folders) -> Result<PathBuf, String> {
    let fixture = folders.fixtures.join("rams").join("basic.bin.zip");
    let mut zip = zip::ZipArchive::new(File::open(&fixture).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut image = Vec::new();
    zip.by_index(0)
        .map_err(|e| e.to_string())?
        .read_to_end(&mut image)
        .map_err(|e| e.to_string())?;
    let saves = folders.sandbox.join("backup4x");
    fs::create_dir_all(&saves).map_err(|e| e.to_string())?;
    let backup_ram = saves.join("bup-int.bin");
    fs::write(&backup_ram, image).map_err(|e| e.to_string())?;

    let name = "NiGHTS";
    let id = ProfileId::random();
    let mut profiles = ProfileSet::default();
    profiles.profiles.push(Profile {
        id,
        name: name.to_owned(),
        kind: ProfileKind::Saves(SaveProfile {
            backup_folder: FolderName::from_profile_name(name),
            source: SaveSource::Emulator(EmulatorSave::YmirBup {
                backup_ram,
                save_id: "NIGHTS_DATA".to_owned(),
            }),
            overrides: Overrides::default(),
            auto_backup: None,
        }),
        extra: serde_json::Map::new(),
    });
    let settings = Settings::defaults(folders.sandbox.join("backups"));
    let ctx = AppContext::new(settings, profiles, LockedBackups::Known(BTreeMap::new()))
        .with_clock(FixedClock);
    let plan = plan_backup(&ctx, &[id], Trigger::Cli, BackupOptions::default())
        .map_err(|e| e.to_string())?;
    if let Some(skipped) = plan.skipped.first() {
        return Err(format!("4.0 backup refused: {}", skipped.problem));
    }
    let outcome = run_backup(&ctx, &plan, &mut NoObserver)
        .into_iter()
        .next()
        .ok_or("4.0 backup made nothing")?;
    let done = outcome.result.map_err(|e| e.to_string())?;
    Ok(done.written.path)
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
