//! Where Steam is installed, as Windows records it: the `SteamPath` and
//! `InstallPath` values of `Software\Valve\Steam` (3.x
//! `_find_steam_windows`). Read only: nothing here writes the registry.
//! Which value wins is decided by `ss_sources::steam::steam_path_windows`.

/// The `Software\Valve\Steam` values of one registry hive. A value is
/// `None` when it is missing or is not text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamKeyValues {
    pub steam_path: Option<String>,
    pub install_path: Option<String>,
}

/// The Steam key of `HKEY_CURRENT_USER` and of `HKEY_LOCAL_MACHINE`, in
/// that order; `None` where the key does not exist. Always `(None, None)`
/// outside Windows.
pub fn steam_registry() -> (Option<SteamKeyValues>, Option<SteamKeyValues>) {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        let read = |hive| {
            let key = RegKey::predef(hive)
                .open_subkey_with_flags(r"Software\Valve\Steam", KEY_READ)
                .ok()?;
            Some(SteamKeyValues {
                steam_path: key.get_value("SteamPath").ok(),
                install_path: key.get_value("InstallPath").ok(),
            })
        };
        (read(HKEY_CURRENT_USER), read(HKEY_LOCAL_MACHINE))
    }
    #[cfg(not(windows))]
    {
        (None, None)
    }
}
