//! Windows registry values that emulators read (Dolphin keeps the place of
//! its `User` folder there; the real `Documents` folder is there too).
//!
//! The search code never opens the registry itself: the values travel in
//! [`EmuContext::environ`](crate::EmuContext) under the names
//! `registry:<value path>` ([`env_name`]), so tests and parity worlds give
//! their own and the real registry is never read by them.
//! [`EmuContext::from_process`](crate::EmuContext::from_process) reads the
//! real values ([`read_into`]), only when `APPDATA` is the real roaming
//! folder of the user: with `APPDATA` pointed elsewhere (the GUI sandbox)
//! the registry would describe another world than the one searched, so
//! it is left out.

use crate::EmuContext;

/// Dolphin: the `User` folder chosen by the user (or written by Dolphin
/// itself, see `UICommon.cpp` `SetUserDirectory`). `REG_SZ`.
pub const DOLPHIN_USER_CONFIG_PATH: &str = r"HKCU\Software\Dolphin Emulator\UserConfigPath";
/// Dolphin: non-zero = the `User` folder next to the executable. `DWORD`,
/// kept as decimal text.
pub const DOLPHIN_LOCAL_USER_CONFIG: &str = r"HKCU\Software\Dolphin Emulator\LocalUserConfig";
/// The user's `Documents` folder (moved to another drive or to `OneDrive`
/// on many systems). `REG_EXPAND_SZ`: `%USERPROFILE%\Documents`.
pub const DOCUMENTS: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders\Personal";

/// Every value [`read_into`] reads.
pub const VALUES: [&str; 3] = [
    DOLPHIN_USER_CONFIG_PATH,
    DOLPHIN_LOCAL_USER_CONFIG,
    DOCUMENTS,
];

/// The name a registry value has in the context's variables.
pub fn env_name(value: &str) -> String {
    format!("registry:{value}")
}

/// The registry value `value` (one of the constants), `%VAR%` references
/// expanded with the context's variables. `None` when missing or empty.
pub fn get(ctx: &EmuContext, value: &str) -> Option<String> {
    let raw = ctx.environ.get_non_empty(&env_name(value))?;
    Some(expand(ctx, raw))
}

/// `ExpandEnvironmentStrings`: `%NAME%` becomes the variable's value;
/// unknown names stay as they are.
fn expand(ctx: &EmuContext, text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                if let Some(value) = ctx.environ.get(name) {
                    out.push_str(value);
                } else {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Puts the real registry values (and the drive letters,
/// [`places::DRIVES_VAR`](crate::toolbox::places::DRIVES_VAR)) into
/// `environ`, when its `APPDATA` is the user's real roaming folder
/// (`Shell Folders\AppData`).
#[cfg(windows)]
pub fn read_into(environ: &mut ss_sources::py::Environ) {
    use ::winreg::RegKey;
    use ::winreg::enums::HKEY_CURRENT_USER;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let real_appdata: Option<String> = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
        .and_then(|key| key.get_value("AppData"))
        .ok();
    let same = |a: &str, b: &str| {
        a.trim_end_matches('\\')
            .eq_ignore_ascii_case(b.trim_end_matches('\\'))
    };
    match (environ.get("APPDATA"), real_appdata.as_deref()) {
        (Some(env), Some(real)) if same(env, real) => {}
        _ => return,
    }
    // The drives that exist (3.x SameBoy looks for ROM folders on each).
    let drives: Vec<String> = ('C'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| std::path::Path::new(root).exists())
        .collect();
    environ.set(crate::toolbox::places::DRIVES_VAR, &drives.join(";"));
    for value in VALUES {
        let Some((key, name)) = value
            .strip_prefix(r"HKCU\")
            .and_then(|p| p.rsplit_once('\\'))
        else {
            continue;
        };
        let Ok(key) = hkcu.open_subkey(key) else {
            continue;
        };
        let text = key
            .get_value::<String, _>(name)
            .ok()
            .or_else(|| key.get_value::<u32, _>(name).ok().map(|n| n.to_string()));
        if let Some(text) = text {
            environ.set(&env_name(value), &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use ss_sources::py::{Environ, Os};

    use super::*;

    #[test]
    fn values_come_from_the_context() {
        let ctx = EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("USERPROFILE", r"C:\Users\u"),
                (
                    &*env_name(DOCUMENTS),
                    r"%USERPROFILE%\Documents %NOPE% 100%",
                ),
            ]),
        };
        assert_eq!(
            get(&ctx, DOCUMENTS).as_deref(),
            Some(r"C:\Users\u\Documents %NOPE% 100%")
        );
        assert_eq!(get(&ctx, DOLPHIN_USER_CONFIG_PATH), None);
    }
}
