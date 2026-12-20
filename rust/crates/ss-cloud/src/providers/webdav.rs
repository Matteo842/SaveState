//! `WebDAV` (Nextcloud, ownCloud, NAS, any RFC 4918 server): backups are
//! files in `<url>/SaveState_Backups/<folder>/` (3.x `webdav_provider.py`).
//!
//! Differences from 3.x:
//! - an upload goes to `<file>.tmp` and is renamed with `MOVE` when complete;
//! - names in the server's answers are read from the `href` the way the
//!   server wrote them (percent-decoded path segment), and the answer about
//!   the folder itself is told apart by its path, not by a name suffix
//!   (3.x skipped any entry whose href ended with the folder's name);
//! - the authentication scheme follows the server's challenge: Digest
//!   (MD5, MD5-sess, SHA-256) when the server asks for it, Basic otherwise.
//!   "Use Digest" only stops the password from being sent as Basic before
//!   the server has asked.

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use ss_model::FolderName;
use ureq::http::{self, Method, StatusCode};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, SendBody};

use super::digest::{Challenge, DigestState, basic_header};
use super::tls::{self, Trust};
use crate::error::{CloudError, redact_url};
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
use crate::secrets::Secret;

/// Python's `urllib.parse.quote` keeps letters, digits and `_.-~`.
const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'_')
    .remove(b'.')
    .remove(b'-')
    .remove(b'~');

const LIST_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/><D:getcontentlength/><D:getlastmodified/></D:prop></D:propfind>"#;

const QUOTA_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:"><D:prop><D:quota-available-bytes/><D:quota-used-bytes/></D:prop></D:propfind>"#;

#[derive(Debug, Clone)]
pub struct WebDavOptions {
    pub url: String,
    pub username: String,
    pub password: Option<Secret>,
    pub use_digest: bool,
    pub trust: Trust,
}

pub struct WebDavProvider {
    /// The configured URL without trailing `/`.
    base: String,
    username: String,
    password: Option<Secret>,
    use_digest: bool,
    trust: Trust,
    agent: Option<Agent>,
    digest: Option<DigestState>,
    /// Basic was asked for by the server (or allowed up front).
    basic: bool,
}

enum Body<'a> {
    Empty,
    Bytes(&'a [u8]),
    Stream(&'a mut dyn Read, u64),
}

impl Body<'_> {
    fn replayable(&self) -> bool {
        !matches!(self, Body::Stream(..))
    }
}

impl WebDavProvider {
    pub fn new(options: WebDavOptions) -> Self {
        Self {
            base: options.url.trim().trim_end_matches('/').to_owned(),
            basic: !options.use_digest,
            username: options.username,
            password: options.password,
            use_digest: options.use_digest,
            trust: options.trust,
            agent: None,
            digest: None,
        }
    }

    fn has_credentials(&self) -> bool {
        !self.username.is_empty() && self.password.is_some()
    }

    fn root_url(&self) -> String {
        format!("{}/{}/", self.base, ProviderKind::WebDav.root_folder_name())
    }

    fn folder_url(&self, folder: &str) -> String {
        format!(
            "{}{}/",
            self.root_url(),
            utf8_percent_encode(folder, PATH_SEGMENT)
        )
    }

    fn file_url(&self, folder: &str, name: &str) -> String {
        format!(
            "{}{}/{}",
            self.root_url(),
            utf8_percent_encode(folder, PATH_SEGMENT),
            utf8_percent_encode(name, PATH_SEGMENT)
        )
    }

    fn agent(&self) -> Result<Agent, CloudError> {
        self.agent.clone().ok_or_else(|| CloudError::Connect {
            target: self.target(),
            detail: "not connected".to_owned(),
        })
    }

