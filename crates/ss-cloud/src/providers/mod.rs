//! The providers: one module per kind of storage.

mod digest;
mod folder;
pub mod ftp;
pub mod gdrive;
pub mod git;
pub mod memory;
mod process;
pub mod romm;
pub mod smb;
pub(crate) mod tls;
pub mod webdav;

pub use tls::Trust;
