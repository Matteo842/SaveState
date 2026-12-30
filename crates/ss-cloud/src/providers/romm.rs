//! `RomM` (<https://romm.app>, 4.8.0 or newer): backups are saves of a game
//! in the user's `RomM` library.
//!
//! `RomM` has no folders of our own: a save always belongs to a game, so
//! each backup folder is linked to the ID of a game (`romm_links` in
//! `cloud_settings.json`). A folder without a link has no place there
//! ([`StorageProvider::accepts`]).
//!
//! - Our saves carry the emulator name [`EMULATOR`]: `RomM` keeps them in a
//!   folder of their own, and the saves other apps put on the same game are
//!   never listed, replaced or deleted here.
//! - No slot is sent. With a slot `RomM` adds a date to the file name and
//!   deletes old versions by itself; without one the name stays
//!   `Backup_*.zip`, and rotation stays ours.
//! - An upload is one form (`multipart/form-data`): `RomM` stores the file
//!   only once it has all of it, so no `.tmp` name is needed.

mod games;
mod new_game;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor, Read, Write};
use std::time::Duration;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ss_model::FolderName;
use ureq::http::{self, StatusCode};
use ureq::{Agent, SendBody};

pub use self::games::{RommGame, RommGames};
pub use self::new_game::{RommPlaceholder, RommPlatform, RommScan, placeholder_file};
use super::tls::{self, Trust};
use crate::error::{CloudError, redact_url};
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
use crate::secrets::Secret;

/// The "emulator" of our saves: the name of their folder in `RomM`.
pub const EMULATOR: &str = "savestate";

/// Games asked for in one listing, so the address stays short.
const GAMES_PER_LISTING: usize = 50;

/// Games found by one search: who wants others types more.
const GAMES_SHOWN: usize = 50;

/// Largest listing read (about 1 KB for each save).
const MAX_ANSWER_BYTES: u64 = 64 * 1024 * 1024;

/// Longest explanation of the server kept in an error.
const MAX_DETAIL_CHARS: usize = 200;

#[derive(Debug, Clone)]
pub struct RommOptions {
    /// The address of the server, as the browser shows it.
    pub url: String,
    /// A client API token (`rmm_...`).
    pub token: Secret,
    /// Backup folder -> ID of the game.
    pub links: BTreeMap<String, u64>,
    pub trust: Trust,
}

pub struct RommProvider {
    /// The configured URL without trailing `/`.
    base: String,
    token: Secret,
    links: BTreeMap<String, u64>,
    trust: Trust,
    agent: Option<Agent>,
    /// IDs of the saves seen so far, by folder and file name.
    ids: HashMap<(String, String), u64>,
}

/// What `RomM` answers without a token.
#[derive(Deserialize)]
struct Heartbeat {
    #[serde(rename = "SYSTEM")]
    system: System,
}

#[derive(Deserialize)]
struct System {
    #[serde(rename = "VERSION")]
    version: String,
}

/// A save as `RomM` lists it (the fields used here).
#[derive(Debug, Deserialize)]
struct Save {
    id: u64,
    rom_id: u64,
    file_name: String,
    #[serde(default)]
    file_size_bytes: u64,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    emulator: Option<String>,
}

impl Save {
    fn is_ours(&self) -> bool {
        self.emulator.as_deref() == Some(EMULATOR)
    }
}

impl RommProvider {
    pub fn new(options: RommOptions) -> Self {
        Self {
            base: options.url.trim().trim_end_matches('/').to_owned(),
            token: options.token,
            links: options.links,
            trust: options.trust,
            agent: None,
            ids: HashMap::new(),
        }
    }

    fn game_of(&self, folder: &FolderName) -> Result<u64, CloudError> {
        self.links
            .get(folder.as_str())
            .copied()
            .ok_or_else(|| CloudError::NotLinked(folder.as_str().to_owned()))
    }

    fn agent(&self) -> Result<Agent, CloudError> {
        self.agent.clone().ok_or_else(|| CloudError::Connect {
            target: self.target(),
            detail: "not connected".to_owned(),
        })
    }

