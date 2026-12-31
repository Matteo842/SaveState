//! Steam and Minecraft for the command line and the window: where Steam
//! is, the installed Steam games with their Steam Cloud status (3.x
//! `steam_dialog.py` with `steam_cloud_utils.py`), and the Minecraft
//! worlds (3.x `minecraft_dialog.py`). Also the save search of the Steam
//! window (3.x `SteamSearchWorkerThread`) with the Steam account it is for.
//!
//! The Steam store is asked only when the caller passes a [`SteamStore`]
//! (the user asked for it); tests pass one that points at a local fake.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use ss_log::{Work, count};
use ss_sources::minecraft::{Launcher, list_worlds, saves_sources};
use ss_sources::py::Environ;
use ss_sources::steam::{SteamGame, SteamUserdata, find_userdata, installed_games_for};
use ss_sources::steam_cloud::{CACHE_FILE_NAME, CloudCache, STORE_API_URL, store_url};
use ss_store::{Retry, write_atomic};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::batch::KnownProfiles;
use crate::detect::{Detection, Search, SteamSearch};
use crate::error::ServiceError;
use crate::log_games;
use crate::service::AppService;

/// The largest store answer read (one game's categories: a few KB).
const MAX_ANSWER_BYTES: u64 = 1024 * 1024;
/// The answers are saved after this many, so closing `SaveState` in the
/// middle of a long list does not lose them.
const SAVE_EVERY: usize = 10;

/// The Steam folder: on Windows the registry (read only, 3.x
/// `_find_steam_windows`), on Linux the usual folders.
pub fn steam_folder() -> Option<String> {
    #[cfg(windows)]
    {
        use ss_sources::steam::{SteamRegistryKey, steam_path_windows};
        let (user, machine) = ss_platform::steam::steam_registry();
        let key = |values: ss_platform::steam::SteamKeyValues| SteamRegistryKey {
            steam_path: values.steam_path,
            install_path: values.install_path,
        };
        steam_path_windows(user.map(key).as_ref(), machine.map(key).as_ref())
    }
    #[cfg(not(windows))]
    {
        ss_sources::steam::steam_path_linux(&Environ::from_process())
    }
}

/// Where and how the Steam store is asked.
#[derive(Debug, Clone)]
pub struct SteamStore {
    base_url: String,
    /// Pause between two questions (3.x `REQUEST_DELAY_SEC`, 0.5 s).
    pause: Duration,
}

impl SteamStore {
    /// The real Steam store.
    pub fn steam() -> Self {
        Self {
            base_url: STORE_API_URL.to_owned(),
            pause: Duration::from_millis(500),
        }
    }

    /// Another address (a local fake in tests), with no pause.
    pub fn at(base_url: &str) -> Self {
        Self {
            base_url: base_url.to_owned(),
            pause: Duration::ZERO,
        }
    }
}

/// The HTTPS client of the store questions.
fn store_agent() -> Agent {
    web_agent(Duration::from_secs(15))
}

/// An HTTPS client whose whole question and answer take `limit` at most.
pub(crate) fn web_agent(limit: Duration) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(crypto())
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(limit))
        .user_agent(concat!("SaveState/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .new_agent()
}

/// The *ring* crypto, as ss-cloud and ss-updater (no C toolchain needed).
#[allow(deprecated)]
fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// One installed Steam game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamGameRow {
    pub app_id: String,
    pub name: String,
    pub install_dir: String,
    /// Steam Cloud: `true`, `false`, or `None` = not known yet.
    pub cloud: Option<bool>,
    /// The profile this game already has ("[EXISTING PROFILE]").
    pub existing: Option<ExistingProfile>,
}

/// The profile a game already has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingProfile {
    pub name: String,
    /// Its (first) save folder.
    pub path: String,
}

/// A Steam account used on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamAccountView {
    /// The folder name in `userdata` (`SteamID3`).
    pub id: String,
    pub name: String,
    /// Last use, in seconds since 1970; `None` when unknown.
    pub last_used: Option<i64>,
    /// The most recently used one: preselected.
    pub recent: bool,
}

