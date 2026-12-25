//! XBSV, the file format of a per-title backup (versions 6 and 7), and its
//! JSON sidecar. Port of the format part of 3.x `xemu_lab/backup.py`.
//!
//! A backup holds guest offsets only: the title's directory entries, its
//! FAT runs, its data clusters and (version 7) the whole QCOW2 clusters
//! those bytes live in ("envelopes"), used when the target has to allocate.
//!
//! Layout (little endian):
//!
//! ```text
//! "XBSV" version:u32 title_id:8 partition:1 fat_entry_size:u32
//! fatx_cluster_size:u32 created_at:u64 source_sha256:32
//! count:u32 { guest_offset:u64 raw:64 }                       directory entries
//! count:u32 { first_cluster:u32 guest_offset:u64 len:u32 blob } FAT runs
//! count:u32 { cluster:u32 guest_offset:u64 len:u32 payload }    data clusters
//! v7: qcow2_cluster_size:u32 count:u32 { guest_cluster:u32 len:u32 payload }
//! ```

use std::fmt::Write as _;
use std::path::PathBuf;

use jiff::Timestamp;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::titles::game_display_name;

pub const XBSV_MAGIC: &[u8; 4] = b"XBSV";
pub const XBSV_VERSION: u32 = 7;
pub const XBSV_MIN_READ_VERSION: u32 = 6;

