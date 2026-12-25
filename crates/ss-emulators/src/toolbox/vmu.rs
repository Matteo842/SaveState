//! Dreamcast VMU images (Visual Memory Unit, 128 KiB): the files on it and
//! the description each game wrote in its file header. Flycast keeps every
//! VMU as such an image (`vmu_save_A1.bin`, `<game id>_vmu_save_A1.bin`).
//!
//! The VMU file system (as the Dreamcast BIOS writes it; Marcus
//! Comstedt's "VMU file system" notes): 256 blocks of 512 bytes. Block 255
//! is the root block: 16 bytes `0x55` when formatted, the FAT block at
//! `0x46` (254), the directory at `0x4A` (its first block, 253) with its
//! size in blocks at `0x4C` (13); the directory is read from that block
//! downwards. A directory entry is 32 bytes: type at `0x00` (`0x33` data
//! file, `0xCC` VMU game, `0x00` free), first block at `0x02`, file name
//! (12 bytes, Shift-JIS) at `0x04`, size in blocks at `0x18`, block of the
//! file header (counted from the first block) at `0x1A`. The FAT holds
//! the next block of each block (`0xFFFA`: last block). The file header
//! starts with the description shown on the VMU (16 bytes) and the one
//! shown in the Dreamcast file manager (32 bytes), both Shift-JIS padded
//! with spaces or zeros.
//!
//! 3.x (`flycast_manager.py`) read the file names of the directory and
//! showed them as game names (`SONICADV_SYS`); the description in the
//! header is the name the Dreamcast itself shows (`SONIC ADVENTURE`).

use std::path::Path;

use crate::toolbox::names;

/// Bytes in a block.
const BLOCK: usize = 512;
/// Blocks on a VMU.
const BLOCKS: usize = 256;
/// The root block.
const ROOT: usize = 255;
/// Type of a data file (game saves).
const DATA_FILE: u8 = 0x33;
/// Type of a VMU mini-game.
const GAME_FILE: u8 = 0xCC;
/// FAT value of the last block of a file.
const LAST_BLOCK: u16 = 0xFFFA;

/// One file on a VMU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmuFile {
    /// The file name in the directory (`SONICADV_SYS`).
    pub name: String,
    /// The description shown in the Dreamcast file manager, else the one
    /// shown on the VMU; empty when the header has none.
    pub description: String,
    /// A VMU mini-game, not a save.
    pub mini_game: bool,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

