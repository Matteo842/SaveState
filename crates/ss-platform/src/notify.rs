//! Native notifications, only where SaveState's own notification window
//! cannot work (`02-architettura-rust.md` §7.4): on Wayland an application
//! cannot place a window in a screen corner, so there the freedesktop
//! notification service shows the backup result. Everywhere else the
//! custom stacked notifications of the window program are used (phase 5).
//!
//! Small on purpose: `notify-send` (libnotify), else `gdbus` calling
//! `org.freedesktop.Notifications.Notify`, both with the host environment
//! of [`crate::open::host_env`]. No D-Bus library is linked.

use std::ffi::OsString;
use std::path::PathBuf;

/// True in a Wayland session (`WAYLAND_DISPLAY` set, or
/// `XDG_SESSION_TYPE=wayland`).
pub fn is_wayland(var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    var("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || var("XDG_SESSION_TYPE").is_some_and(|v| v.eq_ignore_ascii_case("wayland"))
}

/// One notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// Image file or theme icon name; empty = none.
    pub icon: String,
    /// Shown for this long (milliseconds).
    pub timeout_ms: u32,
}

/// The body as servers read it: many take a small markup, so `&`, `<` and
/// `>` are written as entities.
fn body_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A `GVariant` string literal for `gdbus` (single quotes, `\` and `'`
/// escaped).
fn gvariant_string(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The commands to try, in order, for the programs `which` finds.
pub fn notify_commands(
    note: &Notification,
    which: &dyn Fn(&str) -> Option<PathBuf>,
) -> Vec<(PathBuf, Vec<OsString>)> {
    let mut commands = Vec::new();
    let body = body_markup(&note.body);
    if let Some(program) = which("notify-send") {
        let mut args: Vec<OsString> = vec![
            "--app-name=SaveState".into(),
            format!("--expire-time={}", note.timeout_ms).into(),
        ];
        if !note.icon.is_empty() {
            args.push(format!("--icon={}", note.icon).into());
        }
        // `--` so a title starting with `-` is not an option.
        args.extend(["--".into(), note.title.clone().into(), body.clone().into()]);
        commands.push((program, args));
    }
    if let Some(program) = which("gdbus") {
        let args = [
            "call",
            "--session",
            "--dest",
            "org.freedesktop.Notifications",
            "--object-path",
            "/org/freedesktop/Notifications",
            "--method",
            "org.freedesktop.Notifications.Notify",
        ]
        .into_iter()
        .map(String::from)
        .chain([
            gvariant_string("SaveState"),
            "0".to_owned(),
            gvariant_string(&note.icon),
            gvariant_string(&note.title),
            gvariant_string(&body),
            "[]".to_owned(),
            "{}".to_owned(),
            note.timeout_ms.to_string(),
        ])
        .map(OsString::from)
        .collect();
        commands.push((program, args));
    }
    commands
}

/// Shows the notification. Returns `false` when no command worked (the
/// caller then only logs the result).
pub fn send_native(note: &Notification) -> bool {
    #[cfg(not(windows))]
    {
        let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let env = crate::open::host_env(&env);
        notify_commands(note, &which_path)
            .iter()
            .any(|(program, args)| {
                std::process::Command::new(program)
                    .args(args)
                    .env_clear()
                    .envs(env.iter().map(|(k, v)| (k, v)))
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success())
            })
    }
    #[cfg(windows)]
    {
        let _ = note;
        false
    }
}

#[cfg(not(windows))]
pub(crate) fn which_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    ["/usr/bin", "/bin"]
        .map(PathBuf::from)
        .into_iter()
        .chain(std::env::split_paths(&path))
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> Notification {
        Notification {
            title: "-Backup done".to_owned(),
            body: "Tom & Jerry's <save>".to_owned(),
            icon: "/home/me/icon.png".to_owned(),
            timeout_ms: 5000,
        }
    }

    #[test]
    fn wayland_detection() {
        let wayland = |name: &str| (name == "WAYLAND_DISPLAY").then(|| "wayland-0".into());
        assert!(is_wayland(&wayland));
        let session = |name: &str| (name == "XDG_SESSION_TYPE").then(|| "Wayland".into());
        assert!(is_wayland(&session));
        let x11 = |name: &str| (name == "XDG_SESSION_TYPE").then(|| "x11".into());
        assert!(!is_wayland(&x11));
    }

    #[test]
    fn commands_for_both_helpers() {
        let all = |name: &str| Some(PathBuf::from("/usr/bin").join(name));
        let commands = notify_commands(&note(), &all);
        assert_eq!(commands.len(), 2);
        let (program, args) = &commands[0];
        assert!(program.ends_with("notify-send"));
        assert_eq!(
            args[args.len() - 3..],
            [
                OsString::from("--"),
                OsString::from("-Backup done"),
                OsString::from("Tom &amp; Jerry's &lt;save&gt;")
            ]
        );
        let (_, args) = &commands[1];
        assert!(args.contains(&OsString::from("'Tom &amp; Jerry\\'s &lt;save&gt;'")));
        assert_eq!(args.last(), Some(&OsString::from("5000")));
        let none = |_: &str| None;
        assert_eq!(notify_commands(&note(), &none).len(), 0);
    }
}