/// Name of the backup file inside a SaveState zip (same as 3.x).
pub const BIN_NAME: &str = "xemu_save.bin";
/// Name of the JSON sidecar inside a SaveState zip (same as 3.x).
pub const SIDECAR_NAME: &str = "xemu_save.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FatRun {
    pub first_cluster: u64,
    pub guest_offset: u64,
    pub blob: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataChunk {
    /// FATX cluster number.
    pub cluster: u64,
    pub guest_offset: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub guest_cluster: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameBackup {
    pub title_id: String,
    /// Partition letter as stored (one byte, `E`).
    pub partition: u8,
    /// The image the backup was made from (not stored in the XBSV file).
    pub source_path: PathBuf,
    /// SHA-256 of the whole image file, lowercase hex; empty when unknown.
    pub source_sha256: String,
    pub created_at: Timestamp,
    pub fat_entry_size: u32,
    pub fatx_cluster_size: u32,
    pub directory_entries: Vec<(u64, Vec<u8>)>,
    pub fat_runs: Vec<FatRun>,
    pub data_chunks: Vec<DataChunk>,
    pub qcow2_envelopes: Vec<Envelope>,
    pub qcow2_cluster_size: u32,
    pub format_version: u32,
}

impl GameBackup {
    pub fn cluster_count(&self) -> usize {
        self.data_chunks.len()
    }

    pub fn has_qcow2_envelopes(&self) -> bool {
        !self.qcow2_envelopes.is_empty()
    }

    pub fn partition_name(&self) -> String {
        char::from(self.partition).to_string()
    }
}

fn backup_error(message: impl Into<String>) -> Error {
    Error::Backup(message.into())
}

fn put_u32(out: &mut Vec<u8>, value: u64) -> Result<()> {
    let value = u32::try_from(value)
        .map_err(|_| Error::Value("'I' format requires 0 <= number <= 4294967295".into()))?;
    out.extend_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Python's message for a non-ASCII character in `str.encode("ascii")`.
fn ascii_encode_error(text: &str) -> Option<Error> {
    let (position, character) = text.chars().enumerate().find(|(_, c)| !c.is_ascii())?;
    let code = u32::from(character);
    let shown = if code <= 0xFF {
        format!("\\x{code:02x}")
    } else if code <= 0xFFFF {
        format!("\\u{code:04x}")
    } else {
        format!("\\U{code:08x}")
    };
    Some(Error::Backup(format!(
        "'ascii' codec can't encode character '{shown}' in position {position}: ordinal not in range(128)"
    )))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    // Python bytes.fromhex skips spaces; a SHA-256 never has any.
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok())
        .collect()
}

/// The XBSV bytes of a backup.
///
/// # Errors
/// A title id that is not 8 ASCII characters, a bad hash, a directory
/// entry that is not 64 bytes, an envelope of the wrong size, or a number
/// that does not fit its field.
pub fn serialize(backup: &GameBackup) -> Result<Vec<u8>> {
    let mut version = if backup.format_version == 0 {
        XBSV_VERSION
    } else {
        backup.format_version
    };
    if backup.has_qcow2_envelopes() && version < 7 {
        version = 7;
    }
    if version < 7 {
        version = 6;
    }

    let mut out = Vec::new();
    out.extend_from_slice(XBSV_MAGIC);
    out.extend_from_slice(&version.to_le_bytes());
    if let Some(error) = ascii_encode_error(&backup.title_id) {
        return Err(error);
    }
    if backup.title_id.len() != 8 {
        return Err(backup_error("Title ID must be 8 ASCII characters"));
    }
    out.extend_from_slice(backup.title_id.as_bytes());
    out.push(backup.partition);
    out.extend_from_slice(&backup.fat_entry_size.to_le_bytes());
    out.extend_from_slice(&backup.fatx_cluster_size.to_le_bytes());
    let created = u64::try_from(backup.created_at.as_second())
        .map_err(|_| Error::Value("argument out of range".into()))?;
    out.extend_from_slice(&created.to_le_bytes());
    let source_hash = if backup.source_sha256.is_empty() {
        vec![0u8; 32]
    } else {
        unhex(&backup.source_sha256)
            .ok_or_else(|| Error::Value("non-hexadecimal number found in fromhex() arg".into()))?
    };
    if source_hash.len() != 32 {
        return Err(backup_error("Invalid source_sha256"));
    }
    out.extend_from_slice(&source_hash);

    put_u32(&mut out, backup.directory_entries.len() as u64)?;
    for (guest_offset, raw) in &backup.directory_entries {
        if raw.len() != 64 {
            return Err(backup_error("Directory entry must be 64 bytes"));
        }
        out.extend_from_slice(&guest_offset.to_le_bytes());
        out.extend_from_slice(raw);
    }

    put_u32(&mut out, backup.fat_runs.len() as u64)?;
    for run in &backup.fat_runs {
        put_u32(&mut out, run.first_cluster)?;
        out.extend_from_slice(&run.guest_offset.to_le_bytes());
        put_u32(&mut out, run.blob.len() as u64)?;
        out.extend_from_slice(&run.blob);
    }

    put_u32(&mut out, backup.data_chunks.len() as u64)?;
    for chunk in &backup.data_chunks {
        put_u32(&mut out, chunk.cluster)?;
        out.extend_from_slice(&chunk.guest_offset.to_le_bytes());
        put_u32(&mut out, chunk.payload.len() as u64)?;
        out.extend_from_slice(&chunk.payload);
    }

    if version >= 7 {
        out.extend_from_slice(&backup.qcow2_cluster_size.to_le_bytes());
        put_u32(&mut out, backup.qcow2_envelopes.len() as u64)?;
        for envelope in &backup.qcow2_envelopes {
            if backup.qcow2_cluster_size != 0
                && envelope.payload.len() as u64 != u64::from(backup.qcow2_cluster_size)
            {
                return Err(backup_error("QCOW2 envelope size mismatch"));
            }
            put_u32(&mut out, envelope.guest_cluster)?;
            put_u32(&mut out, envelope.payload.len() as u64)?;
            out.extend_from_slice(&envelope.payload);
        }
    }
    Ok(out)
}

/// Reads XBSV bytes (version 6 or 7). Every length is checked against the
/// data, so a damaged file gives an error, never a huge allocation.
///
/// # Errors
/// Truncated, wrong magic or version, or bytes left over at the end.
#[allow(clippy::too_many_lines)] // One 3.x function, kept field by field in its order.
pub fn deserialize(payload: &[u8], source_hint: Option<PathBuf>) -> Result<GameBackup> {
    if payload.len() < 61 {
        return Err(backup_error("Truncated backup"));
    }
    if &payload[..4] != XBSV_MAGIC {
        return Err(backup_error("Missing XBSV magic"));
    }
    let mut reader = Reader {
        data: payload,
        cursor: 4,
    };
    let version = reader.raw_u32();
    if !(XBSV_MIN_READ_VERSION..=XBSV_VERSION).contains(&version) {
        return Err(backup_error(format!(
            "Unsupported backup version: {version}"
        )));
    }
    let title_bytes = &payload[8..16];
    if let Some(position) = title_bytes.iter().position(|byte| !byte.is_ascii()) {
        return Err(backup_error(format!(
            "'ascii' codec can't decode byte 0x{:02x} in position {position}: ordinal not in range(128)",
            title_bytes[position]
        )));
    }
    let title_id: String = title_bytes.iter().map(|&byte| char::from(byte)).collect();
    let partition = payload[16];
    reader.cursor = 17;
    let fat_entry_size = reader.raw_u32();
    let fatx_cluster_size = reader.raw_u32();
    let created = reader.raw_u64();
    let source_sha256 = hex(&payload[33..payload.len().min(65)]);
    reader.cursor = 65;

    reader.need(4)?;
    let count = reader.raw_u32();
    let mut directory_entries = Vec::new();
    for _ in 0..count {
        reader.need(8 + 64)?;
        let guest_offset = reader.raw_u64();
        directory_entries.push((guest_offset, reader.take(64).to_vec()));
    }

    reader.need(4)?;
    let count = reader.raw_u32();
    let mut fat_runs = Vec::new();
    for _ in 0..count {
        reader.need(4 + 8 + 4)?;
        let first_cluster = u64::from(reader.raw_u32());
        let guest_offset = reader.raw_u64();
        let len = reader.raw_u32();
        reader.need(u64::from(len))?;
        fat_runs.push(FatRun {
            first_cluster,
            guest_offset,
            blob: reader.take(len as usize).to_vec(),
        });
    }

    reader.need(4)?;
    let count = reader.raw_u32();
    let mut data_chunks = Vec::new();
    for _ in 0..count {
        reader.need(4 + 8 + 4)?;
        let cluster = u64::from(reader.raw_u32());
        let guest_offset = reader.raw_u64();
        let len = reader.raw_u32();
        reader.need(u64::from(len))?;
        data_chunks.push(DataChunk {
            cluster,
            guest_offset,
            payload: reader.take(len as usize).to_vec(),
        });
    }

    let mut qcow2_cluster_size = 0;
    let mut qcow2_envelopes = Vec::new();
    if version >= 7 {
        reader.need(8)?;
        qcow2_cluster_size = reader.raw_u32();
        let count = reader.raw_u32();
        for _ in 0..count {
            reader.need(8)?;
            let guest_cluster = u64::from(reader.raw_u32());
            let len = reader.raw_u32();
            reader.need(u64::from(len))?;
            qcow2_envelopes.push(Envelope {
                guest_cluster,
                payload: reader.take(len as usize).to_vec(),
            });
        }
    }

    if reader.cursor != payload.len() {
        return Err(backup_error(format!(
            "Trailing bytes in backup: {}",
            payload.len() - reader.cursor
        )));
    }

    let created_at = i64::try_from(created)
        .ok()
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .ok_or_else(|| Error::Value(format!("timestamp out of range: {created}")))?;
    Ok(GameBackup {
        title_id,
        partition,
        source_path: source_hint.unwrap_or_else(|| PathBuf::from(".")),
        source_sha256,
        created_at,
        fat_entry_size,
        fatx_cluster_size,
        directory_entries,
        fat_runs,
        data_chunks,
        qcow2_envelopes,
        qcow2_cluster_size,
        format_version: version,
    })
}

struct Reader<'a> {
    data: &'a [u8],
    cursor: usize,
}

