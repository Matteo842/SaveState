//! `parity-detect`: runs the 3.x save path finders as a black-box oracle and
//! saves what they find, for the tests of `ss-detect`:
//!
//! - builds every world of `rust/tests/fixtures/detect/<mode>.json` on disk
//!   with `ss_detect::fixture::build_world`;
//! - runs `rust/xtask/python/parity_detect.py`, which calls the real 3.x
//!   code on those trees: `guess_save_path` and its helper functions
//!   (`windows`), `DetectionWorkerThread.run()` (`ini`), the name functions
//!   of the Linux finder (`linux-names`, any system) and the Linux
//!   `guess_save_path` (`linux`, Linux only, worlds at the fixed folder
//!   `/tmp/ss-detect-parity` because 3.x scores depend on path length);
//! - writes `rust/tests/parity/detect/<mode>.json`, with each world's root
//!   replaced by `<SANDBOX>`.
//!
//! Python writes only its output; it reads only the sandbox
//! (`rust/target/detect-sandbox/`, user folders pointed there, Steam
//! registry replaced by the case's value). The Rust tests never run
//! Python: they build the same trees and compare.
//!
//! Two local checks (Windows only, nothing to commit, everything written
//! under `rust/target/detect/real/`):
//!
//! - `--fake-games <sandbox>`: the fake games suite
//!   (`Desktop\fake games\fake_games.py install --sandbox <sandbox>`,
//!   with `<sandbox>` under `rust/target/detect/`): 3.x `guess_save_path`
//!   on every game exactly as `fake_games.py test` calls it, then the same
//!   calls in Rust; differences in `fake-games-report.txt`.
//! - `--real-folder <folder>`: the 3.x drop flow of `parity-sources
//!   --real-folder` on the items of `<folder>` records what 3.x hands to
//!   `DetectionWorkerThread`; the real thread and `ss_detect::ini_scan`
//!   then run on those inputs with an empty user profile inside the
//!   sandbox and no Steam folder (Steam userdata is never read);
//!   differences in `games-report.txt`. `<folder>` is compared byte for
//!   byte before and after.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use ss_detect::ini_scan::{self, Control, Engine};
use ss_detect::py::Environ;
use ss_detect::{DetectEnv, SteamGame, fixture, windows};

pub struct Options {
    python: String,
    keep_sandbox: bool,
    /// `--mode`: only these modes (default: the modes of this system).
    modes: Vec<String>,
    /// `--fake-games`: the sandbox of an installed fake games suite.
    fake_games: Option<PathBuf>,
    /// `--real-folder`: a folder of shortcuts, read only.
    real_folder: Option<PathBuf>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            python: "python".to_owned(),
            keep_sandbox: false,
            modes: Vec::new(),
            fake_games: None,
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
                "--mode" => {
                    let mode = args.next().ok_or("--mode needs a value")?;
                    if !["windows", "ini", "linux-names", "linux"].contains(&mode.as_str()) {
                        return Err(format!("unknown mode: {mode}"));
                    }
                    options.modes.push(mode.clone());
                }
                "--fake-games" => {
                    let folder = args.next().ok_or("--fake-games needs a folder")?;
                    options.fake_games = Some(PathBuf::from(folder));
                }
                "--real-folder" => {
                    let folder = args.next().ok_or("--real-folder needs a folder")?;
                    options.real_folder = Some(PathBuf::from(folder));
                }
                other => return Err(format!("unknown option for parity-detect: {other}")),
            }
        }
        Ok(options)
    }
}

struct Layout {
    workspace: PathBuf,
    xtask: PathBuf,
    repo: PathBuf,
    fixtures: PathBuf,
    parity: PathBuf,
    sandbox: PathBuf,
}

fn layout() -> Result<Layout, String> {
    let xtask = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask
        .parent()
        .ok_or("xtask has no parent folder")?
        .to_owned();
    let repo = workspace
        .parent()
        .ok_or("rust/ has no parent folder")?
        .to_owned();
    Ok(Layout {
        fixtures: workspace.join("tests").join("fixtures").join("detect"),
        parity: workspace.join("tests").join("parity").join("detect"),
        sandbox: workspace.join("target").join("detect-sandbox"),
        xtask,
        repo,
        workspace,
    })
}

