//! Whether the desktop shows tray icons. Windows always does. On Linux a
//! panel must offer the `StatusNotifierWatcher` service (KDE, Cinnamon,
//! Xfce; GNOME only with an extension): without it an icon is made but
//! nobody shows it, so a window hidden "in the tray" could not be reached.
//!
//! Asked with `gdbus`, else `busctl`, as in [`crate::notify`]: no D-Bus
//! library is linked. When nobody answers, there is no tray.

use std::path::PathBuf;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// The commands to try, in order, for the programs `which` finds. Each one
/// prints `true` when the service runs.
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "tested everywhere")
)]
fn question(which: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<(PathBuf, Vec<&'static str>)> {
    let gdbus = which("gdbus").map(|program| {
        let args = vec![
            "call",
            "--session",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.NameHasOwner",
            WATCHER,
        ];
        (program, args)
    });
    let busctl = which("busctl").map(|program| {
        let args = vec![
            "--user",
            "call",
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            "s",
            WATCHER,
        ];
        (program, args)
    });
    gdbus.into_iter().chain(busctl).collect()
}

/// True when a tray icon can be seen now. Panels may start after SaveState
/// (start with the system), so ask again each time it matters.
pub fn is_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        let env: Vec<_> = std::env::vars_os().collect();
        let env = crate::open::host_env(&env);
        question(&crate::notify::which_path)
            .into_iter()
            .filter_map(|(program, args)| {
                std::process::Command::new(program)
                    .args(args)
                    .env_clear()
                    .envs(env.iter().map(|(k, v)| (k, v)))
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .output()
                    .ok()
                    .filter(|output| output.status.success())
            })
            .any(|output| String::from_utf8_lossy(&output.stdout).contains("true"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        cfg!(windows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_helpers_ask_for_the_same_service() {
        let all = |name: &str| Some(PathBuf::from("/usr/bin").join(name));
        let commands = question(&all);
        assert_eq!(commands.len(), 2);
        assert!(
            commands
                .iter()
                .all(|(_, args)| args.last() == Some(&WATCHER))
        );
        // Neither is installed: nobody to ask.
        assert_eq!(question(&|_| None).len(), 0);
    }

    #[test]
    fn asking_never_fails() {
        // Windows always has a tray; elsewhere it depends on the desktop.
        assert!(is_available() || !cfg!(windows));
    }
}
