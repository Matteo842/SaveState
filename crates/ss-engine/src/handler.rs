//! How the saves of a profile are read and written back: the Generic
//! handler (plain files and folders) and one handler per emulator image
//! (PS2 memory card, xemu disk, Saturn backup RAM of Ymir).
//!
//! An enum and not a trait object: the list of handlers is fixed and known,
//! and a `match` shows every case in one place.

use std::path::PathBuf;

use ss_model::{EmulatorSave, SaveProfile, SaveSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveHandler {
    /// Plain files and folders, stored with the 3.x layout.
    Generic { paths: Vec<PathBuf> },
    /// One save folder inside a PCSX2 memory card (`.ps2`): only that
    /// folder is backed up and restored, by every trigger (`pcsx2.rs`).
    Pcsx2Memcard { card: PathBuf, save_dir: String },
    /// The saves of one title inside the xemu hard disk (`.qcow2`): only
    /// that title is backed up and restored (`xemu.rs`).
    XemuTitle { hdd: PathBuf, title_id: String },
    /// One save inside a Saturn backup RAM file of Ymir: only that save
    /// is backed up and restored (`ymir.rs`).
    YmirBup {
        backup_ram: PathBuf,
        save_id: String,
    },
}

/// A profile kind whose handler is not written yet. Every kind has one
/// now; the type stays so a later kind can wait for its handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::empty_enums)]
pub enum MissingHandler {}

impl MissingHandler {
    pub fn as_str(self) -> &'static str {
        match self {}
    }
}

impl SaveHandler {
    /// The handler for a profile's saves.
    ///
    /// # Errors
    /// The profile needs an emulator handler that is not written yet.
    pub fn for_profile(saves: &SaveProfile) -> Result<Self, MissingHandler> {
        match &saves.source {
            SaveSource::Files { paths }
            | SaveSource::Emulator(EmulatorSave::Plain { paths, .. }) => Ok(Self::Generic {
                paths: paths.clone(),
            }),
            SaveSource::Emulator(EmulatorSave::Pcsx2Memcard { card, save_dir }) => {
                Ok(Self::Pcsx2Memcard {
                    card: card.clone(),
                    save_dir: save_dir.clone(),
                })
            }
            SaveSource::Emulator(EmulatorSave::YmirBup {
                backup_ram,
                save_id,
            }) => Ok(Self::YmirBup {
                backup_ram: backup_ram.clone(),
                save_id: save_id.clone(),
            }),
            SaveSource::Emulator(EmulatorSave::XemuTitle { hdd, title_id }) => {
                Ok(Self::XemuTitle {
                    hdd: hdd.clone(),
                    title_id: title_id.as_str().to_owned(),
                })
            }
        }
    }

    /// The paths on disk this handler reads and writes.
    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Self::Generic { paths } => paths,
            Self::Pcsx2Memcard { card, .. } => std::slice::from_ref(card),
            Self::XemuTitle { hdd, .. } => std::slice::from_ref(hdd),
            Self::YmirBup { backup_ram, .. } => std::slice::from_ref(backup_ram),
        }
    }
}
