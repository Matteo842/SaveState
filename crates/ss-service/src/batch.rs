//! Several games at once: the "Manage Profiles" list (3.x
//! `multi_profile_dialog.py` with the analysis of `drop_event_logic.py` and
//! `start_steam_batch_configuration`, without the windows).
//!
//! One list for three sources: files dropped together, a launcher's
//! library, games of "Find Games". The page shows the list, the
//! user removes what they do not want, then:
//!
//! 1. [`AppService::analyze_games`] searches the saves of each game and
//!    tells the results one by one;
//! 2. [`AppService::create_profiles`] saves the games that have a folder,
//!    all in one write.
//!
//! Differences from 3.x, each with a `differs_from_3x_` test:
//! - a game without a save folder never becomes a profile (3.x saved the
//!   text "(No path found)" as its path when the window was not in
//!   English);
//! - a Steam game that already has a profile is changed only when the user
//!   said so, and keeps its id, backups and settings (3.x replaced it
//!   without a word);
//! - a name made only of words the cleaning removes ("Launcher", "Game")
//!   stays as it is (3.x called the profile `_invalid_profile_name_`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use ss_log::{Work, count};
use ss_model::{INVALID_NAME_FALLBACK, Profile, ProfileKind, ProfileSet};
use ss_sources::drop::{DropContext, ProfileItem, analysis_request};
use ss_sources::names::sanitize_profile_name;
use ss_sources::py::Os;
use ss_sources::steam::{SteamGame, installed_games_for};

use crate::detect::{Detection, FoundPath, Search};
use crate::drop::{GAME_INSTALL_DIR, game_fields, new_profile, save_path, set_save_folder};
use crate::error::{ErrorView, ServiceError};
use crate::guard::check;
use crate::log_games::{Effort, ManyGames};
use crate::service::AppService;
use crate::steam::{ExistingProfile, SteamAccount};

/// Games searched together, at most. Eight were hardly faster than four
/// (measured with 57 games), and the rest of the computer goes on working.
const MOST_AT_ONCE: usize = 4;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameItem {
    pub name: String,
    /// The dropped file, or the install folder of a library game.
    pub path: String,
    /// The profile this game already has.
    pub existing: Option<ExistingProfile>,
}

/// Where the games of the list come from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GameSource {
    /// Dropped files, or the games of a launcher's library.
    Items,
    /// Steam games of "Find Games", for one Steam account (`None`: the most recent).
    Steam { account: Option<String> },
    /// "Find Games": the games with an `appId` are searched as in the Steam
    /// window (most recent account), the others as a library.
    Installed,
}

/// One game to search. `id` is the page's own number for the line.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameToAnalyze {
    pub id: u32,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub app_id: Option<String>,
}

/// What the search of one game gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAnalyzed {
    pub id: u32,
    /// The best folder; `None` = no path found.
    pub found: Option<FoundPath>,
    /// Sent back in [`BatchProfile`].
    pub executable: Option<String>,
    pub install_dir: Option<String>,
    /// The profile that saves `found` already, also under another name.
    pub existing: Option<ExistingProfile>,
}

/// What [`AppService::analyze_games`] tells while it works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AnalysisStep {
    /// The search of this game starts.
    Started {
        id: u32,
    },
    Finished {
        game: GameAnalyzed,
    },
}

/// One profile to save.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProfile {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(default)]
    pub install_dir: Option<String>,
    /// The name of the existing profile that gets this save folder: the
    /// user agreed to change it.
    #[serde(default)]
    pub replaces: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProfiles {
    pub profiles: Vec<BatchProfile>,
    /// Clean the names as 3.x does for files and libraries (drops "Play",
    /// "Launcher", ".exe", ...). Steam names are already the game's.
    pub clean_names: bool,
}

/// A saved profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedProfile {
    pub id: String,
    pub name: String,
}

/// A profile that was not saved, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotSaved {
    pub name: String,
    pub error: ErrorView,
}

/// What [`AppService::create_profiles`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSaved {
    pub added: Vec<SavedProfile>,
    /// Existing profiles with a new save folder.
    pub updated: Vec<SavedProfile>,
    /// Left out (a folder that is gone, a drive root): the others are saved.
    pub failed: Vec<NotSaved>,
}

/// Which games already have a profile: by name (as 3.x), else by the
/// game's folder, so a renamed profile is found too.
pub(crate) struct KnownProfiles<'a> {
    profiles: &'a ProfileSet,
    /// Compared install folder → profile.
    folders: Vec<(PathBuf, &'a Profile)>,
}

