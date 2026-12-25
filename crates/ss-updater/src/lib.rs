//! `ss-updater`: SaveState updates itself from its GitHub releases.
//!
//! 1. [`Updater::check`]: the newest **stable** release
//!    (`/repos/Matteo842/SaveState/releases/latest`) and whether it is
//!    newer ([`version`]: the 3.x tag order, plus pre-releases). Only when
//!    the user asked or allowed it: the caller decides (setting
//!    `check_updates_on_startup`, or an explicit command).
//! 2. [`install::detect`]: may this program replace itself (portable zip
//!    on Windows, `AppImage` on Linux) or does a package manager own it
//!    (Flatpak, Snap, `WinGet`)?
//! 3. [`Updater::prepare`]: downloads the file for this system and its
//!    `.minisig`, checks the signature against the key built into the
//!    program (and Authenticode on Windows), writes the new program next
//!    to the old one. Nothing is replaced yet; any failure leaves the old
//!    version as it was.
//! 4. [`Updater::install`]: swaps the two files (undone on failure) and,
//!    if asked, starts the new program and waits until it confirms
//!    ([`confirm_started`]); otherwise the old one is put back.
//! 5. [`cleanup_after_update`]: the new program removes the old file.
//!
//! The 3.x updater (`managers/update_manager.py`) checked no signature or
//! hash (analysis 01, Sicurezza 3); see the crate README for every
//! difference.

// The test feature must never reach a shipped program: it accepts a
// public key and a server address from the environment.
#[cfg(all(feature = "local-test-server", not(debug_assertions)))]
compile_error!("ss-updater: the feature local-test-server is for test builds only");

pub mod apply;
#[cfg(windows)]
mod authenticode;
mod error;
mod http;
pub mod install;
pub mod release;
#[cfg(feature = "local-test-server")]
pub mod testing;
mod updater;
pub mod verify;
pub mod version;

pub use apply::{
    CONFIRM_ENV, Restart, Swapped, cleanup_after_update, confirm_started, started_by_update,
};
pub use error::UpdateError;
pub use http::{CancelToken, MAX_DOWNLOAD_BYTES, Progress};
pub use install::{InstallTarget, Manager, NotInstallable, SystemView};
pub use release::{Asset, Package, Release};
pub use updater::{
    CheckOutcome, GITHUB_API, GITHUB_REPO, PUBLIC_KEY_ENV, Prepared, Updater, UpdaterConfig,
};
