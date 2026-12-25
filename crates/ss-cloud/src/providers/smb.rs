//! Network folder (SMB/CIFS share, NAS): a folder the system can open.
//!
//! On Windows an `smb://server/share` or `\\server\share` path becomes a UNC
//! path, a mapped drive or local folder is used as it is. On Linux a share
//! is reached through its GVFS mount (`/run/user/<uid>/gvfs/smb-share:...`),
//! mounted with `gio mount` when missing (3.x `smb_provider.py`).
//!
//! The user name and password are used only by `gio mount` on Linux. On
//! Windows the system's own saved credentials open the share, as in 3.x.

use std::io::{Read, Write};
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

use ss_model::FolderName;

use super::folder::FolderStore;
use crate::error::CloudError;
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
use crate::secrets::Secret;

/// Server, share and sub-folder of an SMB path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharePath {
    pub server: String,
    pub share: String,
    /// Without leading or trailing separators, `/`-separated; may be empty.
    pub subpath: String,
}

/// Parses `smb://[user@]server[:port]/share/sub` and `\\server\share\sub`
/// (or `//server/share/sub`). `None` for anything else: a local folder or
/// a mapped drive (3.x `_parse_share_path`).
pub fn parse_share_path(raw: &str) -> Option<SharePath> {
    let path = raw.trim();
    if path.is_empty() {
        return None;
    }
    if path.len() >= 6 && path[..6].eq_ignore_ascii_case("smb://") {
        let rest = &path[6..];
        let (authority, tail) = rest.split_once('/')?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let server = host_port.split(':').next().unwrap_or_default();
        // 3.x: user info has no '/' or '@', the port is digits only.
        if let Some((_, port)) = host_port.split_once(':')
            && (port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        let (share, sub) = tail.split_once('/').unwrap_or((tail, ""));
        if server.is_empty() || share.is_empty() {
            return None;
        }
        return Some(SharePath {
            server: server.to_owned(),
            share: share.to_owned(),
            subpath: sub.trim_matches(['/', '\\']).to_owned(),
        });
    }
    if path.starts_with("\\\\") || path.starts_with("//") {
        let normalized = path.replace('\\', "/");
        let rest = normalized.trim_start_matches('/');
        let mut parts = rest.splitn(3, '/');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        let sub = parts.next().unwrap_or_default();
        if server.is_empty() || share.is_empty() {
            return None;
        }
        return Some(SharePath {
            server: server.to_owned(),
            share: share.to_owned(),
            subpath: sub.trim_matches('/').to_owned(),
        });
    }
    None
}

/// `\\server\share\sub` (3.x `_to_windows_unc`).
pub fn to_windows_unc(share: &SharePath) -> String {
    let mut unc = format!("\\\\{}\\{}", share.server, share.share);
    if !share.subpath.is_empty() {
        unc.push('\\');
        unc.push_str(&share.subpath.replace('/', "\\"));
    }
    unc
}

/// Credentials for `gio mount` (Linux).
pub struct SmbCredentials {
    pub username: String,
    pub password: Option<Secret>,
}

pub struct SmbProvider {
    path: String,
    #[cfg_attr(windows, allow(dead_code))]
    credentials: Option<SmbCredentials>,
    /// Where GVFS mounts live; `None` = `/run/user/<uid>/gvfs`.
    gvfs_root: Option<PathBuf>,
    store: Option<FolderStore>,
}

impl SmbProvider {
    pub fn new(path: &str, credentials: Option<SmbCredentials>) -> Self {
        Self {
            path: path.trim().to_owned(),
            credentials,
            gvfs_root: None,
            store: None,
        }
    }

    /// Looks for GVFS mounts in `root` instead of the user's runtime folder
    /// (tests).
    #[must_use]
    pub fn with_gvfs_root(mut self, root: PathBuf) -> Self {
        self.gvfs_root = Some(root);
        self
    }

    fn store(&self) -> Result<&FolderStore, CloudError> {
        self.store.as_ref().ok_or_else(|| CloudError::Connect {
            target: self.path.clone(),
            detail: "not connected".to_owned(),
        })
    }

    fn not_accessible(&self, shown: &str) -> CloudError {
        CloudError::Connect {
            target: self.path.clone(),
            detail: format!("path not accessible: {shown}"),
        }
    }

    /// The local folder that holds the share (3.x `_resolve_base_path`).
    fn resolve(&self) -> Result<PathBuf, CloudError> {
        let share = parse_share_path(&self.path);
        #[cfg(windows)]
        {
            let candidate = match &share {
                Some(share) => PathBuf::from(to_windows_unc(share)),
                None => PathBuf::from(&self.path),
            };
            if candidate.is_dir() {
                return Ok(candidate);
            }
            Err(self.not_accessible(&candidate.display().to_string()))
        }
        #[cfg(unix)]
        {
            match share {
                None => {
                    let candidate = PathBuf::from(&self.path);
                    if candidate.is_dir() {
                        Ok(candidate)
                    } else {
                        Err(self.not_accessible(&self.path))
                    }
                }
                Some(share) => self.resolve_gvfs(&share),
            }
        }
    }

    #[cfg(unix)]
    fn resolve_gvfs(&self, share: &SharePath) -> Result<PathBuf, CloudError> {
        let root = match &self.gvfs_root {
            Some(root) => root.clone(),
            None => default_gvfs_root().ok_or_else(|| CloudError::Connect {
                target: self.path.clone(),
                detail: "GVFS is only available on Linux".to_owned(),
            })?,
        };
        let inside = |mount: PathBuf| {
            if share.subpath.is_empty() {
                mount
            } else {
                mount.join(&share.subpath)
            }
        };
        if let Some(mount) = find_gvfs_mount(&root, &share.server, &share.share) {
            let candidate = inside(mount);
            if candidate.is_dir() {
                return Ok(candidate);
            }
        }
        self.gio_mount(share)?;
        // GVFS can take a moment to show the new mount (3.x: 10 x 200 ms).
        let mut found = false;
        for _ in 0..10 {
            if let Some(mount) = find_gvfs_mount(&root, &share.server, &share.share) {
                found = true;
                let candidate = inside(mount);
                if candidate.is_dir() {
                    return Ok(candidate);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(CloudError::Connect {
            target: self.path.clone(),
            detail: if found {
                format!("mounted share but subfolder not found: /{}", share.subpath)
            } else {
                "mount reported success but no GVFS mount was found".to_owned()
            },
        })
    }

    /// `gio mount smb://server/share`, answering its three questions (user,
    /// domain, password) on stdin so it never waits for typing.
    #[cfg(unix)]
    fn gio_mount(&self, share: &SharePath) -> Result<(), CloudError> {
        let uri = format!("smb://{}/{}", share.server, share.share);
        let (user, domain, password) = match &self.credentials {
            Some(c) => {
                let (user, domain) = split_domain(&c.username);
                (user, domain, c.password.as_ref().map_or("", Secret::expose))
            }
            None => (String::new(), String::new(), ""),
        };
        let input = format!("{user}\n{domain}\n{password}\n");
        let finished = super::process::run(
            "gio",
            &["mount", &uri],
            Path::new("/"),
            &[],
            Some(input.as_bytes()),
            std::time::Duration::from_secs(30),
        )
        .map_err(|e| CloudError::Connect {
            target: self.path.clone(),
            detail: if e.kind() == std::io::ErrorKind::NotFound {
                "the share is not mounted and the 'gio' command is not available: \
                 install gvfs or mount the share in the file manager first"
                    .to_owned()
            } else {
                format!("cannot run gio: {e}")
            },
        })?;
        if finished.success() {
            return Ok(());
        }
        let Some(_) = finished.status else {
            return Err(CloudError::Connect {
                target: uri,
                detail: "mount operation timed out".to_owned(),
            });
        };
        let mut text = if finished.stderr.trim().is_empty() {
            finished.stdout.trim().to_owned()
        } else {
            finished.stderr.trim().to_owned()
        };
        if text.is_empty() {
            "gio mount failed".clone_into(&mut text);
        }
        gio_result(&uri, &text)
    }
}

/// `DOMAIN\user` or `user@domain` split into user and domain (3.x).
pub fn split_domain(username: &str) -> (String, String) {
    if let Some((domain, user)) = username.split_once('\\') {
        return (user.to_owned(), domain.to_owned());
    }
    if let Some((user, domain)) = username.split_once('@') {
        return (user.to_owned(), domain.to_owned());
    }
    (username.to_owned(), String::new())
}

/// What a failed `gio mount` means: "already mounted" is fine.
#[cfg_attr(not(unix), allow(dead_code))]
fn gio_result(uri: &str, text: &str) -> Result<(), CloudError> {
    let low = text.to_lowercase();
    if low.contains("already mounted") {
        return Ok(());
    }
    if [
        "permission denied",
        "password",
        "authentication",
        "logon failure",
    ]
    .iter()
    .any(|t| low.contains(t))
    {
        return Err(CloudError::Auth {
            target: uri.to_owned(),
        });
    }
    let detail = if ["failed to resolve", "host is down", "no route"]
        .iter()
        .any(|t| low.contains(t))
    {
        "cannot reach the server: check the name and the network".to_owned()
    } else {
        text.to_owned()
    };
    Err(CloudError::Connect {
        target: uri.to_owned(),
        detail,
    })
}

/// `$XDG_RUNTIME_DIR/gvfs`, else `/run/user/<uid>/gvfs` with the uid read
/// from `/proc/self/status`.
#[cfg(unix)]
fn default_gvfs_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join("gvfs"));
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?;
    Some(PathBuf::from(format!("/run/user/{uid}/gvfs")))
}

/// The GVFS mount of `server`/`share`: an entry
/// `smb-share:server=<s>,share=<sh>[,user=..][,domain=..]` matching both
/// exactly, ignoring case (3.x `_find_gvfs_mount`).
pub fn find_gvfs_mount(root: &std::path::Path, server: &str, share: &str) -> Option<PathBuf> {
    let server = server.to_lowercase();
    let share = share.to_lowercase();
    for entry in std::fs::read_dir(root).ok()?.filter_map(Result::ok) {
        let name = entry.file_name();
        let Some(payload) = name.to_str().and_then(|n| n.strip_prefix("smb-share:")) else {
            continue;
        };
        let mut found_server = None;
        let mut found_share = None;
        for part in payload.split(',') {
            if let Some((key, value)) = part.split_once('=') {
                match key.trim().to_lowercase().as_str() {
                    "server" => found_server = Some(value.trim().to_lowercase()),
                    "share" => found_share = Some(value.trim().to_lowercase()),
                    _ => {}
                }
            }
        }
        if found_server.as_deref() == Some(server.as_str())
            && found_share.as_deref() == Some(share.as_str())
            && entry.path().is_dir()
        {
            return Some(entry.path());
        }
    }
    None
}

impl StorageProvider for SmbProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Smb
    }

    fn target(&self) -> String {
        self.path.clone()
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        if self.path.is_empty() {
            return Err(CloudError::NotConfigured(ProviderKind::Smb, "smb_path"));
        }
        self.store = None;
        let base = self.resolve()?;
        let store = FolderStore {
            root: base.join(ProviderKind::Smb.root_folder_name()),
            skip_hidden: false,
        };
        store.ensure_root()?;
        self.store = Some(store);
        Ok(())
    }

    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError> {
        self.store()?.list()
    }

    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError> {
        self.store()?.list_folder(folder)
    }

    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        _size: u64,
    ) -> Result<(), CloudError> {
        self.store()?.upload(folder, name, body).map(|_| ())
    }

    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError> {
        self.store()?.download(folder, file, out)
    }

    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError> {
        self.store()?.delete_file(folder, name)
    }

    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError> {
        self.store()?.delete_folder(folder)
    }

    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        let store = self.store()?;
        let stats = fs4::statvfs(&store.root).ok();
        Ok(Some(Quota {
            total: stats.as_ref().map(fs4::FsStats::total_space),
            used: stats
                .as_ref()
                .map(|s| s.total_space().saturating_sub(s.free_space())),
            free: stats.as_ref().map(fs4::FsStats::available_space),
            app_usage: Some(store.usage()),
        }))
    }
}

#[cfg(test)]
mod tests;