    fn request(&self, method: &str, path: &str) -> http::request::Builder {
        http::Request::builder()
            .method(method)
            .uri(format!("{}/api{path}", self.base))
            .header("Authorization", format!("Bearer {}", self.token.expose()))
            .header("Accept", "application/json")
    }

    /// Sends one request, whatever the answer is.
    fn run(
        &self,
        request: http::request::Builder,
        body: SendBody<'_>,
        operation: &str,
    ) -> Result<http::Response<ureq::Body>, CloudError> {
        let request = request
            .body(body)
            .map_err(|e| CloudError::server(operation, e))?;
        self.agent()?
            .run(request)
            .map_err(|e| self.transport_error(&e))
    }

    /// Sends one request; every status except 2xx is an error. `what` is
    /// the file or folder the request is about.
    fn send(
        &self,
        request: http::request::Builder,
        body: SendBody<'_>,
        operation: &str,
        what: &str,
    ) -> Result<http::Response<ureq::Body>, CloudError> {
        let mut response = self.run(request, body, operation)?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        Err(match status {
            StatusCode::UNAUTHORIZED => CloudError::Auth {
                target: self.target(),
            },
            StatusCode::FORBIDDEN => CloudError::Forbidden {
                target: self.target(),
            },
            StatusCode::NOT_FOUND => CloudError::NotFound(what.to_owned()),
            StatusCode::PAYLOAD_TOO_LARGE => CloudError::TooLarge(what.to_owned()),
            _ => CloudError::server(operation, answer(status, &mut response)),
        })
    }

    fn transport_error(&self, error: &ureq::Error) -> CloudError {
        tls::transport_error(self.target(), error)
    }

    /// The answer of a `GET`, read as JSON.
    fn get<T: DeserializeOwned>(&self, path: &str, what: &str) -> Result<T, CloudError> {
        let operation = format!("GET {}", path.split('?').next().unwrap_or(path));
        let response = self.send(
            self.request("GET", path),
            SendBody::none(),
            &operation,
            what,
        )?;
        self.json(response, &operation)
    }