impl<'a> KnownProfiles<'a> {
    pub(crate) fn of(profiles: &'a ProfileSet) -> Self {
        let folders = profiles
            .profiles
            .iter()
            .filter_map(|profile| {
                let folder = profile.extra.get(GAME_INSTALL_DIR)?.as_str()?;
                Some((comparable(folder)?, profile))
            })
            .collect();
        Self { profiles, folders }
    }

    pub(crate) fn steam_game(&self, game: &SteamGame) -> Option<ExistingProfile> {
        self.find(&game.name, Some(&game.install_dir))
    }

    /// The save profile called `name`, or the one of the game in `folder`.
    pub(crate) fn find(&self, name: &str, folder: Option<&str>) -> Option<ExistingProfile> {
        let by_folder = || {
            let folder = comparable(folder?)?;
            let (_, profile) = self.folders.iter().find(|(known, _)| *known == folder)?;
            Some(*profile)
        };
        let profile = self
            .profiles
            .find_by_name(name)
            .filter(|profile| profile.as_group().is_none())
            .or_else(by_folder)?;
        existing(profile)
    }

    /// The profile that saves `path`, a folder of it or a folder with it
    /// inside: the game is the same, whatever its name is.
    pub(crate) fn find_by_save(&self, path: &str) -> Option<ExistingProfile> {
        let path = comparable(path)?;
        let profile = self.profiles.profiles.iter().find(|profile| {
            let ProfileKind::Saves(saves) = &profile.kind else {
                return false;
            };
            saves.source.paths().iter().any(|known| {
                comparable(&known.display().to_string())
                    .is_some_and(|known| known.starts_with(&path) || path.starts_with(&known))
            })
        })?;
        existing(profile)
    }
}

/// `None`: a group.
fn existing(profile: &Profile) -> Option<ExistingProfile> {
    let ProfileKind::Saves(saves) = &profile.kind else {
        return None;
    };
    Some(ExistingProfile {
        name: profile.name.clone(),
        path: saves
            .source
            .paths()
            .first()
            .map_or_else(String::new, |path| path.display().to_string()),
    })
}

/// A folder to compare: uniform separators, no case on Windows.
pub(crate) fn comparable(folder: &str) -> Option<PathBuf> {
    if folder.trim().is_empty() {
        return None;
    }
    let folder = if cfg!(windows) {
        folder.to_lowercase()
    } else {
        folder.to_string()
    };
    Some(Path::new(&folder).components().collect())
}

/// The name of a new profile: cleaned as 3.x, unless nothing is left.
pub(crate) fn cleaned(name: &str) -> String {
    let clean = sanitize_profile_name(name);
    if clean.is_empty() || clean == INVALID_NAME_FALLBACK {
        name.trim().to_string()
    } else {
        clean
    }
}

/// `name`, or `name (2)`, `name (3)`, ... until it is free.
fn free_name(name: String, is_taken: impl Fn(&str) -> bool) -> String {
    if !is_taken(&name) {
        return name;
    }
    let mut number = 2;
    loop {
        let candidate = format!("{name} ({number})");
        if !is_taken(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

/// What a thread that searches tells the one that started it, with the
/// place of the game in the list.
enum Told {
    Started(usize),
    Finished(usize, Box<GameAnalyzed>, Detection, Effort),
}

/// A game whose search broke: it has no folder, the others go on.
fn failed(game: &GameToAnalyze) -> (GameAnalyzed, Detection) {
    let analyzed = GameAnalyzed {
        id: game.id,
        found: None,
        executable: None,
        install_dir: None,
        existing: None,
    };
    let message = Some("internal error of the search".to_owned());
    (analyzed, Detection::Error { message })
}

/// How many games are searched together: half the processor, at most
/// [`MOST_AT_ONCE`].
fn at_once(games: usize) -> usize {
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    (processors / 2).clamp(1, MOST_AT_ONCE).min(games)
}

/// Runs `one_game` for each game, on [`at_once`] threads that take the next
/// one of the list; `tell` gets what they say on this thread. After a Cancel
/// no other game is taken.
fn search_together(
    games: &[GameToAnalyze],
    cancel: &AtomicBool,
    one_game: &(dyn Fn(&GameToAnalyze) -> (GameAnalyzed, Detection) + Sync),
    tell: &mut dyn FnMut(Told),
) {
    let next = AtomicUsize::new(0);
    let (say, said) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..at_once(games.len()) {
            let (say, next) = (say.clone(), &next);
            scope.spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(game) = games.get(at) else {
                        return;
                    };
                    let place = format!("{} of {}", at + 1, games.len());
                    let what = format!("'{}' (game {place})", game.name);
                    let one = Work::one_of_many(what, &place);
                    let _ = say.send(Told::Started(at));
                    // The panic is in the log already (`ss_log::start`).
                    let (analyzed, detection) = catch_unwind(AssertUnwindSafe(|| one_game(game)))
                        .unwrap_or_else(|_| failed(game));
                    let effort = Effort::of(&one);
                    let _ = say.send(Told::Finished(at, Box::new(analyzed), detection, effort));
                }
            });
        }
        // What is said ends with the last thread.
        drop(say);
        said.into_iter().for_each(tell);
    });
}

