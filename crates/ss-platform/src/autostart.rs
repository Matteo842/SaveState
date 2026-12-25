//! Start SaveState with the system, hidden in the tray (3.x
//! `common/autostart_utils.py`). Same places and same values as 3.x, so a
//! setting turned on by 3.x is seen by 4.0 and the other way round:
//!
//! - Windows: the per-user `Run` key,
//!   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value
//!   `SaveState` = `"<exe>" --minimized`. No admin rights; Task Manager >
//!   Startup shows it.
//! - Linux: `~/.config/autostart/SaveState.desktop` (XDG autostart, read
//!   by KDE, GNOME, XFCE, Cinnamon, ...). Not inside Flatpak or Snap,
//!   where the sandbox needs the background portal instead (as 3.x).
//!
//! The registry and the folder are behind [`RegistryValues`] and a folder
//! path, so tests use a [`MemoryRegistry`] and a temporary folder. Nothing
//! is written unless the user turns the option on or off.
//!
//! Better than 3.x (tests `differs_from_3x_*`): the status also says when
//! the entry starts another program (an older copy of SaveState) and when
//! the system turned it off (Task Manager > Startup "Disabled", GNOME
//! `X-GNOME-Autostart-enabled=false`, `Hidden=true`); 3.x said "on" for
//! both.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::exe::MINIMIZED_ARG;
use crate::quote::{desktop_exec_arg, desktop_unescape, desktop_value, windows_arg};

pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager keeps its "Enabled / Disabled" choice (read only).
pub const STARTUP_APPROVED_PATH: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const RUN_VALUE_NAME: &str = "SaveState";
pub const DESKTOP_FILE_NAME: &str = "SaveState.desktop";

/// What starts with the system now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartStatus {
    /// The command of the entry (Windows value, Linux `Exec=` unescaped);
    /// `None` = off.
    pub entry: Option<String>,
    /// The entry starts this program with `--minimized` (what turning the
    /// option on writes).
    pub this_program: bool,
    /// The entry is there but the system will not run it (Task Manager >
    /// Startup "Disabled", or turned off in the desktop's settings).
    pub turned_off_by_system: bool,
    /// Where the entry lives, for messages.
    pub location: String,
}

impl AutostartStatus {
    /// On, for this program, and not turned off by the system.
    pub fn is_on(&self) -> bool {
        self.entry.is_some() && self.this_program && !self.turned_off_by_system
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AutostartError {
    #[error("start with the system is not available here: {0}")]
    Unsupported(&'static str),
    #[error("{location}: {source}")]
    Io {
        location: String,
        #[source]
        source: io::Error,
    },
}

/// The start-with-the-system entry of one system.
pub trait Autostart: Send + Sync {
    /// Reads the entry; `exe` is this program, to tell whether the entry
    /// is ours.
    ///
    /// # Errors
    /// The entry cannot be read.
    fn status(&self, exe: &Path) -> Result<AutostartStatus, AutostartError>;

    /// Writes the entry for `exe --minimized` (replacing an older one).
    ///
    /// # Errors
    /// The entry cannot be written.
    fn enable(&self, exe: &Path) -> Result<(), AutostartError>;

    /// Removes the entry; no entry is not an error.
    ///
    /// # Errors
    /// The entry cannot be removed.
    fn disable(&self) -> Result<(), AutostartError>;

    /// The file the entry is written to, when it is a file (Linux): the
    /// service checks it against the sandbox. `None` for the registry.
    fn file(&self) -> Option<PathBuf>;
}

/// The Windows command, as 3.x `build_command`: `"<exe>" --minimized`.
pub fn windows_command(exe: &Path) -> String {
    format!("{} {MINIMIZED_ARG}", windows_arg(&exe.to_string_lossy()))
}

/// The `Exec=` value before the file escaping.
fn exec_line(exe: &Path) -> String {
    format!(
        "{} {MINIMIZED_ARG}",
        desktop_exec_arg(&exe.to_string_lossy(), false)
    )
}

/// The Linux autostart file, as 3.x `_desktop_file_content` (the `Exec=`
/// value also gets the file's backslash escaping, which 3.x missed).
pub fn desktop_autostart_file(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=SaveState\n\
         Comment=Start SaveState minimized to the system tray\n\
         Exec={}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        desktop_value(&exec_line(exe))
    )
}

// ---------------------------------------------------------------------------
// Windows: the Run key
// ---------------------------------------------------------------------------

/// The few registry operations the Run key needs, on `HKEY_CURRENT_USER`.
pub trait RegistryValues: Send + Sync {
    /// # Errors
    /// The key exists but cannot be read.
    fn get_string(&self, key: &str, name: &str) -> io::Result<Option<String>>;
    /// # Errors
    /// The key exists but cannot be read.
    fn get_binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// # Errors
    /// The key cannot be opened or written.
    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()>;
    /// A missing value is not an error.
    ///
    /// # Errors
    /// The key cannot be opened or written.
    fn delete(&self, key: &str, name: &str) -> io::Result<()>;
}

/// The Run key entry.
pub struct RunKey<R> {
    pub registry: R,
}

impl<R: RegistryValues> RunKey<R> {
    fn io(source: io::Error) -> AutostartError {
        AutostartError::Io {
            location: format!(r"HKEY_CURRENT_USER\{RUN_KEY_PATH}\{RUN_VALUE_NAME}"),
            source,
        }
    }
}

/// Task Manager writes 12 bytes: the first is even when the entry is
/// enabled (2, 6) and odd when it is disabled (3, 7).
fn approved_says_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|first| first & 1 == 1)
}