/// The Steam Cloud status of one game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamCloudRow {
    pub app_id: String,
    /// `None` = not known (not asked, or the store did not tell).
    pub cloud: Option<bool>,
    /// The answer came from the store now, not from the cache.
    pub asked: bool,
}

/// What [`AppService::steam_cloud`] tells while it works. `done` games of
/// `total` were asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SteamCloudStep {
    /// The store is being asked about this game.
    Asking {
        app_id: String,
        done: usize,
        total: usize,
    },
    /// Its answer.
    Answered {
        row: SteamCloudRow,
        done: usize,
        total: usize,
    },
}

/// One Minecraft `saves` folder and its worlds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftSourceView {
    /// `Minecraft` or `Prism: <instance>`.
    pub label: String,
    /// `vanilla` or `prism`.
    pub launcher: &'static str,
    pub saves: String,
    pub worlds: Vec<MinecraftWorldView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftWorldView {
    pub folder_name: String,
    /// The name the game shows (`level.dat`), else the folder name.
    pub world_name: String,
    /// The folder a profile backs up.
    pub path: String,
}

impl AppService {
    /// The installed Steam games of the Steam folder `steam_path`, by name,
    /// with the Steam Cloud status known from the cache and the profile each
    /// one already has. Reads only.
    pub fn steam_games(&self, steam_path: Option<&str>) -> Vec<SteamGameRow> {
        let work = Work::start("reading the installed Steam games");
        let cache = self.steam_cloud_cache();
        let ctx = self.context();
        let known = KnownProfiles::of(&ctx.profiles);
        let mut rows: Vec<SteamGameRow> = installed_games_for(steam_path)
            .games
            .into_iter()
            .map(|game| SteamGameRow {
                cloud: cache.get(&game.app_id),
                existing: known.steam_game(&game),
                app_id: game.app_id,
                name: game.name,
                install_dir: game.install_dir,
            })
            .collect();
        rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.app_id.clone()));
        tracing::info!(
            "Steam: {} in {}, {} with a profile already (read in {})",
            count(rows.len(), "installed game"),
            steam_path.unwrap_or("no Steam folder"),
            rows.iter().filter(|row| row.existing.is_some()).count(),
            work.took()
        );
        rows
    }

    /// The Steam accounts used on this computer, the most recent first.
    /// Reads only.
    pub fn steam_accounts(&self, steam_path: Option<&str>) -> Vec<SteamAccountView> {
        let Some(userdata) = steam_path.and_then(find_userdata) else {
            return Vec::new();
        };
        let recent = userdata.likely_id;
        let mut users = userdata.users;
        users.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
        users
            .into_iter()
            .map(|user| SteamAccountView {
                recent: recent.as_deref() == Some(user.id3.as_str()),
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "seconds since 1970 fit an i64"
                )]
                last_used: (user.mtime > 0.0).then_some(user.mtime as i64),
                id: user.id3,
                name: user.display_name,
            })
            .collect()
    }

    /// The save search for one installed Steam game (3.x
    /// `SteamSearchWorkerThread`): it also looks in the `userdata` folder of
    /// `account`. Without an account the most recent one is used. As
    /// [`AppService::detect_save_paths`]: one at a time with backups and
    /// restores, stopped by [`AppService::cancel`].
    ///
    /// # Errors
    /// [`ServiceError::Busy`], a game that is not installed, an account that
    /// is not on this computer.
    pub fn search_steam_game(
        &self,
        app_id: &str,
        account: Option<&str>,
        steam_path: Option<&str>,
    ) -> Result<Detection, ServiceError> {
        let _job = self.start_job()?;
        let games = installed_games_for(steam_path);
        let game = games
            .get(app_id)
            .ok_or_else(|| ServiceError::SteamGameNotInstalled(app_id.to_string()))?;
        let account = SteamAccount::choose(steam_path, account)?;
        let search = Search::new(self, steam_path, &games);
        let work = Work::start(format!("search of the saves of '{}'", game.name));
        log_games::search_started(&game.name, Some(&game.install_dir), Some(app_id));
        search.log_places();
        let detection = search.steam_game(&account.search(game), self.cancel_flag());
        log_games::search_ended(&game.name, &detection, &work);
        Ok(detection)
    }

    /// The Steam Cloud status of games. Without `store` only the cache is
    /// read. With it, the store is asked for the games the cache does not
    /// know (all of them with `refresh`), one at a time, and the answers are
    /// saved in `steam_cloud_cache.json`. A refused question (HTTP 429,
    /// too many questions) stops the asking: the rest stays unknown.
    ///
    /// `on_step` is called before each question and after each answer;
    /// `cancel` stops before the next question and keeps the answers so
    /// far. The store can take minutes for a long list, so this is not a
    /// job: backups and restores go on.
    ///
    /// # Errors
    /// Outside the sandbox, or the cache cannot be written.
    pub fn steam_cloud(
        &self,
        app_ids: &[String],
        store: Option<&SteamStore>,
        refresh: bool,
        cancel: &AtomicBool,
        on_step: &mut dyn FnMut(SteamCloudStep),
    ) -> Result<Vec<SteamCloudRow>, ServiceError> {
        let cache = self.steam_cloud_cache();
        let mut rows: Vec<SteamCloudRow> = app_ids
            .iter()
            .map(|app_id| SteamCloudRow {
                app_id: app_id.clone(),
                cloud: cache.get(app_id),
                asked: false,
            })
            .collect();
        let Some(store) = store else {
            return Ok(rows);
        };
        self.before_change(&self.store())?;
        let agent = store_agent();
        let due: Vec<(usize, String)> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| refresh || row.cloud.is_none())
            .filter_map(|(at, row)| Some((at, store_url(&store.base_url, &row.app_id)?)))
            .collect();
        let total = due.len();
        let work = Work::start("asking the Steam store about Steam Cloud");
        tracing::info!(
            "Steam Cloud: the store is asked about {}",
            count(total, "game")
        );
        let mut answered = 0;
        let mut new_answers = Vec::new();
        for (done, (at, url)) in due.into_iter().enumerate() {
            if done > 0 {
                std::thread::sleep(store.pause);
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            ss_log::step(|| format!("game {} of {total}", done + 1));
            let row = &mut rows[at];
            on_step(SteamCloudStep::Asking {
                app_id: row.app_id.clone(),
                done,
                total,
            });
            let known = match ask(&agent, &url) {
                Answer::TooMany => break,
                Answer::Failed => None,
                Answer::Json(answer) => {
                    ss_sources::steam_cloud::cloud_from_answer(&row.app_id, &answer)
                }
            };
            row.asked = true;
            answered += 1;
            // A question that failed does not erase what was known.
            if known.is_some() || row.cloud.is_none() {
                row.cloud = known;
                new_answers.push(row.clone());
            }
            on_step(SteamCloudStep::Answered {
                row: row.clone(),
                done: done + 1,
                total,
            });
            if new_answers.len() >= SAVE_EVERY {
                self.save_steam_cloud(&new_answers)?;
                new_answers.clear();
            }
        }
        if !new_answers.is_empty() {
            self.save_steam_cloud(&new_answers)?;
        }
        tracing::info!(
            "Steam Cloud: {answered} of {total} asked in {}{}",
            work.took(),
            if answered < total {
                "; stopped, or the store refused more questions"
            } else {
                ""
            }
        );
        Ok(rows)
    }

    /// Adds answers to `steam_cloud_cache.json`. The file is read again
    /// first: another window or command line may have added its own.
    fn save_steam_cloud(&self, answers: &[SteamCloudRow]) -> Result<(), ServiceError> {
        // One writer at a time.
        let store = self.store();
        let path = store.location().dir.join(CACHE_FILE_NAME);
        let mut cache = read_cache(&path);
        let now = jiff::Timestamp::now().to_string();
        for row in answers {
            cache.set(&row.app_id, row.cloud, &now);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| ServiceError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        write_atomic(&path, cache.to_json().as_bytes(), Retry::DEFAULT)
            .map_err(|source| ServiceError::Io { path, source })
    }

    /// The Minecraft `saves` folders (official launcher, Prism instances)
    /// and their worlds. Reads only.
    pub fn minecraft_worlds(&self) -> Vec<MinecraftSourceView> {
        let work = Work::start("reading the Minecraft worlds");
        let found = minecraft_worlds_with(&self.environ());
        for source in &found {
            tracing::info!(
                "Minecraft, {}: {} in {}",
                source.label,
                count(source.worlds.len(), "world"),
                source.saves
            );
        }
        if found.is_empty() {
            tracing::info!("Minecraft: no worlds folder found ({})", work.took());
        }
        found
    }

    pub(crate) fn steam_cloud_cache(&self) -> CloudCache {
        read_cache(&self.config_dir().join(CACHE_FILE_NAME))
    }
}

