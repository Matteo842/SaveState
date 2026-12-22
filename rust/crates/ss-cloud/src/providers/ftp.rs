//! FTP and FTPS (explicit TLS, `AUTH TLS`): backups are files in
//! `<base path>/SaveState_Backups/<folder>/` (3.x `ftp_provider.py`). A base
//! path of `/` (the default) means the folder the server opens after login,
//! as in 3.x.
//!
//! Differences from 3.x:
//! - FTPS checks the server certificate unless "Verify SSL" is unticked
//!   (3.x never checked it; files without the new key keep the 3.x way);
//! - an upload goes to `<file>.tmp` and is renamed when complete;
//! - every path is absolute, so a failed step cannot leave the session in
//!   another folder (3.x moved with `cwd ..`);
//! - the password is never written to the log (3.x logged it).

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use jiff::Timestamp;
use ss_model::FolderName;
use suppaftp::RustlsConnector;
use suppaftp::list::{File as ListEntry, ListParser};
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode, RustlsFtpStream, Status};

use super::tls::{self, Trust};
use crate::error::CloudError;
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
use crate::secrets::Secret;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct FtpOptions {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<Secret>,
    pub base_path: String,
    pub use_tls: bool,
    pub passive: bool,
    /// Only used with `use_tls`.
    pub trust: Trust,
}

pub struct FtpProvider {
    options: FtpOptions,
    stream: Option<RustlsFtpStream>,
    /// Absolute path of `SaveState_Backups`.
    root: String,
    /// The server answered `MLSD`; `false` after it refused it.
    mlsd: bool,
}

impl FtpProvider {
    pub fn new(options: FtpOptions) -> Self {
        Self {
            options,
            stream: None,
            root: String::new(),
            mlsd: true,
        }
    }

    fn target_host(&self) -> String {
        format!("{}:{}", self.options.host.trim(), self.options.port)
    }

    fn error(&self, operation: &str, error: FtpError) -> CloudError {
        match error {
            // rustls reports a refused certificate as an I/O error of the
            // first read.
            FtpError::ConnectionError(e) => {
                let detail = e.to_string();
                if tls::is_certificate_error(&detail) {
                    CloudError::Certificate {
                        target: self.target_host(),
                        detail,
                    }
                } else {
                    CloudError::Connect {
                        target: self.target_host(),
                        detail,
                    }
                }
            }
            FtpError::SecureError(detail) => {
                if tls::is_certificate_error(&detail) {
                    CloudError::Certificate {
                        target: self.target_host(),
                        detail,
                    }
                } else {
                    CloudError::Connect {
                        target: self.target_host(),
                        detail,
                    }
                }
            }
            FtpError::UnexpectedResponse(response) => CloudError::server(
                operation,
                format!(
                    "{} {}",
                    response.status.code(),
                    String::from_utf8_lossy(&response.body).trim()
                ),
            ),
            other => CloudError::server(operation, other),
        }
    }

    fn stream(&mut self) -> Result<&mut RustlsFtpStream, CloudError> {
        if self.stream.is_none() {
            self.connect()?;
        }
        self.stream.as_mut().ok_or_else(|| CloudError::Connect {
            target: format!("{}:{}", self.options.host.trim(), self.options.port),
            detail: "not connected".to_owned(),
        })
    }

