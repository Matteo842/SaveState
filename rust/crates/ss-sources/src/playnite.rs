//! Playnite: the games of its library database (`library/games.db`, a
//! `LiteDB` file). Same database places, filters and blacklist as 3.x
//! (`launcher_utils/playnite_manager.py`).
//!
//! 3.x searched the file for the bytes of a `Name` text field and read the
//! document around it. 4.0 reads it properly (tests `differs_from_3x_*`):
//! - a `LiteDB` 4 file (what Playnite writes) is read by its pages
//!   ([`crate::litedb`]): a game too long for one page (a long description)
//!   is found whole, and a deleted game, whose bytes stay in the free part
//!   of a page, is not listed. The links inside a game are part of it, not
//!   documents of their own;
//! - other files are searched for the `Name` field as 3.x did, but the
//!   document is the nearest one that holds this very field, read by the
//!   BSON rules. 3.x took the first thing up to 1000 bytes back that looked
//!   like a document start (50 to 50000 bytes long), so of two games less
//!   than 1000 bytes apart, the second was read as the first one;
//! - a damaged document is skipped. 3.x read it anyway, could loop forever
//!   (the app froze) or stop with an error and show no games at all;
//! - an id stored as a GUID is written as a GUID, not as Python bytes.

use std::fmt::Write as _;

use crate::launchers::LauncherGame;
use crate::py::{Environ, Os};
use crate::{fsx, litedb};

/// Names of entries that are not games (shops, social sites, servers).
const NON_GAME_BLACKLIST: &[&str] = &[
    "discord",
    "twitch",
    "twitter",
    "facebook",
    "instagram",
    "youtube",
    "bluesky",
    "reddit",
    "subreddit",
    "steam",
    "gog",
    "epic games",
    "ubisoft connect",
    "origin",
    "ea app",
    "battle.net",
    "amazon games",
    "xbox",
    "playstation",
    "nintendo",
    "google play",
    "app store",
    "app store (iphone)",
    "app store (ipad)",
    "wikipedia",
    "community wiki",
    "official website",
    "dedicated server",
    "palworld dedicated server",
];

/// Why the Playnite library gave no games.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlayniteError {
    /// Playnite is running and keeps the database locked (3.x:
    /// `PlayniteDatabaseLockedException`, shown to the user).
    #[error("the Playnite database is locked (is Playnite running?): {db_path}")]
    Locked { db_path: String },
}

/// `get_playnite_library_path`: the portable database next to the
/// executable (or in the given folder), then `%APPDATA%`, then
/// `%LOCALAPPDATA%` (Windows only).
pub fn library_path(executable_path: Option<&str>, os: Os, environ: &Environ) -> Option<String> {
    if let Some(executable) = executable_path.filter(|p| !p.is_empty()) {
        let exe_dir = if fsx::isfile(executable) {
            Some(os.dirname(executable))
        } else if fsx::isdir(executable) {
            Some(executable.to_owned())
        } else {
            None
        };
        if let Some(exe_dir) = exe_dir.filter(|d| !d.is_empty()) {
            let portable = os.join(&exe_dir, &["library", "games.db"]);
            if fsx::isfile(&portable) {
                return Some(portable);
            }
        }
    }
    if os == Os::Windows {
        for variable in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(base) = environ.get_non_empty(variable) {
                let db = os.join(base, &["Playnite", "library", "games.db"]);
                if fsx::isfile(&db) {
                    return Some(db);
                }
            }
        }
    }
    None
}

/// A BSON value, of the types `LiteDB` writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Bson {
    Str(String),
    Doc(Vec<(String, Bson)>),
    Array(Vec<Bson>),
    Bool(bool),
    Int(i64),
    Double(f64),
    ObjectId([u8; 12]),
    Binary {
        subtype: u8,
        bytes: Vec<u8>,
    },
    DateTime(i64),
    Decimal([u8; 16]),
    Null,
    /// `MinValue` / `MaxValue`.
    Bound,
}

/// Playnite documents are a few levels deep; anything deeper is damage.
const MAX_DEPTH: usize = 64;

/// A well-formed BSON document read from the file.
struct Document {
    fields: Vec<(String, Bson)>,
    /// Where each top-level field starts, in the same order as `fields`.
    field_starts: Vec<usize>,
    end: usize,
}

