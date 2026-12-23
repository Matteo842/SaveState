//! Parity with 3.x `save_path_finder.py`: the results that
//! `cargo xtask parity-detect` saved from the real 3.x code
//! (`rust/tests/parity/detect/windows.json`) against this port, on the same
//! trees (`rust/tests/fixtures/detect/windows.json`).
//!
//! Every difference is a porting bug: paths, scores, order, helper results.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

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

fn fixture_json() -> Value {
    load(&workspace().join("tests/fixtures/detect/windows.json"))
}

fn oracle() -> Value {
    load(&workspace().join("tests/parity/detect/windows.json"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|v| v.as_str().expect("string").to_owned())
        .collect()
}

fn sorted_unique(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values.dedup();
    values
}

#[test]
fn config_lists_match_3x() {
    let oracle = oracle();
    let config = &oracle["config"];
    let sorted = |list: &[&str]| sorted_unique(list.iter().map(|s| (*s).to_owned()).collect());
    let ordered = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        strings(&config["SIMILARITY_IGNORE_WORDS"]),
        sorted(SIMILARITY_IGNORE_WORDS)
    );
    assert_eq!(
        strings(&config["COMMON_SAVE_EXTENSIONS"]),
        sorted(COMMON_SAVE_EXTENSIONS)
    );
    assert_eq!(
        strings(&config["COMMON_SAVE_FILENAMES"]),
        sorted(COMMON_SAVE_FILENAMES)
    );
    assert_eq!(
        strings(&config["COMMON_SAVE_SUBDIRS"]),
        ordered(COMMON_SAVE_SUBDIRS)
    );
    assert_eq!(
        strings(&config["BANNED_FOLDER_NAMES_LOWER"]),
        sorted(BANNED_FOLDER_NAMES_LOWER)
    );
    assert_eq!(
        strings(&config["COMMON_PUBLISHERS"]),
        ordered(COMMON_PUBLISHERS)
    );
}

