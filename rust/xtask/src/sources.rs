//! `parity-sources`: runs the 3.x drop and launcher code as a black-box
//! oracle and saves what it does, for the tests of `ss-sources`:
//!
//! - builds every world of `rust/tests/fixtures/sources/cases.json` on disk
//!   with `ss_sources::fixture::build_world` (shortcuts, `.url` files, Steam,
//!   Heroic and Playnite folders);
//! - runs `rust/xtask/python/parity_sources.py`, which calls the 3.x code on
//!   those trees (the real `dropEvent` with recorders instead of windows);
//! - writes `rust/tests/parity/sources/<world>.json`, with the tree's root
//!   replaced by `<SANDBOX>`.
//!
//! Python writes only inside its sandbox (`rust/target/sources-sandbox/`,
//! user folders pointed there) and the output folder; the script checks
//! both. The Rust tests never run Python: they build the same trees and
//! compare.
//!
//! `--real-folder <folder>` (local only, nothing to commit): runs the 3.x
//! drops and the 4.0 drops on the real items of `<folder>`, with the
//! user's real Steam, Heroic and Playnite, read only, and writes the
//! differences to `rust/target/sources-real/report.txt`. Python's writes
//! outside `rust/target/sources-real/` are refused, and the folder is
//! compared byte for byte before and after.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use ss_sources::drop::{DropContext, DropPayload, DroppedItem, handle_drop};
use ss_sources::fixture::{StubEmulators, analysis_json, outcome_json, unreadable_shortcut};
use ss_sources::py::{Environ, Os};

