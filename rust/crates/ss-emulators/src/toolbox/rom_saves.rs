//! Emulators that keep one save file per game, named after the ROM
//! (`Pokemon Red.gb` → `Pokemon Red.sav`), often next to the ROM itself
//! (mGBA, `SameBoy`, Snes9x): the folders come from the emulator's own
//! settings (save folder, recent ROMs, last ROM folder), never from a scan
//! of the disk.

use std::path::{Path, PathBuf};

use super::saves;
use crate::{EmulatorGame, EmulatorScan};

/// The folder a settings value points at: the value itself when it is a
/// folder, the folder of the file when it names a file (a recent ROM, a
/// "last directory" that is really the last file opened). `None` when
/// neither exists.
pub fn folder_of(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        Some(path.to_path_buf())
    } else if path.is_file() {
        path.parent().map(Path::to_path_buf)
    } else {
        None
    }
}

/// The games of the save files `files` (folders in the emulator's order,
/// see [`saves::group_by_stem`]): one game per save name, id the file name
/// without extension (3.x `id`), shown as `name(stem)`.
pub fn games(
    emulator: &'static str,
    files: impl IntoIterator<Item = PathBuf>,
    name: impl Fn(&str) -> String,
) -> EmulatorScan {
    let games = saves::group_by_stem(files)
        .into_iter()
        .map(|(stem, files)| {
            let mut files = files.into_iter();
            EmulatorGame {
                emulator,
                game_name: name(&stem),
                title_id: stem,
                folder_label: String::new(),
                label_in_name: false,
                save_folder: files.next().unwrap_or_default(),
                extra_folders: files.collect(),
            }
        })
        .collect();
    EmulatorScan::Games(games)
}
