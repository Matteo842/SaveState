//! Whether SaveState 3.x is open. It writes the same configuration files
//! and does not know the locks of 4.0, so the user has to close it first.
//! Only looks: 3.x is never contacted, signalled or stopped.
//!
//! - Windows: 3.x listens on a named pipe with a fixed name (`main.py`,
//!   `QLocalServer`), and the names of the open pipes can be listed. It
//!   works for the `.exe` and for 3.x started from its sources.
//! - Linux: 3.x writes its process id into `savestate.lock` in the folder
//!   for running programs. The file outlives a crash, so the process has to
//!   be a SaveState too.

use std::io;
use std::path::Path;

/// `config.LOCAL_SERVER_NAME` of 3.x.
#[cfg(any(windows, test))]
const SERVER_NAME: &str =
    "SaveState_App_Unique_GUID_6f459a83-4f6a-4e3e-8c1e-7a4d5e3d2b1a_LocalServer";

/// Whether a 3.x is open now.
///
/// # Errors
/// Windows: the open pipes cannot be listed.
#[cfg_attr(
    not(windows),
    allow(clippy::unnecessary_wraps, reason = "Windows can fail")
)]
pub fn is_running() -> io::Result<bool> {
    #[cfg(windows)]
    return pipe_is_open(Path::new(r"\\.\pipe\"));
    #[cfg(target_os = "linux")]
    return Ok(lock_is_held(
        &runtime_dir().join("savestate.lock"),
        Path::new("/proc"),
    ));
    #[cfg(not(any(windows, target_os = "linux")))]
    Ok(false)
}

#[cfg(any(windows, test))]
fn pipe_is_open(pipes: &Path) -> io::Result<bool> {
    for entry in std::fs::read_dir(pipes)? {
        if entry?.file_name().to_str() == Some(SERVER_NAME) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// As `main.py` `get_lock_file_path`.
#[cfg(target_os = "linux")]
fn runtime_dir() -> std::path::PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => format!("/run/user/{}", rustix::process::getuid().as_raw()).into(),
    }
}

/// `lock` holds the id of a process that is a 3.x: its command line names
/// the program (`SaveState`, the `.AppImage`) or `main.py`.
#[cfg(any(target_os = "linux", test))]
fn lock_is_held(lock: &Path, proc: &Path) -> bool {
    let Some(pid) = std::fs::read_to_string(lock)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
    else {
        return false;
    };
    // A left-over id that now is this very program.
    if pid == std::process::id() {
        return false;
    }
    std::fs::read(proc.join(pid.to_string()).join("cmdline")).is_ok_and(|command| {
        let command = String::from_utf8_lossy(&command).to_lowercase();
        command.contains("savestate") || command.contains("main.py")
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_pipe_of_3x_is_found_by_its_name() {
        let dir = tempfile::tempdir().expect("temp");
        fs::write(dir.path().join("another-program"), "").expect("write");
        assert!(!pipe_is_open(dir.path()).expect("list"));
        fs::write(dir.path().join(SERVER_NAME), "").expect("write");
        assert!(pipe_is_open(dir.path()).expect("list"));
        assert!(pipe_is_open(&dir.path().join("none")).is_err());
    }

    /// The real list of pipes, with a pipe of this test.
    #[cfg(windows)]
    #[test]
    fn the_open_pipes_can_be_listed() {
        use interprocess::local_socket::{GenericNamespaced, ListenerOptions, prelude::*};

        let name = format!("savestate-test-{}", std::process::id());
        let listed = || {
            fs::read_dir(r"\\.\pipe\")
                .expect("list")
                .filter_map(Result::ok)
                .any(|entry| entry.file_name().to_str() == Some(name.as_str()))
        };
        assert!(!listed());
        let listener = ListenerOptions::new()
            .name(
                name.as_str()
                    .to_ns_name::<GenericNamespaced>()
                    .expect("name"),
            )
            .create_sync()
            .expect("pipe");
        assert!(listed());
        drop(listener);
    }

    #[test]
    fn a_lock_file_counts_only_while_its_savestate_runs() {
        let dir = tempfile::tempdir().expect("temp");
        let lock = dir.path().join("savestate.lock");
        let proc = dir.path().join("proc");
        let run = |pid: u32, command: &str| {
            let folder = proc.join(pid.to_string());
            fs::create_dir_all(&folder).expect("mkdir");
            fs::write(folder.join("cmdline"), command).expect("write");
        };
        run(700_001, "/usr/bin/python3\0/opt/app/main.py\0");
        run(700_002, "/home/me/SaveState-3.4.AppImage\0");
        run(700_003, "/usr/bin/firefox\0");
        run(std::process::id(), "savestate\0");

        assert!(!lock_is_held(&lock, &proc), "no lock file");
        for (pid, held) in [
            (700_001, true),
            (700_002, true),
            (700_003, false),
            (700_004, false),
            (std::process::id(), false),
        ] {
            fs::write(&lock, format!("{pid}\n")).expect("write");
            assert_eq!(lock_is_held(&lock, &proc), held, "{pid}");
        }
        fs::write(&lock, "not a number").expect("write");
        assert!(!lock_is_held(&lock, &proc));
    }
}