pub struct Options {
    python: String,
    keep_sandbox: bool,
    real_folder: Option<PathBuf>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            python: "python".to_owned(),
            keep_sandbox: false,
            real_folder: None,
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
                "--real-folder" => {
                    let folder = args.next().ok_or("--real-folder needs a folder")?;
                    options.real_folder = Some(PathBuf::from(folder));
                }
                other => return Err(format!("unknown option for parity-sources: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    if let Some(folder) = &options.real_folder {
        return run_real(options, folder);
    }
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_sources.py");
    let cases = workspace
        .join("tests")
        .join("fixtures")
        .join("sources")
        .join("cases.json");
    let parity = workspace.join("tests").join("parity").join("sources");
    let sandbox = workspace.join("target").join("sources-sandbox");
    let worlds = sandbox.join("worlds");

    // Third-party packages (PySide6, winshell, vdf) live in the real user
    // site, which is not found once APPDATA points into the sandbox.
    let user_site = python_user_site(&options.python)?;
    for folder in [&sandbox, &parity] {
        if folder.exists() {
            fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
    }
    for folder in [
        "config",
        "localappdata",
        "appdata",
        "temp",
        "home",
        "xdg-data",
        "xdg-config",
    ] {
        fs::create_dir_all(sandbox.join(folder)).map_err(|e| e.to_string())?;
    }

    let spec: Value = serde_json::from_str(
        &fs::read_to_string(&cases).map_err(|e| format!("{}: {e}", cases.display()))?,
    )
    .map_err(|e| format!("{}: {e}", cases.display()))?;
    for world in spec["worlds"].as_array().ok_or("cases.json: no worlds")? {
        let name = world["name"]
            .as_str()
            .ok_or("cases.json: world without name")?;
        ss_sources::fixture::build_world(world, &worlds.join(name))?;
    }

    // No PYTHONUTF8: 3.x read `.url` files with the Windows code page, and
    // the oracle must too.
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
        .env_remove("PYTHONUTF8")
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
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    if !output.status.success() {
        return Err(format!(
            "parity_sources.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!("wrote {}", parity.display());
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

// ---------------------------------------------------------------------------
// Real folder (read only, local only)
// ---------------------------------------------------------------------------

/// Every file under `folder` with its bytes and modification time.
type Snapshot = Vec<(PathBuf, Vec<u8>, Option<std::time::SystemTime>)>;

fn snapshot(folder: &Path) -> Result<Snapshot, String> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            let meta =
                fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if meta.is_dir() {
                stack.push(path);
            } else {
                let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                out.push((path, bytes, meta.modified().ok()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn run_real(options: &Options, folder: &Path) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("parity_sources.py");
    let out = workspace.join("target").join("sources-real");
    let sandbox = out.join("sandbox");
    let folder = std::path::absolute(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    if out.exists() {
        fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    for sub in ["temp", "localappdata"] {
        fs::create_dir_all(sandbox.join(sub)).map_err(|e| e.to_string())?;
    }
    let before = snapshot(&folder)?;
    let user_site = python_user_site(&options.python)?;
    let python_out = sandbox.join("real-3x.json");

    let output = Command::new(&options.python)
        .arg("-B")
        .arg(&script)
        .arg("--real")
        .arg(repo)
        .arg(&sandbox)
        .arg(&user_site)
        .arg(&folder)
        .arg(&python_out)
        .current_dir(&sandbox)
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONUTF8")
        .env("PYTHONIOENCODING", "utf-8")
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("TEMP", sandbox.join("temp"))
        .env("TMP", sandbox.join("temp"))
        .env("TMPDIR", sandbox.join("temp"))
        // 3.x creates its own data folder here; Playnite is found through
        // its shortcut and APPDATA.
        .env("LOCALAPPDATA", sandbox.join("localappdata"))
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    let after = snapshot(&folder)?;
    if before != after {
        return Err(format!(
            "{} CHANGED during the run: stop and check it",
            folder.display()
        ));
    }
    println!("{} unchanged ({} files)", folder.display(), after.len());
    if !output.status.success() {
        return Err(format!(
            "parity_sources.py --real failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let python: Value = serde_json::from_str(
        &fs::read_to_string(&python_out).map_err(|e| format!("{}: {e}", python_out.display()))?,
    )
    .map_err(|e| format!("{}: {e}", python_out.display()))?;
    let report = compare_real(&python);
    let report_file = out.join("report.txt");
    fs::write(&report_file, &report).map_err(|e| format!("{}: {e}", report_file.display()))?;
    println!("wrote {}", report_file.display());
    Ok(())
}

/// Runs the 4.0 drops on the same items and lists where they differ.
fn compare_real(python: &Value) -> String {
    let steam_path = python["steam_path"].as_str();
    let steam_games = ss_sources::steam::installed_games_for(steam_path);
    let environ = Environ::from_process();
    let ctx = DropContext {
        steam_games: &steam_games,
        emulators: &StubEmulators,
        environ: &environ,
        os: Os::Windows,
    };
    let mut lines = vec![format!(
        "folder: {}\nSteam: {} ({} games for 3.x, {} for 4.0)\nwrites refused: {}\n",
        python["folder"].as_str().unwrap_or("?"),
        steam_path.unwrap_or("not found"),
        python["steam_games"],
        steam_games.games.len(),
        python["blocked_writes"],
    )];
    let mut differences = 0;
    let specs = python["drops_spec"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let results = python["drops"].as_array().map_or(&[][..], Vec::as_slice);
    for (spec, result) in specs.iter().zip(results) {
        let name = spec["name"].as_str().unwrap_or("?");
        let payload = DropPayload {
            text: None,
            items: spec["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| item[1].as_str())
                // Qt's toLocalFile() gives forward slashes.
                .map(|path| DroppedItem::Local(path.replace('\\', "/")))
                .collect(),
        };
        let outcome = handle_drop(&payload, &ctx);
        let mut pairs = vec![(
            name.to_owned(),
            outcome_json(&outcome),
            unreadable_shortcut(result["outcome"].clone(), &outcome),
        )];
        if let Some(python_analysis) = result.get("analysis") {
            let rust = analysis_json(&outcome, &ctx).unwrap_or(Value::Null);
            pairs.extend(analysis_pairs(name, &rust, python_analysis));
        }
        for (key, rust, python) in pairs {
            if rust != python {
                differences += 1;
                lines.push(format!("== {key}\n3.x: {python}\n4.0: {rust}\n"));
            }
        }
    }
    lines.insert(
        1,
        format!("{} drops, {differences} differences\n", specs.len()),
    );
    println!("{} drops, {differences} differences", specs.len());
    lines.join("\n")
}

/// The analysis lines of one drop, paired by profile name.
fn analysis_pairs(drop: &str, rust: &Value, python: &Value) -> Vec<(String, Value, Value)> {
    let by_name = |list: &Value| -> Vec<(String, Value)> {
        list.as_array()
            .into_iter()
            .flatten()
            .map(|e| {
                (
                    e["profile_name"].as_str().unwrap_or("").to_owned(),
                    e.clone(),
                )
            })
            .collect()
    };
    let (rust, python) = (by_name(rust), by_name(python));
    let mut names: Vec<&String> = python.iter().map(|(n, _)| n).collect();
    for (n, _) in &rust {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let find = |list: &[(String, Value)], n: &str| {
        list.iter()
            .find(|(m, _)| m == n)
            .map_or(json!(null), |(_, v)| v.clone())
    };
    names
        .into_iter()
        .map(|n| {
            (
                format!("{drop} / analysis / {n}"),
                find(&rust, n),
                find(&python, n),
            )
        })
        .collect()
}
