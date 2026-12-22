//! What one emulator search did, for the log: the folders it looked at, the
//! settings files that moved one, what it left out and why, the ids without
//! a name. The helpers of the toolbox write most of the notes; an emulator
//! file adds one only where it decides something on its own.
//!
//! The notes belong to the thread that searches and exist only inside
//! [`collect`]: outside it (tests, other callers) every function here does
//! nothing. They never change what is found.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ss_log::count;

use crate::{EmulatorGame, EmulatorScan};

/// Folders that exist told one by one; more than any emulator has places.
const MOST_FOLDERS: usize = 40;
/// Usual places that do not exist told one by one. `SameBoy` guesses hundreds
/// of folder names: they would hide the few that matter.
const MOST_MISSING: usize = 10;
/// Ids told by name in the line of those without a title.
const MOST_IDS: usize = 10;

/// Why something is left out, in words more than one emulator uses.
pub const NOT_A_GAME_ID: &str = "the name is not the id of a game";
pub const NOT_A_USER: &str = "the name is not the one of a user";
pub const ALREADY_FOUND: &str = "the same game was already found in an earlier folder";
pub const SAME_FOLDER: &str = "the same folder or file was already read";
pub const NOTHING_INSIDE: &str = "there is no save inside";
pub const NOT_READABLE: &str = "it cannot be read";

struct Looked {
    folder: PathBuf,
    exists: bool,
}

