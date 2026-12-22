//! Git repository: backups are files in `<repo>/SaveState_Backups/<folder>`,
//! committed and optionally pushed with the system `git` program (3.x
//! `git_provider.py`).
//!
//! Differences from 3.x, each fixing a bug:
//! - a failed pull stops the operation; only "the branch is not on the
//!   remote yet" is fine (3.x treated almost every error as fine);
//! - a failed commit or push is reported (3.x ignored both);
//! - `origin` is added when the remote URL is set after the repository was
//!   created, and updated when it changes (3.x only added it at `git init`);
//! - one commit per batch of changes, made by [`StorageProvider::finish`];
//! - git never waits for a typed password (`GIT_TERMINAL_PROMPT=0`) and a
//!   missing `user.name`/`user.email` does not stop the commit.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ss_model::FolderName;

use super::folder::FolderStore;
use super::process;
use crate::error::CloudError;
use crate::kind::ProviderKind;
use crate::provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};

/// Local commands (3.x: 120 s for every command).
const LOCAL_LIMIT: Duration = Duration::from_secs(120);
/// Pull and push move backups over the network: give them longer.
const NETWORK_LIMIT: Duration = Duration::from_secs(600);
/// What 3.x writes into `SaveState_Backups/.gitignore`.
pub const GITIGNORE_TEXT: &str = "# SaveState backup folder\n";

#[derive(Debug, Clone)]
pub struct GitOptions {
    pub repo_path: PathBuf,
    /// Empty = no remote: commits stay local.
    pub remote_url: String,
    pub branch: String,
    pub auto_push: bool,
    pub auto_pull: bool,
}

pub struct GitProvider {
    options: GitOptions,
    store: Option<FolderStore>,
}

impl GitProvider {
    pub fn new(mut options: GitOptions) -> Self {
        if options.branch.trim().is_empty() {
            "main".clone_into(&mut options.branch);
        }
        Self {
            options,
            store: None,
        }
    }

    fn repo(&self) -> &Path {
        &self.options.repo_path
    }

    fn has_remote(&self) -> bool {
        !self.options.remote_url.trim().is_empty()
    }

    fn store(&self) -> Result<&FolderStore, CloudError> {
        self.store.as_ref().ok_or_else(|| CloudError::Connect {
            target: self.target(),
            detail: "not connected".to_owned(),
        })
    }

    fn git(&self, args: &[&str], limit: Duration) -> Result<process::Finished, CloudError> {
        process::run(
            "git",
            args,
            self.repo(),
            &[("GIT_TERMINAL_PROMPT", "0")],
            None,
            limit,
        )
        .map_err(|e| CloudError::Git {
            command: args.first().copied().unwrap_or_default().to_owned(),
            detail: if e.kind() == std::io::ErrorKind::NotFound {
                "Git is not installed or not in PATH".to_owned()
            } else {
                e.to_string()
            },
        })
    }

    /// Runs `git args` and fails unless it succeeds.
    fn git_ok(&self, args: &[&str], limit: Duration) -> Result<String, CloudError> {
        let finished = self.git(args, limit)?;
        if finished.success() {
            return Ok(finished.output());
        }
        Err(CloudError::Git {
            command: args.join(" "),
            detail: if finished.status.is_none() {
                "timed out".to_owned()
            } else {
                finished.output()
            },
        })
    }

    /// `origin` as configured: added when missing, updated when changed.
    fn ensure_origin(&self) -> Result<(), CloudError> {
        if !self.has_remote() {
            return Ok(());
        }
        let url = self.options.remote_url.trim();
        let current = self.git(&["remote", "get-url", "origin"], LOCAL_LIMIT)?;
        if !current.success() {
            self.git_ok(&["remote", "add", "origin", url], LOCAL_LIMIT)?;
        } else if current.stdout.trim() != url {
            self.git_ok(&["remote", "set-url", "origin", url], LOCAL_LIMIT)?;
        }
        Ok(())
    }

    /// `git pull origin <branch> --rebase` when pulling is on. A branch
    /// the remote does not have yet is fine (first push).
    fn pull(&self) -> Result<(), CloudError> {
        if !self.options.auto_pull || !self.has_remote() {
            return Ok(());
        }
        let branch = self.options.branch.as_str();
        let finished = self.git(&["pull", "origin", branch, "--rebase"], NETWORK_LIMIT)?;
        if finished.success() || is_missing_remote_branch(&finished.output()) {
            return Ok(());
        }
        Err(CloudError::Git {
            command: "pull".to_owned(),
            detail: if finished.status.is_none() {
                "timed out".to_owned()
            } else {
                finished.output()
            },
        })
    }

