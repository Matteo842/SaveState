//! A GitHub release (the fields SaveState reads) and the choice of the
//! file to download.
//!
//! Asset names are the release workflow's, unchanged from 3.x (the `WinGet`
//! manifest and the `VirusTotal` job look for the same names):
//! - Windows: `SaveState_v<version>_Win.zip` (`SaveState.exe`, `LICENSE`,
//!   `README.md` at the root);
//! - Linux: `SaveState_v<version>.AppImage`;
//! - each with its minisign signature `<name>.minisig` next to it.
//!
//! Differences from 3.x `_pick_release_asset`: 3.x took the first `.exe`,
//! else any `win*.zip`, else any `.zip` (Linux: `.AppImage`, then any
//! `.tar.gz`/`linux*.zip`). Here only the exact name of this release's
//! version is taken, with its signature: another `.zip` (a source archive,
//! a 3.x build next to a 4.0 one) is never installed by mistake, and the
//! name ties the file to the version that was compared.

use serde::{Deserialize, Serialize};

/// The fields of `GET /repos/{repo}/releases/latest` that are used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    /// The release page (for "download it yourself").
    #[serde(default)]
    pub html_url: Option<String>,
    /// The release notes (Markdown).
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// One file of a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    /// Bytes, as GitHub reports them.
    #[serde(default)]
    pub size: u64,
    pub browser_download_url: String,
}

/// What SaveState is distributed as, per system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Package {
    /// Windows: the portable zip with `SaveState.exe`.
    WindowsZip,
    /// Linux: the `.AppImage` file.
    AppImage,
}

impl Package {
    /// The file name of this package in the release of `tag`.
    pub fn asset_name(self, tag: &str) -> String {
        // The workflow names files `SaveState_v<version>` and tags
        // releases `v<version>`; a tag typed without `v` still matches.
        let version = tag.trim().trim_start_matches(['v', 'V']);
        match self {
            Self::WindowsZip => format!("SaveState_v{version}_Win.zip"),
            Self::AppImage => format!("SaveState_v{version}.AppImage"),
        }
    }
}

/// The file to install and its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetPair {
    pub file: Asset,
    pub signature: Asset,
}

/// Why a release has nothing to install.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssetProblem {
    #[error("the release has no file named {0}")]
    Missing(String),
    #[error("the release has no signature {0} (unsigned files are never installed)")]
    Unsigned(String),
}

/// The package file of `release` and its `.minisig`.
///
/// # Errors
/// The file or its signature is not in the release.
pub fn pick_assets(release: &Release, package: Package) -> Result<AssetPair, AssetProblem> {
    let wanted = package.asset_name(&release.tag_name);
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|asset| asset.name.eq_ignore_ascii_case(name))
            .cloned()
    };
    let file = find(&wanted).ok_or_else(|| AssetProblem::Missing(wanted.clone()))?;
    let signature_name = format!("{}.minisig", file.name);
    let signature = find(&signature_name).ok_or(AssetProblem::Unsigned(signature_name))?;
    Ok(AssetPair { file, signature })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.to_owned(),
            size: 10,
            browser_download_url: format!("https://example.invalid/{name}"),
        }
    }

    fn release(tag: &str, names: &[&str]) -> Release {
        Release {
            tag_name: tag.to_owned(),
            name: None,
            draft: false,
            prerelease: false,
            html_url: None,
            body: None,
            published_at: None,
            assets: names.iter().map(|name| asset(name)).collect(),
        }
    }

    const FULL: &[&str] = &[
        "SaveState_v4.1_Win.zip",
        "SaveState_v4.1_Win.zip.minisig",
        "SaveState_v4.1.AppImage",
        "SaveState_v4.1.AppImage.minisig",
        "SaveState_v4.1_Linux.tar.xz",
        "SHA256SUMS",
    ];

    #[test]
    fn picks_the_workflow_names_with_their_signatures() {
        let release = release("v4.1", FULL);
        let win = pick_assets(&release, Package::WindowsZip).expect("windows");
        assert_eq!(win.file.name, "SaveState_v4.1_Win.zip");
        assert_eq!(win.signature.name, "SaveState_v4.1_Win.zip.minisig");
        let linux = pick_assets(&release, Package::AppImage).expect("linux");
        assert_eq!(linux.file.name, "SaveState_v4.1.AppImage");
        assert_eq!(linux.signature.name, "SaveState_v4.1.AppImage.minisig");
    }

    #[test]
    fn a_tag_without_v_and_other_case_still_match() {
        let release = release(
            "4.1",
            &["savestate_v4.1_win.zip", "SAVESTATE_V4.1_WIN.ZIP.MINISIG"],
        );
        let pair = pick_assets(&release, Package::WindowsZip).expect("pair");
        assert_eq!(pair.file.name, "savestate_v4.1_win.zip");
    }

    #[test]
    fn missing_file_or_signature_is_refused() {
        let unsigned = release("v4.1", &["SaveState_v4.1_Win.zip"]);
        assert_eq!(
            pick_assets(&unsigned, Package::WindowsZip),
            Err(AssetProblem::Unsigned(
                "SaveState_v4.1_Win.zip.minisig".to_owned()
            ))
        );
        let linux_only = release(
            "v4.1",
            &["SaveState_v4.1.AppImage", "SaveState_v4.1.AppImage.minisig"],
        );
        assert_eq!(
            pick_assets(&linux_only, Package::WindowsZip),
            Err(AssetProblem::Missing("SaveState_v4.1_Win.zip".to_owned()))
        );
    }

    #[test]
    fn differs_from_3x_no_bare_exe_or_other_zip() {
        // 3.x: ".exe" first, then any "win*.zip", then any ".zip".
        let release = release(
            "v4.1",
            &[
                "SaveState.exe",
                "SaveState_v4.0_Win.zip",
                "SaveState_v4.0_Win.zip.minisig",
                "source.zip",
            ],
        );
        assert_eq!(
            pick_assets(&release, Package::WindowsZip),
            Err(AssetProblem::Missing("SaveState_v4.1_Win.zip".to_owned()))
        );
    }

    #[test]
    fn differs_from_3x_no_tarball_on_linux() {
        // 3.x fell back to a ".tar.gz"; 4.0 replaces only the AppImage.
        let release = release(
            "v4.1",
            &[
                "SaveState_v4.1_Linux.tar.gz",
                "SaveState_v4.1_Linux.tar.gz.minisig",
            ],
        );
        assert!(matches!(
            pick_assets(&release, Package::AppImage),
            Err(AssetProblem::Missing(_))
        ));
    }

    #[test]
    fn reads_a_github_answer() {
        let json = r#"{"tag_name":"v4.1","name":"SaveState v4.1","draft":false,
            "prerelease":false,"html_url":"https://github.com/x/y/releases/tag/v4.1",
            "body":"notes","published_at":"2026-12-01T10:00:00Z","id":1,
            "assets":[{"name":"a.zip","size":5,"browser_download_url":"https://x/a.zip","id":2}]}"#;
        let release: Release = serde_json::from_str(json).expect("json");
        assert_eq!(release.tag_name, "v4.1");
        assert_eq!(release.assets[0].size, 5);
    }
}
