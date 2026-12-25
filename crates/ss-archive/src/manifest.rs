//! `savestate/manifest.json`, the description stored inside every backup.
//!
//! 4.0 writes schema 2: every field of schema 1 (what 3.x and its restore
//! dialog read), plus the handler, how each source path maps into the
//! archive, and the size and SHA-256 of every file. The reader is tolerant:
//! schema 1, schema 2, unknown fields and wrong types are all accepted, so
//! any 3.x backup can be listed and restored.

use serde_json::{Map, Value, json};

/// Path of the manifest inside the zip (same as 3.x).
pub const MANIFEST_PATH: &str = "savestate/manifest.json";

/// Schema written by 4.0.
pub const MANIFEST_SCHEMA: i64 = 2;

/// The largest manifest the reader accepts. 3.x reads the source paths of a
/// manifest only up to 64 KiB; a backup with many files can be larger.
pub const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

/// What made the backup, as written in `handler`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    /// Plain files and folders.
    Generic,
    Pcsx2,
    Ymir,
    Xemu,
    DuckStation,
}

impl Handler {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Pcsx2 => "pcsx2",
            Self::Ymir => "ymir",
            Self::Xemu => "xemu",
            Self::DuckStation => "duckstation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Folder,
    File,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::File => "file",
        }
    }
}

/// One source path and where it is inside the archive: the top folder for
/// a folder (`Saves`), the full entry name for a file (`Game/save.dat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    pub path: String,
    pub kind: SourceKind,
    pub archive_path: String,
}

/// One file stored in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    /// Lowercase hexadecimal.
    pub sha256: String,
}

/// A manifest as read from a backup. Fields missing in the file (3.x writes
/// none of the schema 2 ones) are `None` or empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    /// `schema` (0 when missing).
    pub schema: i64,
    /// Program that wrote the backup (`SaveState 4.0.0`), schema 2.
    pub app: Option<String>,
    pub app_version: Option<String>,
    /// ISO 8601 local time.
    pub created_at: Option<String>,
    pub profile_name: Option<String>,
    /// Source paths on the computer that made the backup.
    pub paths: Vec<String>,
    pub multiple_paths: Option<bool>,
    /// `Windows` or `Linux` (Python `platform.system()`).
    pub platform: Option<String>,
    /// Kept as text: a newer SaveState may write a handler this one does not know.
    pub handler: Option<String>,
    pub sources: Vec<SourceEntry>,
    pub files: Vec<FileEntry>,
    /// Files the user chose to skip because they could not be read. Empty
    /// for a normal backup.
    pub files_skipped: Vec<String>,
    /// Fields this version does not know, kept in file order.
    pub extra: Map<String, Value>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("the manifest is not valid JSON: {0}")]
    InvalidJson(String),
    #[error("the manifest is not a JSON object")]
    NotAnObject,
}

const KNOWN_KEYS: &[&str] = &[
    "schema",
    "app",
    "app_version",
    "created_at",
    "profile_name",
    "paths",
    "multiple_paths",
    "platform",
    "handler",
    "sources",
    "files",
    "files_skipped",
];

/// Reads manifest text of any schema.
///
/// # Errors
/// The text is not a JSON object. Fields with a wrong type are ignored.
pub fn parse_manifest(text: &str) -> Result<Manifest, ManifestError> {
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| ManifestError::InvalidJson(error.to_string()))?;
    let Value::Object(object) = value else {
        return Err(ManifestError::NotAnObject);
    };
    let text_field = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_owned);
    let list = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
    };

    Ok(Manifest {
        schema: object.get("schema").and_then(Value::as_i64).unwrap_or(0),
        app: text_field("app"),
        app_version: text_field("app_version"),
        created_at: text_field("created_at"),
        profile_name: text_field("profile_name"),
        paths: list("paths")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        multiple_paths: object.get("multiple_paths").and_then(Value::as_bool),
        platform: text_field("platform"),
        handler: text_field("handler"),
        sources: list("sources").iter().filter_map(read_source).collect(),
        files: list("files").iter().filter_map(read_file).collect(),
        files_skipped: list("files_skipped")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        extra: object
            .iter()
            .filter(|(key, _)| !KNOWN_KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    })
}

fn read_source(value: &Value) -> Option<SourceEntry> {
    let kind = match value.get("kind")?.as_str()? {
        "folder" => SourceKind::Folder,
        "file" => SourceKind::File,
        _ => return None,
    };
    Some(SourceEntry {
        path: value.get("path")?.as_str()?.to_owned(),
        kind,
        archive_path: value.get("archive_path")?.as_str()?.to_owned(),
    })
}

fn read_file(value: &Value) -> Option<FileEntry> {
    Some(FileEntry {
        path: value.get("path")?.as_str()?.to_owned(),
        size: value.get("size")?.as_u64()?,
        sha256: value.get("sha256")?.as_str()?.to_owned(),
    })
}