#[test]
fn fuzz_scores_match_thefuzz() {
    let fixture = fixture_json();
    let oracle = oracle();
    let list = strings(&fixture["names"]["fuzz"]);
    let expected = oracle["fuzz"].as_array().expect("fuzz");
    let mut k = 0;
    let mut bad = Vec::new();
    for a in &list {
        for b in &list {
            let got = json!([
                fuzz::ratio(a, b),
                fuzz::token_sort_ratio(a, b),
                fuzz::token_set_ratio(a, b)
            ]);
            if got != expected[k] {
                bad.push(format!("{a:?} / {b:?}: 3.x {} 4.0 {got}", expected[k]));
            }
            k += 1;
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn fnmatch_matches_python() {
    let fixture = fixture_json();
    let oracle = oracle();
    let patterns = strings(&fixture["names"]["fnmatch_patterns"]);
    let names = strings(&fixture["names"]["fnmatch_names"]);
    let expected = strings(&oracle["fnmatch"]);
    let mut bad = Vec::new();
    for (pattern, row) in patterns.iter().zip(&expected) {
        let got: String = names
            .iter()
            .map(|n| {
                if fsx::fnmatch_nt(n, pattern) {
                    '1'
                } else {
                    '0'
                }
            })
            .collect();
        if &got != row {
            bad.push(format!("{pattern:?}: 3.x {row} 4.0 {got}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn helpers_match_3x() {
    let oracle = oracle();
    let mut bad = Vec::new();
    for (name, expected) in oracle["helpers"].as_object().expect("helpers") {
        let got = json!({
            "variants": folder_name_variants(name),
            "versions": title_version_tokens(name),
            "clean": clean_for_comparison(name),
            "numerals": normalize_numerals(name),
            "has_version": has_version_number(name),
            "compact": compact_title(name),
            "folder_abbreviations": sorted_unique(generate_folder_abbreviations(name)),
            "split_acronym": split_acronym_word(name)
                .into_iter()
                .map(|(a, b)| json!([a, b]))
                .collect::<Vec<_>>(),
            "numeral_variants": sorted_unique(get_numeral_variants(name)),
        });
        if &got != expected {
            bad.push(format!("{name:?}:\n  3.x {expected}\n  4.0 {got}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn name_matching_matches_3x() {
    let fixture = fixture_json();
    let oracle = oracle();
    let games = strings(&fixture["names"]["games"]);
    let folders = strings(&fixture["names"]["folders"]);
    let home = tempfile::tempdir().expect("tempdir");
    let home = home.path().to_string_lossy().into_owned();
    let env = DetectEnv {
        environ: Environ::from_pairs([("USERPROFILE", home.as_str())]),
        steam_install_path: None,
    };
    let mut bad = Vec::new();
    for game in &games {
        let request = Request {
            game_name: game.clone(),
            ..Request::default()
        };
        let context = GameContext::new(&request, &env.environ).expect("context");
        let got_context = json!({
            "sanitized": context.sanitized_name,
            "abbreviations": context.game_abbreviations,
            "sig_words": context.game_title_sig_words,
        });
        let finder = SavePathFinder::new(context, &env, None);
        let mut got_context = got_context;
        got_context["core_words"] = json!(finder.core_words(game));
        let expected_context = &oracle["contexts"][game];
        if &got_context != expected_context {
            bad.push(format!(
                "{game:?}:\n  3.x {expected_context}\n  4.0 {got_context}"
            ));
        }
        let sanitized = finder.context.sanitized_name.clone();
        let row: String = folders
            .iter()
            .map(|folder| {
                let similar = finder.are_names_similar(&sanitized, folder);
                let matched = finder.is_game_match(folder);
                let abbrev = finder.context.matches_game_abbreviation(folder);
                let shares_core = finder.share_core_title(&sanitized, folder);
                let code = u32::from(similar)
                    + 2 * u32::from(matched)
                    + 4 * u32::from(abbrev)
                    + 8 * u32::from(shares_core);
                char::from_digit(code, 16).expect("digit")
            })
            .collect();
        let expected_row = oracle["matrix"][game].as_str().expect("row");
        for ((folder, e), g) in folders.iter().zip(expected_row.chars()).zip(row.chars()) {
            if e != g {
                bad.push(format!(
                    "{game:?} vs folder {folder:?}: 3.x {e} 4.0 {g} (hex bits: core, abbrev, match, similar)"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn cases_match_3x() {
    let fixture = fixture_json();
    let oracle = oracle();
    // Under rust/target/: the system temp folder is scanned by the antivirus
    // and makes the walk twice as slow.
    let target = workspace().join("target");
    std::fs::create_dir_all(&target).expect("target folder");
    let temp = tempfile::tempdir_in(&target).expect("tempdir");
    for world in fixture["worlds"].as_array().expect("worlds") {
        let name = world["name"].as_str().expect("name");
        fixture::build_world(world, &temp.path().join(name)).expect("world");
    }
    let mut bad = Vec::new();
    // Every case also runs as one game of a search of them all.
    let reads = Arc::<Reads>::default();
    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("name");
        let world = case["world"].as_str().expect("world");
        let root = temp.path().join(world).to_string_lossy().into_owned();
        let got = fixture::run_windows_case(case, &root);
        let together = {
            let _sharing = reads.share();
            fixture::run_windows_case(case, &root)
        };
        if together != got {
            bad.push(format!(
                "case {name}: with what the others read\n  {together}\n  alone\n  {got}"
            ));
        }
        let mut expected = oracle["cases"][name].clone();
        if let Some(obj) = expected.as_object_mut() {
            obj.remove("error");
        }
        if got != expected {
            bad.push(format!(
                "case {name}:\n  3.x {}\n  4.0 {}",
                serde_json::to_string_pretty(&expected).unwrap_or_default(),
                serde_json::to_string_pretty(&got).unwrap_or_default()
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
