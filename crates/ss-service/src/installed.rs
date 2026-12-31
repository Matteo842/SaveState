//! "Find Games" (new in 4.1, issue 71): the games of this computer that have
//! no profile yet. Reads only.
//!
//! They come from two sides: the launchers know what is installed, the list
//! of save folders ([`crate::save_list`]) knows where saves are, also of the
//! games no launcher has. The saves of an installed game that the list does
//! not have are searched with [`AppService::analyze_games`], as for the
//! other lists.

use serde::Serialize;
use ss_log::{Work, count};
use ss_sources::installed::{self, InstalledGames, Store};
use ss_sources::py::Os;
use ss_sources::save_list::finder::{self, Found};
use ss_sources::steam::{InstalledSteamGames, installed_games_for};
use ss_sources::stores::LauncherPlaces;

use crate::batch::{KnownProfiles, cleaned};
use crate::detect::{FoundPath, Search};
use crate::save_list::{KeptList, SaveListView};
use crate::service::AppService;
use crate::steam::ExistingProfile;

/// One installed game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGameView {
    pub name: String,
    /// The install folder.
    pub path: String,
    /// Steam games only: their saves are searched in the Steam account too.
    pub app_id: Option<String>,
    pub existing: Option<ExistingProfile>,
}

/// The games of one launcher, by name; never empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledStoreView {
    /// The name of the launcher, as its users know it.
    pub name: &'static str,
    pub games: Vec<InstalledGameView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGamesView {
    pub stores: Vec<InstalledStoreView>,
    /// Playnite is open and holds its list: its games are missing.
    pub playnite_locked: bool,
}

/// A game of the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundGameView {
    pub name: String,
    /// The install folder; `None` for a game found by its saves.
    pub install_dir: Option<String>,
    /// Steam games only.
    pub app_id: Option<String>,
    /// Its save folder, from the list; `None`: it must be searched.
    pub found: Option<FoundPath>,
    /// The profile it has already. Steam games only: the page shows all of
    /// them, of the other launchers only the ones without a profile.
    pub existing: Option<ExistingProfile>,
    /// Steam games only: Steam Cloud, as the cache knows it.
    pub cloud: Option<bool>,
}

/// The games of one launcher, or the ones found by their saves; never empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundGroupView {
    /// `None`: the games that no launcher has.
    pub launcher: Option<&'static str>,
    pub games: Vec<FoundGameView>,
}

/// The "Find Games" page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundGamesView {
    pub groups: Vec<FoundGroupView>,
    /// Playnite is open and holds its list: its games are missing.
    pub playnite_locked: bool,
    /// The list of save folders; `None`: not downloaded yet, so only the
    /// games of the launchers are here.
    pub list: Option<SaveListView>,
}

impl AppService {
    /// What the launchers of this computer wrote for
    /// [`AppService::installed_games`]. Nothing in a sandbox with its own
    /// user folders.
    pub fn launcher_places(&self) -> LauncherPlaces {
        ss_platform::launchers::launcher_places(&self.environ())
    }

    /// The installed games of every launcher, each game once. Reads only.
    pub fn installed_games(
        &self,
        steam_path: Option<&str>,
        places: &LauncherPlaces,
    ) -> InstalledGamesView {
        let work = Work::start("reading the installed games of every launcher");
        let found = self.read_launchers(&installed_games_for(steam_path), places);
        let ctx = self.context();
        let known = KnownProfiles::of(&ctx.profiles);
        let mut stores = Vec::new();
        for store in Store::ALL {
            let mut games: Vec<InstalledGameView> = found
                .games
                .iter()
                .filter(|game| game.store == store)
                .map(|game| InstalledGameView {
                    // The names the profiles get: only the ones of Steam
                    // are not cleaned.
                    existing: known
                        .find(&game.name, Some(&game.path))
                        .or_else(|| known.find(&cleaned(&game.name), None)),
                    name: game.name.clone(),
                    path: game.path.clone(),
                    app_id: (store == Store::Steam).then(|| game.id.clone()),
                })
                .collect();
            if games.is_empty() {
                continue;
            }
            games.sort_by_cached_key(|game| (game.name.to_lowercase(), game.path.clone()));
            stores.push(InstalledStoreView {
                name: store.name(),
                games,
            });
        }
        let with_profile = stores
            .iter()
            .flat_map(|store| &store.games)
            .filter(|game| game.existing.is_some())
            .count();
        tracing::info!(
            "Installed games: {} of {}, {with_profile} with a profile already (read in {})",
            count(found.games.len(), "game"),
            count(stores.len(), "launcher"),
            work.took()
        );
        InstalledGamesView {
            stores,
            playnite_locked: found.playnite_locked.is_some(),
        }
    }

