//! How this SaveState was installed, and so whether it may replace itself
//! (3.x `detect_install_type`).
//!
//! - Windows portable zip: the program is `SaveState.exe` in a folder the
//!   user can write to → self-update.
//! - Linux `AppImage`: the `.AppImage` file (`$APPIMAGE`) in a folder the
//!   user can write to → self-update.
//! - Snap, `WinGet`: the package manager owns the files and the
//!   version number → no self-update, the user is told which command
//!   updates it.
//! - Microsoft Store: the same, and the Store updates it without a command.
//! - Flatpak: SaveState is a `.flatpak` file of the GitHub release, with no
//!   remote behind it. No command updates it: the user installs the new file.
//! - Anything else (a development build, a program renamed, a read-only
//!   folder) → no self-update, with the reason.
//!
//! Differences from 3.x: `WinGet` is recognised (3.x replaced the files
//! `WinGet` tracks, so `winget upgrade` then saw a version it did not
//! install); the folder is tested by really creating a file (3.x
//! `os.access`, which on Windows ignores the folder's permissions); the
//! "run from source" mode does not exist in 4.0.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::release::Package;

/// The window program's file name in the Windows zip.
pub const WINDOWS_EXE_NAME: &str = "SaveState.exe";

/// A package manager that updates SaveState instead of SaveState itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Manager {
    Flatpak,
    Snap,
    WinGet,
    MicrosoftStore,
}

impl Manager {
    /// The command that updates SaveState (`None`: the Store does it, or
    /// the user installs a new `.flatpak` file).
    pub fn update_command(self) -> Option<&'static str> {
        match self {
            Self::Snap => Some("snap refresh"),
            Self::WinGet => Some("winget upgrade Matteo842.SaveState"),
            Self::Flatpak | Self::MicrosoftStore => None,
        }
    }

    /// The same for the error text.
    fn update_with(self) -> &'static str {
        match self {
            Self::Flatpak => "the new .flatpak file",
            _ => self.update_command().unwrap_or("the Store"),
        }
    }
}

/// Why SaveState cannot replace itself here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum NotInstallable {
    #[error("installed with {manager:?}: update it with {}", manager.update_with())]
    Managed { manager: Manager },
    /// Not the released program (a development build, another name, not
    /// an `AppImage` on Linux).
    #[error("{program} is not a released SaveState program")]
    NotARelease { program: PathBuf },
    #[error("the folder of {program} cannot be written")]
    ReadOnly { program: PathBuf },
    #[error("{program} does not exist")]
    Missing { program: PathBuf },
    #[error("SaveState does not update itself on this system")]
    UnsupportedSystem,
}

/// A program SaveState may replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallTarget {
    /// The file that is replaced (`SaveState.exe`, the `.AppImage`).
    pub program: PathBuf,
    pub package: Package,
}

/// What [`detect`] reads from the system; tests pass their own.
pub struct SystemView<'a> {
    /// One environment variable.
    pub var: &'a dyn Fn(&str) -> Option<OsString>,
    /// `/.flatpak-info` exists.
    pub flatpak_info: bool,
}

impl SystemView<'_> {
    /// The real environment.
    pub fn real() -> SystemView<'static> {
        SystemView {
            var: &|name| std::env::var_os(name),
            flatpak_info: cfg!(target_os = "linux") && Path::new("/.flatpak-info").exists(),
        }
    }
}

/// Whether `program` can update itself, and as which package.
///
/// `program` is the SaveState program (for the running window program:
/// `ss_platform::exe::current_app_exe`, which already gives `$APPIMAGE`).
///
/// # Errors
/// The reason it cannot.
pub fn detect(program: &Path, system: &SystemView<'_>) -> Result<InstallTarget, NotInstallable> {
    detect_for(program, system, current_os())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    Windows,
    Linux,
    Other,
}

fn current_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        Os::Other
    }
}