/// Shift-JIS text padded with spaces or zeros, white space collapsed.
fn text(raw: &[u8]) -> String {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(&raw[..end]);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The block `steps` blocks after `first` in the FAT chain.
fn follow(image: &[u8], fat: usize, first: usize, steps: usize) -> Option<usize> {
    let mut block = first;
    for _ in 0..steps {
        let next = u16_at(image, fat * BLOCK + block * 2)?;
        if next == LAST_BLOCK || usize::from(next) >= BLOCKS {
            return None;
        }
        block = usize::from(next);
    }
    Some(block)
}

/// The files of a VMU image, in directory order (empty: a formatted VMU
/// with no file, as Flycast creates one for every game started). `None`
/// for an image that is not a formatted VMU.
pub fn files(image: &[u8]) -> Option<Vec<VmuFile>> {
    if image.len() < BLOCKS * BLOCK {
        return None;
    }
    let root = &image[ROOT * BLOCK..(ROOT + 1) * BLOCK];
    if root[..16].iter().any(|b| *b != 0x55) {
        return None;
    }
    let fat = usize::from(u16_at(root, 0x46)?);
    let dir = usize::from(u16_at(root, 0x4A)?);
    let dir_size = usize::from(u16_at(root, 0x4C)?);
    if fat >= BLOCKS || dir >= BLOCKS || dir_size > dir + 1 {
        return None;
    }
    let mut out = Vec::new();
    for block in (dir + 1 - dir_size..=dir).rev() {
        for entry in image[block * BLOCK..(block + 1) * BLOCK]
            .as_chunks::<32>()
            .0
        {
            let kind = entry[0];
            if kind != DATA_FILE && kind != GAME_FILE {
                continue;
            }
            let name = text(&entry[0x04..0x10]);
            if name.is_empty() {
                continue;
            }
            let first = usize::from(u16_at(entry, 0x02).unwrap_or(u16::MAX));
            let header_steps = usize::from(u16_at(entry, 0x1A).unwrap_or(0));
            let description = (first < BLOCKS)
                .then(|| follow(image, fat, first, header_steps))
                .flatten()
                .map_or_default(|header| {
                    let header = &image[header * BLOCK..(header + 1) * BLOCK];
                    let dc = text(&header[0x10..0x30]);
                    if dc.is_empty() {
                        text(&header[..0x10])
                    } else {
                        dc
                    }
                });
            out.push(VmuFile {
                name,
                description,
                mini_game: kind == GAME_FILE,
            });
        }
    }
    Some(out)
}

/// The game that wrote the first save on the VMU `path` (else its first
/// mini-game).
pub fn game_name(path: &Path) -> Option<String> {
    let files = files(&std::fs::read(path).ok()?)?;
    let file = files
        .iter()
        .find(|file| !file.mini_game)
        .or_else(|| files.first())?;
    Some(game_of(file))
}

/// What a file on a VMU is of: its description without what the game says
/// of the file (`SONIC ADVENTURE / Main Save File`), else its name.
fn game_of(file: &VmuFile) -> String {
    let game = file.description.split(" / ").next().unwrap_or_default();
    let game = names::clean_title(game);
    if game.is_empty() {
        names::clean_title(&file.name)
    } else {
        game
    }
}

/// Games named in the name of shared VMUs.
const NAMED_GAMES: usize = 3;

/// The games with saves on the VMUs `paths`, which are backed up together:
/// `SONIC ADVENTURE, CRAZY TAXI`. `None` when none can be read.
pub fn shared_name<P: AsRef<Path>>(paths: &[P]) -> Option<String> {
    let mut games: Vec<String> = Vec::new();
    for path in paths {
        let image = std::fs::read(path).unwrap_or_default();
        for file in files(&image).unwrap_or_default() {
            let game = game_of(&file);
            let known = |one: &String| one.eq_ignore_ascii_case(&game);
            if !file.mini_game && !game.is_empty() && !games.iter().any(known) {
                games.push(game);
            }
        }
    }
    let more = games.len().saturating_sub(NAMED_GAMES);
    games.truncate(NAMED_GAMES);
    let name = games.join(", ");
    match (name.is_empty(), more) {
        (true, _) => None,
        (false, 0) => Some(name),
        (false, _) => Some(format!("{name} +{more}")),
    }
}

/// A formatted VMU image holding one-block data files `(file name, Dreamcast
/// description)`, for tests and fixtures (no real save is ever copied).
///
/// # Panics
/// More than 200 saves (they do not fit on a VMU).
pub fn build(saves: &[(&str, &str)]) -> Vec<u8> {
    let mut image = vec![0u8; BLOCKS * BLOCK];
    let fat = 254;
    let dir = 253;
    let dir_size = 13;
    let root = ROOT * BLOCK;
    image[root..root + 16].fill(0x55);
    image[root + 0x46..root + 0x48]
        .copy_from_slice(&u16::try_from(fat).expect("small").to_le_bytes());
    image[root + 0x48..root + 0x4A].copy_from_slice(&1u16.to_le_bytes());
    image[root + 0x4A..root + 0x4C]
        .copy_from_slice(&u16::try_from(dir).expect("small").to_le_bytes());
    image[root + 0x4C..root + 0x4E]
        .copy_from_slice(&u16::try_from(dir_size).expect("small").to_le_bytes());
    image[root + 0x50..root + 0x52].copy_from_slice(&200u16.to_le_bytes());
    // Every block free, then the system blocks and the files used.
    for block in 0..BLOCKS {
        let at = fat * BLOCK + block * 2;
        image[at..at + 2].copy_from_slice(&0xFFFCu16.to_le_bytes());
    }
    for block in (dir + 1 - dir_size)..BLOCKS {
        let at = fat * BLOCK + block * 2;
        let next = if block == ROOT || block == fat || block == dir + 1 - dir_size {
            LAST_BLOCK
        } else {
            u16::try_from(block - 1).expect("small")
        };
        image[at..at + 2].copy_from_slice(&next.to_le_bytes());
    }
    let sjis = |s: &str, len: usize| {
        let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(s);
        let mut bytes = bytes.into_owned();
        bytes.resize(len, b' ');
        bytes
    };
    for (index, (name, description)) in saves.iter().enumerate() {
        // Saves fill the user blocks from the top (199, 198, ...).
        let block = 199 - index;
        let at = fat * BLOCK + block * 2;
        image[at..at + 2].copy_from_slice(&LAST_BLOCK.to_le_bytes());
        let header = block * BLOCK;
        image[header..header + 16].copy_from_slice(&sjis(description, 16));
        image[header + 0x10..header + 0x30].copy_from_slice(&sjis(description, 32));
        image[header + 0x30..header + 0x40].copy_from_slice(&sjis("SaveState", 16));
        let entry = dir * BLOCK + index * 32;
        image[entry] = DATA_FILE;
        image[entry + 0x02..entry + 0x04]
            .copy_from_slice(&u16::try_from(block).expect("small").to_le_bytes());
        image[entry + 0x04..entry + 0x10].copy_from_slice(&sjis(name, 12));
        image[entry + 0x18..entry + 0x1A].copy_from_slice(&1u16.to_le_bytes());
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_descriptions() {
        let image = build(&[
            ("SONICADV_SYS", "SONIC ADVENTURE"),
            ("CRAZYTAXI_00", "クレイジータクシー"),
        ]);
        assert_eq!(
            files(&image).expect("vmu"),
            [
                VmuFile {
                    name: "SONICADV_SYS".into(),
                    description: "SONIC ADVENTURE".into(),
                    mini_game: false,
                },
                VmuFile {
                    name: "CRAZYTAXI_00".into(),
                    description: "クレイジータクシー".into(),
                    mini_game: false,
                },
            ]
        );
        assert_eq!(files(&build(&[])), Some(Vec::new()));
    }

    /// Shared VMUs have the names of their games, each once, without what
    /// the game says of the file.
    #[test]
    fn shared_vmus_are_called_after_their_games() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let vmu = |name: &str, saves: &[(&str, &str)]| {
            let path = tmp.path().join(name);
            std::fs::write(&path, build(saves)).expect("write");
            path
        };
        let sonic = ("SONICADV_INT", "SONIC ADVENTURE / Main Save File");
        let a1 = vmu("a1", &[sonic, ("CHAO", "SONIC ADVENTURE / Chao Garden")]);
        assert_eq!(game_name(&a1).as_deref(), Some("SONIC ADVENTURE"));
        assert_eq!(shared_name(&[&a1]).as_deref(), Some("SONIC ADVENTURE"));
        let a2 = vmu("a2", &[("B", "Game B"), ("C", ""), ("D", "Game D"), sonic]);
        assert_eq!(
            shared_name(&[&a1, &a2]).as_deref(),
            Some("SONIC ADVENTURE, Game B, C +1")
        );
        assert_eq!(shared_name(&[vmu("a3", &[])]), None);
    }

    #[test]
    fn not_a_vmu() {
        assert_eq!(files(b"short"), None);
        // Right size, not formatted.
        assert_eq!(files(&vec![0u8; BLOCKS * BLOCK]), None);
        // A broken directory location.
        let mut image = build(&[("A", "B")]);
        image[ROOT * BLOCK + 0x4C] = 0xFF;
        assert_eq!(files(&image), None);
    }

    #[test]
    fn header_after_the_first_block() {
        // A VMU mini-game keeps its header in its second block.
        let mut image = build(&[("MINIGAME", "")]);
        let fat = 254 * BLOCK;
        let entry = 253 * BLOCK;
        image[entry] = GAME_FILE;
        image[entry + 0x02..entry + 0x04].copy_from_slice(&0u16.to_le_bytes());
        image[entry + 0x1A..entry + 0x1C].copy_from_slice(&1u16.to_le_bytes());
        image[fat..fat + 2].copy_from_slice(&1u16.to_le_bytes());
        image[fat + 2..fat + 4].copy_from_slice(&LAST_BLOCK.to_le_bytes());
        image[BLOCK + 0x10..BLOCK + 0x30].copy_from_slice(b"CHAO ADVENTURE                  ");
        let found = files(&image).expect("vmu");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].description, "CHAO ADVENTURE");
        assert!(found[0].mini_game);
    }
}
