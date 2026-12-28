//! The desktop shortcut that backs up one profile (3.x
//! `create_backup_shortcut`): it starts `SaveState.exe --backup
//! "<profile>"`.
//!
//! Kept from 3.x so old and new shortcuts are interchangeable: the file
//! names (`Backup - <name>.lnk`, `SaveState-Backup-<name>.desktop`), the
//! target (the window program), the arguments, the working folder (the
//! program's folder) and the `.desktop` keys.
//!
//! - Windows: a `.lnk` written by the shell itself ([`crate::lnk_windows`]).
//! - Linux: a `.desktop` file, escaped as the freedesktop specification
//!   says (3.x wrote `Exec=` unquoted: a program path with a space, or a
//!   `%` in the profile name, broke the shortcut).

use std::io;
use std::path::{Path, PathBuf};

use crate::exe::{BACKUP_ARG, working_dir};
use crate::quote::{desktop_exec_arg, desktop_value, windows_arg};

/// 3.x `sanitize_shortcut_filename` fallback when nothing is left of the name.
pub const FALLBACK_FILE_NAME: &str = "profilo_backup";

/// Characters Windows does not allow in file names (the 3.x list).
const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// The part of a file name made from a profile name (3.x
/// `sanitize_shortcut_filename`): the characters Windows forbids are
/// removed, spaces around are trimmed. Control characters are removed
/// too (3.x kept them, and Windows refuses a file name with one).
pub fn sanitize_shortcut_filename(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| !FORBIDDEN.contains(c) && !c.is_control())
        .collect();
    let trimmed = kept.trim();
    if trimmed.is_empty() {
        FALLBACK_FILE_NAME.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Which kind of shortcut file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutKind {
    /// Windows `.lnk`.
    Lnk,
    /// freedesktop `.desktop` (Linux).
    Desktop,
}

impl ShortcutKind {
    /// The kind this system uses.
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Lnk
        } else {
            Self::Desktop
        }
    }
}

/// The file name of the shortcut of `profile`, as 3.x named it.
pub fn shortcut_file_name(profile: &str, kind: ShortcutKind) -> String {
    let safe = sanitize_shortcut_filename(profile);
    match kind {
        ShortcutKind::Lnk => format!("Backup - {safe}.lnk"),
        ShortcutKind::Desktop => format!("SaveState-Backup-{safe}.desktop"),
    }
}

/// The arguments of the shortcut on Windows: `--backup "<profile>"`.
pub fn backup_arguments(profile: &str) -> String {
    format!("{BACKUP_ARG} {}", windows_arg(profile))
}

/// The icon of the shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutIcon {
    /// The first icon inside the program file (Windows `<exe>,0`).
    Program,
    /// An image file (Linux: the PNG from [`crate::icon`]).
    File(PathBuf),
    /// A name from the icon theme (3.x fallback `document-save`).
    Theme(String),
}

/// One backup shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupShortcut {
    /// The window program (see [`crate::exe::app_exe`]).
    pub exe: PathBuf,
    pub profile: String,
    /// The tooltip / `Comment=`, already translated by the caller (3.x:
    /// "Runs the SaveState backup for the profile '{0}'").
    pub description: String,
    pub icon: ShortcutIcon,
}

/// The English description 3.x used (the GUI passes the translated one).
pub fn default_description(profile: &str) -> String {
    format!("Runs the SaveState backup for the profile '{profile}'")
}

/// The `.desktop` file of a shortcut. Same keys and order as 3.x; values
/// escaped as the specification says, and the file ends with a newline.
pub fn desktop_entry(shortcut: &BackupShortcut) -> String {
    let exec = format!(
        "{} {BACKUP_ARG} {}",
        desktop_exec_arg(&shortcut.exe.to_string_lossy(), false),
        desktop_exec_arg(&shortcut.profile, true)
    );
    let icon = match &shortcut.icon {
        // A `.desktop` file cannot point inside a program: theme icon.
        ShortcutIcon::Program => "document-save".to_owned(),
        ShortcutIcon::File(path) => path.to_string_lossy().into_owned(),
        ShortcutIcon::Theme(name) => name.clone(),
    };
    let safe = sanitize_shortcut_filename(&shortcut.profile);
    [
        "[Desktop Entry]".to_owned(),
        "Type=Application".to_owned(),
        format!("Name={}", desktop_value(&format!("Backup {safe}"))),
        format!("Comment={}", desktop_value(&shortcut.description)),
        format!("Exec={}", desktop_value(&exec)),
        format!(
            "Path={}",
            desktop_value(&working_dir(&shortcut.exe).to_string_lossy())
        ),
        "Terminal=false".to_owned(),
        "Categories=Utility;".to_owned(),
        format!("Icon={}", desktop_value(&icon)),
    ]
    .join("\n")
        + "\n"
}