    fn build_agent(&self) -> Agent {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(tls::crypto());
        let tls = match &self.trust {
            Trust::System => tls.root_certs(RootCerts::PlatformVerifier),
            Trust::SystemPlus(roots) => tls.root_certs(RootCerts::Specific(Arc::new(
                roots
                    .iter()
                    .map(|r| ureq::tls::Certificate::from_der(r.as_ref()).to_owned())
                    .collect(),
            ))),
            Trust::Nothing => tls.disable_verification(true),
        };
        Agent::config_builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(120)))
            .user_agent("SaveState")
            .tls_config(tls.build())
            .build()
            .new_agent()
    }

    fn authorization(&mut self, method: &str, url: &str) -> Option<String> {
        if !self.has_credentials() {
            return None;
        }
        let password = self.password.as_ref()?.expose();
        if let Some(digest) = &mut self.digest {
            let uri = request_target(url);
            return Some(digest.header(&self.username, password, method, &uri));
        }
        self.basic.then(|| basic_header(&self.username, password))
    }

    /// Sends one request. A `401` with a challenge we can answer is
    /// retried once when the body can be sent again.
    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(&str, String)],
        mut body: Body<'_>,
    ) -> Result<http::Response<ureq::Body>, CloudError> {
        let agent = self.agent()?;
        for attempt in 0..2 {
            let mut request = http::Request::builder()
                .method(
                    Method::from_bytes(method.as_bytes())
                        .map_err(|e| CloudError::server(method, e))?,
                )
                .uri(url);
            for (name, value) in headers {
                request = request.header(*name, value);
            }
            if let Some(auth) = self.authorization(method, url) {
                request = request.header("Authorization", auth);
            }
            let replayable = body.replayable();
            let result = match &mut body {
                Body::Empty => agent.run(
                    request
                        .body(SendBody::none())
                        .map_err(|e| CloudError::server(method, e))?,
                ),
                Body::Bytes(bytes) => agent.run(
                    request
                        .header("Content-Type", "application/xml; charset=utf-8")
                        .header("Content-Length", bytes.len().to_string())
                        .body(*bytes)
                        .map_err(|e| CloudError::server(method, e))?,
                ),
                Body::Stream(reader, size) => agent.run(
                    request
                        .header("Content-Type", "application/octet-stream")
                        .header("Content-Length", size.to_string())
                        .body(SendBody::from_reader(&mut **reader))
                        .map_err(|e| CloudError::server(method, e))?,
                ),
            };
            let response = result.map_err(|e| self.transport_error(&e))?;
            if response.status() != StatusCode::UNAUTHORIZED {
                return Ok(response);
            }
            if attempt == 0
                && replayable
                && self.has_credentials()
                && self.accept_challenge(&response)
            {
                continue;
            }
            return Err(CloudError::Auth {
                target: self.target(),
            });
        }
        Err(CloudError::Auth {
            target: self.target(),
        })
    }

    /// Reads the `WWW-Authenticate` challenges; true when the next attempt
    /// will answer differently.
    fn accept_challenge(&mut self, response: &http::Response<ureq::Body>) -> bool {
        let values: Vec<&str> = response
            .headers()
            .get_all("www-authenticate")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        let challenges = Challenge::parse_all(&values);
        if let Some(digest) = challenges.iter().find_map(DigestState::from_challenge) {
            let renewed = self
                .digest
                .as_ref()
                .is_none_or(|old| digest.is_stale() || old.nonce() != digest.nonce());
            self.digest = Some(digest);
            return renewed;
        }
        if !self.basic
            && challenges
                .iter()
                .any(|c| c.scheme.eq_ignore_ascii_case("basic"))
        {
            self.basic = true;
            self.digest = None;
            return true;
        }
        false
    }

    fn transport_error(&self, error: &ureq::Error) -> CloudError {
        let detail = error.to_string();
        let tls = matches!(error, ureq::Error::Tls(_) | ureq::Error::Rustls(_))
            || tls::is_certificate_error(&detail);
        if tls {
            CloudError::Certificate {
                target: self.target(),
                detail,
            }
        } else {
            CloudError::Connect {
                target: self.target(),
                detail,
            }
        }
    }

    fn propfind(
        &mut self,
        url: &str,
        depth: &str,
        body: &str,
    ) -> Result<Option<Vec<DavEntry>>, CloudError> {
        let mut response = self.send(
            "PROPFIND",
            url,
            &[("Depth", depth.to_owned())],
            Body::Bytes(body.as_bytes()),
        )?;
        match response.status().as_u16() {
            404 => Ok(None),
            207 => {
                let xml = response
                    .body_mut()
                    .read_to_vec()
                    .map_err(|e| self.transport_error(&e))?;
                parse_multistatus(&xml)
                    .map(Some)
                    .map_err(|e| CloudError::server("PROPFIND", format!("unreadable answer ({e})")))
            }
            status => Err(CloudError::server(
                format!("PROPFIND {}", redact_url(url)),
                status,
            )),
        }
    }

    /// The children of a collection (not the collection itself).
    fn children(&mut self, url: &str) -> Result<Option<Vec<DavEntry>>, CloudError> {
        let Some(entries) = self.propfind(url, "1", LIST_BODY)? else {
            return Ok(None);
        };
        let own = decoded_path(url);
        Ok(Some(
            entries
                .into_iter()
                .filter(|entry| decoded_path(&entry.href) != own)
                .collect(),
        ))
    }

    fn files_of(&mut self, folder: &str) -> Result<Option<Vec<RemoteFile>>, CloudError> {
        let url = self.folder_url(folder);
        Ok(self.children(&url)?.map(|entries| {
            entries
                .into_iter()
                .filter(|entry| !entry.collection)
                .filter_map(|entry| {
                    Some(RemoteFile {
                        name: last_segment(&entry.href)?,
                        size: entry.size.unwrap_or(0),
                        modified: entry.modified,
                    })
                })
                .collect()
        }))
    }

    /// Creates a collection unless it exists (3.x: `PROPFIND`, then
    /// `MKCOL` on 404). Servers answer `MKCOL` on an existing collection
    /// with 405, 409 or even 500, so the answer alone is not trusted.
    fn ensure_collection(&mut self, url: &str) -> Result<(), CloudError> {
        if self.propfind(url, "0", LIST_BODY)?.is_some() {
            return Ok(());
        }
        let response = self.send("MKCOL", url, &[], Body::Empty)?;
        match response.status().as_u16() {
            201 | 405 => Ok(()),
            status => {
                drop(response);
                if self.propfind(url, "0", LIST_BODY)?.is_some() {
                    Ok(())
                } else {
                    Err(CloudError::server(
                        format!("MKCOL {}", redact_url(url)),
                        status,
                    ))
                }
            }
        }
    }

    fn delete_url(&mut self, url: &str, what: &str) -> Result<(), CloudError> {
        let response = self.send("DELETE", url, &[], Body::Empty)?;
        match response.status().as_u16() {
            200 | 202 | 204 => Ok(()),
            404 => Err(CloudError::NotFound(what.to_owned())),
            status => Err(CloudError::server(
                format!("DELETE {}", redact_url(url)),
                status,
            )),
        }
    }
}