impl Document {
    fn get(&self, key: &str) -> Option<&Bson> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

fn i32_at(data: &[u8], pos: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        *data.get(pos..pos.checked_add(4)?)?.first_chunk()?,
    ))
}

fn bytes_at<const N: usize>(data: &[u8], pos: usize, limit: usize) -> Option<[u8; N]> {
    let end = pos.checked_add(N)?;
    if end > limit {
        return None;
    }
    data.get(pos..end)?.first_chunk().copied()
}

/// The BSON document at `start`, or `None` unless it is well formed: its
/// size inside the data, every field of a known type and inside the
/// document, texts ending in a zero byte, and the closing zero byte where
/// the size says.
fn read_document(data: &[u8], start: usize, depth: usize) -> Option<Document> {
    if depth > MAX_DEPTH {
        return None;
    }
    let size = usize::try_from(i32_at(data, start)?).ok()?;
    let end = start.checked_add(size)?;
    if size < 5 || end > data.len() || data[end - 1] != 0 {
        return None;
    }
    let last = end - 1;
    let mut fields = Vec::new();
    let mut field_starts = Vec::new();
    let mut pos = start + 4;
    while pos < last {
        let kind = data[pos];
        let name_start = pos + 1;
        let name_len = data[name_start..last].iter().position(|&b| b == 0)?;
        let name = std::str::from_utf8(&data[name_start..name_start + name_len]).ok()?;
        let (value, next) = read_value(data, kind, name_start + name_len + 1, last, depth)?;
        fields.push((name.to_owned(), value));
        field_starts.push(pos);
        pos = next;
    }
    (pos == last).then_some(Document {
        fields,
        field_starts,
        end,
    })
}

/// One field value of type `kind` at `pos`, which must end by `limit`; the
/// value and the position after it.
fn read_value(
    data: &[u8],
    kind: u8,
    pos: usize,
    limit: usize,
    depth: usize,
) -> Option<(Bson, usize)> {
    let value = match kind {
        0x01 => (
            Bson::Double(f64::from_le_bytes(bytes_at(data, pos, limit)?)),
            pos + 8,
        ),
        0x02 => {
            let len = usize::try_from(i32_at(data, pos)?).ok()?;
            let text_start = pos + 4;
            let end = text_start.checked_add(len)?;
            if len == 0 || end > limit || data[end - 1] != 0 {
                return None;
            }
            let text = String::from_utf8_lossy(&data[text_start..end - 1]).into_owned();
            (Bson::Str(text), end)
        }
        0x03 | 0x04 => {
            let doc = read_document(data, pos, depth + 1)?;
            if doc.end > limit {
                return None;
            }
            let value = if kind == 0x03 {
                Bson::Doc(doc.fields)
            } else {
                Bson::Array(doc.fields.into_iter().map(|(_, v)| v).collect())
            };
            (value, doc.end)
        }
        0x05 => {
            let len = usize::try_from(i32_at(data, pos)?).ok()?;
            let subtype = *data.get(pos + 4)?;
            let bytes_start = pos + 5;
            let end = bytes_start.checked_add(len)?;
            if end > limit {
                return None;
            }
            let bytes = data[bytes_start..end].to_vec();
            (Bson::Binary { subtype, bytes }, end)
        }
        0x07 => (Bson::ObjectId(bytes_at(data, pos, limit)?), pos + 12),
        0x08 => match bytes_at::<1>(data, pos, limit)? {
            [0] => (Bson::Bool(false), pos + 1),
            [1] => (Bson::Bool(true), pos + 1),
            _ => return None,
        },
        0x09 => (
            Bson::DateTime(i64::from_le_bytes(bytes_at(data, pos, limit)?)),
            pos + 8,
        ),
        0x0A => (Bson::Null, pos),
        0x10 => (
            Bson::Int(i32::from_le_bytes(bytes_at(data, pos, limit)?).into()),
            pos + 4,
        ),
        0x12 => (
            Bson::Int(i64::from_le_bytes(bytes_at(data, pos, limit)?)),
            pos + 8,
        ),
        0x13 => (Bson::Decimal(bytes_at(data, pos, limit)?), pos + 16),
        0x7F | 0xFF => (Bson::Bound, pos),
        _ => return None,
    };
    Some(value)
}

/// One game found in the database file, before the final filter.
#[derive(Debug, Clone, PartialEq)]
pub struct RawGame {
    pub name: String,
    /// `GameId`, else `Id`, else `_id` as text; else the name.
    pub id: String,
    /// `InstallDirectory`, when it is text.
    pub path: Option<String>,
}