#[derive(Debug, thiserror::Error)]
pub enum ShortcutError {
    #[error("the folder {0} does not exist")]
    FolderMissing(PathBuf),
    #[error("cannot write the shortcut {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Writes the shortcut of `shortcut` into `folder` (normally the desktop,
/// [`desktop_dir`]) and returns its path. An old shortcut with the same
/// name is replaced, as in 3.x.
///
/// # Errors
/// The folder does not exist, or the file cannot be written.
pub fn create_backup_shortcut(
    folder: &Path,
    shortcut: &BackupShortcut,
    kind: ShortcutKind,
) -> Result<PathBuf, ShortcutError> {
    if !folder.is_dir() {
        return Err(ShortcutError::FolderMissing(folder.to_path_buf()));
    }
    let path = folder.join(shortcut_file_name(&shortcut.profile, kind));
    let written = match kind {
        ShortcutKind::Lnk => write_lnk(&path, shortcut),
        ShortcutKind::Desktop => write_desktop_file(&path, &desktop_entry(shortcut)),
    };
    written.map_err(|source| ShortcutError::Write {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

#[cfg(windows)]
fn write_lnk(path: &Path, shortcut: &BackupShortcut) -> io::Result<()> {
    let icon_path = match &shortcut.icon {
        ShortcutIcon::File(file) => file.as_path(),
        ShortcutIcon::Program | ShortcutIcon::Theme(_) => shortcut.exe.as_path(),
    };
    let arguments = backup_arguments(&shortcut.profile);
    let working_dir = working_dir(&shortcut.exe);
    crate::lnk_windows::write_lnk(
        path,
        &crate::lnk_windows::LnkFields {
            target: &shortcut.exe,
            arguments: &arguments,
            working_dir: &working_dir,
            description: &shortcut.description,
            icon_path,
            icon_index: 0,
        },
    )
}

#[cfg(not(windows))]
fn write_lnk(_path: &Path, _shortcut: &BackupShortcut) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Windows shortcuts are written only on Windows",
    ))
}

/// Writes a `.desktop` file through a temporary file and makes it
/// executable (file managers launch only executable desktop files).
fn write_desktop_file(path: &Path, text: &str) -> io::Result<()> {
    crate::fsx::write_replace(path, text.as_bytes())?;
    crate::fsx::make_executable(path)
}

/// The user's desktop folder.
///
/// - Windows: the shell's Desktop folder (also when `OneDrive` moved it).
/// - Linux: `XDG_DESKTOP_DIR` from `user-dirs.dirs` (a localized name such
///   as `~/Scrivania`), else `~/Desktop`.
pub fn desktop_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        dirs::desktop_dir()
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let config_home = ss_sources::flatpak::host_var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let user_dirs = std::fs::read_to_string(config_home.join("user-dirs.dirs")).ok();
        Some(xdg_desktop_dir(&home, user_dirs.as_deref()))
    }
}

