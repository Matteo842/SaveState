//! `parity-emulators`: runs the 3.x emulator code as a black-box oracle
//! and saves what it does, for the tests of `ss-emulators`:
//!
//! - builds every world of `rust/tests/fixtures/emulators/<family>/cases.json`
//!   on disk with `ss_emulators::fixture::build_world` (synthetic emulator
//!   folders: portable, `AppData`, Linux XDG and Flatpak, config files);
//! - runs `rust/xtask/python/parity_emulators.py`, which calls the real
//!   3.x recognition and finders on those trees;
//! - writes `rust/tests/parity/emulators/<family>/<world>.json`, with the
//!   world's root (`worlds/w01`, `w02`, ...) replaced by `<ROOT>`.
//!
//! Python writes only inside its sandbox (`rust/target/emulators-sandbox/`,
//! user folders pointed there) and the output folder; the script checks
//! both. The Rust tests never run Python: they build the same trees and
//! compare.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// Families with fixtures (`rust/tests/fixtures/emulators/<family>/`).
const FAMILIES: [&str; 26] = [
    "yuzu",
    "shadps4",
    "kyty",
    "ppsspp",
    "rpcs3",
    "vita3k",
    "ryujinx",
    "citra",
    "dolphin",
    "cemu",
    "mgba",
    "snes9x",
    "sameboy",
    "pcsx2",
    "xemu",
    "duckstation",
    "xenia",
    "gopher64",
    "mednafen",
    "desmume",
    "xbased",
    "ares",
    "retroarch",
    "flycast",
    "ymir",
    "melonds",
];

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
                other => return Err(format!("unknown option for parity-emulators: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_emulators.py");
    let sandbox = workspace.join("target").join("emulators-sandbox");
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
        "programdata",
    ] {
        fs::create_dir_all(sandbox.join(folder)).map_err(|e| e.to_string())?;
    }
    for family in FAMILIES {
        let cases = workspace
            .join("tests")
            .join("fixtures")
            .join("emulators")
            .join(family)
            .join("cases.json");
        let parity = workspace
            .join("tests")
            .join("parity")
            .join("emulators")
            .join(family);
        // Neutral folder names (`w01`, ...): the recognition reads every
        // part of the path, so neither the family nor the world name may
        // appear in it.
        let worlds = sandbox.join("worlds");
        if worlds.exists() {
            fs::remove_dir_all(&worlds).map_err(|e| format!("{}: {e}", worlds.display()))?;
        }
        if parity.exists() {
            fs::remove_dir_all(&parity).map_err(|e| format!("{}: {e}", parity.display()))?;
        }
        let spec: Value = serde_json::from_str(
            &fs::read_to_string(&cases).map_err(|e| format!("{}: {e}", cases.display()))?,
        )
        .map_err(|e| format!("{}: {e}", cases.display()))?;
        let list = spec["worlds"].as_array().ok_or("cases.json: no worlds")?;
        for (index, world) in list.iter().enumerate() {
            ss_emulators::fixture::build_world(world, &worlds.join(format!("w{:02}", index + 1)))?;
        }
        let output = Command::new(&options.python)
            .arg("-B")
            .arg(&script)
            .arg(repo)
            .arg(&sandbox)
            .arg(&user_site)
            .arg(&cases)
            .arg(&worlds)
            .arg(&parity)
            .current_dir(&sandbox)
            .env_remove("PYTHONPATH")
            .env("PYTHONIOENCODING", "utf-8")
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("LOCALAPPDATA", sandbox.join("localappdata"))
            .env("APPDATA", sandbox.join("appdata"))
            .env("TEMP", sandbox.join("temp"))
            .env("TMP", sandbox.join("temp"))
            .env("TMPDIR", sandbox.join("temp"))
            .env("HOME", sandbox.join("home"))
            .env("USERPROFILE", sandbox.join("home"))
            .env("XDG_DATA_HOME", sandbox.join("xdg-data"))
            .env("XDG_CONFIG_HOME", sandbox.join("xdg-config"))
            .env("PROGRAMDATA", sandbox.join("programdata"))
            .output()
            .map_err(|e| format!("cannot start {}: {e}", options.python))?;
        print!("{}", String::from_utf8_lossy(&output.stdout));
        if !output.status.success() {
            return Err(format!(
                "parity_emulators.py failed\n{}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        println!("wrote {}", parity.display());
    }
    if !options.keep_sandbox {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    Ok(())
}

/// The user site-packages of the real Python, asked before the user
/// folders are redirected (`winshell` for `.lnk` files lives there).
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