/// The games in the bytes of the database: every document that has a
/// `Name` text field. The first document with a name wins.
///
/// A `LiteDB` 4 file is read by its pages. Other bytes are searched for the
/// field (see [`scan_marked_games`]).
pub fn scan_games(bytes: &[u8]) -> Vec<RawGame> {
    let Some(documents) = litedb::documents(bytes) else {
        return scan_marked_games(bytes);
    };
    let mut games = Vec::new();
    for data in documents {
        let Some(doc) = read_document(&data, 0, 0).filter(|doc| doc.end == data.len()) else {
            continue;
        };
        if let Some(Bson::Str(name)) = doc.get("Name") {
            push_game(&mut games, &doc, name);
        }
    }
    games
}

/// The games of a file that is not a `LiteDB` 4 file: every document that
/// has a `Name` text field, found from the field back to the start of its
/// document. A document longer than 8 KiB is not found.
fn scan_marked_games(bytes: &[u8]) -> Vec<RawGame> {
    const MARKER: &[u8] = b"\x02Name\x00";
    const PAGE: usize = 8192;
    let mut games: Vec<RawGame> = Vec::new();
    let markers = bytes
        .windows(MARKER.len())
        .enumerate()
        .filter(|(_, window)| *window == MARKER)
        .map(|(at, _)| at);
    for marker in markers {
        // The nearest start whose document has this very field: the
        // document the name belongs to (a link inside a game is its own
        // small document, and the blacklist drops it).
        let found = (marker.saturating_sub(PAGE)..marker)
            .rev()
            .find_map(|start| {
                let doc = read_document(bytes, start, 0)?;
                let index = doc.field_starts.iter().position(|&at| at == marker)?;
                Some((doc, index))
            });
        let Some((doc, index)) = found else {
            continue;
        };
        if let Bson::Str(name) = &doc.fields[index].1 {
            push_game(&mut games, &doc, name);
        }
    }
    games
}

/// Adds the game of `doc` unless its name is empty or already listed.
fn push_game(games: &mut Vec<RawGame>, doc: &Document, name: &str) {
    if name.is_empty() || games.iter().any(|game| game.name == name) {
        return;
    }
    let id = ["GameId", "Id", "_id"]
        .into_iter()
        .find_map(|key| doc.get(key).and_then(id_text))
        .unwrap_or_else(|| name.to_owned());
    let path = match doc.get("InstallDirectory") {
        Some(Bson::Str(path)) => Some(path.clone()),
        _ => None,
    };
    games.push(RawGame {
        name: name.to_owned(),
        id,
        path,
    });
}

/// An id field as text: a non-empty text, a non-zero number, an `ObjectId`
/// in hex, a GUID in its usual form.
fn id_text(value: &Bson) -> Option<String> {
    let hex = |bytes: &[u8]| {
        bytes.iter().fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
    };
    match value {
        Bson::Str(text) if !text.is_empty() => Some(text.clone()),
        Bson::Int(number) if *number != 0 => Some(number.to_string()),
        Bson::ObjectId(bytes) => Some(hex(bytes)),
        Bson::Binary {
            subtype: 3 | 4,
            bytes,
        } if bytes.len() == 16 => Some(guid(bytes)),
        Bson::Binary { bytes, .. } if !bytes.is_empty() => Some(hex(bytes)),
        _ => None,
    }
}

/// A .NET `Guid` from its 16 stored bytes (the first three groups are
/// little-endian).
fn guid(bytes: &[u8]) -> String {
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut out = String::with_capacity(36);
    for (i, &at) in order.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{:02x}", bytes[at]);
    }
    out
}

/// `read_games_db` on a file: [`PlayniteError::Locked`] when the file is
/// locked (Playnite running), no games for any other read error.
///
/// # Errors
/// [`PlayniteError::Locked`].
pub fn read_games_db(db_path: &str) -> Result<Vec<RawGame>, PlayniteError> {
    match std::fs::read(db_path) {
        Ok(bytes) => Ok(scan_games(&bytes)),
        Err(error) if is_lock_error(&error) => Err(PlayniteError::Locked {
            db_path: db_path.to_owned(),
        }),
        Err(_) => Ok(Vec::new()),
    }
}

/// Python's `PermissionError`: access denied, or (Windows) another program
/// holds the file (sharing or lock violation).
fn is_lock_error(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::PermissionDenied
        || (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)))
}

