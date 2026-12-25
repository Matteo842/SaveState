//! Writes a Windows shortcut (`.lnk`) with the shell's own writer
//! (`IShellLinkW` + `IPersistFile`, the object behind `WScript.Shell`
//! that 3.x used through `pywin32`). The shell fills in everything a
//! shortcut holds (item list, `LinkInfo`, tracker data) the way Explorer
//! does, which a hand-made file would only imitate.
//!
//! Why `unsafe`: COM calls are foreign functions. The unsafe part is the
//! five setters and `Save` below, on objects created and released inside
//! one function, on a thread of its own (its own COM apartment, so the
//! caller's COM state, for example the window's, is never touched).

#![allow(unsafe_code)]

use std::io;
use std::path::Path;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

/// What goes into the shortcut file.
pub struct LnkFields<'a> {
    pub target: &'a Path,
    pub arguments: &'a str,
    pub working_dir: &'a Path,
    pub description: &'a str,
    pub icon_path: &'a Path,
    pub icon_index: i32,
}

/// Writes (or replaces) the shortcut at `path`.
///
/// # Errors
/// COM or the shell refused (the message carries the Windows error).
pub fn write_lnk(path: &Path, fields: &LnkFields<'_>) -> io::Result<()> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| write_on_own_thread(path, fields))
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the shortcut writer stopped")))
    })
}

fn write_on_own_thread(path: &Path, fields: &LnkFields<'_>) -> io::Result<()> {
    // SAFETY: a new thread has no COM apartment yet; this makes one and
    // the matching CoUninitialize below ends it.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|error| to_io(&error))?;
    // Every COM object lives inside `save` and is released when it returns,
    // before the apartment ends.
    let result = save(path, fields);
    // SAFETY: pairs the successful CoInitializeEx above, on the same thread.
    unsafe { CoUninitialize() };
    result.map_err(|error| to_io(&error))
}

fn save(path: &Path, fields: &LnkFields<'_>) -> windows::core::Result<()> {
    // SAFETY: plain COM calls with valid wide strings (`HSTRING` keeps each
    // one alive for the call); the interfaces are reference counted and
    // released by their `Drop`.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(fields.target.as_os_str()))?;
        link.SetArguments(&HSTRING::from(fields.arguments))?;
        link.SetWorkingDirectory(&HSTRING::from(fields.working_dir.as_os_str()))?;
        link.SetDescription(&HSTRING::from(fields.description))?;
        link.SetIconLocation(
            &HSTRING::from(fields.icon_path.as_os_str()),
            fields.icon_index,
        )?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(path.as_os_str()), true)
    }
}

fn to_io(error: &windows::core::Error) -> io::Error {
    io::Error::other(error.message())
}