pub fn run(options: &Options) -> Result<(), String> {
    let layout = layout()?;
    if options.fake_games.is_some() || options.real_folder.is_some() {
        return run_local(options, &layout);
    }
    let user_site = python_user_site(&options.python)?;
    if layout.sandbox.exists() {
        fs::remove_dir_all(&layout.sandbox)
            .map_err(|e| format!("{}: {e}", layout.sandbox.display()))?;
    }
    fs::create_dir_all(&layout.parity).map_err(|e| e.to_string())?;
    for folder in ["localappdata", "appdata", "temp", "home"] {
        fs::create_dir_all(layout.sandbox.join(folder)).map_err(|e| e.to_string())?;
    }

    let default_modes: &[&str] = if cfg!(windows) {
        &["windows", "ini", "linux-names"]
    } else {
        &["linux-names", "linux"]
    };
    let modes: Vec<&str> = if options.modes.is_empty() {
        default_modes.to_vec()
    } else {
        options.modes.iter().map(String::as_str).collect()
    };
    for mode in modes {
        run_mode(options, &layout, &user_site, mode)?;
    }

    if !options.keep_sandbox {
        fs::remove_dir_all(&layout.sandbox)
            .map_err(|e| format!("{}: {e}", layout.sandbox.display()))?;
    }
    Ok(())
}

/// One mode of the oracle: builds the worlds of `<mode>.json` and writes
/// `rust/tests/parity/detect/<mode>.json`.
fn run_mode(options: &Options, layout: &Layout, user_site: &str, mode: &str) -> Result<(), String> {
    // linux-names reads the names of linux.json and builds no world.
    let fixture_name = if mode == "linux-names" { "linux" } else { mode };
    let fixture = layout.fixtures.join(format!("{fixture_name}.json"));
    let worlds = if mode == "linux" {
        let worlds = PathBuf::from(ss_detect::fixture::LINUX_WORLDS);
        if worlds.exists() {
            fs::remove_dir_all(&worlds).map_err(|e| format!("{}: {e}", worlds.display()))?;
        }
        worlds
    } else {
        layout.sandbox.join(mode)
    };
    let spec: Value = serde_json::from_str(
        &fs::read_to_string(&fixture).map_err(|e| format!("{}: {e}", fixture.display()))?,
    )
    .map_err(|e| format!("{}: {e}", fixture.display()))?;
    let no_worlds = Vec::new();
    let world_list = if mode == "linux-names" {
        &no_worlds
    } else {
        spec["worlds"].as_array().ok_or("fixture without worlds")?
    };
    for world in world_list {
        let name = world["name"].as_str().ok_or("world without name")?;
        ss_detect::fixture::build_world(world, &worlds.join(name))?;
    }
    let out = layout.parity.join(format!("{mode}.json"));
    python(
        options,
        layout,
        &layout.sandbox,
        &[
            mode.as_ref(),
            layout.repo.as_os_str(),
            layout.sandbox.as_os_str(),
            user_site.as_ref(),
            fixture.as_os_str(),
            worlds.as_os_str(),
            out.as_os_str(),
        ],
    )?;
    println!("wrote {}", out.display());
    Ok(())
}

