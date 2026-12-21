//! The 4.0 tag order and asset choice against what the real 3.x code
//! answered (`cargo xtask parity-updater` recorded it in
//! `rust/tests/parity/updater/updater.json`; no Python runs here).

use std::cmp::Ordering;
use std::path::Path;

use serde_json::Value;
use ss_updater::release::{Asset, Package, Release, pick_assets};
use ss_updater::version::compare_tags;

fn recorded() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parity/updater/updater.json");
    let text = std::fs::read_to_string(&path).expect("run `cargo xtask parity-updater` first");
    serde_json::from_str(&text).expect("json")
}

fn as_number(order: Option<Ordering>) -> Value {
    match order {
        None => Value::Null,
        Some(Ordering::Less) => (-1).into(),
        Some(Ordering::Equal) => 0.into(),
        Some(Ordering::Greater) => 1.into(),
    }
}

/// Tags whose order differs from 3.x on purpose: pre-releases (3.x read
/// `4.0.0-beta.1` as `4.0.0.1`, after `4.0.0`) and an empty pre-release
/// part. See `version.rs`, tests `differs_from_3x_*`.
fn differs_on_purpose(tag: &str) -> bool {
    tag.contains('-')
}

#[test]
fn tag_order_matches_3x_except_pre_releases() {
    let recorded = recorded();
    let pairs = recorded["compare"].as_array().expect("compare");
    assert!(pairs.len() > 1000, "{} pairs", pairs.len());
    let mut differing = Vec::new();
    for pair in pairs {
        let a = pair[0].as_str().expect("a");
        let b = pair[1].as_str().expect("b");
        let ours = as_number(compare_tags(a, b));
        if ours == pair[2] {
            continue;
        }
        assert!(
            differs_on_purpose(a) || differs_on_purpose(b),
            "{a:?} vs {b:?}: 3.x {}, 4.0 {ours}",
            pair[2]
        );
        differing.push((a.to_owned(), b.to_owned()));
    }
    // The bug that is fixed really is in the recording.
    assert!(differing.contains(&("v4.0.0-beta.1".to_owned(), "v4.0.0".to_owned())));
}

/// What 4.0 picks for each recorded case (system, asset names): the exact
/// workflow name of this release's version with its `.minisig`, or nothing.
fn expected_4x(system: &str, names: &[&str]) -> Option<&'static str> {
    let has = |name: &str| names.contains(&name);
    match system {
        "windows" if has("SaveState_v4.1_Win.zip") && has("SaveState_v4.1_Win.zip.minisig") => {
            Some("SaveState_v4.1_Win.zip")
        }
        "linux" if has("SaveState_v4.1.AppImage") && has("SaveState_v4.1.AppImage.minisig") => {
            Some("SaveState_v4.1.AppImage")
        }
        _ => None,
    }
}

#[test]
fn asset_choice_matches_3x_where_3x_picked_the_signed_release_file() {
    let recorded = recorded();
    let mut differences = 0;
    for case in recorded["assets"].as_array().expect("assets") {
        let system = case["system"].as_str().expect("system");
        let names: Vec<&str> = case["names"]
            .as_array()
            .expect("names")
            .iter()
            .map(|name| name.as_str().expect("name"))
            .collect();
        let release = Release {
            tag_name: "v4.1".to_owned(),
            name: None,
            draft: false,
            prerelease: false,
            html_url: None,
            body: None,
            published_at: None,
            assets: names
                .iter()
                .map(|name| Asset {
                    name: (*name).to_owned(),
                    size: 1,
                    browser_download_url: format!("https://example.invalid/{name}"),
                })
                .collect(),
        };
        let package = if system == "windows" {
            Package::WindowsZip
        } else {
            Package::AppImage
        };
        let ours = pick_assets(&release, package)
            .ok()
            .map(|pair| pair.file.name);
        assert_eq!(
            ours.as_deref(),
            expected_4x(system, &names),
            "{system} {names:?}"
        );
        let theirs = case["picked"].as_str();
        if ours.as_deref() != theirs {
            // differs_from_3x: 3.x took a bare .exe, an unsigned zip, an
            // older version's zip or a tarball; 4.0 only the signed file
            // with this release's name (release.rs).
            differences += 1;
        } else if let Some(name) = theirs {
            assert!(names.contains(&format!("{name}.minisig").as_str()));
        }
    }
    assert!(differences > 0);
}
