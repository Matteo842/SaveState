//! Parity with 3.x `DetectionWorkerThread.run()`: the outcomes that
//! `cargo xtask parity-detect` saved from the real 3.x thread
//! (`rust/tests/parity/detect/ini.json`) against this port, on the same
//! trees (`rust/tests/fixtures/detect/ini.json`), with the Windows engine.
//!
//! Besides the results, the number of cancellation checks and of
//! `is_running` reads must be the same, and stopping at each of them must
//! give the same outcome: cancellation works at the same points as 3.x.
//!
//! The only exception: a case with `differs_from_3x` in the fixture, where
//! 4.0 fixes a 3.x bug on purpose (see [`expected_4x`]).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::*;
use crate::{Reads, fixture};

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace folder")
        .to_owned()
}

fn load(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A manager that says yes from its `until`-th check on.
struct CountingManager {
    calls: Cell<usize>,
    until: Option<usize>,
}

impl Cancel for CountingManager {
    fn check_cancelled(&self) -> bool {
        self.calls.set(self.calls.get() + 1);
        self.until.is_some_and(|until| self.calls.get() >= until)
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    })
}

/// One run, as the oracle records it, with the number of manager checks
/// and `is_running` reads.
fn outcome(
    fixture_json: &Value,
    case: &Value,
    root: &str,
    manager_until: Option<usize>,
    running_until: Option<usize>,
) -> (Value, usize, usize) {
    let environ = fixture::windows_environ(case, root);
    let env = DetectEnv {
        environ,
        steam_install_path: case["steam_install"]
            .as_str()
            .map(|v| fixture::windows_path(root, v)),
    };
    let request = Request {
        game_install_dir: case["install_dir"]
            .as_str()
            .map(|v| fixture::windows_path(root, v)),
        profile_name_suggestion: case["profile_name"].as_str().unwrap_or("").to_owned(),
        ini_whitelist: strings(if case["whitelist"].is_null() {
            &fixture_json["whitelist"]
        } else {
            &case["whitelist"]
        }),
        ini_blacklist: strings(if case["blacklist"].is_null() {
            &fixture_json["blacklist"]
        } else {
            &case["blacklist"]
        }),
        installed_steam_games: case["installed"].as_array().map_or_else(Vec::new, |games| {
            games
                .iter()
                .map(|g| SteamGame {
                    appid: g[0].as_str().unwrap_or("").to_owned(),
                    name: g[1].as_str().unwrap_or("").to_owned(),
                })
                .collect()
        }),
        steam_app_id: case["steam_app_id"].as_str().map(str::to_owned),
    };
    let manager = CountingManager {
        calls: Cell::new(0),
        until: manager_until,
    };
    let reads = Cell::new(0usize);
    let is_running = || {
        reads.set(reads.get() + 1);
        running_until.is_none_or(|until| reads.get() < until)
    };
    let control = Control {
        cancellation_requested: case["cancellation_requested"].as_bool().unwrap_or(false),
        is_running: &is_running,
        manager: Some(&manager),
    };
    let mut progress = Vec::new();
    let result = detect(&request, &env, Engine::Windows, control, &mut |p| {
        progress.push(fixture::progress_name(&p));
    });
    let out = fixture::ini_outcome_json(&progress, &result, Some(root));
    (out, manager.calls.get(), reads.get())
}

/// What 4.0 must give where 3.x gave `outcome_3x`.
///
/// For a case with `differs_from_3x` (bug a of `detect-notes.md`, fixed
/// by decision of Matteo, 2026-12-20: the `[DEFAULT]` of one INI file no
/// longer leaks into the next ones) that is the 3.x outcome without the
/// folders 3.x found only through the leak. Everything else, scores and
/// order included, stays as in 3.x.
fn expected_4x(case: &Value, outcome_3x: &Value) -> Value {
    let removed: Vec<String> = strings(&case["differs_from_3x"]["without_paths"])
        .iter()
        .map(|p| format!("<SANDBOX>\\{}", p.replace('/', "\\")))
        .collect();
    let mut outcome = outcome_3x.clone();
    if let Some(path_data) = outcome.get_mut("path_data").and_then(Value::as_array_mut) {
        path_data.retain(|entry| {
            !entry[0]
                .as_str()
                .is_some_and(|p| removed.iter().any(|r| r == p))
        });
    }
    outcome
}

#[test]
fn ini_scan_matches_3x() {
    ini_scan_matches();
}

/// The same with one [`Reads`] for all the cases, as in a search of many
/// games: results and points where a Cancel is seen stay the same.
#[test]
fn ini_scan_matches_3x_with_shared_reads() {
    let reads = Arc::<Reads>::default();
    let _sharing = reads.share();
    ini_scan_matches();
}

fn ini_scan_matches() {
    let fixture_json = load(&workspace().join("tests/fixtures/detect/ini.json"));
    let oracle = load(&workspace().join("tests/parity/detect/ini.json"));
    let target = workspace().join("target");
    std::fs::create_dir_all(&target).expect("target folder");
    let temp = tempfile::tempdir_in(&target).expect("tempdir");
    for world in fixture_json["worlds"].as_array().expect("worlds") {
        let name = world["name"].as_str().expect("name");
        fixture::build_world(world, &temp.path().join(name)).expect("world");
    }
    let mut bad = Vec::new();
    for case in fixture_json["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("name");
        let root = temp
            .path()
            .join(case["world"].as_str().expect("world"))
            .to_string_lossy()
            .into_owned();
        let expected = &oracle["cases"][name];
        let want = expected_4x(case, &expected["outcome"]);
        if !case["differs_from_3x"].is_null() && want == expected["outcome"] {
            bad.push(format!(
                "case {name}: marked differs_from_3x, but the fix changes nothing in the 3.x outcome"
            ));
        }
        let (got, calls, reads) = outcome(&fixture_json, case, &root, None, None);
        if got != want {
            bad.push(format!("case {name}:\n  want {want}\n  4.0  {got}"));
            continue;
        }
        let expected_calls = expected["manager_calls"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let expected_reads = expected["running_reads"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        if calls != expected_calls || reads != expected_reads {
            bad.push(format!(
                "case {name}: checks 3.x {expected_calls}/{expected_reads} 4.0 {calls}/{reads} (manager/is_running)"
            ));
            continue;
        }
        if !case["cancel_sweep"].as_bool().unwrap_or(false) {
            continue;
        }
        let table = expected["outcomes"].as_array().expect("outcomes");
        for (kind, key) in [
            ("manager", "manager_sweep"),
            ("is_running", "running_sweep"),
        ] {
            for (k, index) in expected[key].as_array().expect("sweep").iter().enumerate() {
                let k = k + 1;
                let want = expected_4x(
                    case,
                    &table[usize::try_from(index.as_u64().expect("index")).expect("index")],
                );
                let (got, _, _) = if kind == "manager" {
                    outcome(&fixture_json, case, &root, Some(k), None)
                } else {
                    outcome(&fixture_json, case, &root, None, Some(k))
                };
                if got != want {
                    bad.push(format!(
                        "case {name}, {kind} stops at {k}:\n  want {want}\n  4.0  {got}"
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
