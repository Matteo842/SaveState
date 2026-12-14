//! Title ids on an image and their display names. Port of 3.x
//! `xemu_lab/titles.py`. The full Xbox title list (`xbox_title_id_map`)
//! belongs to the emulator detection of phase 3; this small table is the
//! one `xemu_lab` writes into the backup sidecar.

use std::collections::HashSet;

use crate::error::Result;
use crate::fatx::Volume;
use crate::host::HostFile;
use crate::qcow2::Qcow2;

/// Same six names as 3.x `xemu_lab.titles.GAME_NAMES`.
const GAME_NAMES: [(&str, &str); 6] = [
    ("4c410015", "Mercenaries"),
    ("5345000f", "ToeJam & Earl III"),
    ("4d530064", "Halo 2"),
    ("4541005a", "NFS Underground 2"),
    ("45410083", "Black"),
    ("4d53006e", "Forza Motorsport"),
];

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
            name: game_display_name(&game.title_id),
            title_id: game.title_id,
            area: game.area,
            first_cluster: game.entry.first_cluster,
        });
    }
    Ok(games)
}