/// `find_playnite_profiles`: games whose install folder exists and whose
/// name is not on the blacklist.
///
/// # Errors
/// [`PlayniteError::Locked`] when Playnite holds the database.
pub fn find_profiles(
    executable_path: Option<&str>,
    os: Os,
    environ: &Environ,
) -> Result<Vec<LauncherGame>, PlayniteError> {
    let Some(db_path) = library_path(executable_path, os, environ) else {
        return Ok(Vec::new());
    };
    let mut profiles = Vec::new();
    for game in read_games_db(&db_path)? {
        let Some(path) = game.path.filter(|path| fsx::isdir(path)) else {
            continue;
        };
        let name_lower = game.name.trim().to_lowercase();
        let blacklisted = NON_GAME_BLACKLIST.iter().any(|item| {
            name_lower == *item
                || name_lower
                    .strip_prefix(item)
                    .is_some_and(|rest| rest.starts_with(' '))
        });
        if blacklisted {
            continue;
        }
        profiles.push(LauncherGame {
            id: serde_json::Value::String(game.id),
            name: game.name,
            path,
            runner: None,
        });
    }
    Ok(profiles)
}

/// Builds Playnite-like database files for tests and parity fixtures.
#[doc(hidden)]
pub mod build {
    /// One BSON field.
    pub enum Field<'a> {
        Str(&'a str, &'a str),
        Int(&'a str, i32),
        Bool(&'a str, bool),
        Binary(&'a str, &'a [u8]),
        Null(&'a str),
    }

    fn cstring(out: &mut Vec<u8>, name: &str) {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }

    /// A BSON document with the given fields.
    pub fn document(fields: &[Field<'_>]) -> Vec<u8> {
        let mut body = Vec::new();
        for field in fields {
            match field {
                Field::Str(name, value) => {
                    body.push(0x02);
                    cstring(&mut body, name);
                    let len = i32::try_from(value.len() + 1).unwrap_or(i32::MAX);
                    body.extend_from_slice(&len.to_le_bytes());
                    cstring(&mut body, value);
                }
                Field::Int(name, value) => {
                    body.push(0x10);
                    cstring(&mut body, name);
                    body.extend_from_slice(&value.to_le_bytes());
                }
                Field::Bool(name, value) => {
                    body.push(0x08);
                    cstring(&mut body, name);
                    body.push(u8::from(*value));
                }
                Field::Binary(name, value) => {
                    body.push(0x05);
                    cstring(&mut body, name);
                    let len = i32::try_from(value.len()).unwrap_or(i32::MAX);
                    body.extend_from_slice(&len.to_le_bytes());
                    body.push(4);
                    body.extend_from_slice(value);
                }
                Field::Null(name) => {
                    body.push(0x0A);
                    cstring(&mut body, name);
                }
            }
        }
        let size = i32::try_from(body.len() + 5).unwrap_or(i32::MAX);
        let mut out = size.to_le_bytes().to_vec();
        out.extend(body);
        out.push(0);
        out
    }

    /// A database file: some filler (like `LiteDB` page headers), then the
    /// documents, each followed by `gap` bytes of filler.
    pub fn database(documents: &[Vec<u8>], gap: usize) -> Vec<u8> {
        let mut out = vec![0xAA; 128];
        for doc in documents {
            out.extend_from_slice(doc);
            out.extend(std::iter::repeat_n(0xAA, gap));
        }
        out.extend_from_slice(&[0xAA; 128]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::{Field, database, document};
    use super::*;

    fn names(db: &[u8]) -> Vec<String> {
        scan_games(db).into_iter().map(|game| game.name).collect()
    }

    #[test]
    fn finds_games_in_documents() {
        let guid = [
            0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let db = database(
            &[
                document(&[
                    Field::Binary("_id", &guid),
                    Field::Str("Name", "Hollow Knight"),
                    Field::Str("InstallDirectory", r"C:\Games\HK"),
                    Field::Str("GameId", "367520"),
                ]),
                document(&[
                    Field::Str("Name", "Celeste"),
                    Field::Str("GameId", ""),
                    Field::Binary("_id", &guid),
                    Field::Int("Playtime", 5),
                ]),
                document(&[
                    Field::Str("Name", "Hollow Knight"),
                    Field::Str("GameId", "dup"),
                ]),
                document(&[Field::Str("Name", "No Id"), Field::Null("InstallDirectory")]),
            ],
            1100,
        );
        let games = scan_games(&db);
        assert_eq!(games.len(), 3);
        assert_eq!(games[0].name, "Hollow Knight");
        assert_eq!(games[0].id, "367520");
        assert_eq!(games[0].path.as_deref(), Some(r"C:\Games\HK"));
        assert_eq!(games[1].id, "00112233-4455-6677-8899-aabbccddeeff");
        assert_eq!(games[1].path, None);
        assert_eq!(games[2].id, "No Id");
    }

    #[test]
    fn differs_from_3x_close_documents_are_both_found() {
        let first = document(&[
            Field::Str("Name", "First"),
            Field::Str("InstallDirectory", r"C:\Games\First"),
        ]);
        let second = document(&[
            Field::Str("Name", "Second"),
            Field::Str("InstallDirectory", r"C:\Games\Second"),
        ]);
        assert_eq!(
            names(&database(&[first.clone(), second.clone()], 0)),
            ["First", "Second"]
        );
        assert_eq!(
            names(&database(&[first, second], 1100)),
            ["First", "Second"]
        );
    }

    #[test]
    fn a_link_inside_a_game_is_its_own_document() {
        // Playnite stores links as small documents inside the game; they
        // are found as documents of their own and the blacklist drops them.
        let link = document(&[
            Field::Str("Name", "Wikipedia"),
            Field::Str("Url", "https://x"),
        ]);
        let mut game = document(&[Field::Str("Name", "Hades")]);
        // Put the link document inside the game as field "Links" (type 3).
        let body_end = game.len() - 1;
        let mut field = vec![0x03];
        field.extend_from_slice(b"Links\0");
        field.extend_from_slice(&link);
        game.splice(body_end..body_end, field);
        let size = i32::try_from(game.len()).expect("size");
        game[..4].copy_from_slice(&size.to_le_bytes());
        assert_eq!(names(&database(&[game], 16)), ["Hades", "Wikipedia"]);
    }

    #[test]
    fn differs_from_3x_damaged_documents_are_skipped() {
        // A text field whose length points back at itself: the 3.x reader
        // read the same field forever and the app froze.
        let mut doc = document(&[
            Field::Str("Name", "Loop"),
            Field::Str("Pad", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
        ]);
        let pad_len_at = doc.windows(4).position(|w| w == b"Pad\0").expect("field") + 4;
        doc[pad_len_at..pad_len_at + 4].copy_from_slice(&(-9i32).to_le_bytes());
        assert_eq!(scan_games(&database(&[doc], 16)), []);
        // A field of an unknown type.
        let mut doc = document(&[Field::Str("Name", "Odd"), Field::Int("X", 1)]);
        let x_at = doc.windows(2).position(|w| w == b"X\0").expect("field") - 1;
        doc[x_at] = 0x42;
        assert_eq!(scan_games(&database(&[doc], 16)), []);
    }

    #[test]
    fn differs_from_3x_litedb_pages_are_read() {
        // A game with a long description lives in extend pages; a link
        // inside a game is part of the game; a deleted game's bytes stay
        // in the free part of a page.
        let long = "x".repeat(9000);
        let split = document(&[
            Field::Str("Description", &long),
            Field::Str("Name", "Long Game"),
            Field::Str("InstallDirectory", r"C:\Games\Long"),
        ]);
        let link = document(&[Field::Str("Name", "Wikipedia")]);
        let mut game = document(&[Field::Str("Name", "Hades")]);
        let body_end = game.len() - 1;
        let mut field = vec![0x03];
        field.extend_from_slice(b"Links\0");
        field.extend_from_slice(&link);
        game.splice(body_end..body_end, field);
        let size = i32::try_from(game.len()).expect("size");
        game[..4].copy_from_slice(&size.to_le_bytes());
        let deleted = document(&[Field::Str("Name", "Deleted")]);
        let file = crate::litedb::build::file(&[game, split], &deleted);
        let games = scan_games(&file);
        assert_eq!(names(&file), ["Hades", "Long Game"]);
        assert_eq!(games[1].path.as_deref(), Some(r"C:\Games\Long"));
    }

    #[test]
    fn guid_layout() {
        let bytes: Vec<u8> = (0..16).collect();
        assert_eq!(guid(&bytes), "03020100-0504-0706-0809-0a0b0c0d0e0f");
    }
}
