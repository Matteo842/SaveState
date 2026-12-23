//! What the log says about drops, save searches and emulators: what was
//! dropped, what it was taken for and why, where the saves were looked for,
//! what was found, and how long it took. The details of a search (every
//! folder looked at) are written by `ss-detect` and `ss-emulators`, at
//! DEBUG.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use ss_log::{Work, count, took};
use ss_sources::drop::{DropPayload, DroppedItem};
use ss_sources::lnk::ShellLink;
use ss_sources::py::Environ;
use ss_sources::steam::InstalledSteamGames;
use ss_sources::url_file::read_url_file;

use crate::detect::{Detection, FoundPath};
use crate::drop::DropView;
use crate::emulators::EmulatorGameGroup;

/// Names of a list written in one line.
const NAMES: usize = 10;
/// Folders of a search written with their score.
const BEST: usize = 5;
/// Rows of an emulator's game list.
const ROWS: usize = 100;
/// Slowest games told at the end of a search of many.
const SLOWEST: usize = 5;

/// `Hades, Celeste and 82 more`.
pub(crate) fn some_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = names.collect();
    let shown = all.iter().take(NAMES).copied().collect::<Vec<_>>();
    let mut text = shown.join(", ");
    if all.len() > NAMES {
        let _ = write!(text, " and {} more", all.len() - NAMES);
    }
    text
}

fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
}

/// What was dropped, as it is on the disk: a shortcut with what it starts.
pub(crate) fn dropped(payload: &DropPayload, environ: &Environ) {
    match payload.items.as_slice() {
        [] => tracing::info!(
            "Dropped: {}",
            match payload.text.as_deref().map(str::trim) {
                // Other texts are not of SaveState: they may be private.
                Some(text) if text.contains("://") => format!("link {text}"),
                Some(text) => format!("a text of {}", count(text.chars().count(), "character")),
                None => "nothing".to_owned(),
            }
        ),
        [item] => dropped_one(item, environ),
        items => {
            let name = |item: &DroppedItem| match item {
                DroppedItem::Url(url) => url.clone(),
                DroppedItem::Local(path) => path.clone(),
            };
            let short: Vec<String> = items
                .iter()
                .map(|item| {
                    let name = name(item);
                    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
                    last.to_owned()
                })
                .collect();
            tracing::info!(
                "Dropped: {} together: {}",
                count(items.len(), "item"),
                some_names(short.iter().map(String::as_str))
            );
            for item in items {
                tracing::debug!("Dropped: {}", name(item));
            }
        }
    }
}

fn dropped_one(item: &DroppedItem, environ: &Environ) {
    let path = match item {
        DroppedItem::Url(url) => {
            tracing::info!("Dropped: link {url}");
            return;
        }
        DroppedItem::Local(path) => path,
    };
    let what = if Path::new(path).is_dir() {
        "folder"
    } else if !Path::new(path).exists() {
        "something that does not exist (any more),"
    } else if has_extension(path, "lnk") {
        "shortcut"
    } else if has_extension(path, "url") {
        "link file"
    } else if has_extension(path, "exe") {
        "program"
    } else {
        "file"
    };
    tracing::info!("Dropped: {what} {path}");
    if what == "link file" {
        if let Some(url) = read_url_file(Path::new(path)) {
            tracing::info!("The link file opens {url}");
        } else {
            tracing::info!("The link file has no link that can be read");
        }
    }
    if what == "shortcut" {
        match ShellLink::read(Path::new(path)) {
            Ok(link) => {
                let or_none = |text: &str| {
                    let text = text.trim();
                    if text.is_empty() { "none" } else { text }.to_owned()
                };
                tracing::info!(
                    "The shortcut starts {}; arguments: {}; working folder: {}",
                    or_none(&link.target(environ)),
                    or_none(&link.arguments),
                    or_none(&link.working_dir)
                );
            }
            Err(error) => tracing::info!("The shortcut cannot be read: {error}"),
        }
    }
}

/// The Steam games known to a drop or a search.
pub(crate) fn steam_list(games: &InstalledSteamGames, steam_path: Option<&str>, time: Duration) {
    match steam_path {
        None => tracing::debug!("Steam is not installed"),
        Some(folder) => tracing::debug!(
            "Steam in {folder}: {} read in {}",
            count(games.games.len(), "installed game"),
            took(time)
        ),
    }
}