fn detect_for(
    program: &Path,
    system: &SystemView<'_>,
    os: Os,
) -> Result<InstallTarget, NotInstallable> {
    let set = |name: &str| (system.var)(name).is_some_and(|value| !value.is_empty());
    if os == Os::Linux && (set("FLATPAK_ID") || system.flatpak_info) {
        return Err(NotInstallable::Managed {
            manager: Manager::Flatpak,
        });
    }
    if os == Os::Linux && set("SNAP") {
        return Err(NotInstallable::Managed {
            manager: Manager::Snap,
        });
    }
    if os == Os::Windows && is_winget_path(program) {
        return Err(NotInstallable::Managed {
            manager: Manager::WinGet,
        });
    }
    if os == Os::Windows && is_store_path(program) {
        return Err(NotInstallable::Managed {
            manager: Manager::MicrosoftStore,
        });
    }
    let package = match os {
        Os::Windows => Package::WindowsZip,
        Os::Linux => Package::AppImage,
        Os::Other => return Err(NotInstallable::UnsupportedSystem),
    };
    let file_name = program.file_name().and_then(|name| name.to_str());
    let released = match package {
        Package::WindowsZip => {
            file_name.is_some_and(|name| name.eq_ignore_ascii_case(WINDOWS_EXE_NAME))
        }
        Package::AppImage => file_name.is_some_and(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("appimage"))
        }),
    };
    if !released {
        return Err(NotInstallable::NotARelease {
            program: program.to_path_buf(),
        });
    }
    if !program.is_file() {
        return Err(NotInstallable::Missing {
            program: program.to_path_buf(),
        });
    }
    let folder = program.parent().unwrap_or_else(|| Path::new("."));
    if !folder_is_writable(folder) {
        return Err(NotInstallable::ReadOnly {
            program: program.to_path_buf(),
        });
    }
    Ok(InstallTarget {
        program: program.to_path_buf(),
        package,
    })
}

/// `WinGet` keeps portable packages in `...\WinGet\Packages\<id>\` (per user
/// under `%LOCALAPPDATA%\Microsoft`, per machine under `Program Files`).
fn is_winget_path(program: &Path) -> bool {
    // Split by hand: a Windows path read on Linux (tests) has `\` inside
    // one component.
    let text = program.to_string_lossy().to_ascii_lowercase();
    let names: Vec<&str> = text.split(['/', '\\']).collect();
    names
        .windows(2)
        .any(|pair| pair[0] == "winget" && pair[1] == "packages")
}

/// The Microsoft Store keeps its packages in `...\WindowsApps\<package>\`
/// (the program under `Program Files`, its alias under `%LOCALAPPDATA%`).
fn is_store_path(program: &Path) -> bool {
    let text = program.to_string_lossy().to_ascii_lowercase();
    text.split(['/', '\\']).any(|name| name == "windowsapps")
}

