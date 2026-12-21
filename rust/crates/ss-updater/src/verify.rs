//! The minisign check of a downloaded file, before anything is replaced.
//!
//! - The public key is SaveState's release key, built into the program
//!   (see [`crate::UpdaterConfig::release`]).
//! - Only current minisign signatures are accepted: Ed25519 on the
//!   `BLAKE2b` hash of the file (minisign's default since 0.10) or
//!   SLH-DSA. The old "legacy" mode (signature on the whole file) is
//!   refused.
//! - The trusted comment (signed together with the file) must name the
//!   file: `file:<asset name>`, which minisign writes by default. Without
//!   it, a valid signature of an older release could be served under the
//!   newer name.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use minisign_verify::{PublicKey, Signature};

use crate::error::UpdateError;

/// The key that signs releases.
#[derive(Debug, Clone)]
pub struct TrustedKey(PublicKey);

impl TrustedKey {
    /// Reads a key: the base64 line (`RW...`) or a whole `minisign.pub`
    /// file (comment line + key line).
    ///
    /// # Errors
    /// Not a minisign public key.
    pub fn parse(text: &str) -> Result<Self, UpdateError> {
        let text = text.trim();
        let key = if text.lines().count() > 1 {
            PublicKey::decode(text)
        } else {
            PublicKey::from_base64(text)
        };
        key.map(Self)
            .map_err(|e| UpdateError::BadPublicKey(e.to_string()))
    }
}

/// Checks that `signature` (the text of the `.minisig` file) is a valid
/// signature by `key` of the file at `path`, made for `file_name`.
///
/// # Errors
/// The signature does not decode, is not by this key, does not match the
/// file, is a legacy signature, or names another file.
pub fn verify_file(
    key: &TrustedKey,
    path: &Path,
    signature: &str,
    file_name: &str,
) -> Result<(), UpdateError> {
    let bad = |reason: String| UpdateError::BadSignature {
        file: file_name.to_owned(),
        reason,
    };
    let signature = Signature::decode(signature).map_err(|e| bad(e.to_string()))?;
    let mut verifier = key
        .0
        .verify_stream(&signature)
        .map_err(|e| bad(e.to_string()))?;
    let io_error = |source| UpdateError::Io {
        path: path.to_path_buf(),
        source,
    };
    let mut file = File::open(path).map_err(io_error)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(io_error)?;
        if read == 0 {
            break;
        }
        verifier.update(&buffer[..read]);
    }
    verifier.finalize().map_err(|e| bad(e.to_string()))?;

    let signed = signature
        .trusted_comment()
        .split(['\t', ' '])
        .find_map(|field| field.strip_prefix("file:"));
    match signed {
        Some(signed) if signed.eq_ignore_ascii_case(file_name) => Ok(()),
        Some(signed) => Err(UpdateError::WrongFile {
            file: file_name.to_owned(),
            signed: signed.to_owned(),
        }),
        None => Err(UpdateError::WrongFile {
            file: file_name.to_owned(),
            signed: String::new(),
        }),
    }
}
