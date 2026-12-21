//! Shows a folder in the file manager (3.x `open_folder_in_file_manager`).
//!
//! - Windows: `explorer.exe "<folder>"`.
//! - Linux, as 3.x learned on KDE (Bazzite, Plasma 6): first ask the
//!   running file manager over D-Bus (`org.freedesktop.FileManager1`), then
//!   `xdg-open` and the usual openers. Each helper is started with the
//!   environment of the session, not the one of the `AppImage`: libraries
//!   and data folders of the bundle make host programs crash at start.
//!
//! The list of commands is built by pure functions ([`linux_methods`],
//! [`host_env`]) that the tests check; only [`open_folder`] runs them.

use std::ffi::OsString;
use std::fmt::Write as _;
#[cfg(not(windows))]
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(not(windows))]
use std::process::Stdio;
#[cfg(not(windows))]
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("the folder {0} does not exist")]
    Missing(PathBuf),
    #[error("no file manager could open {path}: {last}")]
    Failed { path: PathBuf, last: String },
}

/// Opens `folder` in the file manager.
///
/// # Errors
/// The folder does not exist, or no method worked.
pub fn open_folder(folder: &Path) -> Result<(), OpenError> {
    if !folder.is_dir() {
        return Err(OpenError::Missing(folder.to_path_buf()));
    }
    #[cfg(windows)]
    {
        open_windows(folder)
    }
    #[cfg(not(windows))]
    {
        let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let clean = host_env(&env);
        let methods = linux_methods(folder, &which_host);
        run_methods(folder, &methods, &clean)
    }
}

#[cfg(windows)]
fn open_windows(folder: &Path) -> Result<(), OpenError> {
    use std::os::windows::process::CommandExt;
    // explorer.exe has its own argument rules (a comma splits them), so
    // the folder goes in quotes, as it is. Its exit code means nothing.
    let quoted = format!("\"{}\"", folder.display());
    Command::new("explorer.exe")
        .raw_arg(quoted)
        .spawn()
        .map(drop)
        .map_err(|error| OpenError::Failed {
            path: folder.to_path_buf(),
            last: error.to_string(),
        })
}

/// One way to open the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method {
    pub name: &'static str,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Wait for the end (D-Bus calls, `systemd-run`); else the program
    /// may keep running (a file manager), only an early failure counts.
    pub wait: bool,
}

/// Variables an `AppImage` (and the GTK/WebKit parts of Tauri's) sets for
/// its own programs; a host program must not see them.
const BUNDLE_KEYS: &[&str] = &[
    "GDK_PIXBUF_MODULE_FILE",
    "GDK_PIXBUF_MODULEDIR",
    "GIO_EXTRA_MODULES",
    "GIO_MODULE_DIR",
    "GSETTINGS_SCHEMA_DIR",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_IM_MODULE_FILE",
    "GTK_PATH",
    "WEBKIT_EXEC_PATH",
    "QT_PLUGIN_PATH",
    "PYTHONHOME",
    "PYTHONPATH",
];