    fn open(&self) -> Result<RustlsFtpStream, CloudError> {
        let host = self.options.host.trim();
        let address: SocketAddr = (host, self.options.port)
            .to_socket_addrs()
            .map_err(|e| CloudError::Connect {
                target: self.target_host(),
                detail: e.to_string(),
            })?
            .next()
            .ok_or_else(|| CloudError::Connect {
                target: self.target_host(),
                detail: "no address for this host".to_owned(),
            })?;
        let socket = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|e| {
            CloudError::Connect {
                target: self.target_host(),
                detail: e.to_string(),
            }
        })?;
        let _ = socket.set_read_timeout(Some(CONTROL_TIMEOUT));
        let _ = socket.set_write_timeout(Some(CONTROL_TIMEOUT));
        let mut stream =
            RustlsFtpStream::connect_with_stream(socket).map_err(|e| self.error("connect", e))?;
        if self.options.use_tls {
            let config = tls::client_config(&self.options.trust)?;
            stream = stream
                .into_secure(RustlsConnector::from(config), host)
                .map_err(|e| self.error("AUTH TLS", e))?;
        }
        let user = if self.options.username.trim().is_empty() {
            "anonymous"
        } else {
            self.options.username.trim()
        };
        let password = match &self.options.password {
            Some(secret) => secret.expose(),
            // What Python's ftplib sends for an anonymous login.
            None if user == "anonymous" => "anonymous@",
            None => "",
        };
        stream.login(user, password).map_err(|e| match e {
            FtpError::UnexpectedResponse(r) if r.status == Status::NotLoggedIn => {
                CloudError::Auth {
                    target: self.target_host(),
                }
            }
            other => self.error("login", other),
        })?;
        if !self.options.passive {
            stream = stream.active_mode(CONTROL_TIMEOUT);
        } else if address.is_ipv6() {
            stream.set_mode(Mode::ExtendedPassive);
        } else {
            stream.set_mode(Mode::Passive);
            // Use the control connection's address, like Python's ftplib
            // (servers behind NAT announce a private address).
            stream.set_passive_nat_workaround(true);
        }
        stream
            .transfer_type(FileType::Binary)
            .map_err(|e| self.error("TYPE I", e))?;
        Ok(stream)
    }

    fn folder_path(&self, folder: &str) -> String {
        format!("{}/{folder}", self.root)
    }

    fn file_path(&self, folder: &str, name: &str) -> String {
        format!("{}/{folder}/{name}", self.root)
    }

    /// The entries of a folder, `None` when it does not exist.
    fn entries(&mut self, path: &str) -> Result<Option<Vec<ListEntry>>, CloudError> {
        if self.mlsd {
            let result = self.stream()?.mlsd(Some(path));
            match result {
                Ok(lines) => {
                    return Ok(Some(
                        lines
                            .iter()
                            .filter_map(|l| ListParser::parse_mlsd(l).ok())
                            .filter(|e| !matches!(e.name(), "." | ".."))
                            .collect(),
                    ));
                }
                Err(FtpError::UnexpectedResponse(r))
                    if matches!(
                        r.status,
                        Status::NotImplemented
                            | Status::BadCommand
                            | Status::BadArguments
                            | Status::NotImplementedParameter
                    ) =>
                {
                    self.mlsd = false;
                }
                Err(FtpError::UnexpectedResponse(r)) if r.status == Status::FileUnavailable => {
                    return Ok(None);
                }
                Err(e) => return Err(self.error("MLSD", e)),
            }
        }
        let stream = self.stream()?;
        // LIST of a missing folder answers 550 on most servers, an empty
        // list on some: check the folder first.
        if let Err(e) = stream.cwd(path) {
            return match e {
                FtpError::UnexpectedResponse(r) if r.status == Status::FileUnavailable => Ok(None),
                other => Err(self.error("CWD", other)),
            };
        }
        let lines = self
            .stream()?
            .list(None)
            .map_err(|e| self.error("LIST", e))?;
        Ok(Some(
            lines
                .iter()
                .filter_map(|l| {
                    ListParser::parse_posix(l)
                        .or_else(|_| ListParser::parse_dos(l))
                        .ok()
                })
                .filter(|e| !matches!(e.name(), "." | ".."))
                .collect(),
        ))
    }

    fn files(&mut self, folder: &str) -> Result<Option<Vec<RemoteFile>>, CloudError> {
        let path = self.folder_path(folder);
        Ok(self.entries(&path)?.map(|entries| {
            entries
                .iter()
                .filter(|e| e.is_file())
                .map(|e| RemoteFile {
                    name: e.name().to_owned(),
                    size: e.size() as u64,
                    modified: Timestamp::try_from(e.modified()).ok(),
                })
                .collect()
        }))
    }

    /// Creates `path` and its parents, ignoring "already exists".
    fn make_dirs(&mut self, path: &str) -> Result<(), CloudError> {
        let absolute = path.starts_with('/');
        let mut current = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if absolute || !current.is_empty() {
                current.push('/');
            }
            current.push_str(part);
            let _ = self.stream()?.mkdir(&current);
        }
        Ok(())
    }

    fn remove_tree(&mut self, path: &str) -> Result<(), CloudError> {
        let Some(entries) = self.entries(path)? else {
            return Err(CloudError::NotFound(path.to_owned()));
        };
        for entry in entries {
            let child = format!("{path}/{}", entry.name());
            if entry.is_directory() {
                self.remove_tree(&child)?;
            } else {
                self.stream()?
                    .rm(&child)
                    .map_err(|e| self.error("DELE", e))?;
            }
        }
        self.remove_empty_folder(path)
    }

    /// `RMD`, asked again for a moment when the server says the problem is
    /// a passing one (4yz answers, RFC 959): on Windows servers a file just
    /// deleted can still hold its folder for some milliseconds. The folder
    /// may go away in the meantime: then it is done.
    fn remove_empty_folder(&mut self, path: &str) -> Result<(), CloudError> {
        let first = Duration::from_millis(50);
        let mut pause = first;
        loop {
            match self.stream()?.rmdir(path) {
                Err(FtpError::UnexpectedResponse(answer))
                    if passing(answer.status.code()) && pause < Duration::from_secs(1) =>
                {
                    std::thread::sleep(pause);
                    pause *= 2;
                }
                Err(FtpError::UnexpectedResponse(answer))
                    if pause > first
                        && answer.status == Status::FileUnavailable
                        && self.entries(path)?.is_none() =>
                {
                    return Ok(());
                }
                result => return result.map_err(|e| self.error("RMD", e)),
            }
        }
    }

    /// Drops the session after a failed transfer: the next call reconnects.
    fn after_failure<T>(&mut self, result: Result<T, CloudError>) -> Result<T, CloudError> {
        if result.is_err()
            && let Some(mut stream) = self.stream.take()
        {
            let _ = stream.quit();
        }
        result
    }
}

