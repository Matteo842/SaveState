//! Which program the shortcuts, scripts and the start with the system
//! launch: the SaveState window program (`SaveState.exe`), as in 3.x, so
//! `--backup "<profile>"` and `--minimized` keep working with the same
//! file name and arguments.
//!
//! - Called from the window program itself: that program.
//! - Called from the development command line (`savestate-cli`): the
//!   window program next to it (`SaveState` from a release build,
//!   `savestate-gui` from `cargo build`).
//! - Inside an `AppImage` (Linux): the `.AppImage` file (`$APPIMAGE`), not
//!   the program inside it. That one lives in a temporary mount that is
//!   gone once SaveState closes.
//! - Inside a Flatpak: the script Flatpak makes to start it from outside
//!   ([`ss_sources::flatpak::launcher`]).
//! - From the Microsoft Store: the alias Windows keeps for the package
//!   (`%LOCALAPPDATA%\Microsoft\WindowsApps\<package family>\SaveState.exe`).
//!   The real folder has the version in its name and is gone after an update.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The argument the shortcuts and scripts pass, with the profile name after it.
pub const BACKUP_ARG: &str = "--backup";
/// The argument of the start with the system: stay in the tray.
pub const MINIMIZED_ARG: &str = "--minimized";

/// File names of the window program, release name first.
const APP_NAMES: &[&str] = &["SaveState", "savestate-gui"];