/// Runs `parity_detect.py` with the user and temp folders of the Python
/// process inside `sandbox`.
fn python(
    options: &Options,
    layout: &Layout,
    sandbox: &Path,
    args: &[&std::ffi::OsStr],
) -> Result<(), String> {
    let script = layout.xtask.join("python").join("parity_detect.py");
    let output = Command::new(&options.python)
        .arg("-B")
        .arg(&script)
        .args(args)
        .current_dir(sandbox)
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
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    if !output.status.success() {
        return Err(format!(
            "parity_detect.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

/// The user site-packages of the real Python (thefuzz, rapidfuzz), asked
/// before the user folders are redirected.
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
// Local checks on real trees (`--fake-games`, `--real-folder`)
// ---------------------------------------------------------------------------

/// Runs the local checks; everything is written under
/// `rust/target/detect/real/`, recreated at each run.
fn run_local(options: &Options, layout: &Layout) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("--fake-games and --real-folder run on Windows only".to_owned());
    }
    let target = layout.workspace.join("target").join("detect");
    let real = target.join("real");
    if real.exists() {
        fs::remove_dir_all(&real).map_err(|e| format!("{}: {e}", real.display()))?;
    }
    for folder in ["localappdata", "appdata", "temp", "home"] {
        fs::create_dir_all(real.join(folder)).map_err(|e| e.to_string())?;
    }
    let user_site = python_user_site(&options.python)?;
    let mut differences = 0;
    if let Some(fake) = &options.fake_games {
        differences += fake_games(options, layout, &target, &real, &user_site, fake)?;
    }
    if let Some(folder) = &options.real_folder {
        differences += real_folder(options, layout, &target, &real, &user_site, folder)?;
    }
    if differences > 0 {
        return Err(format!(
            "{differences} differences from 3.x: see the reports"
        ));
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn environ_of(env: &Value) -> Environ {
    let pairs: Vec<(&str, &str)> = env.as_object().map_or_default(|o| {
        o.iter()
            .filter_map(|(k, v)| v.as_str().map(|v| (k.as_str(), v)))
            .collect()
    });
    Environ::from_pairs(pairs)
}

/// Adds one job to the report; returns whether 3.x and Rust differ.
fn report_job(report: &mut String, label: &str, python: &Value, rust: &Value) -> bool {
    if python == rust {
        let _ = writeln!(report, "OK    {label}");
        return false;
    }
    let _ = writeln!(report, "DIFF  {label}\n  3.x {python}\n  4.0 {rust}");
    true
}

/// `--fake-games`: returns the number of games where Rust differs.
fn fake_games(
    options: &Options,
    layout: &Layout,
    target: &Path,
    real: &Path,
    user_site: &str,
    fake: &Path,
) -> Result<usize, String> {
    let fake = fs::canonicalize(fake).map_err(|e| format!("{}: {e}", fake.display()))?;
    let target_abs = fs::canonicalize(target).map_err(|e| format!("{}: {e}", target.display()))?;
    let real_abs = fs::canonicalize(real).map_err(|e| format!("{}: {e}", real.display()))?;
    if !fake.starts_with(&target_abs) || fake.starts_with(&real_abs) {
        return Err(format!(
            "the fake games sandbox must be under {} (and not in real/)",
            target.display()
        ));
    }
    let state = fake.join("fake_games_state.json");
    if !state.is_file() {
        return Err(format!(
            "{} not found: install the suite first",
            state.display()
        ));
    }
    // canonicalize gives a \\?\ path on Windows: Python and the report use
    // the plain one.
    let fake_plain = PathBuf::from(fake.to_string_lossy().trim_start_matches(r"\\?\"));
    let out = real.join("fake-games-3x.json");
    python(
        options,
        layout,
        real,
        &[
            "fake-games".as_ref(),
            layout.repo.as_os_str(),
            target.as_os_str(),
            user_site.as_ref(),
            state.as_os_str(),
            fake_plain.as_os_str(),
            out.as_os_str(),
        ],
    )?;
    let python_json = read_json(&out)?;
    let env = DetectEnv {
        environ: environ_of(&python_json["environ"]),
        steam_install_path: None,
    };
    let mut report = String::new();
    let (mut same, mut different, mut skipped) = (0, 0, 0);
    for job in python_json["jobs"].as_array().ok_or("no jobs")? {
        let title = job["title"].as_str().unwrap_or("?");
        if let Some(reason) = job["skipped"].as_str() {
            skipped += 1;
            let _ = writeln!(report, "SKIP  {title}: {reason}");
            continue;
        }
        let request = windows::Request {
            game_name: job["profile_name"].as_str().unwrap_or("").to_owned(),
            game_install_dir: job["install_dir"].as_str().map(str::to_owned),
            is_steam_game: false,
            installed_steam_games: Some(Vec::new()),
            ..windows::Request::default()
        };
        let rust = match windows::guess_save_path(&request, &env, None) {
            Ok(found) => json!({ "results": found
                .iter()
                .map(|c| json!([c.path, c.score, c.has_saves]))
                .collect::<Vec<_>>() }),
            Err(raised) => json!({ "raised": true, "error": raised.0 }),
        };
        let mut python_outcome = job["outcome"].clone();
        if python_outcome.get("raised").is_some() && rust.get("raised").is_some() {
            // Only "it raised" is compared (3.x prints the exception type).
            python_outcome = json!({ "raised": true });
        }
        let rust_cmp = if rust.get("raised").is_some() {
            json!({ "raised": true })
        } else {
            rust
        };
        let label = format!("{title} [{}]", request.game_name);
        if report_job(&mut report, &label, &python_outcome, &rust_cmp) {
            different += 1;
        } else {
            same += 1;
        }
    }
    let summary = format!(
        "fake games: {same} identical, {different} different, {skipped} skipped (of {})",
        same + different + skipped
    );
    report.insert_str(0, &format!("{summary}\n\n"));
    let report_file = real.join("fake-games-report.txt");
    fs::write(&report_file, &report).map_err(|e| format!("{}: {e}", report_file.display()))?;
    println!("{summary}\nwrote {}", report_file.display());
    Ok(different)
}

type Snapshot = Vec<(PathBuf, Vec<u8>, Option<std::time::SystemTime>)>;

/// Every file under `folder` with its bytes and time, to check that the
/// folder is the same after the run.
fn snapshot(folder: &Path) -> Result<Snapshot, String> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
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

/// `--real-folder`: returns the number of detections where Rust differs.
fn real_folder(
    options: &Options,
    layout: &Layout,
    target: &Path,
    real: &Path,
    user_site: &str,
    folder: &Path,
) -> Result<usize, String> {
    let folder = std::path::absolute(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let before = snapshot(&folder)?;

    let jobs = drop_inputs(options, layout, real, user_site, &folder)?;

    // The real DetectionWorkerThread on those inputs, with an empty
    // user profile inside the sandbox.
    let profile = real.join("profile");
    let user = profile.join("Users").join("Player");
    let env = json!({
        "USERPROFILE": user,
        "APPDATA": user.join("AppData").join("Roaming"),
        "LOCALAPPDATA": user.join("AppData").join("Local"),
        "PUBLIC": profile.join("Users").join("Public"),
        "ProgramData": profile.join("ProgramData"),
    });
    for value in env.as_object().into_iter().flat_map(|o| o.values()) {
        if let Some(path) = value.as_str() {
            fs::create_dir_all(path).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    let jobs_file = real.join("games-jobs.json");
    fs::write(
        &jobs_file,
        serde_json::to_string_pretty(&json!({ "env": env, "jobs": jobs }))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", jobs_file.display()))?;
    let out = real.join("games-3x.json");
    python(
        options,
        layout,
        real,
        &[
            "jobs".as_ref(),
            layout.repo.as_os_str(),
            target.as_os_str(),
            user_site.as_ref(),
            jobs_file.as_os_str(),
            real.as_os_str(),
            out.as_os_str(),
        ],
    )?;
    let python_json = read_json(&out)?;

    let mut report = String::new();
    let (same, different) = compare_detections(&python_json, &mut report);

    let after = snapshot(&folder)?;
    if before != after {
        return Err(format!(
            "{} CHANGED during the run: stop and check it",
            folder.display()
        ));
    }
    let summary = format!(
        "{}: {same} identical, {different} different detections ({} files unchanged)",
        folder.display(),
        after.len()
    );
    report.insert_str(0, &format!("{summary}\n\n"));
    let report_file = real.join("games-report.txt");
    fs::write(&report_file, &report).map_err(|e| format!("{}: {e}", report_file.display()))?;
    println!("{summary}\nwrote {}", report_file.display());
    Ok(different)
}

/// Runs the 3.x drop flow (`parity_sources.py --real`, which refuses writes
/// outside its sandbox) on `folder` and returns what 3.x handed to
/// `DetectionWorkerThread`, without repeats.
fn drop_inputs(
    options: &Options,
    layout: &Layout,
    real: &Path,
    user_site: &str,
    folder: &Path,
) -> Result<Vec<Value>, String> {
    // Same call as parity-sources --real-folder.
    let sources = real.join("sources");
    for sub in ["temp", "localappdata"] {
        fs::create_dir_all(sources.join(sub)).map_err(|e| e.to_string())?;
    }
    let drops_out = sources.join("real-3x.json");
    let output = Command::new(&options.python)
        .arg("-B")
        .arg(layout.xtask.join("python").join("parity_sources.py"))
        .arg("--real")
        .arg(&layout.repo)
        .arg(&sources)
        .arg(user_site)
        .arg(folder)
        .arg(&drops_out)
        .current_dir(&sources)
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONUTF8")
        .env("PYTHONIOENCODING", "utf-8")
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("TEMP", sources.join("temp"))
        .env("TMP", sources.join("temp"))
        .env("TMPDIR", sources.join("temp"))
        .env("LOCALAPPDATA", sources.join("localappdata"))
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_sources.py --real failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let drops = read_json(&drops_out)?;
    let mut jobs: Vec<Value> = Vec::new();
    for drop in drops["drops"].as_array().ok_or("no drops")? {
        for event in drop["outcome"].as_array().into_iter().flatten() {
            if event["kind"] != "detect" {
                continue;
            }
            let job = json!({
                "drop": drop["name"],
                "game_install_dir": event["game_install_dir"],
                "profile_name": event["profile_name"],
                "with_steam_games": event["with_steam_games"],
                "steam_app_id": event["steam_app_id"],
            });
            let key = |j: &Value| {
                (
                    j["game_install_dir"].clone(),
                    j["profile_name"].clone(),
                    j["with_steam_games"].clone(),
                    j["steam_app_id"].clone(),
                )
            };
            if !jobs.iter().any(|j| key(j) == key(&job)) {
                jobs.push(job);
            }
        }
    }
    Ok(jobs)
}

/// Runs `ss_detect::ini_scan` on the inputs of the 3.x run and reports
/// each one; returns (identical, different).
fn compare_detections(python_json: &Value, report: &mut String) -> (usize, usize) {
    let strings = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect()
    };
    let installed: Vec<SteamGame> = python_json["installed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| SteamGame {
            appid: g[0].as_str().unwrap_or("").to_owned(),
            name: g[1].as_str().unwrap_or("").to_owned(),
        })
        .collect();
    let detect_env = DetectEnv {
        environ: environ_of(&python_json["environ"]),
        steam_install_path: None,
    };
    let never = AtomicBool::new(false);
    let (mut same, mut different) = (0, 0);
    for job in python_json["jobs"].as_array().into_iter().flatten() {
        let request = ini_scan::Request {
            game_install_dir: job["game_install_dir"].as_str().map(str::to_owned),
            profile_name_suggestion: job["profile_name"].as_str().unwrap_or("").to_owned(),
            ini_whitelist: strings(&python_json["ini_whitelist"]),
            ini_blacklist: strings(&python_json["ini_blacklist"]),
            installed_steam_games: if job["with_steam_games"].as_bool() == Some(true) {
                installed.clone()
            } else {
                Vec::new()
            },
            steam_app_id: job["steam_app_id"].as_str().map(str::to_owned),
        };
        let control = Control {
            cancellation_requested: false,
            is_running: &|| true,
            manager: Some(&never),
        };
        let mut progress = Vec::new();
        let outcome = ini_scan::detect(&request, &detect_env, Engine::Windows, control, &mut |p| {
            progress.push(fixture::progress_name(&p));
        });
        let rust = fixture::ini_outcome_json(&progress, &outcome, None);
        let label = format!(
            "{} [{}]",
            job["drop"].as_str().unwrap_or("?"),
            request.profile_name_suggestion
        );
        if report_job(report, &label, &job["outcome"], &rust) {
            different += 1;
        } else {
            same += 1;
        }
    }
    (same, different)
}
