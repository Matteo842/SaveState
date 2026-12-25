//! Windows: the Authenticode check of the new `SaveState.exe`
//! (`WinVerifyTrust`, the check Explorer and `SmartScreen` use), after the
//! minisign check and before the swap.
//!
//! What it proves: the file carries an embedded signature that chains to
//! a root Windows trusts, and the file was not changed after signing
//! (`SignPath` signs `SaveState.exe` inside the release zip). It does not
//! pin who signed: the minisign key already pins the publisher, so this
//! is a second, independent check.
//!
//! Options: no window (`WTD_UI_NONE`), no revocation check over the
//! network (`WTD_REVOKE_NONE` + cache only): the update must not hang on a
//! certificate server and must not send anything besides the download.
//!
//! Why `unsafe`: `WinVerifyTrust` is a foreign function that takes
//! pointers. Everything it points to (the path, the two structures, the
//! action GUID) lives on this function's stack for the whole call, and
//! the state it opens is closed by the second call (`WTD_STATEACTION_CLOSE`).

#![allow(unsafe_code)]

use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows::core::{HSTRING, PCWSTR};

/// `Ok` when `file` has a valid embedded Authenticode signature; else the
/// `WinVerifyTrust` status (for example `0x800B0100` = not signed).
pub(crate) fn check(file: &Path) -> Result<(), u32> {
    let path = HSTRING::from(file.as_os_str());
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: struct_size::<WINTRUST_FILE_INFO>(),
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: HANDLE::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: struct_size::<WINTRUST_DATA>(),
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &raw mut file_info,
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // No window may appear: INVALID_HANDLE_VALUE = "no interactive user".
    let no_window = HWND(INVALID_HANDLE_VALUE.0);
    // SAFETY: `action`, `data`, `file_info` and `path` outlive the call;
    // `data.cbStruct` and `file_info.cbStruct` give their sizes.
    let status = unsafe {
        WinVerifyTrust(
            no_window,
            &raw mut action,
            (&raw mut data).cast::<core::ffi::c_void>(),
        )
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: the same structures; this frees the state the first call
    // left in `data.hWVTStateData`.
    unsafe {
        WinVerifyTrust(
            no_window,
            &raw mut action,
            (&raw mut data).cast::<core::ffi::c_void>(),
        );
    }
    if status == 0 {
        Ok(())
    } else {
        // An HRESULT: the bit pattern is what Microsoft documents.
        Err(status.cast_unsigned())
    }
}

fn struct_size<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file_is_refused() {
        let dir = tempfile::tempdir().expect("dir");
        let file = dir.path().join("SaveState.exe");
        std::fs::write(&file, b"MZ not really a program").expect("write");
        assert!(check(&file).is_err());
    }

    #[test]
    fn a_missing_file_is_refused() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(check(&dir.path().join("none.exe")).is_err());
    }

    /// Manual check with a real signed program: set
    /// `SS_UPDATER_SIGNED_EXE` to its path (for example Git's `git.exe`).
    #[test]
    fn a_signed_program_is_accepted_when_one_is_given() {
        let Some(path) = std::env::var_os("SS_UPDATER_SIGNED_EXE") else {
            return;
        };
        assert_eq!(check(Path::new(&path)), Ok(()));
    }
}
