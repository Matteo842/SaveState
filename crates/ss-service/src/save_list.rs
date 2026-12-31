//! The list of the save folders of thousands of games ("Find Games", 4.1):
//! downloading it and keeping it.
//!
//! It is the manifest of Ludusavi, made from the pages of `PCGamingWiki` and
//! updated by its author every day. SaveState does not contain it and never
//! downloads it by itself: the user asks for it, in the settings or in the
//! "Find Games" page. What is kept is `save_folder_list.json` in the
//! configuration folder, with only what this system uses; deleting it only
//! means downloading it again.

use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use ss_log::{Work, count};
use ss_sources::py::Os;
use ss_sources::save_list::{ListedGame, manifest};
use ss_store::{Retry, write_atomic};
use ureq::http::Response;
use ureq::{Agent, Body};

use crate::error::ServiceError;
use crate::service::AppService;
use crate::steam::web_agent;

/// The kept list, in the configuration folder.
pub const SAVE_LIST_FILE_NAME: &str = "save_folder_list.json";

const LUDUSAVI_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/data/data/manifest.yaml";

/// The layout of the kept file; another one is downloaded again.
const VERSION: u32 = 1;
/// 2.4 MB on 2026-12-30: also on a slow line.
const TIME_LIMIT: Duration = Duration::from_secs(180);
/// 18 MB on 2026-12-30. More than this is not the list.
const MAX_BYTES: u64 = 128 * 1024 * 1024;
/// Fewer games than this: a page of the network, or half a file. Not for
/// the lists of the tests.
const FEWEST_GAMES: usize = 1_000;

/// Where the list is downloaded from.
#[derive(Debug, Clone)]
pub struct SaveListSource {
    url: String,
    fewest_games: usize,
}

impl SaveListSource {
    pub fn ludusavi() -> Self {
        Self {
            url: LUDUSAVI_URL.to_owned(),
            fewest_games: FEWEST_GAMES,
        }
    }

    /// Another address (a local fake in tests), also with a short list.
    pub fn at(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            fewest_games: 1,
        }
    }
}

/// The kept list as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveListView {
    /// The games whose save folders it knows.
    pub games: usize,
    /// The last time it was downloaded or found up to date, in seconds
    /// since 1970.
    pub updated: i64,
}

/// `save_folder_list.json`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct KeptList {
    version: u32,
    /// The system it was made for: a portable configuration can move.
    system: String,
    updated: i64,
    /// What the server calls this version of the list.
    #[serde(default)]
    etag: Option<String>,
    pub(crate) games: Vec<ListedGame>,
}

impl KeptList {
    pub(crate) fn view(&self) -> SaveListView {
        SaveListView {
            games: self
                .games
                .iter()
                .filter(|game| !game.saves.is_empty())
                .count(),
            updated: self.updated,
        }
    }
}

impl AppService {
    /// The kept list; `None` when it was never downloaded.
    pub fn save_list(&self) -> Option<SaveListView> {
        Some(self.kept_list()?.view())
    }

    fn save_list_path(&self) -> PathBuf {
        self.config_dir().join(SAVE_LIST_FILE_NAME)
    }

    pub(crate) fn kept_list(&self) -> Option<KeptList> {
        let path = self.save_list_path();
        let bytes = std::fs::read(&path).ok()?;
        match serde_json::from_slice::<KeptList>(&bytes) {
            Ok(list) if list.version == VERSION && list.system == std::env::consts::OS => {
                Some(list)
            }
            Ok(_) => {
                tracing::info!("The list of save folders is of another version or system");
                None
            }
            Err(error) => {
                tracing::warn!("{} cannot be read: {error}", path.display());
                None
            }
        }
    }

    /// Downloads the list, when there is a newer one, and keeps it. What was
    /// kept stays when something goes wrong. Not a job: backups go on.
    ///
    /// # Errors
    /// [`ServiceError::SaveList`]: no answer, or not the list. Outside the
    /// sandbox, or the file cannot be written.
    pub fn update_save_list(
        &self,
        source: Option<&SaveListSource>,
    ) -> Result<SaveListView, ServiceError> {
        let source =
            source.ok_or_else(|| ServiceError::SaveList("no address in this sandbox".into()))?;
        self.before_change(&self.store())?;
        let work = Work::start("downloading the list of save folders");
        let kept = self.kept_list();
        let etag = kept.as_ref().and_then(|list| list.etag.as_deref());
        let now = jiff::Timestamp::now().as_second();
        let list = match download(&web_agent(TIME_LIMIT), source, etag)? {
            None => {
                let mut list =
                    kept.ok_or_else(|| ServiceError::SaveList("no list in the answer".to_owned()))?;
                list.updated = now;
                tracing::info!("The list of save folders is up to date");
                list
            }
            Some((games, etag)) => KeptList {
                version: VERSION,
                system: std::env::consts::OS.to_owned(),
                updated: now,
                etag,
                games,
            },
        };
        let path = self.save_list_path();
        let bytes =
            serde_json::to_vec(&list).map_err(|error| ServiceError::SaveList(error.to_string()))?;
        // One writer at a time.
        let _store = self.store();
        write_atomic(&path, &bytes, Retry::DEFAULT).map_err(|source| ServiceError::Io {
            path: path.clone(),
            source,
        })?;
        let view = list.view();
        tracing::info!(
            "List of save folders: {}, kept in {} ({})",
            count(view.games, "game"),
            path.display(),
            work.took()
        );
        Ok(view)
    }
}

/// A list just downloaded, and the name of its version.
type NewList = (Vec<ListedGame>, Option<String>);

/// The list; `None` when its version is still `etag`.
fn download(
    agent: &Agent,
    source: &SaveListSource,
    etag: Option<&str>,
) -> Result<Option<NewList>, ServiceError> {
    let failed = |problem: String| ServiceError::SaveList(problem);
    let mut request = agent.get(&source.url).header("Accept-Encoding", "gzip");
    if let Some(etag) = etag {
        request = request.header("If-None-Match", etag);
    }
    let response = request.call().map_err(|error| failed(error.to_string()))?;
    match response.status().as_u16() {
        200 => {}
        304 if etag.is_some() => return Ok(None),
        status => return Err(failed(format!("the server answered {status}"))),
    }
    let header = |response: &Response<Body>, name: &str| {
        let value = response.headers().get(name)?;
        value.to_str().ok().map(str::to_owned)
    };
    let new_etag = header(&response, "etag");
    let is_gzip = header(&response, "content-encoding").as_deref() == Some("gzip");
    let body = response
        .into_body()
        .into_with_config()
        .limit(MAX_BYTES)
        .reader();
    let mut text = String::new();
    let read = if is_gzip {
        GzDecoder::new(body)
            .take(MAX_BYTES)
            .read_to_string(&mut text)
    } else {
        body.take(MAX_BYTES).read_to_string(&mut text)
    };
    read.map_err(|error| failed(error.to_string()))?;
    let games = manifest::read(&text, Os::HOST);
    if games.len() < source.fewest_games {
        return Err(failed(format!(
            "the file is not the list ({} in it)",
            count(games.len(), "game")
        )));
    }
    Ok(Some((games, new_etag)))
}