impl AppService {
    /// The lines of the list, each with the profile it already has.
    pub(crate) fn game_items(&self, items: Vec<ProfileItem>) -> Vec<GameItem> {
        let ctx = self.context();
        let known = KnownProfiles::of(&ctx.profiles);
        items
            .into_iter()
            .map(|item| {
                // Only a library line is the game's folder.
                let folder = Path::new(&item.path).is_dir().then_some(&*item.path);
                GameItem {
                    existing: known.find(&cleaned(&item.name), folder),
                    name: item.name,
                    path: item.path,
                }
            })
            .collect()
    }

    /// Searches the saves of `games`, a few at a time: they look in the same
    /// places, and what one read is not read again for the others
    /// ([`ss_detect::Reads`]). `on_step` gets each result as soon as it is
    /// there, always on this thread; `cancel` stops the games being searched
    /// and the ones that follow, and nothing is told any more. A search that
    /// fails is a game without a folder: the others go on. Returns false when
    /// it was stopped.
    ///
    /// Reads only, and for minutes with a large library: not a job, so an
    /// automatic backup due in the meantime runs.
    ///
    /// # Errors
    /// A Steam account that is not on this computer.
    pub fn analyze_games(
        &self,
        source: &GameSource,
        games: &[GameToAnalyze],
        steam_path: Option<&str>,
        cancel: &AtomicBool,
        on_step: &mut dyn FnMut(AnalysisStep),
    ) -> Result<bool, ServiceError> {
        let work = Work::start(format!("search of the saves of {} games", games.len()));
        let mut told = ManyGames::start(
            games.len(),
            match source {
                GameSource::Items => "of the list",
                GameSource::Steam { .. } => "of one Steam account",
                GameSource::Installed => "of \"Find Games\"",
            },
        );
        let steam_games = installed_games_for(steam_path);
        let search = Search::new(self, steam_path, &steam_games);
        let account = match source {
            GameSource::Steam { account } => {
                Some(SteamAccount::choose(steam_path, account.as_deref())?)
            }
            GameSource::Installed if games.iter().any(|game| game.app_id.is_some()) => {
                Some(SteamAccount::choose(steam_path, None)?)
            }
            GameSource::Items | GameSource::Installed => None,
        };
        let is_library = *source == GameSource::Installed;
        let profiles = self.context().profiles;
        let known = KnownProfiles::of(&profiles);
        let environ = self.environ();
        let emulators = self.emulators();
        search.log_places();
        let one_game = |game: &GameToAnalyze| -> (GameAnalyzed, Detection) {
            let mut analyzed = GameAnalyzed {
                id: game.id,
                found: None,
                executable: None,
                install_dir: None,
                existing: None,
            };
            let account = account
                .as_ref()
                .filter(|_| !is_library || game.app_id.is_some());
            let detection = if let Some(account) = account {
                // A game uninstalled in the meantime has no path.
                let app_id = game.app_id.as_deref();
                match app_id.and_then(|app_id| steam_games.get(app_id)) {
                    Some(found) => {
                        analyzed.install_dir = Some(found.install_dir.clone());
                        search.steam_game(&account.search(found), cancel)
                    }
                    None => Detection::NotFound,
                }
            } else {
                let ctx = DropContext {
                    steam_games: &steam_games,
                    emulators: &emulators,
                    environ: &environ,
                    os: Os::HOST,
                };
                let request = analysis_request(&game.name, &game.path, &ctx).into();
                let detection = search.game(&request, cancel);
                // The path of a library line is the game's folder, which is
                // no program (3.x saved it as one).
                analyzed.executable = request
                    .executable
                    .filter(|program| Path::new(program).is_file());
                analyzed.install_dir = request.install_dir;
                detection
            };
            (analyzed, detection)
        };
        let mut done = 0;
        search_together(games, cancel, &one_game, &mut |step| {
            let go_on = !cancel.load(Ordering::Relaxed);
            match step {
                Told::Started(at) if go_on => {
                    on_step(AnalysisStep::Started { id: games[at].id });
                }
                Told::Started(_) => {}
                Told::Finished(at, mut analyzed, detection, effort) => {
                    told.one(at, &games[at].name, &detection, effort);
                    if !go_on || matches!(detection, Detection::Interrupted) {
                        return;
                    }
                    if let Detection::Found { paths } = detection {
                        // Best first.
                        analyzed.found = paths.into_iter().next();
                        analyzed.existing = analyzed
                            .found
                            .as_ref()
                            .and_then(|found| known.find_by_save(&found.path));
                    }
                    done += 1;
                    ss_log::step(|| format!("{done} of {} done", games.len()));
                    on_step(AnalysisStep::Finished { game: *analyzed });
                }
            }
        });
        if done < games.len() {
            told.end(true, &work);
            return Ok(false);
        }
        told.end(false, &work);
        Ok(true)
    }