/// What the dropped thing was taken for.
pub(crate) fn recognised(view: &DropView, time: Duration) {
    let time = took(time);
    match view {
        DropView::Ignored => tracing::info!("The drop has nothing for SaveState ({time})"),
        DropView::Message { code, values } => tracing::info!(
            "Refused, {} [{code}]{} ({time})",
            why_refused(code),
            if values.is_empty() {
                String::new()
            } else {
                format!(": {}", values.join(", "))
            }
        ),
        DropView::Game { request, existing } => tracing::info!(
            "Recognised as the game '{}', installed in {}, program {}{} ({time})",
            request.profile_name,
            request
                .install_dir
                .as_deref()
                .unwrap_or("an unknown folder"),
            request.executable.as_deref().unwrap_or("unknown"),
            existing.map_or_else(String::new, |kind| format!(
                "; a {kind} with this name exists already"
            ))
        ),
        DropView::Games { launcher, items } => {
            let known = items.iter().filter(|item| item.existing.is_some()).count();
            tracing::info!(
                "Recognised as {}{}, {known} with a profile already: {} ({time})",
                count(items.len(), "game"),
                launcher
                    .as_ref()
                    .map_or_else(String::new, |name| format!(" of the library of {name}")),
                some_names(items.iter().map(|item| item.name.as_str()))
            );
            for item in items {
                tracing::debug!("In the list: '{}', {}", item.name, item.path);
            }
        }
        DropView::Emulator {
            name,
            games,
            rom_folder,
            ..
        } => emulator_rows(name, games, rom_folder.as_deref(), &time),
        DropView::RomFolder { name, searched, .. } => tracing::info!(
            "{name}: no saves found{}; it can keep them next to the ROMs, so the user is asked \
             for the ROM folder ({time})",
            searched
                .as_ref()
                .map_or_else(String::new, |folder| format!(" (also in {folder})"))
        ),
    }
}

/// The list as the user sees it: one line for each game, with the folder of
/// each of its saves.
fn emulator_rows(name: &str, games: &[EmulatorGameGroup], rom_folder: Option<&str>, time: &str) {
    let saves: usize = games.iter().map(|game| game.options.len()).sum();
    tracing::info!(
        "{name}: {} in the list, {}{} ({time})",
        count(games.len(), "game"),
        count(saves, "save"),
        rom_folder.map_or_else(String::new, |folder| format!("; ROM folder {folder}"))
    );
    for (at, game) in games.iter().enumerate() {
        let folders: Vec<String> = game
            .options
            .iter()
            .map(|option| {
                let mut text = option.save_path.clone();
                if !option.extra_paths.is_empty() {
                    let _ = write!(text, " and {} more", option.extra_paths.len());
                }
                if let Some(place) = &option.place {
                    let _ = write!(text, " ({})", place.text);
                } else if !option.label.is_empty() {
                    let _ = write!(text, " ({})", option.label);
                }
                text
            })
            .collect();
        let page = game
            .page
            .as_ref()
            .map_or_else(String::new, |page| format!("{page}: "));
        let line = format!("  {page}{}: {}", game.name, folders.join(" | "));
        if at < ROWS {
            tracing::info!("{line}");
        } else {
            tracing::debug!("{line}");
        }
    }
    if games.len() > ROWS {
        tracing::info!("  ... and {} more", games.len() - ROWS);
    }
}

fn why_refused(code: &str) -> &'static str {
    match code {
        "steamInvalidUrl" => "a Steam link without a game number",
        "steamGameNotInstalled" => "the Steam game with this number is not installed",
        "unsupportedEmulator" => "this emulator is known but not supported",
        "emulatorNotPorted" => "the saves of this emulator are not read yet",
        "emulatorNoGames" => "this emulator has no saves here",
        "unsupportedLauncher" => "the library of this launcher is not read",
        "launcherLocked" => "the launcher is open and holds its library",
        "libraryEmpty" => "the library of this launcher has no games",
        "folderShortcutNotSupported" => "a shortcut to a folder",
        "noExecutableInFolder" => "no program or shortcut at the top of the folder",
        "noValidFiles" => "no item can become a game",
        "shortcutUnresolved" => "what the shortcut starts does not exist",
        "shortcutUnreadable" => "the shortcut cannot be read",
        "desktopExecMissing" => "the program of the .desktop file does not exist",
        "fileTypeNotSupported" => "not a shortcut or a program SaveState knows",
        "notALauncherLink" => "the link is not of a game launcher",
        "ownShortcut" => "a backup shortcut made by SaveState, not a game",
        "pathNotFound" => "it does not exist",
        "profileNameEmpty" => "nothing is left of the name",
        _ => "not usable",
    }
}

pub(crate) fn search_started(name: &str, install_dir: Option<&str>, app_id: Option<&str>) {
    tracing::info!(
        "Search of the saves of '{name}': installed in {}{}",
        install_dir.unwrap_or("an unknown folder"),
        app_id.map_or_else(String::new, |id| format!(", Steam number {id}"))
    );
}