impl StorageProvider for WebDavProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::WebDav
    }

    fn target(&self) -> String {
        redact_url(&self.base)
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        if self.base.is_empty() {
            return Err(CloudError::NotConfigured(
                ProviderKind::WebDav,
                "webdav_url",
            ));
        }
        self.agent = Some(self.build_agent());
        self.digest = None;
        self.basic = !self.use_digest;
        let base = format!("{}/", self.base);
        let response = self.send(
            "PROPFIND",
            &base,
            &[("Depth", "0".to_owned())],
            Body::Bytes(LIST_BODY.as_bytes()),
        )?;
        let status = response.status().as_u16();
        if !matches!(status, 200 | 207) {
            return Err(CloudError::server(
                format!("PROPFIND {}", self.target()),
                status,
            ));
        }
        let root = self.root_url();
        self.ensure_collection(&root)?;
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        let root = self.root_url();
        let entries = self.children(&root)?.ok_or_else(|| {
            CloudError::NotFound(ProviderKind::WebDav.root_folder_name().to_owned())
        })?;
        let mut folders = Vec::new();
        for entry in entries.into_iter().filter(|e| e.collection) {
            let Some(name) = last_segment(&entry.href) else {
                continue;
            };
            let files = self.files_of(&name)?.unwrap_or_default();
            folders.push(RemoteFolder { name, files });
        }
        folders.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(folders)
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        Ok(self.files_of(folder.as_str())?.map(|files| RemoteFolder {
            name: folder.as_str().to_owned(),
            files,
        }))
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        size: u64,
    ) -> Result<(), CloudError> {
        // Also renews an expired Digest nonce before the body, which cannot
        // be sent twice.
        self.ensure_collection(&self.folder_url(folder.as_str()))?;
        let temp_name = format!("{name}{}", ss_archive::TEMPORARY_SUFFIX);
        let temp = self.file_url(folder.as_str(), &temp_name);
        let response = self.send("PUT", &temp, &[], Body::Stream(body, size));
        let status = match response {
            Ok(response) => response.status().as_u16(),
            Err(error) => {
                let _ = self.delete_url(&temp, &temp_name);
                return Err(error);
            }
        };
        if !matches!(status, 200 | 201 | 204) {
            let _ = self.delete_url(&temp, &temp_name);
            return Err(CloudError::server(format!("PUT {name}"), status));
        }
        let destination = self.file_url(folder.as_str(), name);
        let moved = self.send(
            "MOVE",
            &temp,
            &[("Destination", destination), ("Overwrite", "T".to_owned())],
            Body::Empty,
        );
        match moved.map(|r| r.status().as_u16()) {
            Ok(201 | 204) => Ok(()),
            Ok(status) => {
                let _ = self.delete_url(&temp, &temp_name);
                Err(CloudError::server(format!("MOVE {name}"), status))
            }
            Err(error) => {
                let _ = self.delete_url(&temp, &temp_name);
                Err(error)
            }
        }
    }

    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        let url = self.file_url(folder.as_str(), &file.name);
        let mut response = self.send("GET", &url, &[], Body::Empty)?;
        match response.status().as_u16() {
            200 => {}
            404 => return Err(CloudError::NotFound(file.name.clone())),
            status => return Err(CloudError::server(format!("GET {}", file.name), status)),
        }
        let mut reader = response.body_mut().as_reader();
        io::copy(&mut reader, out).map_err(|e| CloudError::Connect {
            target: self.target(),
            detail: e.to_string(),
        })?;
        Ok(())
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        let url = self.file_url(folder.as_str(), name);
        self.delete_url(&url, name)
    }

    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        let url = self.folder_url(folder.as_str());
        self.delete_url(&url, folder.as_str())
    }

    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        let base = format!("{}/", self.base);
        let Some(entries) = self.propfind(&base, "0", QUOTA_BODY)? else {
            return Ok(None);
        };
        let Some(entry) = entries.into_iter().next() else {
            return Ok(None);
        };
        Ok(match (entry.quota_available, entry.quota_used) {
            (Some(free), Some(used)) => Some(Quota {
                total: Some(free.saturating_add(used)),
                used: Some(used),
                free: Some(free),
                app_usage: None,
            }),
            _ => None,
        })
    }
}