/// The environment for a host program: `LD_LIBRARY_PATH` and the bundle
/// variables go back to their `*_ORIG` value (set by the `AppImage`
/// runtime) or are removed; `PATH` and `XDG_DATA_DIRS` lose the folders
/// inside the `AppImage` (`$APPDIR`).
pub fn host_env(env: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
    let get = |name: &str| {
        env.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    let appdir = get("APPDIR").map(PathBuf::from);
    let inside = |part: &Path| appdir.as_ref().is_some_and(|dir| part.starts_with(dir));
    let mut out = Vec::new();
    for (key, value) in env {
        let Some(name) = key.to_str() else {
            out.push((key.clone(), value.clone()));
            continue;
        };
        if name.ends_with("_ORIG") {
            continue;
        }
        if name == "LD_LIBRARY_PATH" || BUNDLE_KEYS.contains(&name) {
            if let Some(original) = get(&format!("{name}_ORIG")).filter(|v| !v.is_empty()) {
                out.push((key.clone(), original));
            }
            continue;
        }
        if name == "PATH" || name == "XDG_DATA_DIRS" {
            let kept: Vec<PathBuf> = std::env::split_paths(value)
                .filter(|part| !part.as_os_str().is_empty() && !inside(part))
                .collect();
            if kept.is_empty() {
                if name == "PATH" {
                    out.push((key.clone(), OsString::from("/usr/bin:/bin")));
                }
            } else if let Ok(joined) = std::env::join_paths(kept) {
                out.push((key.clone(), joined));
            }
            continue;
        }
        out.push((key.clone(), value.clone()));
    }
    out
}

/// A system program: `/usr/bin`, `/usr/local/bin`, `/bin` first (never
/// one inside the `AppImage`), then `PATH`.
#[cfg(not(windows))]
fn which_host(program: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_exe = |path: &Path| {
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    let fixed = ["/usr/bin", "/usr/local/bin", "/bin"].map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    fixed
        .into_iter()
        .chain(std::env::split_paths(&path))
        .map(|dir| dir.join(program))
        .find(|candidate| is_exe(candidate))
}

/// The Linux methods in the 3.x order, for the programs `which` finds.
pub fn linux_methods(folder: &Path, which: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<Method> {
    let uri = file_uri(folder);
    let folder_arg = || OsString::from(folder.as_os_str());
    let mut methods = Vec::new();
    if let Some(program) = which("dbus-send") {
        methods.push(Method {
            name: "FileManager1 (dbus-send)",
            program,
            args: [
                "--session",
                "--print-reply",
                "--reply-timeout=2000",
                "--dest=org.freedesktop.FileManager1",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowFolders",
            ]
            .into_iter()
            .map(OsString::from)
            .chain([
                OsString::from(format!("array:string:{uri}")),
                OsString::from("string:"),
            ])
            .collect(),
            wait: true,
        });
    }
    if let Some(program) = which("gdbus") {
        methods.push(Method {
            name: "FileManager1 (gdbus)",
            program,
            args: [
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowFolders",
            ]
            .into_iter()
            .map(OsString::from)
            .chain([OsString::from(format!("['{uri}']")), OsString::from("")])
            .collect(),
            wait: true,
        });
    }
    let xdg_open = which("xdg-open");
    if let (Some(systemd_run), Some(xdg_open)) = (which("systemd-run"), xdg_open.clone()) {
        // A transient user unit runs with the session's environment.
        methods.push(Method {
            name: "systemd-run xdg-open",
            program: systemd_run,
            args: vec![
                "--user".into(),
                "--collect".into(),
                "--quiet".into(),
                xdg_open.into_os_string(),
                folder_arg(),
            ],
            wait: true,
        });
    }
    let simple: [(&'static str, &str, &[&str], bool); 14] = [
        ("xdg-open", "xdg-open", &[], false),
        ("gio open", "gio", &["open"], false),
        ("kde-open6", "kde-open6", &[], false),
        ("kde-open5", "kde-open5", &[], false),
        ("dolphin", "dolphin", &[], false),
        ("kioclient6", "kioclient6", &["exec"], true),
        ("kioclient", "kioclient", &["exec"], true),
        ("kioclient5", "kioclient5", &["exec"], true),
        ("nautilus", "nautilus", &[], false),
        ("thunar", "thunar", &[], false),
        ("pcmanfm", "pcmanfm", &[], false),
        ("pcmanfm-qt", "pcmanfm-qt", &[], false),
        ("nemo", "nemo", &[], false),
        ("caja", "caja", &[], false),
    ];
    for (name, program, before, takes_uri) in simple {
        let Some(program) = which(program) else {
            continue;
        };
        let mut args: Vec<OsString> = before.iter().map(OsString::from).collect();
        args.push(if takes_uri {
            OsString::from(&uri)
        } else {
            folder_arg()
        });
        methods.push(Method {
            name,
            program,
            args,
            wait: false,
        });
    }
    methods
}

/// `file://` address of a folder, with the bytes outside the unreserved
/// set percent-encoded (RFC 8089 / RFC 3986).
pub fn file_uri(folder: &Path) -> String {
    let text = folder.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !text.starts_with('/') {
        out.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(not(windows))]
fn run_methods(
    folder: &Path,
    methods: &[Method],
    env: &[(OsString, OsString)],
) -> Result<(), OpenError> {
    let mut last = String::from("no file manager found on this system");
    for method in methods {
        match run_one(method, env) {
            Ok(()) => return Ok(()),
            Err(error) => last = format!("{}: {error}", method.name),
        }
    }
    Err(OpenError::Failed {
        path: folder.to_path_buf(),
        last,
    })
}

/// Runs one method: waited ones must end with code 0 within 3 s; the
/// others must not fail within 0.5 s (a file manager keeps running).
#[cfg(not(windows))]
fn run_one(method: &Method, env: &[(OsString, OsString)]) -> io::Result<()> {
    let mut child = Command::new(&method.program)
        .args(&method.args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let limit = if method.wait {
        Duration::from_secs(3)
    } else {
        Duration::from_millis(500)
    };
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("ended with {status}")))
            };
        }
        if started.elapsed() >= limit {
            return if method.wait {
                let _ = child.kill();
                let _ = child.wait();
                Err(io::Error::other("timed out"))
            } else {
                // Still running: the file manager opened. A thread waits
                // for its end, so no finished child is left behind.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                Ok(())
            };
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn pairs(list: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        list.iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn host_env_drops_the_appimage_parts() {
        let env = pairs(&[
            ("APPDIR", "/tmp/.mount_SaveSt1"),
            ("PATH", "/tmp/.mount_SaveSt1/usr/bin:/usr/bin:/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_SaveSt1/usr/share"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_SaveSt1/usr/lib"),
            ("GTK_PATH", "/tmp/.mount_SaveSt1/usr/lib/gtk-3.0"),
            ("GIO_EXTRA_MODULES", "/tmp/.mount_SaveSt1/gio"),
            ("GIO_EXTRA_MODULES_ORIG", "/usr/lib/gio"),
            ("HOME", "/home/me"),
        ]);
        let clean = host_env(&env);
        let get = |name: &str| {
            clean
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.to_string_lossy().into_owned())
        };
        assert_eq!(get("PATH").as_deref(), Some("/usr/bin:/bin"));
        assert_eq!(get("XDG_DATA_DIRS"), None);
        assert_eq!(get("LD_LIBRARY_PATH"), None);
        assert_eq!(get("GTK_PATH"), None);
        assert_eq!(get("GIO_EXTRA_MODULES").as_deref(), Some("/usr/lib/gio"));
        assert_eq!(get("GIO_EXTRA_MODULES_ORIG"), None);
        assert_eq!(get("HOME").as_deref(), Some("/home/me"));
    }

    #[test]
    fn methods_in_order_for_the_programs_found() {
        let found = |name: &str| {
            ["dbus-send", "xdg-open", "kioclient6"]
                .contains(&name)
                .then(|| PathBuf::from("/usr/bin").join(name))
        };
        let methods = linux_methods(Path::new("/home/me/My Saves"), &found);
        let names: Vec<&str> = methods.iter().map(|m| m.name).collect();
        assert_eq!(
            names,
            ["FileManager1 (dbus-send)", "xdg-open", "kioclient6"]
        );
        assert!(methods[0].wait);
        assert!(
            methods[0]
                .args
                .contains(&OsString::from("array:string:file:///home/me/My%20Saves"))
        );
        assert_eq!(methods[1].args, [OsString::from("/home/me/My Saves")]);
        assert_eq!(
            methods[2].args,
            [
                OsString::from("exec"),
                OsString::from("file:///home/me/My%20Saves")
            ]
        );
    }

    #[test]
    fn file_uris() {
        assert_eq!(file_uri(Path::new("/a b/ü")), "file:///a%20b/%C3%BC");
        assert_eq!(file_uri(Path::new(r"C:\Saves")), "file:///C:/Saves");
    }

    #[test]
    fn missing_folder_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(matches!(
            open_folder(&dir.path().join("nope")),
            Err(OpenError::Missing(_))
        ));
    }
}
