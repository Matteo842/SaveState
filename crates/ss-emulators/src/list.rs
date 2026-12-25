//! The list of games the user sees, the same rules for every emulator:
//!
//! - one row is one game of one user;
//! - the list is all the user has to answer. When a game has saves in more
//!   than one folder (two installs, an old and a new layout, the data of
//!   another fork) the row is the save of the emulator that was dropped, the
//!   last one written; the others are [`Row::aside`] and in the log. Only
//!   the yuzu family asks which folder, as 3.x did
//!   ([`EmulatorAdapter::asks_folder`]): its forks share their games, and
//!   the row has all the [`Choice`]s, the last saved first, each with the
//!   [`Place`] it is in;
//! - no two rows of a page have the same text, and no two choices of a row
//!   have the same place. Two different games with the same name get what
//!   tells them apart: their id, else their folder, else a number.
//!
//! The emulator files say only what is special about them
//! ([`EmulatorAdapter::place`], [`EmulatorAdapter::label_is_user`],
//! [`EmulatorAdapter::list_page`]).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ss_log::count;

use crate::toolbox::saves;
use crate::{EmulatorAdapter, EmulatorGame, label_is_user, list_page, registry};

/// What a [`Place`] is called after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaceKind {
    /// The data folder of the emulator `name`.
    #[default]
    Emulator,
    /// The folder the emulator `name` uses now, after it moved its saves.
    Newer,
    /// The folder older versions of the emulator `name` used.
    Older,
    /// `name` says it all: a memory card file, a core.
    Named,
}

/// Where one of the saves of a game is, in words that tell the folders of
/// that game apart. The page writes the text (translated); [`fmt::Display`]
/// is the English one, for the log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Place {
    pub kind: PlaceKind,
    pub name: String,
    /// The console profile, counted from 1, when there is more than one.
    pub profile: Option<u32>,
    /// The start of the user's folder name, when only the user differs.
    pub user: Option<String>,
    /// The folder on the disk, when nothing else tells two places apart.
    pub folder: Option<String>,
}