fn read_cache(path: &Path) -> CloudCache {
    std::fs::read(path).map_or_else(
        |_| CloudCache::default(),
        |bytes| CloudCache::parse(&String::from_utf8_lossy(&bytes)),
    )
}

/// The Steam account whose saves are searched.
pub(crate) struct SteamAccount {
    userdata: Option<SteamUserdata>,
    id: Option<String>,
}

impl SteamAccount {
    /// `wanted`, or the most recent account, or the only one (3.x
    /// `start_steam_configuration`).
    pub(crate) fn choose(
        steam_path: Option<&str>,
        wanted: Option<&str>,
    ) -> Result<Self, ServiceError> {
        let userdata = steam_path.and_then(find_userdata);
        let users = userdata.as_ref().map_or(&[][..], |found| &found.users);
        let id = match wanted {
            Some(wanted) if users.iter().any(|user| user.id3 == wanted) => Some(wanted.to_string()),
            Some(_) => return Err(ServiceError::InvalidValue("steam account")),
            None => userdata
                .as_ref()
                .and_then(|found| found.likely_id.clone())
                .or_else(|| match users {
                    [only] => Some(only.id3.clone()),
                    _ => None,
                }),
        };
        Ok(Self { userdata, id })
    }

    pub(crate) fn search<'a>(&'a self, game: &'a SteamGame) -> SteamSearch<'a> {
        SteamSearch {
            name: &game.name,
            app_id: &game.app_id,
            install_dir: &game.install_dir,
            userdata: self
                .userdata
                .as_ref()
                .map(|found| found.userdata_path.as_str()),
            account: self.id.as_deref(),
        }
    }
}

