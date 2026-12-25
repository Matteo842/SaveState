//! Launcher scripts that back up a profile when a game closes (3.x
//! `generate_playnite_script` and `generate_heroic_script`).
//!
//! - Playnite: one PowerShell line the user pastes into the game's
//!   "Script to execute after exiting a game".
//! - Heroic: a script file the user picks in the game's settings, kept in
//!   `<backup folder>/.savestate/scripts/savestate_backup_<name>.bat` (or
//!   `.sh` on Linux).
//!
//! For plain names the text is byte for byte what 3.x wrote, so scripts
//! already pasted or picked keep working. Characters that broke the 3.x
//! scripts are escaped (tests `differs_from_3x_*`).

use std::io;
use std::path::{Path, PathBuf};

use crate::exe::BACKUP_ARG;
use crate::quote::{batch_text, powershell_double, powershell_single, sh_double, windows_arg};
use crate::shortcut::sanitize_shortcut_filename;

/// Where the Heroic scripts go, inside the backup folder (as 3.x).
pub const SCRIPTS_DIR: [&str; 2] = [".savestate", "scripts"];

/// The script language: the system the script runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptOs {
    /// `.bat` for `cmd.exe`.
    Windows,
    /// `.sh` for `bash`.
    Unix,
}

impl ScriptOs {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// The Playnite line (PowerShell): starts the program hidden with
/// `--backup "<profile>"`.
pub fn playnite_script(exe: &Path, profile: &str) -> String {
    let arguments = format!("{BACKUP_ARG} {}", windows_arg(profile));
    format!(
        "Start-Process -FilePath \"{}\" -ArgumentList '{}' -WindowStyle Hidden",
        powershell_double(&exe.to_string_lossy()),
        powershell_single(&arguments)
    )
}

/// One Heroic script, ready to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroicScript {
    /// `savestate_backup_<name>.bat` / `.sh`.
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// The Heroic script of `profile`.
///
/// Windows: `cmd.exe` reads a batch file in the console code page (850 on
/// an Italian Windows), so 3.x's file, written in the ANSI code page
/// (1252), turned `Pokémon` into `PokÚmon` and the backup found no
/// profile. A name or path that is not plain ASCII now gets
/// `chcp 65001 >nul` and the file is UTF-8.
pub fn heroic_script(exe: &Path, profile: &str, os: ScriptOs) -> HeroicScript {
    let safe = sanitize_shortcut_filename(profile);
    let exe_text = exe.to_string_lossy();
    match os {
        ScriptOs::Windows => {
            let start = format!(
                "start \"\" /B \"{}\" {BACKUP_ARG} {}",
                batch_text(&exe_text),
                batch_text(&windows_arg(profile))
            );
            let mut text = String::from("@echo off\r\n");
            if !(exe_text.is_ascii() && profile.is_ascii()) {
                text.push_str("chcp 65001 >nul\r\n");
            }
            text.push_str(&start);
            text.push_str("\r\n");
            HeroicScript {
                file_name: format!("savestate_backup_{safe}.bat"),
                bytes: text.into_bytes(),
            }
        }
        ScriptOs::Unix => HeroicScript {
            file_name: format!("savestate_backup_{safe}.sh"),
            bytes: format!(
                "#!/bin/bash\n\"{}\" {BACKUP_ARG} \"{}\" &\n",
                sh_double(&exe_text),
                sh_double(profile)
            )
            .into_bytes(),
        },
    }
}

/// The scripts folder of a backup folder.
pub fn scripts_dir(backup_root: &Path) -> PathBuf {
    SCRIPTS_DIR
        .iter()
        .fold(backup_root.to_path_buf(), |dir, part| dir.join(part))
}

/// Writes the script into `dir` (created when missing), replacing an old
/// one, executable on Linux. Returns its path.
///
/// # Errors
/// The folder or the file cannot be written.
pub fn write_heroic_script(dir: &Path, script: &HeroicScript) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(&script.file_name);
    crate::fsx::write_replace(&path, &script.bytes)?;
    if Path::new(&script.file_name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("sh"))
    {
        crate::fsx::make_executable(&path)?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN_EXE: &str = r"C:\Apps\SaveState\SaveState.exe";

    fn text(script: &HeroicScript) -> String {
        String::from_utf8(script.bytes.clone()).expect("utf-8")
    }

    #[test]
    fn playnite_as_3x() {
        assert_eq!(
            playnite_script(Path::new(WIN_EXE), "Hollow Knight"),
            r#"Start-Process -FilePath "C:\Apps\SaveState\SaveState.exe" -ArgumentList '--backup "Hollow Knight"' -WindowStyle Hidden"#
        );
    }

    #[test]
    fn differs_from_3x_playnite_quotes_are_escaped() {
        // 3.x: `-ArgumentList '--backup "Assassin's Creed"'` ended the
        // PowerShell string at the apostrophe (a syntax error in Playnite).
        assert_eq!(
            playnite_script(Path::new(r"C:\$Apps\SaveState.exe"), "Assassin's Creed"),
            r#"Start-Process -FilePath "C:\`$Apps\SaveState.exe" -ArgumentList '--backup "Assassin''s Creed"' -WindowStyle Hidden"#
        );
    }

    #[test]
    fn heroic_as_3x() {
        let bat = heroic_script(Path::new(WIN_EXE), "Hollow Knight", ScriptOs::Windows);
        assert_eq!(bat.file_name, "savestate_backup_Hollow Knight.bat");
        assert_eq!(
            text(&bat),
            "@echo off\r\nstart \"\" /B \"C:\\Apps\\SaveState\\SaveState.exe\" --backup \"Hollow Knight\"\r\n"
        );
        let sh = heroic_script(
            Path::new("/home/me/SaveState.AppImage"),
            "Zelda: BotW",
            ScriptOs::Unix,
        );
        assert_eq!(sh.file_name, "savestate_backup_Zelda BotW.sh");
        assert_eq!(
            text(&sh),
            "#!/bin/bash\n\"/home/me/SaveState.AppImage\" --backup \"Zelda: BotW\" &\n"
        );
    }

    #[test]
    fn differs_from_3x_heroic_batch_percent_and_non_ascii() {
        // `%` is expanded by cmd.exe even between quotes.
        let bat = heroic_script(Path::new(WIN_EXE), "100% Juice", ScriptOs::Windows);
        assert!(text(&bat).contains("--backup \"100%% Juice\"\r\n"));
        // 3.x wrote cp1252 bytes that cmd.exe read in the OEM code page.
        let bat = heroic_script(Path::new(WIN_EXE), "Pokémon", ScriptOs::Windows);
        assert_eq!(
            text(&bat),
            "@echo off\r\nchcp 65001 >nul\r\nstart \"\" /B \"C:\\Apps\\SaveState\\SaveState.exe\" --backup \"Pokémon\"\r\n"
        );
    }

    #[test]
    fn differs_from_3x_heroic_shell_characters_are_escaped() {
        // 3.x: `"$Juice"` was expanded by bash to an empty word.
        let sh = heroic_script(Path::new("/opt/SaveState"), "Price $5 `x`", ScriptOs::Unix);
        assert_eq!(
            text(&sh),
            "#!/bin/bash\n\"/opt/SaveState\" --backup \"Price \\$5 \\`x\\`\" &\n"
        );
    }

    #[test]
    fn write_creates_the_folder_and_replaces() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scripts = scripts_dir(dir.path());
        assert!(scripts.ends_with(Path::new(".savestate").join("scripts")));
        let script = heroic_script(Path::new("/opt/SaveState"), "Celeste", ScriptOs::Unix);
        let path = write_heroic_script(&scripts, &script).expect("write");
        write_heroic_script(&scripts, &script).expect("again");
        assert_eq!(std::fs::read(&path).expect("read"), script.bytes);
        assert_eq!(std::fs::read_dir(&scripts).expect("list").count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }
}