impl Place {
    /// The data folder of the emulator called `name`.
    pub fn emulator(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// The place `kind` called `name`.
    pub fn of(kind: PlaceKind, name: &str) -> Self {
        Self {
            kind,
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// The place a folder label stands for (`Citra Folder`: the data folder
    /// of Citra; `Mcd001.ps2`: that card).
    pub fn from_label(label: &str) -> Self {
        match label.strip_suffix(" Folder") {
            Some(name) if !name.is_empty() => Self::emulator(name),
            _ => Self::of(PlaceKind::Named, label),
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            PlaceKind::Emulator => write!(f, "{} folder", self.name)?,
            PlaceKind::Newer => write!(f, "new {} folder", self.name)?,
            PlaceKind::Older => write!(f, "old {} folder", self.name)?,
            PlaceKind::Named => f.write_str(&self.name)?,
        }
        if let Some(profile) = self.profile {
            write!(f, ", profile {profile}")?;
        }
        if let Some(user) = &self.user {
            write!(f, ", user {user}")?;
        }
        if let Some(folder) = &self.folder {
            write!(f, ", {folder}")?;
        }
        Ok(())
    }
}

/// One save of the game of a [`Row`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub game: EmulatorGame,
    /// Where it is; `None` when the game has no save in another folder.
    pub place: Option<Place>,
    /// Newest change of a file in the save, in seconds since 1970; `None`
    /// when it has no files.
    pub last_saved: Option<i64>,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The game, with its user when two users saved it.
    pub name: String,
    /// The first step of a list in two steps ([`list_page`]).
    pub page: Option<String>,
    /// Never empty; the last saved first. More than one: the user is asked.
    pub choices: Vec<Choice>,
    /// The saves in other folders that are not offered.
    pub aside: Vec<Choice>,
}

impl Row {
    /// The name from the names of its saves.
    fn rename(&mut self, users: bool) {
        self.name = if users {
            self.choices[0].game.display_name()
        } else {
            self.choices[0].game.game_name.clone()
        };
    }

    fn add_to_name(&mut self, what: &str, users: bool) {
        for choice in &mut self.choices {
            choice.game.game_name = format!("{} ({what})", choice.game.game_name);
        }
        self.rename(users);
    }
}

/// The rows of the games `games` of the emulator `key`, by name (see the
/// module notes).
pub fn rows(key: &str, games: &[EmulatorGame]) -> Vec<Row> {
    let adapter = registry::info(key).and_then(|info| info.adapter);
    let users = label_is_user(key);
    let asks = adapter.is_some_and(EmulatorAdapter::asks_folder);
    let mut rows = one_row_per_game(key, games, users);
    for row in &mut rows {
        same_name(row);
        row.rename(users);
        // The emulators look in their own folder first.
        let first = row.choices[0].game.save_folder.clone();
        row.choices
            .sort_by_key(|choice| std::cmp::Reverse(choice.last_saved.unwrap_or(0)));
        if row.choices.len() > 1 {
            name_places(row, adapter, games);
            if !asks {
                keep_one(row, &first);
                row.rename(users);
            }
        }
    }
    unique_names(&mut rows, users);
    rows.sort_by_key(|row| row.name.to_lowercase());
    rows
}

/// Saves of the same game (and user, and page) are one row, in the order
/// of the list.
fn one_row_per_game(key: &str, games: &[EmulatorGame], users: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut known: HashMap<(Option<String>, &str, &str), usize> = HashMap::new();
    for game in games {
        let page = list_page(key, game);
        let user = if users { &*game.folder_label } else { "" };
        let choice = Choice {
            game: game.clone(),
            place: None,
            last_saved: game.folders().filter_map(|f| latest_save_time(f)).max(),
        };
        let at = (page.clone(), &*game.title_id, user);
        if let Some(&row) = known.get(&at)
            && !game.title_id.is_empty()
        {
            rows[row].choices.push(choice);
            continue;
        }
        known.insert(at, rows.len());
        rows.push(Row {
            name: String::new(),
            page,
            choices: vec![choice],
            aside: Vec::new(),
        });
    }
    rows
}

/// The saves of one game have one name: the first that is not only the
/// game's id (a save may hold the name where another does not).
fn same_name(row: &mut Row) {
    let is_id = |game: &EmulatorGame| {
        !game.title_id.is_empty()
            && game
                .game_name
                .to_lowercase()
                .contains(&game.title_id.to_lowercase())
    };
    let Some(name) = row
        .choices
        .iter()
        .find(|choice| !is_id(&choice.game))
        .map(|choice| choice.game.game_name.clone())
    else {
        return;
    };
    for choice in &mut row.choices {
        if is_id(&choice.game) {
            choice.game.game_name.clone_from(&name);
        }
    }
}

/// The places of a game with more than one save, no two the same.
fn name_places(row: &mut Row, adapter: Option<&dyn EmulatorAdapter>, games: &[EmulatorGame]) {
    let mut places: Vec<Place> = row
        .choices
        .iter()
        .map(|choice| {
            adapter.map_or_else(
                || Place::from_label(&choice.game.folder_label),
                |adapter| adapter.place(&choice.game, games),
            )
        })
        .collect();
    let paths: Vec<&Path> = row
        .choices
        .iter()
        .map(|choice| choice.game.save_folder.as_path())
        .collect();
    for same in clashes(places.iter().map(Place::to_string)) {
        let paths: Vec<&Path> = same.iter().map(|&at| paths[at]).collect();
        if let Some(users) = switch_users(&paths) {
            for (&at, user) in same.iter().zip(users) {
                places[at].user = Some(user);
            }
        } else if let Some(folders) = folders_apart(&paths) {
            for (&at, folder) in same.iter().zip(folders) {
                places[at].folder = Some(folder);
            }
        }
    }
    // The same file twice in a list: never seen, but never two equal lines.
    for same in clashes(places.iter().map(Place::to_string)) {
        for (number, &at) in same.iter().enumerate() {
            places[at].folder = Some(format!("{} ({})", paths[at].display(), number + 1));
        }
    }
    for (choice, place) in row.choices.iter_mut().zip(places) {
        choice.place = Some(place);
    }
}

/// Keeps the save to use of a game with saves in more than one folder: of
/// those of the emulator whose save is `first`, the last one written. The
/// profiles and the layouts of one emulator count as that emulator.
fn keep_one(row: &mut Row, first: &Path) {
    let emulator = |choice: &Choice| {
        let place = choice.place.as_ref()?;
        (place.kind != PlaceKind::Named).then(|| place.name.clone())
    };
    let own = row
        .choices
        .iter()
        .find(|choice| choice.game.save_folder == first)
        .and_then(emulator);
    let at = row
        .choices
        .iter()
        .position(|choice| emulator(choice) == own)
        .unwrap_or(0);
    let kept = row.choices.remove(at);
    row.aside = std::mem::replace(&mut row.choices, vec![kept]);
    let place = |choice: &Choice| {
        let place = choice.place.as_ref().map(ToString::to_string);
        format!(
            "{} ({})",
            choice.game.save_folder.display(),
            place.unwrap_or_default()
        )
    };
    tracing::info!(
        "'{}' has saves in {}: the list has {}; not used: {}",
        row.choices[0].game.game_name,
        count(row.aside.len() + 1, "folder"),
        place(&row.choices[0]),
        row.aside.iter().map(place).collect::<Vec<_>>().join(", ")
    );
}

/// The positions of the texts that are the same, in groups of two or more.
fn clashes(texts: impl Iterator<Item = String>) -> Vec<Vec<usize>> {
    let mut order: Vec<String> = Vec::new();
    let mut at: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, text) in texts.enumerate() {
        let text = text.trim().to_lowercase();
        let positions = at.entry(text.clone()).or_default();
        if positions.is_empty() {
            order.push(text);
        }
        positions.push(index);
    }
    order
        .iter()
        .map(|text| at[text].clone())
        .filter(|positions| positions.len() > 1)
        .collect()
}

/// True when no two of `texts` are the same (nor empty).
fn all_differ(texts: &[String]) -> bool {
    let mut seen = HashSet::new();
    texts
        .iter()
        .all(|text| !text.is_empty() && seen.insert(text.to_lowercase()))
}

/// The start of the user folder above each save, when they are the folders
/// of different Switch users (32 hex digits).
fn switch_users(paths: &[&Path]) -> Option<Vec<String>> {
    let users: Vec<String> = paths
        .iter()
        .map(|path| {
            let user = path.parent()?.file_name()?.to_str()?;
            saves::is_hex_id(user, 32).then(|| user[..8].to_owned())
        })
        .collect::<Option<_>>()?;
    all_differ(&users).then_some(users)
}

/// Each path up to the last part that differs: `D:\RPCS3` and `E:\RPCS3
/// old` for two installs with the same folders inside.
fn folders_apart(paths: &[&Path]) -> Option<Vec<String>> {
    let parts: Vec<Vec<_>> = paths
        .iter()
        .map(|path| path.components().collect())
        .collect();
    let shortest = parts.iter().map(Vec::len).min()?;
    let same_end = (1..shortest)
        .take_while(|&back| {
            parts
                .iter()
                .all(|one| one[one.len() - back] == parts[0][parts[0].len() - back])
        })
        .count();
    let folders: Vec<String> = parts
        .iter()
        .map(|one| {
            let folder: PathBuf = one[..one.len() - same_end].iter().collect();
            folder.display().to_string()
        })
        .collect();
    all_differ(&folders).then_some(folders)
}

/// Longest id written after a name.
const MAX_ID: usize = 24;

/// What tells the games with these ids apart: the id, without the start
/// they share when they are long (`MARIO-1A2B...` and `MARIO-9F8E...`).
fn ids_apart(ids: &[&str]) -> Option<Vec<String>> {
    let whole: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    if !all_differ(&whole) {
        return None;
    }
    if whole.iter().all(|id| id.chars().count() <= MAX_ID) {
        return Some(whole);
    }
    let first = ids[0];
    let same = first
        .char_indices()
        .take_while(|&(at, c)| ids.iter().all(|id| id[at..].starts_with(c)))
        .filter(|(_, c)| !c.is_alphanumeric())
        .map(|(at, c)| at + c.len_utf8())
        .last()
        .unwrap_or(0);
    let short: Vec<String> = ids
        .iter()
        .map(|id| id[same..].chars().take(MAX_ID).collect::<String>())
        .map(|id| id.trim().to_owned())
        .collect();
    all_differ(&short).then_some(short)
}

/// No two rows of a page have the same name (see the module notes).
fn unique_names(rows: &mut [Row], users: bool) {
    let text = |row: &Row| format!("{}\n{}", row.page.as_deref().unwrap_or_default(), row.name);
    let told_apart = |rows: &[Row], same: &[usize], before: &str| {
        let now: Vec<&str> = same.iter().map(|&at| rows[at].name.as_str()).collect();
        tracing::info!(
            "{} are called '{before}', told apart as: {}",
            count(same.len(), "game"),
            now.join(", ")
        );
    };
    for by_id in [true, false] {
        for same in clashes(rows.iter().map(text)) {
            let games: Vec<&EmulatorGame> =
                same.iter().map(|&at| &rows[at].choices[0].game).collect();
            let apart = if by_id {
                ids_apart(&games.iter().map(|g| &*g.title_id).collect::<Vec<_>>())
            } else {
                let paths: Vec<&Path> = games.iter().map(|g| g.save_folder.as_path()).collect();
                folders_apart(&paths)
            };
            let Some(apart) = apart else { continue };
            let before = rows[same[0]].name.clone();
            for (&at, what) in same.iter().zip(&apart) {
                rows[at].add_to_name(what, users);
            }
            told_apart(rows, &same, &before);
        }
    }
    let mut taken: HashSet<String> = rows.iter().map(|row| text(row).to_lowercase()).collect();
    for same in clashes(rows.iter().map(text)) {
        let before = rows[same[0]].name.clone();
        for &at in &same[1..] {
            let plain = rows[at].clone();
            for number in 2.. {
                rows[at] = plain.clone();
                rows[at].add_to_name(&number.to_string(), users);
                if taken.insert(text(&rows[at]).to_lowercase()) {
                    break;
                }
            }
        }
        told_apart(rows, &same, &before);
    }
}

/// The newest change of any file in the save `folder` (3.x
/// `_latest_save_time`), in seconds since 1970. A save that is one file
/// (mGBA `.sav`, Dolphin `.gci`) gives its own time.
pub fn latest_save_time(folder: &Path) -> Option<i64> {
    let seconds = |modified: std::time::SystemTime| {
        modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX))
    };
    if folder.is_file() {
        let modified = std::fs::metadata(folder).and_then(|meta| meta.modified());
        return modified.ok().map(seconds);
    }
    let mut latest: Option<i64> = None;
    let mut pending: Vec<PathBuf> = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) {
                latest = latest.max(Some(seconds(modified)));
            }
        }
    }
    latest
}
