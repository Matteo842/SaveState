//! Fixture worlds for the parity tests (`cargo xtask parity-detect` and the
//! tests of this crate build the same trees). Not used by the app.
//!
//! A world is a list of entries relative to its root, with `/` between
//! names: `"a/b/"` is a folder, `"a/b/file.sav"` an empty file and
//! `"a/b/Game.exe:200000"` a file of that many zero bytes; an object
//! `{"path": ..., "text": ...}` or `{"path": ..., "hex": ...}` is a file
//! with that content. Linux worlds also use `{"path": ..., "exec": true}`
//! (an empty file with the execute permission, `"size"` optional) and
//! `{"path": ..., "link": target}` (a symbolic link).
//!
//! A case runs the finder on one world. Paths in a case are relative to the
//! world root and are joined with the separator of the engine; a value that
//! starts with `=` is taken as it is, with `{root}` replaced by the root.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::py::Environ;
use crate::{Candidate, DetectEnv, SteamGame, ini_scan, linux, windows};

/// The mark that stands for the world root in the saved results.
pub const ROOT_MARK: &str = "<SANDBOX>";

/// Builds the entries of `world["tree"]` under `root`.
///
/// # Errors
/// A message when the disk refuses a folder or a file.
pub fn build_world(world: &Value, root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let tree = world["tree"].as_array().ok_or("world without tree")?;
    for entry in tree {
        if entry.is_object() {
            write_file_entry(entry, root)?;
            continue;
        }
        let entry = entry.as_str().ok_or("tree entry is not text")?;
        if let Some(dir) = entry.strip_suffix('/') {
            let path = root.join(dir);
            fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            continue;
        }
        let (name, size) = match entry.rsplit_once(':') {
            Some((name, size)) => (
                name,
                size.parse::<usize>()
                    .map_err(|e| format!("{entry}: bad size: {e}"))?,
            ),
            None => (entry, 0),
        };
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&path, vec![0u8; size]).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// `{"path": ..., "text": ...}` (UTF-8 text) or `{"path": ..., "hex": ...}`
/// (bytes).
fn write_file_entry(entry: &Value, root: &Path) -> Result<(), String> {
    let name = entry["path"].as_str().ok_or("file entry without path")?;
    if let Some(target) = entry["link"].as_str() {
        return make_link(&root.join(name), target);
    }
    if entry["exec"].as_bool() == Some(true) {
        let size = entry["size"].as_u64().unwrap_or(0);
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let bytes = vec![0u8; usize::try_from(size).map_err(|e| e.to_string())?];
        fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        return make_executable(&path);
    }
    let bytes = if let Some(text) = entry["text"].as_str() {
        text.as_bytes().to_vec()
    } else {
        let hex = entry["hex"]
            .as_str()
            .ok_or("file entry without text or hex")?;
        let hex: Vec<char> = hex.chars().filter(|c| !c.is_whitespace()).collect();
        hex.chunks(2)
            .map(|pair| {
                let s: String = pair.iter().collect();
                u8::from_str_radix(&s, 16).map_err(|e| format!("{name}: bad hex {s}: {e}"))
            })
            .collect::<Result<Vec<u8>, String>>()?
    };
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(unix)]
fn make_link(path: &Path, target: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::os::unix::fs::symlink(target, path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(not(unix))]
fn make_link(path: &Path, _target: &str) -> Result<(), String> {
    Err(format!(
        "{}: symbolic links are for Linux worlds",
        path.display()
    ))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Windows has no execute permission: nothing to do (same signature as
/// the Unix version).
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// The default user folders of a Windows world.
const WINDOWS_ENV: &[(&str, &str)] = &[
    ("USERPROFILE", "Users/Player"),
    ("APPDATA", "Users/Player/AppData/Roaming"),
    ("LOCALAPPDATA", "Users/Player/AppData/Local"),
    ("PUBLIC", "Users/Public"),
    ("ProgramData", "ProgramData"),
];

/// A case path for the Windows engine: `root\rel` or the `=` template.
pub fn windows_path(root: &str, value: &str) -> String {
    if let Some(template) = value.strip_prefix('=') {
        return template.replace("{root}", root);
    }
    if value.is_empty() {
        return root.to_owned();
    }
    format!("{root}\\{}", value.replace('/', "\\"))
}

fn opt_path(case: &Value, key: &str, root: &str) -> Option<String> {
    case[key].as_str().map(|v| windows_path(root, v))
}

/// The environment of a Windows case: the defaults, then the case's own
/// `env` (`null` removes a variable).
pub fn windows_environ(case: &Value, root: &str) -> Environ {
    let mut environ = Environ::from_pairs([]);
    for (name, value) in WINDOWS_ENV {
        environ.set(name, &windows_path(root, value));
    }
    if let Some(env) = case["env"].as_object() {
        for (name, value) in env {
            match value.as_str() {
                Some(value) => environ.set(name, &windows_path(root, value)),
                None => environ.remove(name),
            }
        }
    }
    environ
}

/// The request of a Windows case.
pub fn windows_request(case: &Value, root: &str) -> windows::Request {
    windows::Request {
        game_name: case["game_name"].as_str().unwrap_or("").to_owned(),
        game_install_dir: opt_path(case, "install_dir", root),
        appid: case["appid"].as_str().map(str::to_owned),
        steam_userdata_path: opt_path(case, "steam_userdata", root),
        steam_id3_to_use: case["steam_id3"].as_str().map(str::to_owned),
        is_steam_game: case["is_steam_game"].as_bool().unwrap_or(false),
        installed_steam_games: case["installed"].as_array().map(|games| {
            games
                .iter()
                .map(|g| SteamGame {
                    appid: g[0].as_str().unwrap_or("").to_owned(),
                    name: g[1].as_str().unwrap_or("").to_owned(),
                })
                .collect()
        }),
    }
}

/// Runs a Windows case on the world at `root` and returns what the oracle
/// saves: `{"results": [[path, score, has_saves], ...]}` or
/// `{"raised": true}`, with the root replaced by [`ROOT_MARK`].
pub fn run_windows_case(case: &Value, root: &str) -> Value {
    let env = DetectEnv {
        environ: windows_environ(case, root),
        steam_install_path: opt_path(case, "steam_install", root),
    };
    let request = windows_request(case, root);
    match windows::guess_save_path(&request, &env, None) {
        Ok(results) => json!({ "results": results_json(&results, root) }),
        Err(_) => json!({ "raised": true }),
    }
}

/// `[[path, score, has_saves], ...]` with the root replaced.
pub fn results_json(results: &[Candidate], root: &str) -> Value {
    Value::Array(
        results
            .iter()
            .map(|c| json!([c.path.replace(root, ROOT_MARK), c.score, c.has_saves]))
            .collect(),
    )
}

/// The name the oracle gives to a progress message of the INI scan.
pub fn progress_name(progress: &ini_scan::Progress) -> String {
    match progress {
        ini_scan::Progress::Starting(name) => format!("starting:{name}"),
        ini_scan::Progress::ScanningIni => "scanning_ini".to_owned(),
        ini_scan::Progress::CheckingFallback => "checking_fallback".to_owned(),
        ini_scan::Progress::Heuristic => "heuristic".to_owned(),
        ini_scan::Progress::AdditionalHeuristic => "additional_heuristic".to_owned(),
    }
}

/// An INI scan as the oracle records it: the progress names, then what
/// `finished` carried (or `"emitted": false`), with `root` replaced by
/// [`ROOT_MARK`] when given.
pub fn ini_outcome_json(
    progress: &[String],
    outcome: &ini_scan::Outcome,
    root: Option<&str>,
) -> Value {
    use ini_scan::{Message, Outcome, Status};
    let mut out = json!({ "progress": progress });
    match outcome {
        Outcome::NotStarted => out["emitted"] = json!(false),
        Outcome::Finished {
            success,
            status,
            path_data,
            message,
        } => {
            out["success"] = json!(success);
            out["status"] = json!(match status {
                Status::Found => "found",
                Status::NotFound => "not_found",
                Status::Error => "error",
            });
            out["path_data"] = Value::Array(
                path_data
                    .iter()
                    .map(|e| {
                        let path = root
                            .map_or_else(|| e.path.clone(), |root| e.path.replace(root, ROOT_MARK));
                        json!([path, e.score, e.has_saves])
                    })
                    .collect(),
            );
            out["message"] = match message {
                None => Value::Null,
                Some(Message::Interrupted) => json!("interrupted"),
                Some(Message::HeuristicError(_)) => json!("heuristic"),
            };
        }
    }
    out
}

/// The fixed folder of the Linux worlds. 3.x lowers the score of long and
/// deep paths (`_calculate_penalties`), so the oracle and the tests must
/// build the worlds at the same place, short enough for every machine.
pub const LINUX_WORLDS: &str = "/tmp/ss-detect-parity";

/// The default user folders of a Linux world.
const LINUX_ENV: &[(&str, &str)] = &[("HOME", "home/player")];

/// A case path for the Linux engine: `root/rel` or the `=` template.
pub fn linux_path(root: &str, value: &str) -> String {
    if let Some(template) = value.strip_prefix('=') {
        return template.replace("{root}", root);
    }
    if value.is_empty() {
        return root.to_owned();
    }
    format!("{root}/{value}")
}

/// The environment of a Linux case: `HOME`, then the case's own `env`
/// (`null` removes a variable).
pub fn linux_environ(case: &Value, root: &str) -> Environ {
    let mut environ = Environ::from_pairs([]);
    for (name, value) in LINUX_ENV {
        environ.set(name, &linux_path(root, value));
    }
    if let Some(env) = case["env"].as_object() {
        for (name, value) in env {
            match value.as_str() {
                Some(value) => environ.set(name, &linux_path(root, value)),
                None => environ.remove(name),
            }
        }
    }
    environ
}

/// The request of a Linux case.
pub fn linux_request(case: &Value, root: &str) -> linux::Request {
    let path = |key: &str| case[key].as_str().map(|v| linux_path(root, v));
    linux::Request {
        game_name: case["game_name"].as_str().unwrap_or("").to_owned(),
        game_install_dir: path("install_dir"),
        appid: case["appid"].as_str().map(str::to_owned),
        steam_userdata_path: path("steam_userdata"),
        steam_id3_to_use: case["steam_id3"].as_str().map(str::to_owned),
        is_steam_game: case["is_steam_game"].as_bool().unwrap_or(false),
        installed_steam_games: case["installed"].as_array().map(|games| {
            games
                .iter()
                .map(|g| SteamGame {
                    appid: g[0].as_str().unwrap_or("").to_owned(),
                    name: g[1].as_str().unwrap_or("").to_owned(),
                })
                .collect()
        }),
    }
}

/// Runs a Linux case on the world at `root`, stopping at the `stop_at`-th
/// cancel check when given. Returns what the oracle saves
/// (`{"results": ...}` or `{"raised": "<message>"}`) and the number of
/// cancel checks made.
pub fn run_linux_case(case: &Value, root: &str, stop_at: Option<usize>) -> (Value, usize) {
    struct Counting {
        calls: std::cell::Cell<usize>,
        stop_at: Option<usize>,
    }
    impl crate::Cancel for Counting {
        fn check_cancelled(&self) -> bool {
            let n = self.calls.get() + 1;
            self.calls.set(n);
            self.stop_at.is_some_and(|k| n >= k)
        }
    }
    let env = DetectEnv {
        environ: linux_environ(case, root),
        steam_install_path: None,
    };
    let request = linux_request(case, root);
    let counting = Counting {
        calls: std::cell::Cell::new(0),
        stop_at,
    };
    let value = match linux::guess_save_path(&request, &env, Some(&counting)) {
        Ok(results) => json!({ "results": results_json(&results, root) }),
        Err(e) => json!({ "raised": format!("ValueError: {e}") }),
    };
    (value, counting.calls.get())
}
