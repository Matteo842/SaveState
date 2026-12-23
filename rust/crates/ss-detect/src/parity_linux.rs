//! Parity of the Linux engine with 3.x (`save_path_finder_linux.py`).
//!
//! - `linux_names_match_3x` (any system): the name functions against
//!   `rust/tests/parity/detect/linux-names.json`;
//! - `linux_cases_match_3x` (Linux only): `guess_save_path` on the worlds
//!   of `rust/tests/fixtures/detect/linux.json`, built at
//!   [`fixture::LINUX_WORLDS`], against `rust/tests/parity/detect/linux.json`,
//!   with the number of cancel checks and the result of stopping at each
//!   of them (`cancel_sweep` cases).
//!
//! Both oracle files come from `cargo xtask parity-detect`.
//!
//! 4.0 fixes some 3.x bugs on purpose (`detect-notes.md` section 1,
//! decision of Matteo, 2026-12-20); only those may differ from 3.x:
//!
//! - bug b: where 3.x raised `ValueError` (`int()` of `❶`), 4.0 must give
//!   a value; the exact values are pinned by the `differs_from_3x_*` tests
//!   of `linux.rs`;
//! - bug d: `™` is removed before NFKC, so 4.0 on a game name with `™`
//!   must give what 3.x gives on the same name without it (the fixture
//!   lists both names);
//! - the cases of `linux.json` with `differs_from_3x` give the outcome
//!   and the number of cancel checks written there instead of the 3.x ones
//!   (bug b; such a case has no cancel sweep).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
#[cfg(unix)]
use crate::fixture;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace folder")
        .to_owned()
}

fn load(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn fixture_json() -> Value {
    load(&workspace().join("tests/fixtures/detect/linux.json"))
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    })
}

fn sorted(set: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort();
    v
}

#[test]
fn linux_config_matches_3x_defaults() {
    // The values 3.x reads with getattr defaults are checked by hand here;
    // the lists are generated from config.py (see config.rs).
    assert_eq!(config::MAX_SEARCH_DEPTH_LINUX, 5);
    assert_eq!(config::LINUX_MAX_RESULTS, 20);
    const { assert!(config::LINUX_STRICT_EVIDENCE_MODE) };
}

/// Bug d: the 3.x name whose results 4.0 must give for `name`.
fn without_trademark(name: &str) -> String {
    name.replace('™', "")
}

/// The helper fields that depend on bug d (the others keep the raw name).
const TRADEMARK_FIELDS: &[&str] = &[
    "tokens",
    "normalised",
    "versions",
    "compact",
    "clean",
    "abbreviations",
    "acronyms",
];

/// Bug b: 3.x raised where 4.0 must give a value.
fn raised_in_3x(value: &Value) -> bool {
    value.get("raised").is_some()
}

