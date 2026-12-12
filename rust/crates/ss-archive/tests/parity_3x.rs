//! Differential tests against the Python 3.x, on the invented save trees of
//! `rust/tests/fixtures/archive/cases.json`. The Python results are in
//! `rust/tests/parity/archive/`, written by `cargo xtask parity-export`, which
//! also made a zip with this crate and had 3.x restore it.
//!
//! What must hold for every case:
//! - a Rust zip has the same entries as a 3.x zip (names, sizes, checksums,
//!   compression method), apart from the manifest;
//! - 3.x reads the Rust zip and its manifest;
//! - 3.x restores the Rust zip exactly as it restores its own zip;
//! - Rust restores the 3.x zip (`<case>.zip`, saved by the export).

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use common::{TestRoot, now, request, tree};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ss_archive::{MANIFEST_PATH, Mapping, NoObserver, plan_restore, restore, write_backup};
use ss_model::FolderName;

/// Cases that 3.x cannot restore, from its own zips too, with the reason.
/// The 4.0 restore (`ss-archive`, next piece) restores them.
const KNOWN_3X_RESTORE_FAILURES: &[(&str, &str)] = &[(
    "folder-and-file",
    "3.x matches folders by their name and single files by their file name, \
     never both in one restore: a profile with a folder and a file fails",
)];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// (case name, case, Python result), for every case of `cases.json`.
fn cases() -> Vec<(String, Value, Value)> {
    let cases = read_json(&workspace().join("tests/fixtures/archive/cases.json"));
    let cases = cases["cases"].as_object().expect("cases object");
    assert!(!cases.is_empty());
    cases
        .iter()
        .map(|(name, case)| {
            let result = read_json(
                &workspace()
                    .join("tests/parity/archive")
                    .join(format!("{name}.json")),
            );
            (name.clone(), case.clone(), result)
        })
        .collect()
}

fn text_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("list")
        .iter()
        .map(|item| item.as_str().expect("text").to_owned())
        .collect()
}

fn join_relative(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn content_bytes(content: &Value) -> Vec<u8> {
    if let Some(text) = content.as_str() {
        return text.as_bytes().to_vec();
    }
    let text = content["repeat"].as_str().expect("repeat");
    let times = content["times"].as_u64().expect("times");
    text.repeat(usize::try_from(times).expect("times"))
        .into_bytes()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Builds the case's tree below `root.saves()`; returns the sources.
fn build_tree(root: &TestRoot, case: &Value) -> Vec<PathBuf> {
    for (relative, content) in case["files"].as_object().expect("files") {
        let path = join_relative(&root.saves(), relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, content_bytes(content)).expect("write");
    }
    for relative in text_list(&case["empty_folders"]) {
        fs::create_dir_all(join_relative(&root.saves(), &relative)).expect("create dir");
    }
    text_list(&case["sources"])
        .iter()
        .map(|relative| join_relative(&root.saves(), relative))
        .collect()
}

/// Builds the case's tree and backs it up with Rust.
fn rust_backup(root: &TestRoot, case: &Value) -> PathBuf {
    let sources = build_tree(root, case);
    let profile_name = case["profile_name"].as_str().expect("profile name");
    let folder = FolderName::from_profile_name(profile_name);
    let profile_dir = root.profile_dir(&folder);
    let time = now();
    let request = request(profile_name, &folder, &profile_dir, &sources, &time);
    write_backup(&request, &mut NoObserver)
        .expect("Rust backup")
        .path
}

/// The entries as `parity_export.py` lists them: no manifest, sorted.
fn entries(zip_path: &Path) -> Value {
    let mut archive = zip::ZipArchive::new(File::open(zip_path).expect("open")).expect("zip");
    let mut entries = BTreeMap::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).expect("entry");
        let name = entry.name().expect("name").into_owned();
        if name == MANIFEST_PATH {
            continue;
        }
        let method = match entry.compression() {
            zip::CompressionMethod::Stored => 0,
            zip::CompressionMethod::Deflated => 8,
            other => panic!("{name}: unexpected method {other:?}"),
        };
        let value = json!({
            "name": name,
            "size": entry.size(),
            "crc32": entry.crc32(),
            "method": method,
        });
        entries.insert(name, value);
    }
    Value::Array(entries.into_values().collect())
}

