//! Title ids on an image and their display names. Port of 3.x
//! `xemu_lab/titles.py`.
//!
//! The name of a game is the one the console wrote on the disk, in
//! `TitleMeta.xbx` of its folder ([`title_name`], the same file for xemu
//! and xbased); then the small table of 3.x, which `xemu_lab` also writes
//! into the backup sidecar; then `Unknown (<id>)`. No title list is needed.

use std::collections::HashSet;

use crate::error::Result;
use crate::fatx::{GameDirectory, Volume};
use crate::host::HostFile;
use crate::qcow2::{BlockDevice, Qcow2};

/// Same six names as 3.x `xemu_lab.titles.GAME_NAMES`.
const GAME_NAMES: [(&str, &str); 6] = [
    ("4c410015", "Mercenaries"),
    ("5345000f", "ToeJam & Earl III"),
    ("4d530064", "Halo 2"),
    ("4541005a", "NFS Underground 2"),
    ("45410083", "Black"),
    ("4d53006e", "Forza Motorsport"),
];

/// The file with the name of a game, in its `UDATA` folder.
pub const TITLE_META: &str = "TitleMeta.xbx";
/// How much of [`TITLE_META`] is read. The real ones are a few hundred
/// bytes and the name is in the first line.
const TITLE_META_READ: u64 = 4096;
/// The longest name believed, in characters (the program of a game has
/// room for 40): more is a damaged file.
const LONGEST_NAME: usize = 100;

/// `TitleName` of a `TitleMeta.xbx` file: UTF-16 LE, an `FF FE` BOM or
/// none, `Key=Value` lines, the text ends at the first NUL (as xbased reads
/// it, `dash_memory.c` `meta_value`); white space cleaned. `None` when it is
/// missing, empty or no text.
pub fn title_name(bytes: &[u8]) -> Option<String> {
    let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&units);
    let line = text
        .split(['\r', '\n'])
        .find_map(|line| line.strip_prefix("TitleName="))?;
    let name = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let damaged = name.chars().count() > LONGEST_NAME
        || name
            .chars()
            .any(|c| c.is_control() || c == char::REPLACEMENT_CHARACTER);
    (!name.is_empty() && !damaged).then_some(name)
}

/// `TitleMeta.xbx` with `TitleName=name`, as the games write it (UTF-16 LE
/// with a BOM). For tests and fixtures.
pub fn title_meta_bytes(name: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    let text = format!("TitleName={name}\r\nTitleImage=TitleImage.xbx\r\n");
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// The name `game` has on the disk. Whatever is wrong with its file, the
/// game stays in the list: it only has no name here.
fn name_on_disk(
    device: &mut dyn BlockDevice,
    volume: &Volume,
    game: &GameDirectory,
) -> Option<String> {
    let meta = volume
        .find_child(device, game.entry.first_cluster, TITLE_META)
        .ok()??;
    title_name(&volume.read_start(device, &meta, TITLE_META_READ).ok()?)
}

/// `Mercenaries`, or `Unknown (<id>)` for a title not in the table.
pub fn game_display_name(title_id: &str) -> String {
    let normalized = title_id.trim().to_lowercase();
    GAME_NAMES
        .iter()
        .find(|(id, _)| *id == normalized)
        .map_or_else(
            || format!("Unknown ({normalized})"),
            |(_, name)| (*name).to_owned(),
        )
}

/// A title found on an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedGame {
    pub title_id: String,
    pub name: String,
    pub area: String,
    pub first_cluster: u64,
}

/// The title ids under `areas` of partition `E` (SaveState lists `UDATA`),
/// in disk order, each area and title once.
///
/// # Errors
/// The image or the FATX partition cannot be read.
pub fn list_games<F: HostFile>(device: &mut Qcow2<F>, areas: &[&str]) -> Result<Vec<ListedGame>> {
    let volume = Volume::open_partition(device, "E")?;
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    for game in volume.list_games(device, areas)? {
        if !seen.insert(format!("{}:{}", game.area, game.title_id)) {
            continue;
        }
        games.push(ListedGame {
            name: name_on_disk(device, &volume, &game)
                .unwrap_or_else(|| game_display_name(&game.title_id)),
            title_id: game.title_id,
            area: game.area,
            first_cluster: game.entry.first_cluster,
        });
    }
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_name_as_xbased_reads_it() {
        assert_eq!(
            title_name(&title_meta_bytes("Halo")),
            Some("Halo".to_owned())
        );
        // No BOM, a NUL ends the text, `TitleName` only at a line start.
        let mut bytes: Vec<u8> = "XTitleName=No\nTitleName=Jet Set Radio Future\0junk"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        bytes.push(0x41);
        assert_eq!(title_name(&bytes), Some("Jet Set Radio Future".to_owned()));
        assert_eq!(title_name(&title_meta_bytes("  ")), None);
        assert_eq!(title_name(b""), None);
    }

    #[test]
    fn a_damaged_name_is_no_name() {
        assert_eq!(title_name(&title_meta_bytes(&"x".repeat(101))), None);
        assert_eq!(title_name(&title_meta_bytes("Ha\u{1}lo")), None);
        // Half of a surrogate pair.
        let mut bytes = title_meta_bytes("Halo");
        bytes[22..24].copy_from_slice(&0xD800u16.to_le_bytes());
        assert_eq!(title_name(&bytes), None);
        assert_eq!(title_name(&[0xFF; 64]), None);
    }
}