#[test]
fn linux_names_match_3x() {
    let fixture = fixture_json();
    let oracle = load(&workspace().join("tests/parity/detect/linux-names.json"));
    let games = strings(&fixture["names"]["games"]);
    let folders = strings(&fixture["names"]["folders"]);
    let mut bad = Vec::new();

    for (name, expected) in oracle["helpers"].as_object().expect("helpers") {
        let versions = match version_tokens(name) {
            Ok(v) => json!(sorted(v)),
            Err(e) => json!({ "raised": format!("ValueError: {e}") }),
        };
        let got = json!({
            "tokens": tokenize_name(name),
            "normalised": normalised_name_tokens(name),
            "versions": versions,
            "compact": compact_name(name),
            "clean": clean_for_comparison(name),
            "abbreviations": generate_abbreviations(name, None),
            "acronyms": sorted(acronym_variants(&tokenize_name(name))),
            "exe_suffix": strip_executable_suffix(name),
            "unity_game": unity_product_game(name),
            "renpy": strip_renpy_identifier(name),
            "numbered_dat": is_numbered_save_dat(name),
        });
        let mut want = expected.clone();
        if name.contains('™') {
            let plain = &oracle["helpers"][without_trademark(name)];
            assert!(
                plain.is_object(),
                "{name:?}: the fixture must also list it without ™"
            );
            for field in TRADEMARK_FIELDS {
                want[*field] = plain[*field].clone();
            }
        }
        if raised_in_3x(&want["versions"]) && !raised_in_3x(&got["versions"]) {
            want["versions"] = got["versions"].clone();
        }
        if got != want {
            bad.push(format!("{name:?}:\n  want {want}\n  4.0  {got}"));
        }
    }

    let home = tempfile::tempdir().expect("tempdir");
    let home = home.path().to_string_lossy().into_owned();
    let env = DetectEnv {
        environ: py::Environ::from_pairs([("HOME", home.as_str())]),
        steam_install_path: None,
    };
    for game in &games {
        let request = Request {
            game_name: game.clone(),
            ..Request::default()
        };
        let state = build_search_state(&request, None, None, &env, None);
        let got_context = json!({
            "cleaned": state.game_name_cleaned,
            "abbreviations": state.game_abbreviations,
            "abbreviations_lower": sorted(state.game_abbreviations_lower.iter().cloned()),
            "sig_words": state.game_title_original_sig_words_for_seq,
        });
        let game_3x = without_trademark(game);
        let expected_context = &oracle["contexts"][&game_3x];
        if &got_context != expected_context {
            bad.push(format!(
                "{game:?}:\n  3.x {expected_context}\n  4.0 {got_context}"
            ));
        }
        let sig = state.game_title_original_sig_words_for_seq.clone();
        let row: String = folders
            .iter()
            .map(|folder| {
                let cell = || -> R<char> {
                    let a = are_names_similar(game, folder, 85, Some(&sig))?;
                    let b = state.component_matches_game(folder)?;
                    let c = are_names_similar(game, folder, 88, None)?;
                    let d = matches_initial_sequence(folder, &sig);
                    let code =
                        u32::from(a) + 2 * u32::from(b) + 4 * u32::from(c) + 8 * u32::from(d);
                    Ok(char::from_digit(code, 16).expect("digit"))
                };
                cell().unwrap_or('r')
            })
            .collect();
        let expected_row = oracle["matrix"][&game_3x].as_str().expect("row");
        for ((folder, e), g) in folders.iter().zip(expected_row.chars()).zip(row.chars()) {
            if e != g && !(e == 'r' && g != 'r') {
                bad.push(format!(
                    "{game:?} vs folder {folder:?}: 3.x {e} 4.0 {g} (hex bits: initials, similar88, component, similar85; r = raised)"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[cfg(unix)]
#[test]
fn linux_cases_match_3x() {
    let fixture = fixture_json();
    let oracle = load(&workspace().join("tests/parity/detect/linux.json"));
    let worlds = Path::new(fixture::LINUX_WORLDS);
    if worlds.exists() {
        std::fs::remove_dir_all(worlds).expect("remove old worlds");
    }
    for world in fixture["worlds"].as_array().expect("worlds") {
        let name = world["name"].as_str().expect("world name");
        fixture::build_world(world, &worlds.join(name)).expect("build world");
    }
    let mut bad = Vec::new();
    // Every case also runs as one game of a search of them all.
    let reads = std::sync::Arc::<crate::Reads>::default();
    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("case name");
        let root = format!(
            "{}/{}",
            fixture::LINUX_WORLDS,
            case["world"].as_str().expect("world")
        );
        let expected = &oracle["cases"][name];
        // A fixed 3.x bug: the outcome and/or the number of cancel checks
        // written in the fixture replace the 3.x ones.
        let differs = &case["differs_from_3x"];
        let want = differs.get("outcome").unwrap_or(&expected["outcome"]);
        let want_calls = differs
            .get("manager_calls")
            .unwrap_or(&expected["manager_calls"]);
        assert!(
            differs.is_null() || case["cancel_sweep"].is_null(),
            "case {name}: differs_from_3x and cancel_sweep together are not supported"
        );
        if !differs.is_null()
            && want == &expected["outcome"]
            && want_calls == &expected["manager_calls"]
        {
            bad.push(format!(
                "case {name}: marked differs_from_3x, but it says the same as 3.x"
            ));
        }
        let (got, calls) = fixture::run_linux_case(case, &root, None);
        let together = {
            let _sharing = reads.share();
            fixture::run_linux_case(case, &root, None)
        };
        if together != (got.clone(), calls) {
            bad.push(format!(
                "case {name}: with what the others read\n  {together:?}\n  alone\n  {got} {calls}"
            ));
        }
        if &got != want {
            bad.push(format!("case {name}:\n  want {want}\n  4.0  {got}"));
            continue;
        }
        let expected_calls = want_calls
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        if calls != expected_calls {
            bad.push(format!(
                "case {name}: cancel checks want {expected_calls} 4.0 {calls}"
            ));
            continue;
        }
        if !case["cancel_sweep"].as_bool().unwrap_or(false) {
            continue;
        }
        let table = expected["outcomes"].as_array().expect("outcomes");
        let points = expected["sweep_points"].as_array().expect("points");
        for (point, index) in points
            .iter()
            .zip(expected["sweep"].as_array().expect("sweep"))
        {
            let k = usize::try_from(point.as_u64().expect("point")).expect("point");
            let want = &table[usize::try_from(index.as_u64().expect("index")).expect("index")];
            let (got, _) = fixture::run_linux_case(case, &root, Some(k));
            if &got != want {
                bad.push(format!(
                    "case {name}, cancelled at check {k}:\n  3.x {want}\n  4.0 {got}"
                ));
            }
        }
    }
    std::fs::remove_dir_all(worlds).expect("remove worlds");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