    fn read_launchers(
        &self,
        steam_games: &InstalledSteamGames,
        places: &LauncherPlaces,
    ) -> InstalledGames {
        installed::find(steam_games, places, Os::HOST, &self.environ())
    }

    /// The save folders the list knows: nothing without a list.
    fn saves_of_the_list(
        &self,
        list: Option<&KeptList>,
        installed: &InstalledGames,
        steam_path: Option<&str>,
    ) -> Found {
        let Some(list) = list else {
            return Found {
                installed: vec![None; installed.games.len()],
                others: Vec::new(),
            };
        };
        let emulators = &ss_emulators::registry::EMULATORS;
        let emulators: Vec<&str> = emulators.iter().map(|e| e.display_name).collect();
        finder::find(
            &list.games,
            &installed.games,
            &emulators,
            steam_path,
            &self.environ(),
        )
    }

    /// The games of this computer without a profile, each one once, and the
    /// Steam games with one.
    pub fn find_games(&self, steam_path: Option<&str>, places: &LauncherPlaces) -> FoundGamesView {
        let work = Work::start("looking for games without a profile");
        let steam_games = installed_games_for(steam_path);
        let installed = self.read_launchers(&steam_games, places);
        let list = self.kept_list();
        let listed = self.saves_of_the_list(list.as_ref(), &installed, steam_path);
        let ctx = self.context();
        let known = KnownProfiles::of(&ctx.profiles);
        let search = Search::new(self, steam_path, &steam_games);
        let cloud = self.steam_cloud_cache();
        let mut with_profile = 0;
        let mut profile_of = |names: [&str; 2], folder: Option<&str>, saves: Option<&str>| {
            let by_name = |name: &&str| {
                known
                    .find(name, folder)
                    .or_else(|| known.find(&cleaned(name), None))
            };
            let profile = names
                .iter()
                .find_map(by_name)
                .or_else(|| known.find_by_save(saves?));
            with_profile += usize::from(profile.is_some());
            profile
        };

        let mut groups: Vec<FoundGroupView> = Vec::new();
        for (game, listed) in installed.games.iter().zip(listed.installed) {
            let (listed_name, saves) = listed.map_or((None, None), |l| (Some(l.name), l.path));
            // Who adds a game by hand writes its name in a hurry; the list
            // has the real one.
            let by_hand = matches!(game.store, Store::Playnite | Store::Heroic);
            let name = match listed_name {
                Some(name) if by_hand => name,
                None if by_hand => cleaned(&game.name),
                _ => game.name.clone(),
            };
            let is_steam = game.store == Store::Steam;
            let existing = profile_of([&game.name, &name], Some(&game.path), saves.as_deref());
            if existing.is_some() && !is_steam {
                continue;
            }
            let view = FoundGameView {
                name,
                install_dir: Some(game.path.clone()),
                app_id: is_steam.then(|| game.id.clone()),
                found: saves
                    .filter(|_| existing.is_none())
                    .map(|path| search.known(&path, Some(&game.path))),
                existing,
                cloud: is_steam.then(|| cloud.get(&game.id)).flatten(),
            };
            // The games come launcher by launcher.
            let launcher = Some(game.store.name());
            match groups.last_mut().filter(|group| group.launcher == launcher) {
                Some(group) => group.games.push(view),
                None => groups.push(FoundGroupView {
                    launcher,
                    games: vec![view],
                }),
            }
        }
        let others: Vec<FoundGameView> = listed
            .others
            .into_iter()
            .filter(|game| profile_of([&game.name; 2], None, Some(&game.path)).is_none())
            .map(|game| FoundGameView {
                found: Some(search.known(&game.path, None)),
                name: game.name,
                install_dir: None,
                app_id: None,
                existing: None,
                cloud: None,
            })
            .collect();
        if !others.is_empty() {
            groups.push(FoundGroupView {
                launcher: None,
                games: others,
            });
        }
        for group in &mut groups {
            group
                .games
                .sort_by_cached_key(|game| game.name.to_lowercase());
            tracing::info!(
                "New games of {}: {}",
                group.launcher.unwrap_or("no launcher"),
                group.games.iter().filter(|g| g.existing.is_none()).count()
            );
        }
        tracing::info!(
            "Find Games: {} with a profile already (all in {})",
            count(with_profile, "game"),
            work.took()
        );
        FoundGamesView {
            groups,
            playnite_locked: installed.playnite_locked.is_some(),
            list: list.as_ref().map(KeptList::view),
        }
    }
}
