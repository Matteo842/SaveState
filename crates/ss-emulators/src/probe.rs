//! [`Emulators`]: the emulator rules for the drop flow (`ss-sources` asks
//! through its `EmulatorProbe` trait) and the game list of a recognized
//! emulator.

use std::path::{Path, PathBuf};

use ss_log::Work;
use ss_sources::drop::{EmulatorProbe, EmulatorStatus};
use ss_sources::lnk::ShellLink;
use ss_sources::py::Os;

use crate::registry::{self, Known};
use crate::toolbox::notes;
use crate::{EmuContext, EmulatorScan};

/// The emulator rules, for one system.
pub struct Emulators {
    ctx: EmuContext,
}

impl Emulators {
    pub fn new(ctx: EmuContext) -> Self {
        Self { ctx }
    }

    /// The running system.
    pub fn from_process() -> Self {
        Self::new(EmuContext::from_process())
    }

    pub fn context(&self) -> &EmuContext {
        &self.ctx
    }

    /// The games of the emulator `key` (from `DropOutcome::Emulator`), for
    /// the dropped `target`: when it is a file its folder is searched as a
    /// portable install, when it is a folder that folder is.
    /// `NotPorted` for keys whose 4.0 code does not exist yet (and for
    /// unknown keys).
    pub fn find_profiles(&self, key: &str, target: &str) -> EmulatorScan {
        let Some(adapter) = registry::info(key).and_then(|info| info.adapter) else {
            return EmulatorScan::NotPorted;
        };
        let exe_dir: Option<PathBuf> = if target.is_empty() {
            None
        } else if Path::new(target).is_file() {
            Path::new(target).parent().map(Path::to_path_buf)
        } else {
            Some(PathBuf::from(target))
        };
        let _work = Work::start(format!("search of the {} saves", adapter.display_name()));
        let (found, notes) = notes::collect(|| adapter.find(exe_dir.as_deref(), &self.ctx));
        for line in notes.lines(&found) {
            tracing::info!("{line}");
        }
        found
    }
}

impl EmulatorProbe for Emulators {
    /// 3.x `is_known_emulator`: missing paths are not emulators; a Windows
    /// shortcut is judged by its target (read with the 4.0 `.lnk` reader).
    fn known_emulator(&self, path: &str) -> EmulatorStatus {
        if path.is_empty() || !Path::new(path).exists() {
            return EmulatorStatus::NotFound;
        }
        let mut target = path.to_owned();
        if self.ctx.os == Os::Windows && path.to_lowercase().ends_with(".lnk") {
            let resolved = ShellLink::read(Path::new(path))
                .map_or_else(|_| String::new(), |link| link.target(&self.ctx.environ));
            if resolved.is_empty() || !Path::new(&resolved).exists() {
                return EmulatorStatus::NotFound;
            }
            target = resolved;
        }
        match registry::known_status(&target) {
            Known::Supported(key) => EmulatorStatus::Supported(key.to_owned()),
            Known::Unsupported(key) => EmulatorStatus::Unsupported(key.to_owned()),
            Known::NotFound => EmulatorStatus::NotFound,
        }
    }

    fn detect(&self, target: &str) -> Option<String> {
        registry::detect_key(target).map(str::to_owned)
    }
}
