//! What the game launchers wrote in the Windows registry: the values
//! `ss_sources::stores` reads the installed games from. Read only: nothing
//! here writes the registry.

use ss_sources::py::Environ;
use ss_sources::stores::LauncherPlaces;

/// The places of the launchers of this computer. Empty outside Windows
/// (there the games come from Steam and Heroic), and when `environ` is not
/// the one of the user (a sandbox with its own `APPDATA`): the registry
/// would describe another computer than the one that is looked at.
pub fn launcher_places(environ: &Environ) -> LauncherPlaces {
    #[cfg(windows)]
    {
        if windows::is_the_users(environ) {
            return windows::read(environ);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = environ;
    }
    LauncherPlaces::default()
}

#[cfg(windows)]
mod windows {
    use ss_sources::py::Environ;
    use ss_sources::stores::{LauncherPlaces, RegistryKey};
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::{HKEY, RegKey};

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    /// `APPDATA` is the real roaming folder of the user.
    pub fn is_the_users(environ: &Environ) -> bool {
        let real = open(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
            0,
        )
        .and_then(|key| key.get_value::<String, _>("AppData").ok());
        let (Some(here), Some(real)) = (environ.get("APPDATA"), real) else {
            return false;
        };
        here.trim_end_matches('\\')
            .eq_ignore_ascii_case(real.trim_end_matches('\\'))
    }

    pub fn read(environ: &Environ) -> LauncherPlaces {
        let machine = |path: &str, names: &[&str]| {
            // The launchers are 32-bit programs, some games are not.
            let mut keys = below(HKEY_LOCAL_MACHINE, path, KEY_WOW64_32KEY, names);
            keys.extend(below(HKEY_LOCAL_MACHINE, path, KEY_WOW64_64KEY, names));
            keys
        };
        let program = ["DisplayName", "InstallLocation", "UninstallString"];
        let mut uninstall = machine(UNINSTALL, &program);
        uninstall.extend(below(HKEY_CURRENT_USER, UNINSTALL, 0, &program));
        LauncherPlaces {
            gog: machine(
                r"SOFTWARE\GOG.com\Games",
                &["gameName", "gameID", "path", "dependsOn"],
            ),
            ubisoft: machine(r"SOFTWARE\Ubisoft\Launcher\Installs", &["InstallDir"]),
            ea: machine(r"SOFTWARE\EA Games", &["DisplayName", "Install Dir"]),
            uninstall,
            epic_data: epic_data(environ),
            playnite: playnite(),
            drives: ('C'..='Z')
                .map(|letter| format!("{letter}:\\"))
                .filter(|root| std::path::Path::new(root).exists())
                .collect(),
        }
    }

    fn open(hive: HKEY, path: &str, view: u32) -> Option<RegKey> {
        RegKey::predef(hive)
            .open_subkey_with_flags(path, KEY_READ | view)
            .ok()
    }

    /// The keys inside `path`, with the values called `names`.
    fn below(hive: HKEY, path: &str, view: u32, names: &[&str]) -> Vec<RegistryKey> {
        let Some(parent) = open(hive, path, view) else {
            return Vec::new();
        };
        parent
            .enum_keys()
            .flatten()
            .filter_map(|name| {
                let key = parent.open_subkey_with_flags(&name, KEY_READ | view).ok()?;
                let values = names
                    .iter()
                    .filter_map(|name| {
                        let value = key.get_value::<String, _>(name).ok()?;
                        Some(((*name).to_owned(), value))
                    })
                    .collect();
                Some(RegistryKey { name, values })
            })
            .collect()
    }

    /// The folder the Epic launcher wrote in the registry, else its usual
    /// one.
    fn epic_data(environ: &Environ) -> Option<String> {
        let path = r"SOFTWARE\Epic Games\EpicGamesLauncher";
        open(HKEY_LOCAL_MACHINE, path, KEY_WOW64_32KEY)
            .and_then(|key| key.get_value::<String, _>("AppDataPath").ok())
            .filter(|folder| std::path::Path::new(folder).is_dir())
            .or_else(|| {
                let data = environ.get_non_empty("PROGRAMDATA")?;
                Some(format!(r"{data}\Epic\EpicGamesLauncher\Data"))
            })
    }

    /// The program that opens the `playnite://` links: also a portable
    /// Playnite writes itself there. The value is `"<program>" --uridata "%1"`.
    fn playnite() -> Option<String> {
        let path = r"Software\Classes\playnite\shell\open\command";
        let command: String = open(HKEY_CURRENT_USER, path, 0)?.get_value("").ok()?;
        let program = command.strip_prefix('"')?.split('"').next()?;
        Some(program.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_appdata_gets_nothing_of_this_computer() {
        let environ = Environ::from_pairs([("APPDATA", r"C:\sandbox\appdata")]);
        assert_eq!(launcher_places(&environ), LauncherPlaces::default());
    }
}