    fn json<T: DeserializeOwned>(
        &self,
        mut response: http::Response<ureq::Body>,
        operation: &str,
    ) -> Result<T, CloudError> {
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER_BYTES)
            .read_to_vec()
            .map_err(|e| self.transport_error(&e))?;
        serde_json::from_slice(&bytes)
            .map_err(|e| CloudError::server(operation, format!("something unreadable ({e})")))
    }

    /// `5.5.2` as `(5, 5)`; `None` for a version without numbers (a
    /// development build).
    fn version(&self) -> Result<Option<(u32, u32)>, CloudError> {
        let heartbeat: Heartbeat = self.get("/heartbeat", "RomM")?;
        let mut numbers = heartbeat.system.version.split('.').map(str::parse);
        Ok(match (numbers.next(), numbers.next()) {
            (Some(Ok(major)), Some(Ok(minor))) => Some((major, minor)),
            _ => None,
        })
    }

    /// Our saves of `games`.
    fn saves_of(&self, games: &[u64]) -> Result<Vec<Save>, CloudError> {
        let mut found = Vec::new();
        for some in games.chunks(GAMES_PER_LISTING) {
            let query: Vec<String> = match some {
                // `rom_ids` is newer than `rom_id`.
                [one] => vec![format!("rom_id={one}")],
                _ => some.iter().map(|id| format!("rom_ids={id}")).collect(),
            };
            let saves: Vec<Save> = self.get(&format!("/saves?{}", query.join("&")), "saves")?;
            // A server that does not know `rom_ids` answers with every save.
            found.extend(
                saves
                    .into_iter()
                    .filter(|save| save.is_ours() && some.contains(&save.rom_id)),
            );
        }
        Ok(found)
    }

    /// The folder with its files, remembering their IDs; `None` when it has
    /// none (in `RomM` an empty folder does not exist).
    fn folder_of(&mut self, folder: &str, saves: &[&Save]) -> Option<RemoteFolder> {
        self.ids.retain(|(of, _), _| of != folder);
        let mut files = Vec::new();
        for save in saves {
            self.ids
                .insert((folder.to_owned(), save.file_name.clone()), save.id);
            files.push(RemoteFile {
                name: save.file_name.clone(),
                size: save.file_size_bytes,
                modified: save.updated_at.as_deref().and_then(|at| at.parse().ok()),
            });
        }
        (!files.is_empty()).then(|| RemoteFolder {
            name: folder.to_owned(),
            files,
        })
    }

    fn id_of(&mut self, folder: &FolderName, name: &str) -> Result<u64, CloudError> {
        let key = (folder.as_str().to_owned(), name.to_owned());
        if !self.ids.contains_key(&key) {
            self.list_folder(folder)?;
        }
        self.ids
            .get(&key)
            .copied()
            .ok_or_else(|| CloudError::NotFound(name.to_owned()))
    }

    /// The games of the library that look like `text`, the most alike first;
    /// all of them, by name, when it is empty. Needs no
    /// [`StorageProvider::connect`] first.
    ///
    /// # Errors
    /// Server unreachable, token refused or without `roms.read`.
    pub fn find_games(&mut self, text: &str) -> Result<RommGames, CloudError> {
        self.agent.get_or_insert_with(|| build_agent(&self.trust));
        let mut found = RommGames::default();
        for search in games::searches(text) {
            let page: games::Page = self.get(
                &format!(
                    "/roms?limit={GAMES_SHOWN}&with_char_index=false&with_filter_values=false\
                     &with_rom_id_index=false&with_provider_metadata=false{}",
                    if search.is_empty() {
                        String::new()
                    } else {
                        let term = utf8_percent_encode(&search, NON_ALPHANUMERIC);
                        format!("&search_term={term}")
                    }
                ),
                "games",
            )?;
            found = page.into_games(text);
            if !found.games.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// The game with this ID; `None` when it is not in the library any more.
    ///
    /// # Errors
    /// As [`RommProvider::find_games`].
    pub fn game(&mut self, id: u64) -> Result<Option<RommGame>, CloudError> {
        self.agent.get_or_insert_with(|| build_agent(&self.trust));
        match self.get::<games::Rom>(&format!("/roms/{id}"), "game") {
            Ok(rom) => Ok(Some(rom.into())),
            Err(CloudError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn delete(&self, ids: &[u64], what: &str) -> Result<(), CloudError> {
        let body = serde_json::json!({ "saves": ids }).to_string();
        let request = self
            .request("POST", "/saves/delete")
            .header("Content-Type", "application/json")
            .header("Content-Length", body.len().to_string());
        self.send(
            request,
            SendBody::from_reader(&mut body.as_bytes()),
            "POST /saves/delete",
            what,
        )
        .map(drop)
    }
}

impl StorageProvider for RommProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Romm
    }

    fn target(&self) -> String {
        redact_url(&self.base)
    }

    fn accepts(&self, folder: &FolderName) -> bool {
        self.links.contains_key(folder.as_str())
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        if self.base.is_empty() {
            return Err(CloudError::NotConfigured(ProviderKind::Romm, "romm_url"));
        }
        self.agent = Some(build_agent(&self.trust));
        self.ids.clear();
        // Any web server answers something: only RomM answers this.
        let heartbeat: Heartbeat = self
            .get("/heartbeat", "RomM")
            .map_err(|error| match error {
                CloudError::NotFound(_) | CloudError::Server { .. } => CloudError::Connect {
                    target: self.target(),
                    detail: format!("no RomM at this address ({error})"),
                },
                other => other,
            })?;
        tracing::info!("Cloud: RomM {} answers", heartbeat.system.version);
        // The first request that needs the token.
        let _: Vec<u64> = self.get("/saves/identifiers", "saves")?;
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        let games: Vec<u64> = self.links.values().copied().collect();
        let saves = self.saves_of(&games)?;
        let folders: Vec<(String, u64)> = self
            .links
            .iter()
            .map(|(folder, game)| (folder.clone(), *game))
            .collect();
        Ok(folders
            .iter()
            .filter_map(|(folder, game)| {
                let of_game: Vec<&Save> = saves.iter().filter(|s| s.rom_id == *game).collect();
                self.folder_of(folder, &of_game)
            })
            .collect())
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        let Ok(game) = self.game_of(folder) else {
            return Ok(None);
        };
        let saves = self.saves_of(&[game])?;
        Ok(self.folder_of(folder.as_str(), &saves.iter().collect::<Vec<_>>()))
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        size: u64,
    ) -> Result<(), CloudError> {
        let game = self.game_of(folder)?;
        let boundary = boundary()?;
        let head = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"saveFile\"; \
             filename=\"{name}\"\r\nContent-Type: application/zip\r\n\r\n"
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        let length = head.len() as u64 + size + tail.len() as u64;
        let mut form = Cursor::new(head)
            .chain(body.take(size))
            .chain(Cursor::new(tail));
        let request = self
            .request(
                "POST",
                &format!("/saves?rom_id={game}&emulator={EMULATOR}&overwrite=true"),
            )
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .header("Content-Length", length.to_string())
            // A file above the limit of the server is refused before it is
            // sent, not after.
            .header("Expect", "100-continue");
        let operation = "POST /saves";
        let response = self
            .send(request, SendBody::from_reader(&mut form), operation, name)
            .map_err(|error| match error {
                // The game was deleted in RomM after it was linked.
                CloudError::NotFound(_) => CloudError::NotLinked(folder.as_str().to_owned()),
                other => other,
            })?;
        let save: Save = self.json(response, operation)?;
        if save.file_name != name || save.file_size_bytes != size {
            // Under another name it would be sent again at every sync.
            let _ = self.delete(&[save.id], name);
            return Err(CloudError::server(
                operation,
                format!(
                    "{} of {} bytes instead of {name} of {size} bytes",
                    save.file_name, save.file_size_bytes
                ),
            ));
        }
        self.ids
            .insert((folder.as_str().to_owned(), name.to_owned()), save.id);
        Ok(())
    }

    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        let id = self.id_of(folder, &file.name)?;
        let mut response = self.send(
            self.request("GET", &format!("/saves/{id}/content")),
            SendBody::none(),
            "GET /saves/content",
            &file.name,
        )?;
        io::copy(&mut response.body_mut().as_reader(), out).map_err(|e| CloudError::Connect {
            target: self.target(),
            detail: e.to_string(),
        })?;
        Ok(())
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        let id = self.id_of(folder, name)?;
        self.delete(&[id], name)?;
        self.ids
            .remove(&(folder.as_str().to_owned(), name.to_owned()));
        Ok(())
    }

    /// Deletes our saves of the game. The game, the saves of other apps and
    /// the link stay.
    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        let game = self.game_of(folder)?;
        let ids: Vec<u64> = self.saves_of(&[game])?.iter().map(|s| s.id).collect();
        if ids.is_empty() {
            return Err(CloudError::NotFound(folder.as_str().to_owned()));
        }
        self.delete(&ids, folder.as_str())?;
        self.ids.retain(|(of, _), _| of != folder.as_str());
        Ok(())
    }

    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        Ok(None)
    }
}

fn build_agent(trust: &Trust) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        // A redirect would carry the token to another address.
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(120)))
        .user_agent("SaveState")
        .tls_config(tls::ureq_config(trust))
        .build()
        .new_agent()
}

/// A form separator that is not in the file.
fn boundary() -> Result<String, CloudError> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| CloudError::server("random numbers", e))?;
    Ok(format!("SaveState-{:032x}", u128::from_be_bytes(random)))
}

/// `422 (the archive can't be read)`: the status, with the explanation
/// `RomM` puts in `detail`.
fn answer(status: StatusCode, response: &mut http::Response<ureq::Body>) -> String {
    let detail = response
        .body_mut()
        .read_to_vec()
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|json| match json.get("detail")? {
            serde_json::Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        });
    match detail {
        Some(detail) => {
            let short: String = detail.chars().take(MAX_DETAIL_CHARS).collect();
            format!("{} ({short})", status.as_u16())
        }
        None => status.as_u16().to_string(),
    }
}

#[cfg(test)]
mod tests;
