//! `parity-export`: runs the Python 3.x on the `config-v3` fixtures and on
//! the archive cases, and saves what it computes in `rust/tests/parity/`.
//! The Rust differential tests read those files; they never run Python
//! themselves, so CI does not need it.
//!
//! Every Python run gets its own sandbox folder in `rust/target/parity-sandbox/`
//! and its user folders (`LOCALAPPDATA`, `APPDATA`, `TEMP`, `HOME`, XDG) point
//! there. The script `python/parity_export.py` checks again, from inside
//! Python, that every folder the 3.x code would write to is in the sandbox.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Map, Value};

use crate::archive;

/// Replaces the sandbox folder in every exported path, so the files do not
/// depend on where the repository is.
const SANDBOX_MARK: &str = "<SANDBOX>";

/// Settings fixture used with every profiles fixture.
const SETTINGS_FOR_PROFILES: &str = "settings-full.json";

const PROFILE_FIXTURES: &[&str] = &[
    "profiles-old-format.json",
    "profiles-basic.json",
    "profiles-groups.json",
    "profiles-groups-invalid.json",
    "profiles-overrides-autobackup.json",
    "profiles-emulators.json",
    "profiles-invalid-entries.json",
    "profiles-unknown-fields.json",
    "profiles-corrupt.json",
];

const SETTINGS_FIXTURES: &[&str] = &[
    "settings-full.json",
    "settings-minimal.json",
    "settings-invalid-values.json",
    "settings-portable.json",
    "settings-corrupt.json",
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
                other => return Err(format!("unknown option for parity-export: {other}")),
            }
        }
        Ok(options)
    }
}

/// Folders of the repository, found from this crate's location.
struct Layout {
    repo: PathBuf,
    fixtures: PathBuf,
    archive_cases: PathBuf,
    output: PathBuf,
    sandboxes: PathBuf,
    script: PathBuf,
}

impl Layout {
    fn new() -> Result<Self, String> {
        let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
        let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
        Ok(Self {
            repo: repo.to_path_buf(),
            fixtures: workspace.join("tests").join("fixtures").join("config-v3"),
            archive_cases: workspace
                .join("tests")
                .join("fixtures")
                .join("archive")
                .join("cases.json"),
            output: workspace.join("tests").join("parity"),
            sandboxes: workspace.join("target").join("parity-sandbox"),
            script: xtask.join("python").join("parity_export.py"),
        })
    }
}

/// One Python run.
struct Case {
    /// File name of the result, without `.json`.
    name: String,
    part: &'static str,
    profiles: Option<&'static str>,
    settings: Option<&'static str>,
    /// Name of the case in `fixtures/archive/cases.json`.
    archive: Option<String>,
}

fn cases() -> Vec<Case> {
    let mut cases = vec![Case {
        name: "config/first-launch".into(),
        part: "config",
        profiles: None,
        settings: None,
        archive: None,
    }];
    for settings in SETTINGS_FIXTURES {
        cases.push(Case {
            name: format!("config/{}", settings.trim_end_matches(".json")),
            part: "config",
            profiles: None,
            settings: Some(settings),
            archive: None,
        });
    }
    for profiles in PROFILE_FIXTURES {
        cases.push(Case {
            name: format!("config/{}", profiles.trim_end_matches(".json")),
            part: "config",
            profiles: Some(profiles),
            settings: Some(SETTINGS_FOR_PROFILES),
            archive: None,
        });
    }
    cases.push(Case {
        name: "sanitize".into(),
        part: "sanitize",
        profiles: None,
        settings: None,
        archive: None,
    });
    cases
}

fn archive_cases(layout: &Layout) -> Result<Vec<Case>, String> {
    Ok(archive::case_names(&layout.archive_cases)?
        .into_iter()
        .map(|name| Case {
            name: format!("archive/{name}"),
            part: "archive",
            profiles: None,
            settings: None,
            archive: Some(name),
        })
        .collect())
}

pub fn run(options: &Options) -> Result<(), String> {
    let layout = Layout::new()?;
    let user_site = python_user_site(&options.python)?;
    let mut all = cases();
    all.extend(archive_cases(&layout)?);
    for case in all {
        let sandbox = layout.sandboxes.join(case.name.replace('/', "-"));
        let result = run_case(&layout, options, &user_site, &case, &sandbox)?;
        let path = layout.output.join(format!("{}.json", case.name));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
        text.push('\n');
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", path.display());
        if case.archive.is_some() {
            // The 3.x zip, for the Rust restore tests.
            let zip = path.with_extension("zip");
            fs::copy(sandbox.join("backup_3x.zip"), &zip)
                .map_err(|e| format!("{}: {e}", zip.display()))?;
            println!("wrote {}", zip.display());
        }
        if !options.keep_sandbox {
            fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
        }
    }
    if !options.keep_sandbox {
        // Only removes the folder if it is empty (nothing else lives there).
        let _ = fs::remove_dir(&layout.sandboxes);
    }
    Ok(())
}

/// The user site-packages of the real Python (third-party packages are
/// installed there). Asked before the user folders are redirected.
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

