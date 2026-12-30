//! "Find Games": the installed games of every launcher, with the profile
//! each one already has (new in 4.1, issue 71). Reads only; the search of
//! their saves is [`AppService::analyze_games`], as for the other lists.

use serde::Serialize;
use ss_log::{Work, count};
use ss_sources::installed::{self, Store};
use ss_sources::py::Os;
use ss_sources::steam::installed_games_for;
use ss_sources::stores::LauncherPlaces;

use crate::batch::{KnownProfiles, cleaned};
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
        let found = installed::find(
            &installed_games_for(steam_path),
            places,
            Os::HOST,
            &self.environ(),
        );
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
}
