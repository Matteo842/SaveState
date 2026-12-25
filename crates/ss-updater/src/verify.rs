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
    /// Reads a key: the base64 line (`U0w...` or `RW...`) or a whole `minisign.pub`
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by the real `minisign` 2.0.1 with the commands of the release
    /// workflow and a key thrown away at once (`SLH-DSA`, the kind of
    /// SaveState's key).
    const PUBLIC_KEY: &str = include_str!("../tests/fixtures/minisign2.pub");
    const SIGNATURE: &str = include_str!("../tests/fixtures/minisign2.minisig");
    const FILE_NAME: &str = "SaveState_v4.1_Win.zip";

    fn check(content: &[u8], signature: &str, file_name: &str) -> Result<(), UpdateError> {
        // As in the workflow: only the second line of the `.pub` file.
        let line = PUBLIC_KEY.lines().nth(1).expect("key line");
        let key = TrustedKey::parse(line).expect("key");
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("download");
        std::fs::write(&path, content).expect("file");
        verify_file(&key, &path, signature, file_name)
    }

    #[test]
    fn a_signature_of_minisign_2_is_accepted() {
        check(b"not a real update\n", SIGNATURE, FILE_NAME).expect("valid");
    }

    #[test]
    fn a_signature_of_minisign_2_covers_the_file_and_its_name() {
        assert!(matches!(
            check(b"not a real updatE\n", SIGNATURE, FILE_NAME),
            Err(UpdateError::BadSignature { .. })
        ));
        assert!(matches!(
            check(b"not a real update\n", SIGNATURE, "SaveState_v4.2_Win.zip"),
            Err(UpdateError::WrongFile { .. })
        ));
        let renamed = SIGNATURE.replace("v4.1", "v4.2");
        assert!(matches!(
            check(b"not a real update\n", &renamed, "SaveState_v4.2_Win.zip"),
            Err(UpdateError::BadSignature { .. })
        ));
    }
}
