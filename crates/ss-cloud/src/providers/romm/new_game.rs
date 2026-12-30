//! A new game in the `RomM` library, for a profile whose game is not there.
//!
//! A game of `RomM` is a file in the folder of a console, so a small text
//! file ([`placeholder_file`]) is put there. The upload does not add the
//! game: a scan of the library does. `RomM` 5.4 lets a token start it, when
//! it has `tasks.run` (administrators only); in every other case the user
//! starts it, and [`RommProvider::new_game`] finds the game either way.

use serde::Deserialize;
use ureq::SendBody;
use ureq::http::{HeaderValue, StatusCode};

use super::games::{Page, RommGame};
use super::{NON_ALPHANUMERIC, RommProvider, answer, build_agent, utf8_percent_encode};
use crate::error::CloudError;

/// Not an extension `RomM` leaves out of its scans.
const EXTENSION: &str = ".dummy";

/// Longest name of a placeholder without its extension. A file name has at
/// most 255 bytes, and `RomM` repeats it in its errors.
const MAX_NAME_CHARS: usize = 120;
const MAX_NAME_BYTES: usize = 200;

/// The console of PC games: many libraries do not have it.
const WINDOWS_SLUG: &str = "win";
const WINDOWS_NAME: &str = "Windows";

/// A console of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RommPlatform {
    /// `None`: Windows, not in the library yet.
    pub id: Option<u64>,
    pub name: String,
    pub windows: bool,
}

/// Who adds the new game to the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RommScan {
    /// The scan was started.
    Started,
    /// Another scan is running and may miss the new file: ask again later.
    Busy,
    /// The user must start it: `RomM` older than 5.4, a token without
    /// `tasks.run`, or a server that cannot scan now.
    ByHand,
}

/// The placeholder is in the library folder; the game is not there yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RommPlaceholder {
    pub platform: u64,
    pub file: String,
    pub scan: RommScan,
}

/// A console as `RomM` lists it (the fields used here).
#[derive(Debug, Deserialize)]
struct Platform {
    id: u64,
    slug: String,
    display_name: String,
}