fn run_case(
    layout: &Layout,
    options: &Options,
    user_site: &str,
    case: &Case,
    sandbox: &Path,
) -> Result<Value, String> {
    if sandbox.exists() {
        fs::remove_dir_all(sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    let folders = [
        "config",
        "backups",
        "localappdata",
        "appdata",
        "temp",
        "home",
        "xdg-data",
        "xdg-config",
        "saves",
    ];
    for folder in folders {
        fs::create_dir_all(sandbox.join(folder)).map_err(|e| e.to_string())?;
    }
    let config_dir = sandbox.join("config");
    if let Some(name) = case.profiles {
        fs::copy(
            layout.fixtures.join(name),
            config_dir.join("game_save_profiles.json"),
        )
        .map_err(|e| format!("{name}: {e}"))?;
    }
    if let Some(name) = case.settings {
        let text =
            fs::read_to_string(layout.fixtures.join(name)).map_err(|e| format!("{name}: {e}"))?;
        let text = redirect_backup_dir(&text, &sandbox.join("backups"))?;
        fs::write(config_dir.join("settings.json"), text).map_err(|e| e.to_string())?;
    }

    let out_path = sandbox.join("result.json");
    let mut command = Command::new(&options.python);
    command
        .arg("-B")
        .arg(&layout.script)
        .arg(case.part)
        .arg(&layout.repo)
        .arg(sandbox)
        .arg(user_site)
        .arg(&out_path)
        .current_dir(sandbox)
        .env_remove("PYTHONPATH")
        .env("PYTHONUTF8", "1")
        .env("LOCALAPPDATA", sandbox.join("localappdata"))
        .env("APPDATA", sandbox.join("appdata"))
        .env("TEMP", sandbox.join("temp"))
        .env("TMP", sandbox.join("temp"))
        .env("TMPDIR", sandbox.join("temp"))
        .env("HOME", sandbox.join("home"))
        .env("USERPROFILE", sandbox.join("home"))
        .env("XDG_DATA_HOME", sandbox.join("xdg-data"))
        .env("XDG_CONFIG_HOME", sandbox.join("xdg-config"));
    if let Some(name) = &case.archive {
        let rust_zip = archive::prepare(&layout.archive_cases, name, sandbox)?;
        command.arg(&layout.archive_cases).arg(name).arg(rust_zip);
    }
    let output = command
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "{}: Python failed\n{}",
            case.name,
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let text = fs::read_to_string(&out_path).map_err(|e| format!("{}: {e}", out_path.display()))?;
    let mut result: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    hide_sandbox(&mut result, sandbox);

    let mut inputs = Map::new();
    inputs.insert("profiles".into(), case.profiles.into());
    inputs.insert("settings".into(), case.settings.into());
    if let Some(name) = &case.archive {
        inputs.insert(
            "archive_case".into(),
            format!("fixtures/archive/cases.json: {name}").into(),
        );
    }
    if case.settings.is_some() {
        inputs.insert(
            "backup_base_dir_replaced_with".into(),
            format!("{SANDBOX_MARK}/backups").into(),
        );
    }
    let mut file = Map::new();
    file.insert(
        "about".into(),
        "Written by `cargo xtask parity-export` from the Python 3.x. Do not edit.".into(),
    );
    file.insert("inputs".into(), Value::Object(inputs));
    if let Value::Object(fields) = result {
        file.extend(fields);
    }
    Ok(Value::Object(file))
}

/// Points `backup_base_dir` into the sandbox: 3.x creates that folder when it
/// reads the settings. A file that is not a JSON object is copied unchanged
/// (3.x cannot read it, so it creates nothing).
fn redirect_backup_dir(text: &str, backups: &Path) -> Result<String, String> {
    let Ok(Value::Object(mut settings)) = serde_json::from_str::<Value>(text) else {
        return Ok(text.to_owned());
    };
    let dir = backups.to_str().ok_or("sandbox path is not UTF-8")?;
    settings.insert("backup_base_dir".into(), dir.into());
    serde_json::to_string_pretty(&Value::Object(settings)).map_err(|e| e.to_string())
}

/// Replaces the sandbox folder with `<SANDBOX>` (and `\` with `/` after it) in
/// every string.
fn hide_sandbox(value: &mut Value, sandbox: &Path) {
    let prefix = sandbox.to_string_lossy().into_owned();
    walk_strings(value, &mut |text: &mut String| {
        if let Some(rest) = text.strip_prefix(&prefix) {
            *text = format!("{SANDBOX_MARK}{}", rest.replace('\\', "/"));
        }
    });
}

fn walk_strings(value: &mut Value, change: &mut dyn FnMut(&mut String)) {
    match value {
        Value::String(text) => change(text),
        Value::Array(items) => items.iter_mut().for_each(|item| walk_strings(item, change)),
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|item| walk_strings(item, change)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_folder_is_hidden_in_strings() {
        let sandbox = Path::new("D:\\repo\\rust\\target\\parity-sandbox\\case");
        let mut value = serde_json::json!({
            "dir": "D:\\repo\\rust\\target\\parity-sandbox\\case\\backups",
            "other": ["C:\\Games\\Saves"],
        });
        hide_sandbox(&mut value, sandbox);
        assert_eq!(value["dir"], "<SANDBOX>/backups");
        assert_eq!(value["other"][0], "C:\\Games\\Saves");
    }

    #[test]
    fn backup_dir_is_redirected_only_in_json_objects() {
        let backups = Path::new("/sandbox/backups");
        let text = redirect_backup_dir(r#"{"backup_base_dir": "E:\\B", "theme": "dark"}"#, backups)
            .unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["backup_base_dir"], "/sandbox/backups");
        assert_eq!(value["theme"], "dark");
        assert_eq!(
            redirect_backup_dir("{ broken", backups).unwrap(),
            "{ broken"
        );
    }

    #[test]
    fn every_case_has_a_distinct_output_file() {
        let names: std::collections::HashSet<String> =
            cases().into_iter().map(|c| c.name).collect();
        assert_eq!(names.len(), cases().len());
    }
}