/// An answer that invites to try again. Not 421: the server is closing the
/// connection.
fn passing(code: u32) -> bool {
    (400..500).contains(&code) && code != 421
}

impl StorageProvider for FtpProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Ftp
    }

    fn target(&self) -> String {
        let scheme = if self.options.use_tls { "ftps" } else { "ftp" };
        format!("{scheme}://{}", self.target_host())
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        if self.options.host.trim().is_empty() {
            return Err(CloudError::NotConfigured(ProviderKind::Ftp, "ftp_host"));
        }
        if let Some(mut old) = self.stream.take() {
            let _ = old.quit();
        }
        let mut stream = self.open()?;
        let base = self.options.base_path.trim().to_owned();
        if !base.is_empty() && base != "/" && stream.cwd(&base).is_err() {
            self.stream = Some(stream);
            self.make_dirs(&base)?;
            stream = self.stream.take().ok_or_else(|| CloudError::Connect {
                target: self.target_host(),
                detail: "connection lost".to_owned(),
            })?;
            stream.cwd(&base).map_err(|e| self.error("CWD", e))?;
        }
        let home = stream.pwd().map_err(|e| self.error("PWD", e))?;
        self.root = format!(
            "{}/{}",
            home.trim_end_matches('/'),
            ProviderKind::Ftp.root_folder_name()
        );
        if stream.cwd(&self.root).is_err() {
            stream.mkdir(&self.root).map_err(|e| self.error("MKD", e))?;
        }
        self.stream = Some(stream);
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        let root = self.root.clone();
        let entries = self
            .entries(&root)?
            .ok_or_else(|| CloudError::NotFound(ProviderKind::Ftp.root_folder_name().to_owned()))?;
        let mut folders = Vec::new();
        for entry in entries.iter().filter(|e| e.is_directory()) {
            let name = entry.name().to_owned();
            let files = self.files(&name)?.unwrap_or_default();
            folders.push(RemoteFolder { name, files });
        }
        folders.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(folders)
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        Ok(self.files(folder.as_str())?.map(|files| RemoteFolder {
            name: folder.as_str().to_owned(),
            files,
        }))
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        _size: u64,
    ) -> Result<(), CloudError> {
        let dir = self.folder_path(folder.as_str());
        let _ = self.stream()?.mkdir(&dir);
        let final_path = self.file_path(folder.as_str(), name);
        let temp = format!("{final_path}{}", ss_archive::TEMPORARY_SUFFIX);
        let mut body = body;
        let put = self.stream()?.put_file(&temp, &mut body).map(|_| ());
        let put = put.map_err(|e| self.error("STOR", e));
        if put.is_err() {
            let put = self.after_failure(put);
            if let Ok(stream) = self.stream() {
                let _ = stream.rm(&temp);
            }
            return put;
        }
        let stream = self.stream()?;
        let mut renamed = stream.rename(&temp, &final_path);
        if renamed.is_err() {
            // Some servers do not replace an existing file on rename.
            let _ = stream.rm(&final_path);
            renamed = stream.rename(&temp, &final_path);
        }
        if let Err(e) = renamed {
            let _ = self.stream()?.rm(&temp);
            return Err(self.error("RNTO", e));
        }
        Ok(())
    }

    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        let path = self.file_path(folder.as_str(), &file.name);
        let result = self
            .stream()?
            .retr(&path, |reader| {
                io::copy(reader, out)
                    .map(|_| ())
                    .map_err(FtpError::ConnectionError)
            })
            .map_err(|e| match e {
                FtpError::UnexpectedResponse(r) if r.status == Status::FileUnavailable => {
                    CloudError::NotFound(file.name.clone())
                }
                other => self.error("RETR", other),
            });
        self.after_failure(result)
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        let path = self.file_path(folder.as_str(), name);
        self.stream()?.rm(&path).map_err(|e| match e {
            FtpError::UnexpectedResponse(r) if r.status == Status::FileUnavailable => {
                CloudError::NotFound(name.to_owned())
            }
            other => self.error("DELE", other),
        })
    }

    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        let path = self.folder_path(folder.as_str());
        self.remove_tree(&path).map_err(|e| match e {
            CloudError::NotFound(_) => CloudError::NotFound(folder.as_str().to_owned()),
            other => other,
        })
    }

    /// `AVBL` (not standard; 3.x tried it too): free space only.
    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        let root = self.root.clone();
        let Ok(response) = self
            .stream()?
            .custom_command(format!("AVBL {root}"), &[Status::File])
        else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&response.body);
        Ok(text
            .split_whitespace()
            .filter_map(|t| t.parse::<u64>().ok())
            .next_back()
            .map(|free| Quota {
                free: Some(free),
                ..Quota::default()
            }))
    }
}

#[cfg(test)]
mod tests;