    /// `-c user.name=... -c user.email=...` when the repository has no
    /// identity, so the commit does not fail on a fresh system.
    fn identity_args(&self) -> Result<Vec<&'static str>, CloudError> {
        let mut args = Vec::new();
        if !self.git(&["config", "user.name"], LOCAL_LIMIT)?.success() {
            args.extend(["-c", "user.name=SaveState"]);
        }
        if !self.git(&["config", "user.email"], LOCAL_LIMIT)?.success() {
            args.extend(["-c", "user.email=savestate@localhost"]);
        }
        Ok(args)
    }
}

/// True when a pull failed only because the remote has no such branch yet
/// (3.x meant this, but its condition was inverted).
pub(crate) fn is_missing_remote_branch(output: &str) -> bool {
    let low = output.to_lowercase();
    low.contains("couldn't find remote ref") || low.contains("no such ref")
}

impl StorageProvider for GitProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Git
    }

    fn target(&self) -> String {
        if self.has_remote() {
            format!(
                "{} ({})",
                self.repo().display(),
                crate::error::redact_url(self.options.remote_url.trim())
            )
        } else {
            self.repo().display().to_string()
        }
    }

    fn connect(&mut self) -> Result<(), CloudError> {
        if self.repo().as_os_str().is_empty() {
            return Err(CloudError::NotConfigured(
                ProviderKind::Git,
                "git_repo_path",
            ));
        }
        self.store = None;
        let repo = self.repo().to_path_buf();
        fs::create_dir_all(&repo).map_err(|e| CloudError::io(&repo, e))?;
        // The repository folder exists now, so git can run inside it.
        self.git_ok(&["--version"], LOCAL_LIMIT)?;
        // Before `init`: a repository made with a wrong name would pass this
        // point the second time, and fail only at the first push.
        self.git_ok(
            &["check-ref-format", "--branch", &self.options.branch],
            LOCAL_LIMIT,
        )?;
        if !repo.join(".git").exists() {
            self.git_ok(&["init"], LOCAL_LIMIT)?;
            // Works on an empty repository with every git version (3.x:
            // `checkout -b`).
            let head = format!("refs/heads/{}", self.options.branch);
            self.git_ok(&["symbolic-ref", "HEAD", &head], LOCAL_LIMIT)?;
        }
        self.ensure_origin()?;
        // Pull before creating anything, so a new `.gitignore` never
        // collides with the one on the remote.
        self.pull()?;
        let store = FolderStore {
            root: repo.join(ProviderKind::Git.root_folder_name()),
            skip_hidden: true,
        };
        store.ensure_root()?;
        let gitignore = store.root.join(".gitignore");
        if !gitignore.exists() {
            fs::write(&gitignore, GITIGNORE_TEXT).map_err(|e| CloudError::io(&gitignore, e))?;
        }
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

    /// Git has no quota: only the space the backups take (3.x).
    fn quota(&mut self) -> Result<Option<Quota>, CloudError> {
        Ok(Some(Quota {
            app_usage: Some(self.store()?.usage()),
            ..Quota::default()
        }))
    }

    /// Commits every change under the root folder in one commit (also
    /// changes an earlier, interrupted run left behind), then pushes when
    /// pushing is on and the remote is behind.
    fn finish(&mut self, message: &str) -> Result<(), CloudError> {
        self.store()?;
        let root = ProviderKind::Git.root_folder_name();
        self.git_ok(&["add", "-A", "--", root], LOCAL_LIMIT)?;
        let staged = self.git(&["diff", "--cached", "--quiet", "--", root], LOCAL_LIMIT)?;
        if !staged.success() {
            let mut args = self.identity_args()?;
            args.extend(["commit", "-m", message, "--", root]);
            self.git_ok(&args, LOCAL_LIMIT)?;
        }
        if self.options.auto_push && self.has_remote() && self.remote_is_behind()? {
            let branch = self.options.branch.clone();
            self.git_ok(&["push", "origin", &branch], NETWORK_LIMIT)?;
        }
        Ok(())
    }
}

impl GitProvider {
    /// True when the branch has commits `origin` does not have, as far as
    /// the last pull or push knows.
    fn remote_is_behind(&self) -> Result<bool, CloudError> {
        if !self
            .git(&["rev-parse", "--verify", "-q", "HEAD"], LOCAL_LIMIT)?
            .success()
        {
            return Ok(false);
        }
        let range = format!("origin/{}..HEAD", self.options.branch);
        let ahead = self.git(&["rev-list", "--count", &range], LOCAL_LIMIT)?;
        // No `origin/<branch>` yet: the branch was never pushed.
        Ok(!ahead.success() || ahead.stdout.trim() != "0")
    }
}

#[cfg(test)]
mod tests;
