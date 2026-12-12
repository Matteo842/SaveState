//! How the saves of a profile are read and written back. Phase 1 has only
//! the Generic handler (plain files and folders); the emulator handlers
//! (PS2 memory card, Saturn backup RAM, xemu disk) come in phase 2.
//!
//! An enum and not a trait object: the list of handlers is fixed and known,
//! and a `match` shows every case in one place.

use std::path::PathBuf;

use ss_model::{EmulatorSave, SaveProfile, SaveSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveHandler {
    /// Plain files and folders, stored with the 3.x layout.
    Generic { paths: Vec<PathBuf> },
}

/// A profile kind whose handler is not written yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingHandler {
    Pcsx2Memcard,
    YmirBup,
    XemuTitle,
}

impl MissingHandler {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pcsx2Memcard => "PCSX2 memory card",
            Self::YmirBup => "Ymir backup RAM",
            Self::XemuTitle => "xemu hard disk",
        }
    }
}

impl SaveHandler {
    /// The handler for a profile's saves.
    ///
    /// # Errors
    /// The profile needs an emulator handler that phase 1 does not have.
    pub fn for_profile(saves: &SaveProfile) -> Result<Self, MissingHandler> {
        match &saves.source {
            SaveSource::Files { paths }
            | SaveSource::Emulator(EmulatorSave::Plain { paths, .. }) => Ok(Self::Generic {
                paths: paths.clone(),
            }),
            SaveSource::Emulator(EmulatorSave::Pcsx2Memcard { .. }) => {
                Err(MissingHandler::Pcsx2Memcard)
            }
            SaveSource::Emulator(EmulatorSave::YmirBup { .. }) => Err(MissingHandler::YmirBup),
            SaveSource::Emulator(EmulatorSave::XemuTitle { .. }) => Err(MissingHandler::XemuTitle),
        }
    }

    /// The paths on disk this handler reads and writes.
    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Self::Generic { paths } => paths,
        }
    }
}