/// One `<response>` of a `207 Multi-Status` answer.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DavEntry {
    pub href: String,
    pub collection: bool,
    pub size: Option<u64>,
    pub modified: Option<Timestamp>,
    pub quota_available: Option<u64>,
    pub quota_used: Option<u64>,
}

/// Reads a multistatus answer. Properties count only from a `propstat`
/// whose status is 200 (a `404` propstat lists the properties the server
/// does not have).
pub(crate) fn parse_multistatus(xml: &[u8]) -> Result<Vec<DavEntry>, String> {
    use quick_xml::events::Event;
    use quick_xml::name::{Namespace, ResolveResult};

    #[derive(Default)]
    struct Props {
        collection: bool,
        size: Option<u64>,
        modified: Option<Timestamp>,
        quota_available: Option<u64>,
        quota_used: Option<u64>,
    }

    let mut reader = quick_xml::NsReader::from_reader(xml);
    let mut buf = Vec::new();
    // Local names of the open DAV: elements (`None` for other namespaces).
    let mut stack: Vec<Option<String>> = Vec::new();
    let mut entries = Vec::new();
    let mut entry: Option<DavEntry> = None;
    let mut props = Props::default();
    let mut status = String::new();
    let mut text = String::new();

    loop {
        let (ns, event) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|e| e.to_string())?;
        let dav = matches!(ns, ResolveResult::Bound(Namespace("DAV:")));
        match event {
            Event::Start(e) => {
                let name = e.local_name().as_ref().to_owned();
                text.clear();
                match (dav, name.as_str()) {
                    (true, "response") => entry = Some(DavEntry::default()),
                    (true, "propstat") => {
                        props = Props::default();
                        status.clear();
                    }
                    (true, "collection") => props.collection = true,
                    _ => {}
                }
                stack.push(dav.then_some(name));
            }
            Event::Empty(e) => {
                if dav && e.local_name().as_ref() == "collection" {
                    props.collection = true;
                }
            }
            Event::Text(e) => text.push_str(&e.xml10_content()),
            Event::CData(e) => text.push_str(e.as_ref()),
            Event::GeneralRef(e) => text.extend(resolve_reference(&e)),
            Event::End(_) => {
                let closed = stack.pop().flatten();
                let value = text.trim().to_owned();
                text.clear();
                match closed.as_deref() {
                    Some("href") => {
                        // Only the response's own href, not one inside a
                        // property.
                        if let Some(entry) = entry.as_mut()
                            && stack.iter().flatten().last().map(String::as_str) == Some("response")
                        {
                            entry.href = value;
                        }
                    }
                    Some("status") => status = value,
                    Some("getcontentlength") => props.size = value.parse().ok(),
                    Some("getlastmodified") => props.modified = parse_http_date(&value),
                    Some("quota-available-bytes") => props.quota_available = value.parse().ok(),
                    Some("quota-used-bytes") => props.quota_used = value.parse().ok(),
                    Some("propstat") => {
                        let ok = status
                            .split_whitespace()
                            .nth(1)
                            .is_none_or(|code| code == "200");
                        if ok && let Some(entry) = entry.as_mut() {
                            let found = std::mem::take(&mut props);
                            entry.collection |= found.collection;
                            entry.size = entry.size.or(found.size);
                            entry.modified = entry.modified.or(found.modified);
                            entry.quota_available = entry.quota_available.or(found.quota_available);
                            entry.quota_used = entry.quota_used.or(found.quota_used);
                        }
                    }
                    Some("response") => {
                        if let Some(done) = entry.take()
                            && !done.href.is_empty()
                        {
                            entries.push(done);
                        }
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(entries)
}

/// `&amp;` and the other predefined entities, `&#38;` and `&#x26;`.
fn resolve_reference(reference: &quick_xml::events::BytesRef<'_>) -> Option<char> {
    match reference.xml10_content().as_ref() {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => reference.resolve_char_ref().ok().flatten(),
    }
}

/// `Sun, 06 Nov 1994 08:49:37 GMT` (RFC 9110 date).
fn parse_http_date(text: &str) -> Option<Timestamp> {
    jiff::fmt::rfc2822::parse(text).ok().map(|z| z.timestamp())
}

/// The path of an href or URL, percent-decoded, without trailing `/`.
fn decoded_path(href: &str) -> String {
    let path = match href.find("://") {
        Some(at) => {
            let rest = &href[at + 3..];
            rest.find('/').map_or("/", |slash| &rest[slash..])
        }
        None => href,
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    percent_decode_str(path)
        .decode_utf8_lossy()
        .trim_end_matches('/')
        .to_owned()
}

/// The last path segment of an href, percent-decoded (`None` when empty or
/// not UTF-8).
fn last_segment(href: &str) -> Option<String> {
    let path = href.split(['?', '#']).next().unwrap_or_default();
    let segment = path.trim_end_matches('/').rsplit('/').next()?;
    let name = percent_decode_str(segment).decode_utf8().ok()?.into_owned();
    (!name.is_empty()).then_some(name)
}

/// Path and query of a URL: the `uri` a Digest answer signs.
fn request_target(url: &str) -> String {
    url.parse::<http::Uri>()
        .ok()
        .and_then(|uri| uri.path_and_query().map(|pq| pq.as_str().to_owned()))
        .unwrap_or_else(|| "/".to_owned())
}

#[cfg(test)]
mod tests;