/// Manifest text, schema 2, with 2-space indent like 3.x. `schema` is always
/// written as [`MANIFEST_SCHEMA`].
pub fn manifest_to_json(manifest: &Manifest) -> String {
    let mut object = Map::new();
    object.insert("schema".into(), MANIFEST_SCHEMA.into());
    let mut put_text = |key: &str, value: &Option<String>| {
        if let Some(value) = value {
            object.insert(key.into(), value.clone().into());
        }
    };
    put_text("app", &manifest.app);
    put_text("app_version", &manifest.app_version);
    put_text("created_at", &manifest.created_at);
    put_text("profile_name", &manifest.profile_name);
    object.insert("paths".into(), manifest.paths.clone().into());
    if let Some(multiple) = manifest.multiple_paths {
        object.insert("multiple_paths".into(), multiple.into());
    }
    if let Some(platform) = &manifest.platform {
        object.insert("platform".into(), platform.clone().into());
    }
    if let Some(handler) = &manifest.handler {
        object.insert("handler".into(), handler.clone().into());
    }
    let sources: Vec<Value> = manifest
        .sources
        .iter()
        .map(|source| json!({"path": source.path, "kind": source.kind.as_str(), "archive_path": source.archive_path}))
        .collect();
    object.insert("sources".into(), sources.into());
    let files: Vec<Value> = manifest
        .files
        .iter()
        .map(|file| json!({"path": file.path, "size": file.size, "sha256": file.sha256}))
        .collect();
    object.insert("files".into(), files.into());
    object.insert(
        "files_skipped".into(),
        manifest.files_skipped.clone().into(),
    );
    for (key, value) in &manifest.extra {
        object.entry(key.clone()).or_insert_with(|| value.clone());
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(object)).unwrap_or_default();
    text.push('\n');
    text
}

/// `platform` as 3.x writes it (Python `platform.system()`).
pub fn current_platform() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST_3X: &str = r#"{
  "schema": 1,
  "app_version": "3.4",
  "created_at": "2026-11-20T18:42:07.123456",
  "profile_name": "Lantern Keep",
  "paths": ["C:\\Users\\Player\\Saved Games\\Lantern Keep"],
  "multiple_paths": true,
  "platform": "Windows"
}"#;

    #[test]
    fn reads_a_3x_manifest() {
        let manifest = parse_manifest(MANIFEST_3X).expect("manifest");
        assert_eq!(manifest.schema, 1);
        assert_eq!(manifest.profile_name.as_deref(), Some("Lantern Keep"));
        assert_eq!(
            manifest.paths,
            [r"C:\Users\Player\Saved Games\Lantern Keep"]
        );
        assert_eq!(manifest.multiple_paths, Some(true));
        assert!(
            manifest.files.is_empty() && manifest.sources.is_empty() && manifest.handler.is_none()
        );
    }

    #[test]
    fn schema_2_round_trips_and_keeps_unknown_fields() {
        let mut manifest = parse_manifest(MANIFEST_3X).expect("manifest");
        manifest.app = Some("SaveState 4.0.0".into());
        manifest.handler = Some(Handler::Generic.as_str().into());
        manifest.sources = vec![SourceEntry {
            path: manifest.paths[0].clone(),
            kind: SourceKind::Folder,
            archive_path: "Lantern Keep".into(),
        }];
        manifest.files = vec![FileEntry {
            path: "Lantern Keep/slot1.sav".into(),
            size: 3,
            sha256: "ab".repeat(32),
        }];
        manifest
            .extra
            .insert("future_field".into(), json!({"x": 1}));

        let text = manifest_to_json(&manifest);
        let again = parse_manifest(&text).expect("again");

        assert_eq!(again.schema, MANIFEST_SCHEMA);
        assert_eq!(
            again,
            Manifest {
                schema: MANIFEST_SCHEMA,
                ..manifest
            }
        );
        // The fields 3.x needs are there.
        let value: Value = serde_json::from_str(&text).expect("JSON");
        for key in ["profile_name", "created_at", "paths"] {
            assert!(value.get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn wrong_types_are_ignored() {
        let manifest =
            parse_manifest(r#"{"schema": "two", "paths": [1, "ok"], "files": [{"path": 3}]}"#)
                .expect("manifest");
        assert_eq!(manifest.schema, 0);
        assert_eq!(manifest.paths, ["ok"]);
        assert_eq!(manifest.files, Vec::<FileEntry>::new());
        assert_eq!(parse_manifest("[]"), Err(ManifestError::NotAnObject));
        assert!(matches!(
            parse_manifest("{"),
            Err(ManifestError::InvalidJson(_))
        ));
    }
}
