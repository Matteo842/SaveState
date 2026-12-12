//! Archive cases of `parity-export`. For each case of
//! `rust/tests/fixtures/archive/cases.json` this builds the save tree in the
//! sandbox and backs it up with `ss-archive`, before the Python 3.x runs: the
//! Python then makes its own backup of the same tree and restores both zips.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use ss_archive::{BackupRequest, NoObserver, UnreadablePolicy, write_backup};
use ss_model::{CompressionMode, FolderName};

/// Names of the cases, in the order of the file.
pub fn case_names(cases_file: &Path) -> Result<Vec<String>, String> {
    Ok(read_cases(cases_file)?.keys().cloned().collect())
}

/// Builds the tree of case `name` in `<sandbox>/saves`, backs it up into
/// `<sandbox>/rust-backups/` and returns the path of the zip.
pub fn prepare(cases_file: &Path, name: &str, sandbox: &Path) -> Result<PathBuf, String> {
    let cases = read_cases(cases_file)?;
    let case = cases
        .get(name)
        .ok_or_else(|| format!("{}: no case {name}", cases_file.display()))?;
    let saves = sandbox.join("saves");

    let files = case
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{name}: no \"files\" object"))?;
    for (relative, content) in files {
        let path = join_relative(&saves, relative);
        let parent = path.parent().ok_or("file without a folder")?;
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        fs::write(&path, content_bytes(content)?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    for relative in strings(case, "empty_folders")? {
        let path = join_relative(&saves, &relative);
        fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }

    let sources: Vec<PathBuf> = strings(case, "sources")?
        .iter()
        .map(|relative| join_relative(&saves, relative))
        .collect();
    let profile_name = case
        .get("profile_name")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{name}: no \"profile_name\""))?;
    let folder = FolderName::from_profile_name(profile_name);
    let profile_dir = sandbox.join("rust-backups").join(folder.as_str());
    let now = jiff::ZonedDateTime::now();
    let request = BackupRequest {
        profile_name,
        folder: &folder,
        profile_dir: &profile_dir,
        sources: &sources,
        compression: CompressionMode::Standard,
        unreadable: UnreadablePolicy::Fail,
        now: &now,
    };
    let written = write_backup(&request, &mut NoObserver)
        .map_err(|e| format!("{name}: the Rust backup failed: {e}"))?;
    Ok(written.path)
}

fn read_cases(cases_file: &Path) -> Result<Map<String, Value>, String> {
    let text =
        fs::read_to_string(cases_file).map_err(|e| format!("{}: {e}", cases_file.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", cases_file.display()))?;
    match value.get("cases") {
        Some(Value::Object(cases)) => Ok(cases.clone()),
        _ => Err(format!("{}: no \"cases\" object", cases_file.display())),
    }
}

/// `a/b/c` below `root`, one component at a time, so a Windows path never
/// mixes `\` and `/`.
fn join_relative(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn strings(case: &Value, key: &str) -> Result<Vec<String>, String> {
    let list = case
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("no \"{key}\" list"))?;
    list.iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("\"{key}\" holds a value that is not text: {item}"))
        })
        .collect()
}

/// A text, or `{"repeat": text, "times": n}` for a large file.
fn content_bytes(content: &Value) -> Result<Vec<u8>, String> {
    if let Some(text) = content.as_str() {
        return Ok(text.as_bytes().to_vec());
    }
    let text = content.get("repeat").and_then(Value::as_str);
    let times = content
        .get("times")
        .and_then(Value::as_u64)
        .and_then(|times| usize::try_from(times).ok());
    match (text, times) {
        (Some(text), Some(times)) => Ok(text.repeat(times).into_bytes()),
        _ => Err(format!("unknown file content: {content}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_files_are_a_repeated_text() {
        let content = serde_json::json!({"repeat": "ab", "times": 3});
        assert_eq!(content_bytes(&content).unwrap(), b"ababab");
        assert_eq!(content_bytes(&"x".into()).unwrap(), b"x");
        assert!(content_bytes(&7.into()).is_err());
    }

    #[test]
    fn relative_paths_are_joined_one_part_at_a_time() {
        let path = join_relative(Path::new("root"), "Game/sub/save.dat");
        assert_eq!(
            path,
            Path::new("root").join("Game").join("sub").join("save.dat")
        );
    }
}