/// [`AppService::minecraft_worlds`] with the variables given (tests).
pub fn minecraft_worlds_with(environ: &Environ) -> Vec<MinecraftSourceView> {
    saves_sources(environ)
        .into_iter()
        .map(|source| MinecraftSourceView {
            label: source.label,
            launcher: match source.launcher {
                Launcher::Vanilla => "vanilla",
                Launcher::Prism { .. } => "prism",
            },
            worlds: list_worlds(&source.saves)
                .into_iter()
                .map(|world| MinecraftWorldView {
                    folder_name: world.folder_name,
                    world_name: world.world_name,
                    path: path_text(&world.path),
                })
                .collect(),
            saves: path_text(&source.saves),
        })
        .collect()
}

fn path_text(path: &Path) -> String {
    path.display().to_string()
}

/// The store's answer to one question.
enum Answer {
    Json(Value),
    /// No usable answer for this game (network, HTTP error, not JSON): go on.
    Failed,
    /// Too many questions (HTTP 429): stop asking.
    TooMany,
}

fn ask(agent: &Agent, url: &str) -> Answer {
    let Ok(response) = agent.get(url).call() else {
        return Answer::Failed;
    };
    match response.status().as_u16() {
        200 => {}
        429 => return Answer::TooMany,
        _ => return Answer::Failed,
    }
    response
        .into_body()
        .into_with_config()
        .limit(MAX_ANSWER_BYTES)
        .read_to_string()
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .map_or(Answer::Failed, Answer::Json)
}