    /// Saves the profiles of the list, all in one write. A name that is
    /// taken becomes "Name (2)", as 3.x does for files and libraries; an
    /// existing profile changes only when `replaces` names it, and keeps
    /// its id, backup folder and settings. A profile whose folder cannot be
    /// used is left out and reported.
    ///
    /// # Errors
    /// Outside the sandbox, or the file cannot be saved (then nothing is).
    pub fn create_profiles(&self, batch: &BatchProfiles) -> Result<BatchSaved, ServiceError> {
        let mut store = self.store();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        let mut saved = BatchSaved::default();
        // Everything that can be refused is, before the file is touched.
        let mut accepted = Vec::new();
        for new in &batch.profiles {
            let name = if batch.clean_names {
                cleaned(&new.name)
            } else {
                new.name.trim().to_string()
            };
            let path = if name.is_empty() {
                Err(ServiceError::ProfileNameEmpty)
            } else {
                save_path(&new.path)
            };
            match path {
                Ok(path) => accepted.push((new, name, path)),
                Err(error) => {
                    tracing::warn!("'{}' does not become a profile:", new.name);
                    saved.failed.push(NotSaved {
                        name: new.name.clone(),
                        error: error.view(),
                    });
                }
            }
        }
        if accepted.is_empty() {
            return Ok(saved);
        }
        // On the profiles just read from the file: another program may have
        // changed them since this one read them.
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            for (new, name, path) in accepted {
                let extra = game_fields(new.executable.as_deref(), new.install_dir.as_deref());
                if let Some(replaced) = &new.replaces
                    && let Some(profile) = profiles
                        .profiles
                        .iter_mut()
                        .find(|profile| profile.name == *replaced && profile.as_group().is_none())
                {
                    set_save_folder(profile, path, extra);
                    saved.updated.push(SavedProfile {
                        id: profile.id.to_string(),
                        name: profile.name.clone(),
                    });
                    continue;
                }
                let name = free_name(name, |name| profiles.find_by_name(name).is_some());
                let profile = new_profile(profiles, &name, path, extra);
                saved.added.push(SavedProfile {
                    id: profile.id.to_string(),
                    name,
                });
                profiles.profiles.push(profile);
            }
        })?;
        tracing::info!(
            "Several games: {} added, {} changed, {} not saved",
            count(saved.added.len(), "profile"),
            saved.updated.len(),
            saved.failed.len()
        );
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_from_3x_a_name_with_only_removed_words_is_kept() {
        assert_eq!(cleaned("Play Hollow Knight.exe"), "Hollow Knight");
        assert_eq!(cleaned("Launcher"), "Launcher");
        assert_eq!(cleaned(" Game "), "Game");
    }

    #[test]
    fn a_taken_name_gets_the_next_number() {
        let taken = ["Doom", "Doom (2)"];
        let name = |name: &str| free_name(name.into(), |name| taken.contains(&name));
        assert_eq!(name("Doom"), "Doom (3)");
        assert_eq!(name("Quake"), "Quake");
    }
}