#[test]
fn every_case_has_a_python_result() {
    for (name, _, result) in cases() {
        assert_eq!(result["case"], name.as_str());
    }
    let mut on_disk: Vec<String> = fs::read_dir(workspace().join("tests/parity/archive"))
        .expect("parity folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    on_disk.sort();
    let mut expected: Vec<String> = cases()
        .into_iter()
        .flat_map(|(name, _, _)| [format!("{name}.json"), format!("{name}.zip")])
        .collect();
    expected.sort();
    assert_eq!(
        on_disk, expected,
        "a result without a case, or the opposite"
    );
}

#[test]
fn rust_zips_have_the_entries_of_3x_zips() {
    for (name, case, result) in cases() {
        let root = TestRoot::new();
        let zip_path = rust_backup(&root, &case);
        assert_eq!(
            entries(&zip_path),
            result["backup_3x"]["entries"],
            "case {name}"
        );
    }
}

#[test]
fn the_3x_code_reads_rust_zips() {
    for (name, _, result) in cases() {
        let ours = &result["backup_3x"];
        let rust = &result["rust_zip_seen_by_3x"];
        assert_eq!(rust["valid"], true, "case {name}: {}", rust["error"]);
        assert_eq!(rust["first_bad_entry"], Value::Null, "case {name}");
        assert_eq!(rust["has_manifest"], true, "case {name}");
        assert_eq!(rust["entries"], ours["entries"], "case {name}");
        assert_eq!(ours["manifest"]["schema"], 1, "case {name}");
        assert_eq!(rust["manifest"]["schema"], 2, "case {name}");
        for key in ["profile_name", "paths", "multiple_paths", "platform"] {
            assert_eq!(
                rust["manifest"][key], ours["manifest"][key],
                "case {name}: {key}"
            );
        }
    }
}

#[test]
fn the_3x_code_restores_rust_zips_like_its_own() {
    for (name, case, result) in cases() {
        let ours = &result["restore_3x_zip"];
        let rust = &result["restore_rust_zip"];
        assert_eq!(rust, ours, "case {name}");

        let known_failure = KNOWN_3X_RESTORE_FAILURES
            .iter()
            .any(|(failing, _)| *failing == name);
        assert_eq!(
            ours["success"], !known_failure,
            "case {name}: {}",
            ours["message"]
        );
        if known_failure {
            continue;
        }
        // Every file is back as it was, and nothing else is there: the file
        // added before the restore is gone. Empty folders are not in a 3.x
        // zip, so they do not come back.
        let expected: BTreeMap<String, Value> = case["files"]
            .as_object()
            .expect("files")
            .iter()
            .map(|(relative, content)| {
                let bytes = content_bytes(content);
                let entry = json!({"size": bytes.len(), "sha256": sha256_hex(&bytes)});
                (relative.clone(), entry)
            })
            .collect();
        let restored: BTreeMap<String, Value> = ours["tree"]["files"]
            .as_object()
            .expect("tree")
            .iter()
            .map(|(relative, entry)| (relative.clone(), entry.clone()))
            .collect();
        assert_eq!(restored, expected, "case {name}");
    }
}

/// As `parity_export.py` does before each restore: one save changed and a
/// file that is not in the backup added to every source.
fn damage(sources: &[PathBuf]) {
    for source in sources {
        if source.is_dir() {
            let first = tree(source).into_keys().next().expect("a file");
            fs::write(join_relative(source, &first), "damaged").expect("write");
            fs::write(source.join("stray.tmp"), "not in the backup").expect("write");
        } else {
            fs::write(source, "damaged").expect("write");
        }
    }
}

#[test]
fn rust_restores_the_3x_zips() {
    // Also the folder-and-file case, which 3.x itself cannot restore.
    for (name, case, _) in cases() {
        let root = TestRoot::new();
        let sources = build_tree(&root, &case);
        damage(&sources);
        let zip = workspace()
            .join("tests/parity/archive")
            .join(format!("{name}.zip"));

        let plan = plan_restore(&zip, &sources).unwrap_or_else(|e| panic!("{name}: {e}"));
        // The manifest holds `<SANDBOX>` paths: like a backup from another PC.
        assert_eq!(plan.mapping, Mapping::SameNames, "case {name}");
        restore(plan, &mut NoObserver).unwrap_or_else(|e| panic!("{name}: {e}"));

        let expected: BTreeMap<String, String> = case["files"]
            .as_object()
            .expect("files")
            .iter()
            .map(|(relative, content)| {
                let text = String::from_utf8(content_bytes(content)).expect("text");
                (relative.clone(), text)
            })
            .collect();
        assert_eq!(tree(&root.saves()), expected, "case {name}");
    }
}
