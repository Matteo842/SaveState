//! Which game of `RomM` the backups of a profile go to: the search in the
//! library, the links (`romm_links` in `cloud_settings.json`) and the games
//! created for the profiles that have none there.
//!
//! The link is of the backup folder, not of the profile: renaming the
//! profile does not lose it. A game has one folder only, or the backups of
//! two profiles would be one list there.

use serde::Serialize;
use ss_cloud::providers::romm::{RommGame, RommProvider, RommScan, placeholder_file};
use ss_cloud::{ProviderConfig, ProviderKind, provider_config_with};
use ss_log::{Work, count};
use ss_model::FolderName;

use crate::error::ServiceError;
use crate::service::AppService;

/// A game of the `RomM` library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RommGameRow {
    pub id: u64,
    pub name: String,
    pub platform: String,
    pub file: String,
    /// The backup folder linked to it.
    pub linked_to: Option<String>,
}

/// The result of a search, the most alike first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RommGamesView {
    pub games: Vec<RommGameRow>,
    /// Also the ones that are not in `games`: too many.
    pub total: usize,
}

/// A console of the `RomM` library, for a new game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RommPlatformRow {
    /// `None`: Windows, which is created with the game.
    pub id: Option<u64>,
    pub name: String,
    pub windows: bool,
}

/// A new game, that `RomM` shows only after a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RommNewGameView {
    pub platform: u64,
    pub file: String,
    /// `started`, `busy` (ask again later) or `byHand` (the user starts it).
    pub scan: &'static str,
}

impl AppService {
    /// `RomM` with the saved settings, whichever provider is active.
    fn romm(&self) -> Result<(RommProvider, Links), ServiceError> {
        let settings = self.open_cloud()?.settings;
        let secrets = self.secret_store()?;
        let kind = ProviderKind::Romm;
        let config = provider_config_with(&settings, kind, secrets.as_ref(), &self.google_setup())?;
        let ProviderConfig::Romm(options) = config else {
            return Err(ServiceError::InvalidValue("romm"));
        };
        Ok((RommProvider::new(options), Links(settings.romm.links)))
    }

    /// The games that look like `text` (a profile name, or what the user
    /// typed); all of them, by name, when it is empty.
    ///
    /// # Errors
    /// `RomM` not configured or not reachable, the token refused or without
    /// the permission to read the library.
    pub fn romm_games(&self, text: &str) -> Result<RommGamesView, ServiceError> {
        let (mut romm, links) = self.romm()?;
        let work = Work::start("searching the RomM library");
        let found = romm.find_games(text)?;
        tracing::info!(
            "RomM: {} for {text:?} in {}",
            count(found.total, "game"),
            work.took()
        );
        Ok(RommGamesView {
            games: found
                .games
                .into_iter()
                .map(|game| links.row(game))
                .collect(),
            total: found.total,
        })
    }

    /// The game `folder` is linked to; `None` when it has no link, or the
    /// game is not in the library any more.
    ///
    /// # Errors
    /// As [`AppService::romm_games`].
    pub fn romm_linked_game(&self, folder: &str) -> Result<Option<RommGameRow>, ServiceError> {
        let (mut romm, links) = self.romm()?;
        let Some(id) = links.0.get(folder) else {
            return Ok(None);
        };
        let game = romm.game(*id)?;
        if game.is_none() {
            tracing::warn!("RomM: the game {id} of {folder} is not in the library any more");
        }
        Ok(game.map(|game| links.row(game)))
    }

    /// The consoles a new game can go to.
    ///
    /// # Errors
    /// As [`AppService::romm_games`]; the permission is `platforms.read`.
    pub fn romm_platforms(&self) -> Result<Vec<RommPlatformRow>, ServiceError> {
        let platforms = self.romm()?.0.platforms()?;
        tracing::info!("RomM: {} in the library", count(platforms.len(), "console"));
        Ok(platforms
            .into_iter()
            .map(|platform| RommPlatformRow {
                id: platform.id,
                name: platform.name,
                windows: platform.windows,
            })
            .collect())
    }

    /// Creates a game called `name`, with a small text file in the library
    /// folder of `platform` (`None`: Windows, not there yet), and starts the
    /// scan that adds it. With a file that is there already it only starts
    /// the scan.
    ///
    /// # Errors
    /// `name` cannot be a file name; as [`AppService::romm_games`], with the
    /// permission `roms.write` (and `platforms.write` for a new console).
    pub fn romm_create_game(
        &self,
        name: &str,
        platform: Option<u64>,
    ) -> Result<RommNewGameView, ServiceError> {
        let file = placeholder_file(name).ok_or(ServiceError::InvalidValue("name"))?;
        let made = self.romm()?.0.create_game(platform, &file)?;
        let scan = match made.scan {
            RommScan::Started => "started",
            RommScan::Busy => "busy",
            RommScan::ByHand => "byHand",
        };
        tracing::info!(
            "RomM: {:?} is in the folder of the console {}, scan: {scan}",
            made.file,
            made.platform
        );
        Ok(RommNewGameView {
            platform: made.platform,
            file: made.file,
            scan,
        })
    }

    /// The game made from `file` ([`RommNewGameView`]); `None` until the
    /// scan has added it.
    ///
    /// # Errors
    /// As [`AppService::romm_games`].
    pub fn romm_new_game(
        &self,
        platform: u64,
        file: &str,
    ) -> Result<Option<RommGameRow>, ServiceError> {
        let (mut romm, links) = self.romm()?;
        let game = romm.new_game(platform, file)?;
        if let Some(game) = &game {
            tracing::info!("RomM: {file:?} is the game {} now", game.id);
        }
        Ok(game.map(|game| links.row(game)))
    }

    /// Links `folder` to `game`, or takes its link away (`None`). A game
    /// that had another folder leaves it: that folder is returned. The
    /// backups already in `RomM` stay where they are.
    ///
    /// # Errors
    /// Not a folder name; outside the sandbox, the file cannot be written.
    pub fn romm_link(
        &self,
        folder: &str,
        game: Option<u64>,
    ) -> Result<Option<String>, ServiceError> {
        if FolderName::from_stored(folder).is_none() {
            return Err(ServiceError::InvalidValue("folder"));
        }
        let mut before = None;
        self.update_cloud_settings(|settings| {
            let links = &mut settings.romm.links;
            links.remove(folder);
            if let Some(game) = game {
                before = links
                    .iter()
                    .find(|(_, linked)| **linked == game)
                    .map(|(other, _)| other.clone());
                links.retain(|_, linked| *linked != game);
                links.insert(folder.to_owned(), game);
            }
        })?;
        match (game, &before) {
            (Some(game), Some(other)) => {
                tracing::info!("RomM: {folder} linked to the game {game}, which was of {other}");
            }
            (Some(game), None) => tracing::info!("RomM: {folder} linked to the game {game}"),
            (None, _) => tracing::info!("RomM: {folder} not linked any more"),
        }
        Ok(before)
    }
}

/// Backup folder -> game.
struct Links(std::collections::BTreeMap<String, u64>);

impl Links {
    fn row(&self, game: RommGame) -> RommGameRow {
        let linked = self.0.iter().find(|(_, id)| **id == game.id);
        RommGameRow {
            id: game.id,
            name: game.name,
            platform: game.platform,
            file: game.file,
            linked_to: linked.map(|(folder, _)| folder.clone()),
        }
    }
}