/// The places where every search looks, once for a search of many games.
pub(crate) fn looks_in(environ: &Environ, steam_path: Option<&str>) {
    let mut places = vec!["the game folder and the ones around it".to_owned()];
    if let Some(folder) = steam_path {
        places.push(format!("the Steam saves in {folder}"));
    }
    #[cfg(windows)]
    places.extend(
        ss_detect::windows::common_locations(environ)
            .into_iter()
            .map(|(_, path)| path),
    );
    #[cfg(not(windows))]
    {
        let _ = environ;
        places.push("the home folder, with Proton, Wine, Flatpak and Snap".to_owned());
    }
    tracing::info!("Looks in: {}", places.join("; "));
}

fn folder_line(found: &FoundPath) -> String {
    format!(
        "{} (score {}, {})",
        found.path,
        found.score,
        match found.has_saves {
            Some(true) => "saves inside",
            Some(false) => "no saves seen inside",
            None => "not known if it has saves",
        }
    )
}

/// How the search of one game ended.
pub(crate) fn search_ended(name: &str, detection: &Detection, work: &Work) {
    let effort = format!(
        "{}, {} looked at",
        work.took(),
        count(work.looked(), "folder")
    );
    match detection {
        Detection::Found { paths } => {
            tracing::info!(
                "Search of '{name}' done: {} found ({effort})",
                count(paths.len(), "possible folder")
            );
            for (at, found) in paths.iter().enumerate() {
                let line = format!("  {}. {}", at + 1, folder_line(found));
                if at < BEST {
                    tracing::info!("{line}");
                } else {
                    tracing::debug!("{line}");
                }
            }
        }
        Detection::NotFound => {
            tracing::info!("Search of '{name}' done: no save folder found ({effort})");
        }
        Detection::Interrupted => {
            tracing::info!("Search of '{name}' stopped before the end ({effort})");
        }
        Detection::Error { message } => tracing::error!(
            "Search of '{name}' failed: {} ({effort})",
            message.as_deref().unwrap_or("no reason given")
        ),
    }
}

/// How long the search of one game took and how many folders it read: the
/// ones another game of the same search had read are not read again.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Effort {
    time: Duration,
    folders: u64,
}

impl Effort {
    pub(crate) fn of(work: &Work) -> Self {
        Self {
            time: work.elapsed(),
            folders: work.looked(),
        }
    }
}

/// A search of many games: one line for each, then the total.
pub(crate) struct ManyGames {
    total: usize,
    /// Name and time of each game searched.
    times: Vec<(String, Duration)>,
    found: usize,
    not_found: usize,
    failed: usize,
}

impl ManyGames {
    pub(crate) fn start(total: usize, what: &str) -> Self {
        tracing::info!("Search of the saves of {} {what}", count(total, "game"));
        Self {
            total,
            times: Vec::new(),
            found: 0,
            not_found: 0,
            failed: 0,
        }
    }

    /// The game at place `at` of the list (from 0) is done.
    pub(crate) fn one(&mut self, at: usize, name: &str, detection: &Detection, effort: Effort) {
        self.times.push((name.to_owned(), effort.time));
        let start = format!("  {} of {}, '{name}'", at + 1, self.total);
        let effort = format!(
            "{}, {}",
            took(effort.time),
            count(effort.folders, "folder read")
        );
        match detection {
            Detection::Found { paths } => {
                self.found += 1;
                let best = paths.first().map_or_default(folder_line);
                tracing::info!("{start}: {best} ({effort})");
                for found in paths.iter().skip(1) {
                    tracing::debug!("    also {}", folder_line(found));
                }
            }
            Detection::NotFound => {
                self.not_found += 1;
                tracing::info!("{start}: no save folder found ({effort})");
            }
            Detection::Interrupted => tracing::info!("{start}: stopped ({effort})"),
            Detection::Error { message } => {
                self.failed += 1;
                tracing::error!(
                    "{start}: failed: {} ({effort})",
                    message.as_deref().unwrap_or("no reason given")
                );
            }
        }
    }

    /// Games searched to the end.
    fn searched(&self) -> usize {
        self.found + self.not_found + self.failed
    }

    pub(crate) fn end(mut self, stopped: bool, work: &Work) {
        let searched = self.searched();
        tracing::info!(
            "Search of {} {} after {}: {} with a save folder, {} without, {} failed",
            count(self.total, "game"),
            if stopped {
                format!("stopped at game {searched}")
            } else {
                "done".to_owned()
            },
            work.took(),
            self.found,
            self.not_found,
            self.failed
        );
        if searched > 1 {
            self.times.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
            let slowest: Vec<String> = self
                .times
                .iter()
                .take(SLOWEST)
                .map(|(name, time)| format!("'{name}' {}", took(*time)))
                .collect();
            tracing::info!("Slowest: {}", slowest.join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_are_cut() {
        assert_eq!(some_names(["A", "B"].into_iter()), "A, B");
        let many: Vec<String> = (1..=12).map(|n| n.to_string()).collect();
        assert_eq!(
            some_names(many.iter().map(String::as_str)),
            "1, 2, 3, 4, 5, 6, 7, 8, 9, 10 and 2 more"
        );
    }
}