/// Why the window program was not found.
#[derive(Debug, thiserror::Error)]
pub enum AppExeError {
    #[error("cannot tell which program is running: {0}")]
    CurrentExe(#[source] std::io::Error),
    /// The command line runs alone: say where the window program is.
    #[error("the SaveState program (SaveState or savestate-gui) is not next to {0}")]
    NotFound(PathBuf),
}

/// True when `path` names the window program (any case, with or without
/// `.exe`).
pub fn is_app_exe(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let has_exe = path
        .extension()
        .is_none_or(|ext| ext.eq_ignore_ascii_case("exe"));
    has_exe && APP_NAMES.iter().any(|name| stem.eq_ignore_ascii_case(name))
}

/// The Microsoft Store package `program` belongs to, as the "package family"
/// (`Matteo842.SaveState_ys6p6wycj15f8`); `None` outside a package.
/// Windows keeps the packages in
/// `...\WindowsApps\<name>_<version>_<architecture>__<publisher>\`.
pub fn store_package_family(program: &Path) -> Option<String> {
    // Split by hand: a Windows path read on Linux (tests) has `\` inside
    // one component.
    let text = program.to_string_lossy();
    let mut names = text.split(['/', '\\']);
    names.find(|name| name.eq_ignore_ascii_case("WindowsApps"))?;
    let package = names.next()?;
    // A program follows: `package` is a folder.
    names.next()?;
    let (name, rest) = package.split_once('_')?;
    let publisher = rest.rsplit('_').next()?;
    Some(format!("{name}_{publisher}"))
}

/// The alias of the Store package, when the user did not turn it off
/// (Settings > Apps > App execution aliases).
fn store_alias(current_exe: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let family = store_package_family(current_exe)?;
    let alias = PathBuf::from(var("LOCALAPPDATA")?)
        .join("Microsoft")
        .join("WindowsApps")
        .join(family)
        .join(current_exe.file_name()?);
    // Not `is_file`: an alias is a link only the system can follow.
    std::fs::symlink_metadata(&alias).is_ok().then_some(alias)
}

/// The program to launch, given the running program and the environment
/// (`var` reads one variable; tests pass their own).
///
/// # Errors
/// The running program is not the window program and none is next to it.
pub fn app_exe(
    current_exe: &Path,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, AppExeError> {
    if cfg!(target_os = "linux")
        && let Some(appimage) = var("APPIMAGE").map(PathBuf::from)
        && appimage.is_absolute()
    {
        return Ok(appimage);
    }
    if is_app_exe(current_exe) {
        return Ok(store_alias(current_exe, var).unwrap_or_else(|| current_exe.to_path_buf()));
    }
    let folder = current_exe.parent().unwrap_or_else(|| Path::new("."));
    APP_NAMES
        .iter()
        .map(|name| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| AppExeError::NotFound(current_exe.to_path_buf()))
}

/// [`app_exe`] for the running program and the real environment.
///
/// # Errors
/// See [`app_exe`].
pub fn current_app_exe() -> Result<PathBuf, AppExeError> {
    let current = std::env::current_exe().map_err(AppExeError::CurrentExe)?;
    app_exe(&current, &|name| std::env::var_os(name))
}

/// The program that shortcuts, scripts and the start with the system launch:
/// [`current_app_exe`], or in a Flatpak the script that starts it from
/// outside.
///
/// # Errors
/// See [`app_exe`].
pub fn current_launcher() -> Result<PathBuf, AppExeError> {
    ss_sources::flatpak::launcher().map_or_else(current_app_exe, Ok)
}

/// The folder the program starts in: the program's own folder, as 3.x
/// set it (a relative backup folder such as `.` in a portable setup is
/// read from there).
pub fn working_dir(exe: &Path) -> PathBuf {
    exe.parent().map_or_else(PathBuf::new, Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn the_window_program_is_itself() {
        let exe = Path::new("C:/Apps/SaveState/SaveState.exe");
        assert_eq!(app_exe(exe, &no_env).expect("exe"), exe);
        assert!(is_app_exe(Path::new("/opt/savestate-gui")));
        assert!(is_app_exe(Path::new("SAVESTATE.EXE")));
        assert!(!is_app_exe(Path::new("savestate-cli.exe")));
        assert!(!is_app_exe(Path::new("SaveState.dll")));
    }

    #[test]
    fn the_command_line_finds_the_window_program_next_to_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cli = dir
            .path()
            .join(format!("savestate-cli{}", std::env::consts::EXE_SUFFIX));
        assert!(matches!(
            app_exe(&cli, &no_env),
            Err(AppExeError::NotFound(_))
        ));
        let gui = dir
            .path()
            .join(format!("savestate-gui{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&gui, b"").expect("write");
        assert_eq!(app_exe(&cli, &no_env).expect("found"), gui);
        let release = dir
            .path()
            .join(format!("SaveState{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&release, b"").expect("write");
        // The release name is looked for first.
        assert_eq!(app_exe(&cli, &no_env).expect("found"), release);
    }

    #[test]
    fn the_store_package_is_recognised() {
        let family = |path: &str| store_package_family(Path::new(path));
        let expected = Some("Matteo842.SaveState_ys6p6wycj15f8".to_owned());
        assert_eq!(
            family(
                r"C:\Program Files\WindowsApps\Matteo842.SaveState_4.0.0.0_x64__ys6p6wycj15f8\SaveState.exe"
            ),
            expected
        );
        // The alias itself.
        assert_eq!(
            family(
                r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\Matteo842.SaveState_ys6p6wycj15f8\SaveState.exe"
            ),
            expected
        );
        assert_eq!(family(r"C:\Apps\SaveState\SaveState.exe"), None);
        assert_eq!(family(r"C:\WindowsApps\SaveState.exe"), None);
    }

    #[test]
    fn from_the_store_the_alias_is_launched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let local = dir.path().to_path_buf();
        let env = |name: &str| (name == "LOCALAPPDATA").then(|| local.clone().into_os_string());
        let exe = Path::new(
            "C:/Program Files/WindowsApps/Matteo842.SaveState_4.0.0.0_x64__ys6p6wycj15f8/SaveState.exe",
        );
        // The alias is turned off: the program itself.
        assert_eq!(app_exe(exe, &env).expect("exe"), exe);
        let folder = local
            .join("Microsoft")
            .join("WindowsApps")
            .join("Matteo842.SaveState_ys6p6wycj15f8");
        std::fs::create_dir_all(&folder).expect("folder");
        let alias = folder.join("SaveState.exe");
        std::fs::write(&alias, b"").expect("write");
        assert_eq!(app_exe(exe, &env).expect("exe"), alias);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn inside_an_appimage_the_appimage_file_is_launched() {
        let env = |name: &str| {
            (name == "APPIMAGE").then(|| OsString::from("/home/me/SaveState.AppImage"))
        };
        let inside = Path::new("/tmp/.mount_SaveSt1234/usr/bin/SaveState");
        assert_eq!(
            app_exe(inside, &env).expect("exe"),
            Path::new("/home/me/SaveState.AppImage")
        );
    }

    #[test]
    fn working_dir_is_the_program_folder() {
        assert_eq!(
            working_dir(Path::new("/opt/SaveState/SaveState")),
            Path::new("/opt/SaveState")
        );
    }
}