/// The desktop folder from the text of `user-dirs.dirs` (the format
/// `xdg-user-dirs-update` writes: `XDG_DESKTOP_DIR="$HOME/Desktop"`).
/// 3.x took `~/Desktop` first when it existed, so on an Italian system
/// that also had an empty `~/Desktop` the shortcut never showed on the
/// real desktop (`~/Scrivania`).
pub fn xdg_desktop_dir(home: &Path, user_dirs: Option<&str>) -> PathBuf {
    let from_config = user_dirs.and_then(|text| {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DESKTOP_DIR=")?;
            let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
            let value = value.replace("\\\"", "\"").replace("\\\\", "\\");
            if let Some(rest) = value.strip_prefix("$HOME") {
                let rest = rest.trim_start_matches('/');
                Some(if rest.is_empty() {
                    home.to_path_buf()
                } else {
                    home.join(rest)
                })
            } else if value.starts_with('/') {
                Some(PathBuf::from(value))
            } else {
                None
            }
        })
    });
    from_config.unwrap_or_else(|| home.join("Desktop"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(exe: &str, profile: &str) -> BackupShortcut {
        BackupShortcut {
            exe: PathBuf::from(exe),
            profile: profile.to_owned(),
            description: default_description(profile),
            icon: ShortcutIcon::File(PathBuf::from("/home/me/.local/share/icons/savestate.png")),
        }
    }

    #[test]
    fn file_names_as_3x() {
        assert_eq!(
            shortcut_file_name("Hollow Knight", ShortcutKind::Lnk),
            "Backup - Hollow Knight.lnk"
        );
        assert_eq!(
            shortcut_file_name("Zelda: BotW", ShortcutKind::Desktop),
            "SaveState-Backup-Zelda BotW.desktop"
        );
        assert_eq!(sanitize_shortcut_filename("  <>  "), FALLBACK_FILE_NAME);
        assert_eq!(sanitize_shortcut_filename(" a/b\\c?d* "), "abcd");
    }

    #[test]
    fn differs_from_3x_control_characters_are_left_out_of_file_names() {
        // 3.x kept them; Windows refuses such a name, so the shortcut
        // could not be written.
        assert_eq!(sanitize_shortcut_filename("Game\tOne\u{7}"), "GameOne");
    }

    #[test]
    fn arguments_as_3x() {
        assert_eq!(
            backup_arguments("Hollow Knight"),
            r#"--backup "Hollow Knight""#
        );
        assert_eq!(backup_arguments("100% Juice"), r#"--backup "100% Juice""#);
    }

    #[test]
    fn differs_from_3x_quote_inside_the_name_is_escaped() {
        // 3.x wrote the name between quotes as it was: a `"` ended the
        // argument early and the backup ran on a profile that does not exist.
        assert_eq!(
            backup_arguments(r#"The "Best" Game"#),
            r#"--backup "The \"Best\" Game""#
        );
    }

    #[test]
    fn desktop_file_as_3x_for_plain_names() {
        let text = desktop_entry(&shortcut("/opt/SaveState/SaveState", "Hollow Knight"));
        assert_eq!(
            text,
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Backup Hollow Knight\n\
             Comment=Runs the SaveState backup for the profile 'Hollow Knight'\n\
             Exec=/opt/SaveState/SaveState --backup \"Hollow Knight\"\n\
             Path=/opt/SaveState\n\
             Terminal=false\n\
             Categories=Utility;\n\
             Icon=/home/me/.local/share/icons/savestate.png\n"
        );
    }

    #[test]
    fn differs_from_3x_desktop_exec_is_quoted_by_the_specification() {
        // 3.x: `Exec=/home/me/My Apps/SaveState --backup "100% Juice"`: the
        // program path split at the space, and `%J` is a field code.
        let text = desktop_entry(&shortcut("/home/me/My Apps/SaveState", "100% $Juice"));
        assert!(
            text.contains("\nExec=\"/home/me/My Apps/SaveState\" --backup \"100%% \\\\$Juice\"\n")
        );
        // 3.x ended the file without a newline.
        assert!(text.ends_with('\n'));
    }

    /// The `.desktop` reader of the drop (`ss-sources`) gets the same
    /// program and arguments back, also for awkward names. (A `%` is left
    /// out: that reader keeps `%%` inside quotes as two characters, while
    /// `GLib` and KDE turn it into one, as the writer here expects.)
    #[test]
    fn desktop_file_reads_back_with_ss_sources() {
        for (exe, profile) in [
            ("/opt/SaveState/SaveState", "Hollow Knight"),
            ("/home/me/My Apps/Save$State", r#"Best "Juice" \ `x` 'y'"#),
            ("/home/me/SaveState.AppImage", "Pokémon\tRosso"),
        ] {
            let text = desktop_entry(&shortcut(exe, profile));
            let entry = ss_sources::desktop::parse_desktop_text(&text);
            let args = ss_sources::desktop::exec_arguments(entry.exec.as_deref().expect("exec"))
                .expect("arguments");
            assert_eq!(args, [exe, "--backup", profile], "{text}");
            assert_eq!(
                entry.path.as_deref(),
                Path::new(exe).parent().and_then(Path::to_str)
            );
        }
    }

    #[test]
    fn missing_folder_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = create_backup_shortcut(
            &dir.path().join("nope"),
            &shortcut("/opt/SaveState", "A"),
            ShortcutKind::Desktop,
        )
        .expect_err("missing");
        assert!(matches!(error, ShortcutError::FolderMissing(_)));
    }

    #[test]
    fn desktop_file_is_written_and_replaced() {
        let dir = tempfile::tempdir().expect("tempdir");
        let first = shortcut("/opt/SaveState/SaveState", "Celeste");
        let path =
            create_backup_shortcut(dir.path(), &first, ShortcutKind::Desktop).expect("written");
        assert_eq!(path, dir.path().join("SaveState-Backup-Celeste.desktop"));
        let mut second = first.clone();
        second.description = "Esegue il backup".to_owned();
        create_backup_shortcut(dir.path(), &second, ShortcutKind::Desktop).expect("replaced");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains("Comment=Esegue il backup\n"));
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }
    }

    #[test]
    fn xdg_desktop_folder() {
        let home = Path::new("/home/me");
        let config = "# written by xdg-user-dirs-update\nXDG_DOWNLOAD_DIR=\"$HOME/Scaricati\"\nXDG_DESKTOP_DIR=\"$HOME/Scrivania\"\n";
        assert_eq!(xdg_desktop_dir(home, Some(config)), home.join("Scrivania"));
        assert_eq!(
            xdg_desktop_dir(home, Some("XDG_DESKTOP_DIR=\"/data/desk\"")),
            Path::new("/data/desk")
        );
        assert_eq!(xdg_desktop_dir(home, None), home.join("Desktop"));
        assert_eq!(
            xdg_desktop_dir(home, Some("XDG_DESKTOP_DIR=\"$HOME/\"")),
            home.to_path_buf()
        );
    }

    #[test]
    fn differs_from_3x_xdg_desktop_wins_over_an_existing_english_folder() {
        // 3.x used ~/Desktop whenever it existed, even when the desktop of
        // the session is ~/Scrivania; 4.0 asks the XDG setting first.
        let home = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(home.path().join("Desktop")).expect("mkdir");
        let config = "XDG_DESKTOP_DIR=\"$HOME/Scrivania\"";
        assert_eq!(
            xdg_desktop_dir(home.path(), Some(config)),
            home.path().join("Scrivania")
        );
    }

    /// The shell writes the `.lnk`; `ss-sources` (the drop reader) reads it
    /// back. Only inside a temporary folder.
    #[cfg(windows)]
    #[test]
    fn lnk_written_by_the_shell_reads_back_with_ss_sources() {
        let dir = tempfile::tempdir().expect("tempdir");
        let exe_dir = dir.path().join("Save State");
        std::fs::create_dir(&exe_dir).expect("mkdir");
        let exe = exe_dir.join("SaveState.exe");
        std::fs::write(&exe, b"MZ").expect("write");
        let link = BackupShortcut {
            exe: exe.clone(),
            profile: "Pokémon \"Rosso\" 100%".to_owned(),
            description: default_description("Pokémon"),
            icon: ShortcutIcon::Program,
        };
        let path = create_backup_shortcut(dir.path(), &link, ShortcutKind::Lnk).expect("lnk");
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("Backup - Pokémon Rosso 100%.lnk")
        );
        let read = ss_sources::lnk::ShellLink::read(&path).expect("read back");
        let environ = ss_sources::py::Environ::default();
        let same = |a: &Path, b: &Path| {
            std::fs::canonicalize(a).expect("a") == std::fs::canonicalize(b).expect("b")
        };
        // The shell may store the target relative to the user folder, which
        // the item-list reader does not resolve; `target` then uses the
        // `LinkInfo` path, as the drop does.
        assert!(same(Path::new(&read.target(&environ)), &exe));
        assert_eq!(read.arguments, r#"--backup "Pokémon \"Rosso\" 100%""#);
        assert!(same(Path::new(&read.working_dir), &exe_dir));
        assert_eq!(read.description, default_description("Pokémon"));
        assert!(same(Path::new(&read.icon_location), &exe));
        assert_eq!(read.icon_index, 0);
    }
}
