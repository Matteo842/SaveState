//! xemu (original Xbox) saves for SaveState 4.0: the QCOW2 hard disk image,
//! the FATX file system inside it, and the per-title backup and restore.
//!
//! Port of the 3.x `emulator_utils/xemu_lab`, limited to what SaveState
//! calls. Pure: it reads and writes the image file it is given and
//! nothing else. The "xemu is closed" check and the free disk space come
//! from the caller.
//!
//! The 3.x `xemu_lab` is the oracle: same image and same operation give
//! the same bytes (see `tests/parity_3x.rs`).

pub mod backup;
pub mod error;
pub mod fatx;
pub mod host;
mod inflate;
pub mod qcow2;
pub mod remap;
pub mod restore;
pub mod titles;
pub mod xbsv;

pub use backup::{backup_title, backup_title_from_path};
pub use error::{Error, Result};
pub use host::HostFile;
pub use qcow2::{BlockDevice, Qcow2};
pub use restore::{RestoreMode, RestoreOptions, RestoreReport, restore_to_path};
pub use titles::{
    ListedGame, TITLE_META, game_display_name, list_games, title_meta_bytes, title_name,
};
pub use xbsv::GameBackup;