impl<R: RegistryValues> Autostart for RunKey<R> {
    fn status(&self, exe: &Path) -> Result<AutostartStatus, AutostartError> {
        let entry = self
            .registry
            .get_string(RUN_KEY_PATH, RUN_VALUE_NAME)
            .map_err(Self::io)?;
        // Task Manager's choice: best effort, an unreadable one is "enabled".
        let approved = self
            .registry
            .get_binary(STARTUP_APPROVED_PATH, RUN_VALUE_NAME)
            .ok()
            .flatten();
        Ok(AutostartStatus {
            this_program: entry
                .as_deref()
                .is_some_and(|command| same_windows_command(command, &windows_command(exe))),
            turned_off_by_system: entry.is_some()
                && approved.as_deref().is_some_and(approved_says_disabled),
            entry,
            location: format!(r"HKEY_CURRENT_USER\{RUN_KEY_PATH}"),
        })
    }

    fn enable(&self, exe: &Path) -> Result<(), AutostartError> {
        self.registry
            .set_string(RUN_KEY_PATH, RUN_VALUE_NAME, &windows_command(exe))
            .map_err(Self::io)
    }

    fn disable(&self) -> Result<(), AutostartError> {
        self.registry
            .delete(RUN_KEY_PATH, RUN_VALUE_NAME)
            .map_err(Self::io)
    }

    fn file(&self) -> Option<PathBuf> {
        None
    }
}