impl Reader<'_> {
    fn need(&self, size: u64) -> Result<()> {
        if self.cursor as u64 + size > self.data.len() as u64 {
            return Err(backup_error("Truncated backup during parse"));
        }
        Ok(())
    }

    /// Callers check [`Reader::need`] first.
    fn take(&mut self, len: usize) -> &[u8] {
        let slice = &self.data[self.cursor..self.cursor + len];
        self.cursor += len;
        slice
    }

    fn raw_u32(&mut self) -> u32 {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(self.take(4));
        u32::from_le_bytes(bytes)
    }

    fn raw_u64(&mut self) -> u64 {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(self.take(8));
        u64::from_le_bytes(bytes)
    }
}

/// Lowercase hex SHA-256 of some bytes.
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// Python `datetime.isoformat()` of a UTC time: microseconds only when
/// not zero.
pub fn isoformat_utc(time: Timestamp) -> String {
    let base = time.strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let micros = time.subsec_microsecond();
    if micros == 0 {
        format!("{base}+00:00")
    } else {
        format!("{base}.{micros:06}+00:00")
    }
}

/// The JSON sidecar of a backup, with the same keys in the same order as
/// 3.x `save_backup`. `bin_file` is the name the XBSV file has next to it.
pub fn sidecar(backup: &GameBackup, bin: &[u8], bin_file: &str) -> Map<String, Value> {
    let fields = json!({
        "format": "XBSV",
        "version": backup.format_version,
        "title_id": backup.title_id,
        "game_name": game_display_name(&backup.title_id),
        "partition": backup.partition_name(),
        "source_path": backup.source_path.to_string_lossy(),
        "source_sha256": backup.source_sha256,
        "created_at": isoformat_utc(backup.created_at),
        "fat_entry_size": backup.fat_entry_size,
        "fatx_cluster_size": backup.fatx_cluster_size,
        "directory_entries": backup.directory_entries.len(),
        "fat_runs": backup.fat_runs.len(),
        "data_clusters": backup.cluster_count(),
        "qcow2_envelopes": backup.qcow2_envelopes.len(),
        "qcow2_cluster_size": backup.qcow2_cluster_size,
        "bin_file": bin_file,
        "sha256": sha256_hex(bin),
        "guest_offsets_only": true,
        "qemu": false,
    });
    match fields {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The sidecar as text: two-space indent and a final newline, like
/// Python `json.dumps(meta, indent=2, ensure_ascii=False) + "\n"`.
pub fn sidecar_text(sidecar: &Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(sidecar).unwrap_or_default();
    text.push('\n');
    text
}

/// Reads XBSV bytes and, when a sidecar is given, checks its `sha256`
/// (3.x `load_backup`).
///
/// # Errors
/// The sidecar is not valid JSON, the hash differs, or see [`deserialize`].
pub fn load(
    bin: &[u8],
    sidecar: Option<&[u8]>,
    source_hint: Option<PathBuf>,
) -> Result<GameBackup> {
    if let Some(sidecar) = sidecar {
        let meta: Value = serde_json::from_slice(sidecar)
            .map_err(|error| backup_error(format!("Invalid XBSV sidecar: {error}")))?;
        let Value::Object(meta) = meta else {
            return Err(backup_error("Invalid XBSV sidecar: not a JSON object"));
        };
        if let Some(expected) = meta.get("sha256").filter(|value| truthy(value)) {
            let actual = sha256_hex(bin);
            let expected_text = match expected {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            if Value::String(actual.clone()) != *expected {
                return Err(backup_error(format!(
                    "Backup hash mismatch: {actual} != {expected_text}"
                )));
            }
        }
    }
    deserialize(bin, source_hint)
}

/// Python truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}
