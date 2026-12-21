//! Steam and Minecraft for the command line and the window: where Steam
//! is, the installed Steam games with their Steam Cloud status (3.x
//! `steam_dialog.py` with `steam_cloud_utils.py`), and the Minecraft
//! worlds (3.x `minecraft_dialog.py`).
//!
//! The Steam store is asked only when the caller passes a [`SteamStore`]
//! (the user asked for it); tests pass one that points at a local fake.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use ss_sources::minecraft::{Launcher, list_worlds, saves_sources};
use ss_sources::py::Environ;
use ss_sources::steam::installed_games_for;
use ss_sources::steam_cloud::{CACHE_FILE_NAME, CloudCache, STORE_API_URL, store_url};
use ss_store::{Retry, write_atomic};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

/// The largest store answer read (one game's categories: a few KB).
const MAX_ANSWER_BYTES: u64 = 1024 * 1024;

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
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(crypto())
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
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
    /// The installed Steam games of the Steam folder `steam_path`, with the
    /// Steam Cloud status known from the cache. Reads only.
    pub fn steam_games(&self, steam_path: Option<&str>) -> Vec<SteamGameRow> {
        let cache = self.steam_cloud_cache();
        installed_games_for(steam_path)
            .games
            .into_iter()
            .map(|game| SteamGameRow {
                cloud: cache.get(&game.app_id),
                app_id: game.app_id,
                name: game.name,
                install_dir: game.install_dir,
            })
            .collect()
    }

    /// The Steam Cloud status of games. Without `store` only the cache is
    /// read. With it, the store is asked for the games the cache does not
    /// know (all of them with `refresh`), one at a time, and the answers are
    /// saved in `steam_cloud_cache.json`. A refused question (HTTP 429,
    /// too many questions) stops the asking: the rest stays unknown.
    ///
    /// # Errors
    /// Outside the sandbox, or the cache cannot be written.
    pub fn steam_cloud(
        &self,
        app_ids: &[String],
        store: Option<&SteamStore>,
        refresh: bool,
    ) -> Result<Vec<SteamCloudRow>, ServiceError> {
        let mut cache = self.steam_cloud_cache();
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
        let path = self.config_dir().join(CACHE_FILE_NAME);
        check(self.sandbox(), &path)?;
        let agent = store_agent();
        let mut first = true;
        for row in rows.iter_mut().filter(|row| refresh || row.cloud.is_none()) {
            let Some(url) = store_url(&store.base_url, &row.app_id) else {
                continue;
            };
            if !first {
                std::thread::sleep(store.pause);
            }
            first = false;
            row.cloud = match ask(&agent, &url) {
                Answer::TooMany => break,
                Answer::Failed => None,
                Answer::Json(answer) => {
                    ss_sources::steam_cloud::cloud_from_answer(&row.app_id, &answer)
                }
            };
            row.asked = true;
            cache.set(&row.app_id, row.cloud, &jiff::Timestamp::now().to_string());
        }
        if rows.iter().any(|row| row.asked) {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|source| ServiceError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            write_atomic(&path, cache.to_json().as_bytes(), Retry::DEFAULT)
                .map_err(|source| ServiceError::Io { path, source })?;
        }
        Ok(rows)
    }

    /// The Minecraft `saves` folders (official launcher, Prism instances)
    /// and their worlds. Reads only.
    pub fn minecraft_worlds(&self) -> Vec<MinecraftSourceView> {
        minecraft_worlds_with(&Environ::from_process())
    }

    fn steam_cloud_cache(&self) -> CloudCache {
        std::fs::read(self.config_dir().join(CACHE_FILE_NAME)).map_or_else(
            |_| CloudCache::default(),
            |bytes| CloudCache::parse(&String::from_utf8_lossy(&bytes)),
        )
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