/// Windows paths ignore case; spaces around the command do not count.
fn same_windows_command(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The real `HKEY_CURRENT_USER` (through `winreg`, no unsafe code of ours).
#[cfg(windows)]
pub struct CurrentUserRegistry;

#[cfg(windows)]
impl CurrentUserRegistry {
    fn open(key: &str, flags: u32) -> io::Result<Option<winreg::RegKey>> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        match hkcu.open_subkey_with_flags(key, flags) {
            Ok(key) => Ok(Some(key)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn value<T>(
        key: &str,
        read: impl FnOnce(&winreg::RegKey) -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        let Some(key) = Self::open(key, winreg::enums::KEY_READ)? else {
            return Ok(None);
        };
        match read(&key) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(windows)]
impl RegistryValues for CurrentUserRegistry {
    fn get_string(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        Self::value(key, |key| key.get_value::<String, _>(name))
    }

    fn get_binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>> {
        Self::value(key, |key| {
            key.get_raw_value(name)
                .map(|value| value.bytes.into_owned())
        })
    }

    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(key)?;
        key.set_value(name, &value.to_owned())
    }

    fn delete(&self, key: &str, name: &str) -> io::Result<()> {
        let Some(key) = Self::open(key, winreg::enums::KEY_SET_VALUE)? else {
            return Ok(());
        };
        match key.delete_value(name) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// A registry in memory, for tests (here and in the crates above).
#[derive(Debug, Default)]
pub struct MemoryRegistry {
    strings: Mutex<BTreeMap<(String, String), String>>,
    binaries: Mutex<BTreeMap<(String, String), Vec<u8>>>,
}

impl MemoryRegistry {
    #[must_use]
    pub fn with_string(self, key: &str, name: &str, value: &str) -> Self {
        self.lock_strings()
            .insert((key.to_owned(), name.to_owned()), value.to_owned());
        self
    }

    #[must_use]
    pub fn with_binary(self, key: &str, name: &str, value: &[u8]) -> Self {
        self.binaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((key.to_owned(), name.to_owned()), value.to_vec());
        self
    }

    fn lock_strings(&self) -> std::sync::MutexGuard<'_, BTreeMap<(String, String), String>> {
        self.strings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl RegistryValues for MemoryRegistry {
    fn get_string(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        Ok(self
            .lock_strings()
            .get(&(key.to_owned(), name.to_owned()))
            .cloned())
    }

    fn get_binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(self
            .binaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&(key.to_owned(), name.to_owned()))
            .cloned())
    }

    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()> {
        self.lock_strings()
            .insert((key.to_owned(), name.to_owned()), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str, name: &str) -> io::Result<()> {
        self.lock_strings()
            .remove(&(key.to_owned(), name.to_owned()));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Linux: the XDG autostart file
// ---------------------------------------------------------------------------

/// `<dir>/SaveState.desktop`, where `<dir>` is `~/.config/autostart`.
pub struct XdgAutostart {
    pub dir: PathBuf,
}

impl XdgAutostart {
    fn path(&self) -> PathBuf {
        self.dir.join(DESKTOP_FILE_NAME)
    }

    fn io(&self, source: io::Error) -> AutostartError {
        AutostartError::Io {
            location: self.path().display().to_string(),
            source,
        }
    }
}

/// The first value of each key of `[Desktop Entry]`.
fn desktop_keys(text: &str) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            if inside {
                break;
            }
            inside = line == "[Desktop Entry]";
            continue;
        }
        if inside && let Some((key, value)) = line.split_once('=') {
            keys.entry(key.trim().to_owned())
                .or_insert_with(|| desktop_unescape(value.trim()));
        }
    }
    keys
}

impl Autostart for XdgAutostart {
    fn status(&self, exe: &Path) -> Result<AutostartStatus, AutostartError> {
        let location = self.path().display().to_string();
        let text = match std::fs::read(self.path()) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(AutostartStatus {
                    entry: None,
                    this_program: false,
                    turned_off_by_system: false,
                    location,
                });
            }
            Err(error) => return Err(self.io(error)),
        };
        let keys = desktop_keys(&text);
        let entry = keys.get("Exec").cloned().unwrap_or_default();
        let is_false = |key: &str| {
            keys.get(key)
                .is_some_and(|v| v.eq_ignore_ascii_case("false"))
        };
        let is_true = |key: &str| {
            keys.get(key)
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        };
        Ok(AutostartStatus {
            this_program: entry == exec_line(exe),
            turned_off_by_system: is_true("Hidden") || is_false("X-GNOME-Autostart-enabled"),
            entry: Some(entry),
            location,
        })
    }

    fn enable(&self, exe: &Path) -> Result<(), AutostartError> {
        std::fs::create_dir_all(&self.dir).map_err(|e| self.io(e))?;
        crate::fsx::write_replace(&self.path(), desktop_autostart_file(exe).as_bytes())
            .map_err(|e| self.io(e))
    }

    fn disable(&self) -> Result<(), AutostartError> {
        match std::fs::remove_file(self.path()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(self.io(error)),
            _ => Ok(()),
        }
    }

    fn file(&self) -> Option<PathBuf> {
        Some(self.path())
    }
}

/// `$XDG_CONFIG_HOME/autostart`, else `~/.config/autostart`.
pub fn xdg_autostart_dir(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.has_root())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|config| config.join("autostart"))
}