/// Really creates (and removes) a file in `folder`.
fn folder_is_writable(folder: &Path) -> bool {
    tempfile::Builder::new()
        .prefix(".savestate-write-test")
        .tempfile_in(folder)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    fn view(var: &dyn Fn(&str) -> Option<OsString>) -> SystemView<'_> {
        SystemView {
            var,
            flatpak_info: false,
        }
    }

    fn program(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, b"program").expect("write");
        path
    }

    #[test]
    fn windows_portable_zip_updates_itself() {
        let dir = tempfile::tempdir().expect("dir");
        let exe = program(dir.path(), "SaveState.exe");
        let target = detect_for(&exe, &view(&no_env), Os::Windows).expect("target");
        assert_eq!(target.package, Package::WindowsZip);
        assert_eq!(target.program, exe);
    }

    #[test]
    fn linux_appimage_updates_itself() {
        let dir = tempfile::tempdir().expect("dir");
        let image = program(dir.path(), "SaveState_v4.0.0.AppImage");
        let target = detect_for(&image, &view(&no_env), Os::Linux).expect("target");
        assert_eq!(target.package, Package::AppImage);
    }

    #[test]
    fn flatpak_and_snap_point_to_their_manager() {
        let dir = tempfile::tempdir().expect("dir");
        let image = program(dir.path(), "SaveState.AppImage");
        let flatpak = |name: &str| {
            (name == "FLATPAK_ID").then(|| OsString::from("io.github.Matteo842.SaveState"))
        };
        assert_eq!(
            detect_for(&image, &view(&flatpak), Os::Linux),
            Err(NotInstallable::Managed {
                manager: Manager::Flatpak
            })
        );
        let info = SystemView {
            var: &no_env,
            flatpak_info: true,
        };
        assert!(matches!(
            detect_for(&image, &info, Os::Linux),
            Err(NotInstallable::Managed {
                manager: Manager::Flatpak
            })
        ));
        let snap = |name: &str| (name == "SNAP").then(|| OsString::from("/snap/savestate/1"));
        assert_eq!(
            detect_for(&image, &view(&snap), Os::Linux),
            Err(NotInstallable::Managed {
                manager: Manager::Snap
            })
        );
    }

    #[test]
    fn differs_from_3x_winget_is_recognised() {
        let exe = Path::new(
            r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages\Matteo842.SaveState_Microsoft.Winget.Source_8wekyb3d8bbwe\SaveState.exe",
        );
        assert_eq!(
            detect_for(exe, &view(&no_env), Os::Windows),
            Err(NotInstallable::Managed {
                manager: Manager::WinGet
            })
        );
        assert_eq!(
            Manager::WinGet.update_command(),
            Some("winget upgrade Matteo842.SaveState")
        );
    }

    #[test]
    fn the_store_updates_its_own_package() {
        for exe in [
            r"C:\Program Files\WindowsApps\Matteo842.SaveState_4.0.0.0_x64__ys6p6wycj15f8\SaveState.exe",
            r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\Matteo842.SaveState_ys6p6wycj15f8\SaveState.exe",
        ] {
            assert_eq!(
                detect_for(Path::new(exe), &view(&no_env), Os::Windows),
                Err(NotInstallable::Managed {
                    manager: Manager::MicrosoftStore
                })
            );
        }
        assert_eq!(Manager::MicrosoftStore.update_command(), None);
    }

    #[test]
    fn development_builds_and_other_names_are_not_replaced() {
        let dir = tempfile::tempdir().expect("dir");
        let gui = program(dir.path(), "savestate-gui.exe");
        assert!(matches!(
            detect_for(&gui, &view(&no_env), Os::Windows),
            Err(NotInstallable::NotARelease { .. })
        ));
        let plain = program(dir.path(), "savestate-gui");
        assert!(matches!(
            detect_for(&plain, &view(&no_env), Os::Linux),
            Err(NotInstallable::NotARelease { .. })
        ));
        assert_eq!(
            detect_for(&plain, &view(&no_env), Os::Other),
            Err(NotInstallable::UnsupportedSystem)
        );
    }

    #[test]
    fn a_missing_program_is_reported() {
        let dir = tempfile::tempdir().expect("dir");
        let exe = dir.path().join("SaveState.exe");
        assert!(matches!(
            detect_for(&exe, &view(&no_env), Os::Windows),
            Err(NotInstallable::Missing { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn differs_from_3x_read_only_folder_is_tested_by_writing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("dir");
        let image = program(dir.path(), "SaveState.AppImage");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).expect("chmod");
        let result = detect_for(&image, &view(&no_env), Os::Linux);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        // root can write anywhere; the check is only meaningful for users.
        if running_as_root() {
            return;
        }
        assert!(matches!(result, Err(NotInstallable::ReadOnly { .. })));
    }

    #[cfg(unix)]
    fn running_as_root() -> bool {
        std::env::var("USER").is_ok_and(|user| user == "root")
    }
}