/// The file for a game called `name`, without the signs a file name cannot
/// have on Windows (the library is often on a network folder); `None` when
/// nothing is left.
pub fn placeholder_file(name: &str) -> Option<String> {
    let clean: String = name
        .replace(':', " - ")
        .chars()
        .map(|c| match c {
            '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let mut stem = String::new();
    // A first dot would hide the file from the scan.
    let whole = words.join(" ");
    for c in whole
        .trim_start_matches(['.', ' ', '-'])
        .chars()
        .take(MAX_NAME_CHARS)
    {
        if stem.len() + c.len_utf8() > MAX_NAME_BYTES {
            break;
        }
        stem.push(c);
    }
    let stem = stem.trim_end_matches(['.', ' ', '-']);
    stem.chars()
        .any(char::is_alphanumeric)
        .then(|| format!("{stem}{EXTENSION}"))
}

/// What the file says to who opens it.
fn placeholder_text(file: &str) -> String {
    let name = file.strip_suffix(EXTENSION).unwrap_or(file);
    format!(
        "This is not a game: SaveState put this file here so that RomM has a place\n\
         for the backups of \"{name}\". Deleting the game from RomM deletes them too.\n"
    )
}

/// `file` as a header: one byte for each character, which is all `RomM` reads
/// there. The second value is false when some did not fit.
fn header_name(file: &str) -> (Vec<u8>, bool) {
    let mut whole = true;
    let bytes = file
        .chars()
        .map(|c| {
            u8::try_from(u32::from(c)).unwrap_or_else(|_| {
                whole = false;
                b'_'
            })
        })
        .collect();
    (bytes, whole)
}

impl RommProvider {
    /// The consoles of the library, by name, and Windows at the end when it
    /// is not one of them. Needs no `connect` first, like the others here.
    ///
    /// # Errors
    /// Server unreachable, token refused or without `platforms.read`.
    pub fn platforms(&mut self) -> Result<Vec<RommPlatform>, CloudError> {
        self.agent.get_or_insert_with(|| build_agent(&self.trust));
        let listed: Vec<Platform> = self.get("/platforms", "platforms")?;
        let mut platforms: Vec<RommPlatform> = listed
            .into_iter()
            .map(|platform| RommPlatform {
                id: Some(platform.id),
                name: platform.display_name,
                windows: platform.slug == WINDOWS_SLUG,
            })
            .collect();
        platforms.sort_by_cached_key(|platform| platform.name.to_lowercase());
        if !platforms.iter().any(|platform| platform.windows) {
            platforms.push(RommPlatform {
                id: None,
                name: WINDOWS_NAME.to_owned(),
                windows: true,
            });
        }
        Ok(platforms)
    }

    /// Puts the placeholder `file` ([`placeholder_file`]) in the folder of
    /// `platform` (`None`: Windows, which is created) and starts the scan.
    /// A placeholder that is already there is used as it is, so this can be
    /// asked again.
    ///
    /// # Errors
    /// Server unreachable, token without `roms.write` (for a new console
    /// also `platforms.write`).
    pub fn create_game(
        &mut self,
        platform: Option<u64>,
        file: &str,
    ) -> Result<RommPlaceholder, CloudError> {
        self.agent.get_or_insert_with(|| build_agent(&self.trust));
        let platform = match platform {
            Some(id) => id,
            None => self.create_windows()?,
        };
        match self.upload_placeholder(platform, file) {
            Err(CloudError::Server { answer, .. }) if answer.contains("already exists") => {
                tracing::info!("RomM: {file} is already in the library folder");
            }
            other => other?,
        }
        Ok(RommPlaceholder {
            platform,
            file: file.to_owned(),
            scan: self.start_scan(platform)?,
        })
    }

    /// The game made from the placeholder `file`; `None` until the scan has
    /// added it.
    ///
    /// # Errors
    /// As [`RommProvider::find_games`].
    pub fn new_game(&mut self, platform: u64, file: &str) -> Result<Option<RommGame>, CloudError> {
        self.agent.get_or_insert_with(|| build_agent(&self.trust));
        let name = file.strip_suffix(EXTENSION).unwrap_or(file);
        let page: Page = self.get(
            &format!(
                "/roms?limit=50&with_char_index=false&with_filter_values=false\
                 &with_rom_id_index=false&with_provider_metadata=false\
                 &platform_ids={platform}&search_term={}",
                utf8_percent_encode(name, NON_ALPHANUMERIC)
            ),
            "games",
        )?;
        Ok(page
            .into_games(name)
            .games
            .into_iter()
            .find(|game| game.file == file))
    }

    fn create_windows(&self) -> Result<u64, CloudError> {
        let operation = "POST /platforms";
        let response = self.post_json(
            "/platforms",
            &serde_json::json!({ "fs_slug": WINDOWS_SLUG }),
            operation,
        )?;
        let platform: Platform = self.json(response, operation)?;
        tracing::info!("RomM: console {:?} created", platform.display_name);
        Ok(platform.id)
    }

    fn post_json(
        &self,
        path: &str,
        body: &serde_json::Value,
        operation: &str,
    ) -> Result<ureq::http::Response<ureq::Body>, CloudError> {
        let body = body.to_string();
        let request = self
            .request("POST", path)
            .header("Content-Type", "application/json")
            .header("Content-Length", body.len().to_string());
        self.send(
            request,
            SendBody::from_reader(&mut body.as_bytes()),
            operation,
            path,
        )
    }

    /// The upload of `RomM` in its three steps: start, one piece, end.
    fn upload_placeholder(&self, platform: u64, file: &str) -> Result<(), CloudError> {
        #[derive(Deserialize)]
        struct Started {
            upload_id: String,
        }
        let operation = "POST /roms/upload/start";
        let (header, whole) = header_name(file);
        if !whole && self.version()?.is_some_and(|version| version < (5, 3)) {
            return Err(CloudError::server(
                operation,
                "that before 5.3 a file name can only have Latin letters",
            ));
        }
        let header =
            HeaderValue::from_bytes(&header).map_err(|e| CloudError::server(operation, e))?;
        let text = placeholder_text(file);
        // The name again: 5.3 and newer read it here, with every letter.
        let body = serde_json::json!({ "filename": file }).to_string();
        let request = self
            .request("POST", "/roms/upload/start")
            .header("x-upload-platform", platform)
            .header("x-upload-filename", header)
            .header("x-upload-total-size", text.len())
            .header("x-upload-total-chunks", 1)
            .header("Content-Type", "application/json")
            .header("Content-Length", body.len());
        let response = self.send(
            request,
            SendBody::from_reader(&mut body.as_bytes()),
            operation,
            file,
        )?;
        let Started { upload_id } = self.json(response, operation)?;
        let path = format!(
            "/roms/upload/{}",
            utf8_percent_encode(&upload_id, NON_ALPHANUMERIC)
        );
        let sent = self.finish_upload(&path, &text, file);
        if sent.is_err() {
            // Otherwise the piece stays on the server for a day.
            let _ = self.post_empty(&format!("{path}/cancel"), "POST /roms/upload/cancel", file);
        }
        sent
    }

    fn finish_upload(&self, path: &str, text: &str, file: &str) -> Result<(), CloudError> {
        let request = self
            .request("PUT", path)
            .header("x-chunk-index", 0)
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", text.len());
        self.send(
            request,
            SendBody::from_reader(&mut text.as_bytes()),
            "PUT /roms/upload",
            file,
        )?;
        self.post_empty(
            &format!("{path}/complete"),
            "POST /roms/upload/complete",
            file,
        )
    }

    fn post_empty(&self, path: &str, operation: &str, what: &str) -> Result<(), CloudError> {
        let request = self.request("POST", path).header("Content-Length", 0);
        self.send(
            request,
            SendBody::from_reader(&mut &b""[..]),
            operation,
            what,
        )
        .map(drop)
    }

    /// A quick scan of one console: it adds the new files and leaves the
    /// games that are there as they are.
    fn start_scan(&self, platform: u64) -> Result<RommScan, CloudError> {
        let body = serde_json::json!({ "platforms": [platform] }).to_string();
        let request = self
            .request("POST", "/tasks/scan")
            .header("Content-Type", "application/json")
            .header("Content-Length", body.len());
        let mut response = self.run(
            request,
            SendBody::from_reader(&mut body.as_bytes()),
            "POST /tasks/scan",
        )?;
        let status = response.status();
        if status.is_success() {
            return Ok(RommScan::Started);
        }
        tracing::info!(
            "RomM: the scan was not started: {}",
            answer(status, &mut response)
        );
        Ok(if status == StatusCode::CONFLICT {
            RommScan::Busy
        } else {
            RommScan::ByHand
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_file_name() {
        let file = |name: &str| placeholder_file(name);
        assert_eq!(file("Sonic Mania").as_deref(), Some("Sonic Mania.dummy"));
        assert_eq!(
            file(" Zelda: The  Minish/Cap? ").as_deref(),
            Some("Zelda - The Minish Cap.dummy")
        );
        assert_eq!(file("...hack//G.U.").as_deref(), Some("hack G.U.dummy"));
        assert_eq!(file("ポケモン").as_deref(), Some("ポケモン.dummy"));
        for nothing in ["", "  ", "???", "..", ":"] {
            assert_eq!(file(nothing), None, "{nothing:?}");
        }
        let long = file(&"ポ".repeat(300)).unwrap();
        assert!(long.len() <= MAX_NAME_BYTES + EXTENSION.len() && long.ends_with(EXTENSION));
    }

    #[test]
    fn a_header_has_one_byte_for_each_letter() {
        assert_eq!(header_name("é"), (vec![0xe9], true));
        assert_eq!(header_name("ポ1"), (b"_1".to_vec(), false));
    }
}