/// See the module notes.
#[derive(Default)]
pub struct Notes {
    looked: Vec<Looked>,
    /// The settings file read last.
    settings: Option<PathBuf>,
    /// Folders named by a settings file.
    moved: Vec<(PathBuf, PathBuf)>,
    left_out: Vec<(&'static str, usize)>,
    no_title: Vec<String>,
}

thread_local! {
    static NOTES: RefCell<Option<Notes>> = const { RefCell::new(None) };
}

fn note(write: impl FnOnce(&mut Notes)) {
    NOTES.with_borrow_mut(|notes| {
        if let Some(notes) = notes {
            write(notes);
        }
    });
}

/// Runs `search` and gives back what it noted.
pub fn collect<T>(search: impl FnOnce() -> T) -> (T, Notes) {
    NOTES.set(Some(Notes::default()));
    let found = search();
    (found, NOTES.take().unwrap_or_default())
}

/// A place where the emulator may keep saves: it exists or not.
pub fn looked(folder: &Path, exists: bool) {
    if exists {
        ss_log::looking_in(folder);
    }
    note(|notes| {
        if !notes.looked.iter().any(|l| l.folder == folder) {
            tracing::debug!(
                "Looks in {}{}",
                folder.display(),
                if exists { "" } else { ": does not exist" }
            );
            notes.looked.push(Looked {
                folder: folder.to_path_buf(),
                exists,
            });
        }
    });
}

/// `folder.is_dir()`, noted.
pub fn is_dir(folder: &Path) -> bool {
    let exists = folder.is_dir();
    looked(folder, exists);
    exists
}

/// A settings file of the emulator that was read.
pub fn settings(file: &Path) {
    note(|notes| {
        tracing::debug!("Read the settings file {}", file.display());
        notes.settings = Some(file.to_path_buf());
    });
}

/// The settings file read last names this folder.
pub fn named_in_settings(folder: &Path) {
    note(|notes| {
        if let Some(file) = &notes.settings {
            notes.moved.push((folder.to_path_buf(), file.clone()));
        }
    });
}

/// A file or folder that is not in the list, and why.
pub fn left_out(path: &Path, why: &'static str) {
    note(|notes| {
        tracing::debug!("Left out {}: {why}", path.display());
        match notes.left_out.iter_mut().find(|(known, _)| *known == why) {
            Some((_, times)) => *times += 1,
            None => notes.left_out.push((why, 1)),
        }
    });
}

/// An id the title database does not have.
pub fn no_title(id: &str) {
    note(|notes| {
        if !notes.no_title.iter().any(|known| known == id) {
            notes.no_title.push(id.to_owned());
        }
    });
}

impl Notes {
    /// The lines, one fact each.
    pub fn lines(&self, found: &EmulatorScan) -> Vec<String> {
        let games: &[EmulatorGame] = match found {
            EmulatorScan::Games(games) => games,
            _ => &[],
        };
        let mut out = Vec::new();
        let (mut there, mut missing) = (0, 0);
        for looked in &self.looked {
            let folder = &looked.folder;
            let moved = self.moved.iter().find(|(to, _)| folder.starts_with(to));
            // One a settings file names is told even when it is not there.
            if moved.is_none() {
                let (told, most) = if looked.exists {
                    (&mut there, MOST_FOLDERS)
                } else {
                    (&mut missing, MOST_MISSING)
                };
                *told += 1;
                if *told > most {
                    continue;
                }
            }
            let result = if looked.exists {
                let saves = games
                    .iter()
                    .filter(|game| game.folders().any(|path| path.starts_with(folder)))
                    .count();
                count(saves, "save")
            } else {
                "does not exist".to_owned()
            };
            let settings = moved.map_or_else(String::new, |(_, file)| {
                format!(" (set in {})", file.display())
            });
            out.push(format!(
                "Looked in {}: {result}{settings}",
                folder.display()
            ));
        }
        if there > MOST_FOLDERS {
            out.push(format!(
                "Looked in {} more",
                count(there - MOST_FOLDERS, "folder")
            ));
        }
        if missing > MOST_MISSING {
            out.push(format!(
                "{} more of the usual places: none exists",
                missing - MOST_MISSING
            ));
        }
        for (why, times) in &self.left_out {
            out.push(format!("Left out {}: {why}", count(*times, "item")));
        }
        if !self.no_title.is_empty() {
            let more = self.no_title.len().saturating_sub(MOST_IDS);
            let ids: Vec<&str> = self
                .no_title
                .iter()
                .take(MOST_IDS)
                .map(String::as_str)
                .collect();
            out.push(format!(
                "Not in the title list, so named in another way: {}{}",
                ids.join(", "),
                if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                }
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_tell_places_saves_and_what_was_left_out() {
        // Outside a search nothing is kept.
        left_out(Path::new("x"), "never told");
        let ((), notes) = collect(|| {
            looked(Path::new("/emu/user"), true);
            looked(Path::new("/emu/user"), true);
            looked(Path::new("/home/none"), false);
            named_in_settings(Path::new("/ignored"));
            settings(Path::new("/emu/emu.ini"));
            named_in_settings(Path::new("/other"));
            looked(Path::new("/other/nand"), true);
            left_out(Path::new("/emu/user/tmp"), "not a game id");
            left_out(Path::new("/emu/user/log"), "not a game id");
            no_title("0100");
            no_title("0100");
        });
        let game = EmulatorGame {
            emulator: "yuzu",
            title_id: "0100".into(),
            game_name: "Zelda".into(),
            folder_label: String::new(),
            label_in_name: false,
            save_folder: PathBuf::from("/emu/user/save/0100"),
            extra_folders: Vec::new(),
        };
        assert_eq!(
            notes.lines(&EmulatorScan::Games(vec![game])),
            [
                "Looked in /emu/user: 1 save",
                "Looked in /home/none: does not exist",
                "Looked in /other/nand: 0 saves (set in /emu/emu.ini)",
                "Left out 2 items: not a game id",
                "Not in the title list, so named in another way: 0100",
            ]
        );
    }

    #[test]
    fn many_places_that_do_not_exist_never_hide_the_others() {
        let ((), notes) = collect(|| {
            for number in 0..500 {
                looked(Path::new(&format!("/guess/{number}")), false);
            }
            looked(Path::new("/roms"), true);
            settings(Path::new("/emu.ini"));
            named_in_settings(Path::new("/gone"));
            looked(Path::new("/gone"), false);
        });
        let lines = notes.lines(&EmulatorScan::Games(Vec::new()));
        assert_eq!(lines.len(), MOST_MISSING + 3);
        assert_eq!(
            lines[MOST_MISSING..],
            [
                "Looked in /roms: 0 saves",
                "Looked in /gone: does not exist (set in /emu.ini)",
                "490 more of the usual places: none exists",
            ]
        );
    }
}
