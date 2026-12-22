//! Builds the parity fixture trees (`rust/tests/fixtures/sources/`) on
//! disk, and writes drop results in the event form of the 3.x oracle. Used
//! by `cargo xtask parity-sources` and by the Rust parity tests, so both
//! read the same files and compare the same way. Not part of the crate's
//! API.
//!
//! In the spec every text may contain `<SANDBOX>` (the tree's root folder,
//! native separators) and `<SANDBOX_ESC>` (the same with every `\`
//! doubled, for Steam's VDF files).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::drop::{
    DetectionRequest, DropContext, DropOutcome, EmulatorProbe, EmulatorStatus, analysis_request,
    launcher_items,
};
use crate::lnk::build::{LnkSpec, lnk_bytes};
use crate::playnite::build::{Field, database, document};

pub const SANDBOX_MARK: &str = "<SANDBOX>";
const SANDBOX_ESC_MARK: &str = "<SANDBOX_ESC>";

/// The root as a native path string.
pub fn root_text(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

/// The root as Qt's `QUrl.toLocalFile()` gives it (forward slashes).
pub fn root_qt(root: &Path) -> String {
    root_text(root).replace('\\', "/")
}

/// Puts the root folder into a spec text.
pub fn substitute(text: &str, root: &Path) -> String {
    let native = root_text(root);
    text.replace(SANDBOX_ESC_MARK, &native.replace('\\', "\\\\"))
        .replace(SANDBOX_MARK, &native)
}

/// Takes the root folder out of a result text (native and Qt forms).
pub fn unsubstitute(text: &str, root: &Path) -> String {
    text.replace(&root_text(root), SANDBOX_MARK)
        .replace(&root_qt(root), SANDBOX_MARK)
}

/// [`substitute`] in every string of a JSON value.
pub fn substitute_value(value: &Value, root: &Path) -> Value {
    match value {
        Value::String(text) => Value::String(substitute(text, root)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| substitute_value(v, root)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (substitute(k, root), substitute_value(v, root)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// [`unsubstitute`] in every string of a JSON value.
pub fn unsubstitute_value(value: &Value, root: &Path) -> Value {
    match value {
        Value::String(text) => Value::String(unsubstitute(text, root)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| unsubstitute_value(v, root)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (unsubstitute(k, root), unsubstitute_value(v, root)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn text_field(entry: &Value, key: &str, root: &Path) -> Option<String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .map(|t| substitute(t, root))
}

fn path_of(entry: &Value, root: &Path) -> Result<PathBuf, String> {
    let relative = entry
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("fixture entry without path: {entry}"))?;
    Ok(root.join(relative))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>, String> {
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| format!("bad hex: {hex}"))
        })
        .collect()
}

fn entries<'a>(world: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    world
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn link_spec(entry: &Value, root: &Path) -> LnkSpec {
    LnkSpec {
        id_list_target: text_field(entry, "target", root),
        target_is_dir: entry
            .get("target_is_dir")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        long_names: entry
            .get("long_names")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        link_info_target: text_field(entry, "link_info", root),
        env_target: text_field(entry, "env_target", root),
        working_dir: text_field(entry, "working_dir", root),
        arguments: text_field(entry, "arguments", root),
        icon_location: text_field(entry, "icon", root),
        icon_index: entry
            .get("icon_index")
            .and_then(Value::as_i64)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0),
        ansi_strings: entry.get("ansi").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn playnite_document(fields: &Value, root: &Path) -> Result<Vec<u8>, String> {
    let mut owned: Vec<(String, String, String)> = Vec::new();
    for field in fields.as_array().into_iter().flatten() {
        let parts: Vec<String> = field
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| match p {
                Value::String(t) => substitute(t, root),
                other => other.to_string(),
            })
            .collect();
        let [kind, name, value] = parts.as_slice() else {
            return Err(format!("bad BSON field: {field}"));
        };
        owned.push((kind.clone(), name.clone(), value.clone()));
    }
    let mut binaries = Vec::new();
    for (kind, _, value) in &owned {
        if kind == "binary" {
            binaries.push(hex_bytes(value)?);
        }
    }
    let mut binary_iter = binaries.iter();
    let mut fields = Vec::new();
    for (kind, name, value) in &owned {
        fields.push(match kind.as_str() {
            "str" => Field::Str(name, value),
            "int" => Field::Int(name, value.parse().map_err(|_| format!("bad int {value}"))?),
            "bool" => Field::Bool(name, value == "true"),
            "null" => Field::Null(name),
            "binary" => Field::Binary(name, binary_iter.next().map_or(&[][..], Vec::as_slice)),
            other => return Err(format!("unknown BSON field kind {other}")),
        });
    }
    Ok(document(&fields))
}

/// Creates the files of one world of the spec under `root`.
///
/// # Errors
/// A malformed spec entry or a write error.
pub fn build_world(world: &Value, root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    for dir in entries(world, "dirs") {
        let dir = root.join(dir.as_str().ok_or("dirs: expected text")?);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    for file in entries(world, "files") {
        let path = path_of(file, root)?;
        let bytes = if let Some(hex) = file.get("hex").and_then(Value::as_str) {
            hex_bytes(hex)?
        } else {
            text_field(file, "text", root)
                .unwrap_or_default()
                .into_bytes()
        };
        write(&path, &bytes)?;
    }
    for file in entries(world, "json") {
        let path = path_of(file, root)?;
        let value = substitute_value(file.get("value").unwrap_or(&Value::Null), root);
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        write(&path, text.as_bytes())?;
    }
    for link in entries(world, "links") {
        write(&path_of(link, root)?, &lnk_bytes(&link_spec(link, root)))?;
    }
    for db in entries(world, "playnite") {
        let mut documents = Vec::new();
        for doc in entries(db, "documents") {
            documents.push(playnite_document(doc, root)?);
        }
        let gap = db.get("gap").and_then(Value::as_u64).unwrap_or(1100);
        let gap = usize::try_from(gap).map_err(|e| e.to_string())?;
        write(&path_of(db, root)?, &database(&documents, gap))?;
    }
    for stamp in entries(world, "mtimes") {
        let path = path_of(stamp, root)?;
        let seconds = stamp
            .get("seconds")
            .and_then(Value::as_u64)
            .ok_or("mtimes: seconds")?;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let file = fs::File::options()
            .write(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.set_modified(time)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Drop results in the oracle's event form
// ---------------------------------------------------------------------------

/// The emulator rules belong to `ss-emulators`; the oracle uses this
/// same stub: a path containing "fakeemu" is a supported emulator, one
/// containing "oldemu" a known unsupported one.
pub struct StubEmulators;

impl EmulatorProbe for StubEmulators {
    fn known_emulator(&self, path: &str) -> EmulatorStatus {
        let lower = path.to_lowercase();
        if lower.contains("fakeemu") {
            EmulatorStatus::Supported("fakeemu".to_owned())
        } else if lower.contains("oldemu") {
            EmulatorStatus::Unsupported("OldEmu".to_owned())
        } else {
            EmulatorStatus::NotFound
        }
    }

    fn detect(&self, target: &str) -> Option<String> {
        target
            .to_lowercase()
            .contains("fakeemu")
            .then(|| "fakeemu".to_owned())
    }
}

fn message(title: &str, args: &[&str]) -> Value {
    json!({ "kind": "message", "title": title, "args": args })
}

/// A save-folder search request in the oracle's event form.
pub fn detect_json(request: &DetectionRequest) -> Value {
    json!({
        "kind": "detect",
        "game_install_dir": request.game_install_dir,
        "profile_name": request.profile_name,
        "with_steam_games": request.with_steam_games,
        "steam_app_id": request.steam_app_id,
        "game_executable": request.game_executable,
    })
}

/// The Rust outcome in the oracle's event form.
pub fn outcome_json(outcome: &DropOutcome) -> Value {
    let events = match outcome {
        DropOutcome::Ignored => vec![],
        DropOutcome::SteamInvalidUrl => vec![message("Invalid Steam URL", &[])],
        DropOutcome::SteamGameNotInstalled { app_id } => {
            vec![message("Steam Game Not Found", &[app_id])]
        }
        DropOutcome::UnsupportedEmulator { name } => {
            vec![message("Emulator Recognized", &[name])]
        }
        DropOutcome::UnsupportedLauncher { name } => {
            vec![message("Launcher Recognized", &[name])]
        }
        DropOutcome::LauncherLocked { launcher, db_path } => {
            vec![message(
                &format!("{launcher} Library"),
                &[launcher, db_path],
            )]
        }
        DropOutcome::LauncherLibrary(library) if library.games.is_empty() => {
            vec![message(
                &format!("{} Library", library.launcher),
                &[library.launcher],
            )]
        }
        DropOutcome::LauncherLibrary(library) => vec![json!({
            "kind": "dialog",
            "launcher": true,
            "items": launcher_items(library).iter().map(|i| [&i.name, &i.path]).collect::<Vec<_>>(),
            "title": format!("{} Library", library.launcher),
        })],
        DropOutcome::Emulator { key, target, .. } => {
            vec![json!({ "kind": "emulator", "key": key, "target": target })]
        }
        DropOutcome::FolderShortcutNotSupported => {
            vec![message("Folder Shortcut Not Supported", &[])]
        }
        DropOutcome::NoExecutableInFolder { folder } => {
            vec![message("No Executable Found", &[folder])]
        }
        DropOutcome::NoValidFiles => vec![json!({
            "kind": "status",
            "text": "No valid game files found (emulators were filtered out).",
        })],
        DropOutcome::ShortcutUnresolved { target } => vec![message(
            "Shortcut Error",
            &[if target.is_empty() { "N/A" } else { target }],
        )],
        DropOutcome::ShortcutUnreadable { .. } => {
            vec![message("Shortcut Error", &["<unreadable>"])]
        }
        DropOutcome::DesktopExecMissing { exec } => vec![message(
            "Desktop File Error",
            &[exec.as_deref().unwrap_or("N/A")],
        )],
        DropOutcome::FileTypeNotSupported { file_name } => {
            vec![message("File Type Not Supported", &[file_name])]
        }
        DropOutcome::NotALauncherLink { file_name } => {
            vec![message("Not A Launcher Link", &[file_name])]
        }
        // New in 4.0: no case of the oracle has one.
        DropOutcome::OwnShortcut { file_names } => vec![message(
            "SaveState Shortcut",
            &file_names.iter().map(String::as_str).collect::<Vec<_>>(),
        )],
        DropOutcome::PathNotFound { path } => vec![message("Path Error", &[path])],
        DropOutcome::ProfileNameEmpty => vec![message("Profile Name Error", &[])],
        DropOutcome::Detect(request) => vec![detect_json(request)],
        DropOutcome::MultiProfile { items } => vec![json!({
            "kind": "dialog",
            "launcher": false,
            "items": items.iter().map(|i| [&i.name, &i.path]).collect::<Vec<_>>(),
        })],
    };
    Value::Array(events)
}

/// 3.x put the COM error text in the message; Rust has its own.
pub fn unreadable_shortcut(mut python: Value, outcome: &DropOutcome) -> Value {
    if matches!(outcome, DropOutcome::ShortcutUnreadable { .. })
        && let Some(args) = python.pointer_mut("/0/args")
    {
        *args = json!(["<unreadable>"]);
    }
    python
}

/// The list analysis of a drop that showed a list (one request per
/// line), in the oracle's event form.
pub fn analysis_json(outcome: &DropOutcome, ctx: &DropContext<'_>) -> Option<Value> {
    let items = match outcome {
        DropOutcome::MultiProfile { items } => items.clone(),
        DropOutcome::LauncherLibrary(library) if !library.games.is_empty() => {
            launcher_items(library)
        }
        _ => return None,
    };
    Some(Value::Array(
        items
            .iter()
            .map(|item| detect_json(&analysis_request(&item.name, &item.path, ctx)))
            .collect(),
    ))
}