/// Inside Flatpak or Snap (3.x `_is_flatpak`, `_is_snap`).
pub fn in_app_sandbox(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    var("FLATPAK_ID").is_some_and(|v| !v.is_empty())
        || var("SNAP").is_some_and(|v| !v.is_empty())
        || (cfg!(target_os = "linux") && Path::new("/.flatpak-info").exists())
}

/// The entry of this system.
///
/// # Errors
/// [`AutostartError::Unsupported`]: Flatpak, Snap, no home folder, or a
/// system other than Windows and Linux.
pub fn system_autostart() -> Result<Box<dyn Autostart>, AutostartError> {
    #[cfg(windows)]
    {
        Ok(Box::new(RunKey {
            registry: CurrentUserRegistry,
        }))
    }
    #[cfg(target_os = "linux")]
    {
        let var = |name: &str| std::env::var_os(name);
        if in_app_sandbox(&var) {
            return Err(AutostartError::Unsupported(
                "Flatpak and Snap need the background portal",
            ));
        }
        let dir = xdg_autostart_dir(&var).ok_or(AutostartError::Unsupported("no home folder"))?;
        Ok(Box::new(XdgAutostart { dir }))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err(AutostartError::Unsupported("only Windows and Linux"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Apps\SaveState\SaveState.exe";

    #[test]
    fn windows_command_as_3x() {
        assert_eq!(
            windows_command(Path::new(EXE)),
            r#""C:\Apps\SaveState\SaveState.exe" --minimized"#
        );
    }

    #[test]
    fn run_key_on_off() {
        let run = RunKey {
            registry: MemoryRegistry::default(),
        };
        let exe = Path::new(EXE);
        assert_eq!(run.status(exe).expect("status").entry, None);
        run.enable(exe).expect("on");
        let status = run.status(exe).expect("status");
        assert!(status.is_on(), "{status:?}");
        assert_eq!(
            run.registry
                .get_string(RUN_KEY_PATH, RUN_VALUE_NAME)
                .expect("read")
                .as_deref(),
            Some(r#""C:\Apps\SaveState\SaveState.exe" --minimized"#)
        );
        run.disable().expect("off");
        run.disable().expect("off twice");
        assert!(!run.status(exe).expect("status").is_on());
        assert!(run.file().is_none());
    }

    #[test]
    fn a_3x_entry_for_the_same_program_is_recognised() {
        // Written by 3.x `set_enabled(True)` for the same SaveState.exe.
        let run = RunKey {
            registry: MemoryRegistry::default().with_string(
                RUN_KEY_PATH,
                RUN_VALUE_NAME,
                r#""C:\apps\savestate\SaveState.exe" --minimized"#,
            ),
        };
        assert!(run.status(Path::new(EXE)).expect("status").is_on());
    }

    #[test]
    fn differs_from_3x_entry_of_another_program_is_not_on() {
        // 3.x `is_enabled` only checked that the value exists.
        let run = RunKey {
            registry: MemoryRegistry::default().with_string(
                RUN_KEY_PATH,
                RUN_VALUE_NAME,
                r#""D:\Old\SaveState.exe" --minimized"#,
            ),
        };
        let status = run.status(Path::new(EXE)).expect("status");
        assert!(status.entry.is_some());
        assert!(!status.this_program);
        assert!(!status.is_on());
        // Turning it on points it at this program.
        run.enable(Path::new(EXE)).expect("on");
        assert!(run.status(Path::new(EXE)).expect("status").is_on());
    }

    #[test]
    fn differs_from_3x_disabled_in_task_manager_is_not_on() {
        let run = RunKey {
            registry: MemoryRegistry::default()
                .with_string(
                    RUN_KEY_PATH,
                    RUN_VALUE_NAME,
                    &windows_command(Path::new(EXE)),
                )
                .with_binary(
                    STARTUP_APPROVED_PATH,
                    RUN_VALUE_NAME,
                    &[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8],
                ),
        };
        let status = run.status(Path::new(EXE)).expect("status");
        assert!(status.this_program);
        assert!(status.turned_off_by_system);
        assert!(!status.is_on());
        let enabled = RunKey {
            registry: MemoryRegistry::default()
                .with_string(
                    RUN_KEY_PATH,
                    RUN_VALUE_NAME,
                    &windows_command(Path::new(EXE)),
                )
                .with_binary(
                    STARTUP_APPROVED_PATH,
                    RUN_VALUE_NAME,
                    &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                ),
        };
        assert!(enabled.status(Path::new(EXE)).expect("status").is_on());
    }

    #[test]
    fn linux_file_as_3x() {
        assert_eq!(
            desktop_autostart_file(Path::new("/home/me/Apps/SaveState.AppImage")),
            "[Desktop Entry]\nType=Application\nName=SaveState\nComment=Start SaveState minimized to the system tray\nExec=/home/me/Apps/SaveState.AppImage --minimized\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        assert!(
            desktop_autostart_file(Path::new("/home/me/My Apps/SaveState"))
                .contains("\nExec=\"/home/me/My Apps/SaveState\" --minimized\n")
        );
    }

    #[test]
    fn differs_from_3x_linux_backslash_is_escaped_twice() {
        // 3.x wrote `"a\\b"` (one escaping level): read back it is `a` +
        // an escaped `b`. The specification needs four backslashes.
        assert!(
            desktop_autostart_file(Path::new("/opt/a\\b/SaveState"))
                .contains("\nExec=\"/opt/a\\\\\\\\b/SaveState\" --minimized\n")
        );
    }

    #[test]
    fn xdg_file_on_off() {
        let dir = tempfile::tempdir().expect("tempdir");
        let auto = XdgAutostart {
            dir: dir.path().join("autostart"),
        };
        let exe = Path::new("/home/me/My Apps/Save\\State");
        assert_eq!(auto.status(exe).expect("status").entry, None);
        auto.enable(exe).expect("on");
        let status = auto.status(exe).expect("status");
        assert!(status.is_on(), "{status:?}");
        assert_eq!(
            auto.file(),
            Some(dir.path().join("autostart").join("SaveState.desktop"))
        );
        // Another program: not ours.
        assert!(
            !auto
                .status(Path::new("/opt/Other"))
                .expect("status")
                .this_program
        );
        auto.disable().expect("off");
        auto.disable().expect("off twice");
        assert_eq!(auto.status(exe).expect("status").entry, None);
    }

    #[test]
    fn differs_from_3x_linux_entry_turned_off_by_the_desktop() {
        let dir = tempfile::tempdir().expect("tempdir");
        let auto = XdgAutostart {
            dir: dir.path().to_path_buf(),
        };
        let exe = Path::new("/opt/SaveState");
        let text = desktop_autostart_file(exe).replace(
            "X-GNOME-Autostart-enabled=true",
            "X-GNOME-Autostart-enabled=false",
        );
        std::fs::write(dir.path().join(DESKTOP_FILE_NAME), text).expect("write");
        let status = auto.status(exe).expect("status");
        assert!(status.this_program);
        assert!(status.turned_off_by_system);
        std::fs::write(
            dir.path().join(DESKTOP_FILE_NAME),
            desktop_autostart_file(exe) + "Hidden=true\n",
        )
        .expect("write");
        assert!(auto.status(exe).expect("status").turned_off_by_system);
    }

    #[test]
    fn sandboxes_and_folders() {
        let flatpak = |name: &str| (name == "FLATPAK_ID").then(|| "io.github.x".into());
        assert!(in_app_sandbox(&flatpak));
        let snap = |name: &str| (name == "SNAP").then(|| "/snap/x".into());
        assert!(in_app_sandbox(&snap));
        let home = |name: &str| (name == "HOME").then(|| "/home/me".into());
        assert_eq!(
            xdg_autostart_dir(&home),
            Some(Path::new("/home/me").join(".config").join("autostart"))
        );
    }

    /// Reads the real Run key: read only, nothing is written.
    #[cfg(windows)]
    #[test]
    fn real_run_key_can_be_read() {
        let run = RunKey {
            registry: CurrentUserRegistry,
        };
        run.status(Path::new(EXE)).expect("readable");
    }
}
