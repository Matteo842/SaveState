//! The game's program for the automatic backup "when the game is closed":
//! which one belongs to a profile, and the running programs the editor
//! offers (3.x `_detect_profile_process_name`, `process_watch_utils.py` and
//! the blacklist in `config.py`).

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_model::Profile;
use ss_platform::game_icon::main_program;
use ss_platform::process::ProcessList;
use ss_sources::desktop::{exec_program, parse_desktop_entry};
use ss_sources::lnk::ShellLink;
use ss_sources::py::Environ;

use crate::drop::{GAME_EXECUTABLE, GAME_INSTALL_DIR};
use crate::emulators::EMULATOR_EXECUTABLE;
use crate::error::ServiceError;

/// Programs that are never the game: the 3.x list, in lower case.
///
/// `*` stands for any text, at the start, at the end or both; `.exe` is
/// not part of the name. 3.x looked for each word anywhere in the name, so
/// `rog` (ASUS tools) hid `RogueLegacy.exe`, `signal` hid `Signalis.exe`,
/// `sync` hid anything with those letters (test
/// `differs_from_3x_a_game_is_not_hidden_by_part_of_its_name`). Words that
/// are also found in game names are whole names or beginnings here.
#[rustfmt::skip]
const NOT_GAMES: &[&str] = &[
    // SaveState itself.
    "savestate*",
    // Windows core, session, shell.
    "system", "system idle process", "[system process]", "registry", "memcompression",
    "memory compression", "idle", "secure system", "svchost", "csrss", "lsass", "lsaiso", "smss",
    "wininit", "winlogon", "dwm", "explorer", "sihost", "taskhost*", "taskmgr", "fontdrvhost",
    "dashost", "runtimebroker", "dllhost", "conhost", "ctfmon", "unsecapp", "audiodg", "wlanext",
    "wmiapsrv", "wmiprvse", "wudfhost", "wslservice", "wslhost", "wslrelay", "useroobebroker",
    "applicationframehost", "textinputhost", "searchapp", "searchhost", "searchfilterhost",
    "searchindexer", "searchprotocolhost", "startmenuexperiencehost", "securityhealth*",
    "spoolsv", "services", "windowspackagemanagerserver", "openconsole", "comppkgsrv",
    "crashpad_handler", "crashhelper", "startupchecking*", "systemsettings*", "lockapp",
    "shellexperiencehost", "backgroundtaskhost", "smartscreen", "rundll32", "widgets",
    "widgetservice",
    // Xbox Game Bar and Game DVR (they start with a game).
    "gamebar*", "xboxgamebar*", "xboxgameoverlay*", "gamingoverlay*", "gamedvr*", "bcastdvr*",
    "xboxpcapp*", "xboxapp*", "xbox", "xboxgip*", "xboxnet*",
    // Windows Update and maintenance.
    "tiworker", "trustedinstaller", "wermgr", "werfault*", "msiexec", "usoclient",
    "usocoreworker", "mousocoreworker", "setuphost", "sedlauncher", "sedsvc", "compattelrunner",
    "wsappx",
    // Tools of computer and motherboard makers.
    "armoury*", "asus*", "atkex*", "aisuite*", "ai suite*", "rog", "rog live*", "roglive*",
    "gameturbo*", "acpowernotification", "sonicstudio*", "nahimic*",
    // Graphics, chipset and audio drivers.
    "nvcontainer", "nvdisplay*", "nvidia*", "nvsphelper*", "nvbroadcast*", "amd3d*", "amdfendr*",
    "amddvr*", "amdrsserv*", "radeonsoftware", "rtkaud*", "realtek*", "igfx*", "jhi_service",
    "dsaservice", "dsatray", "dsaupdateservice",
    // Browsers.
    "chrome", "firefox", "msedge*", "opera", "opera_*", "opera gx*", "brave", "bravecrash*",
    "vivaldi", "iexplore", "browser", "*_browser",
    // Adobe.
    "adobe*", "photoshop", "illustrator", "adobe premiere*", "afterfx*", "acrobat*", "acrord*",
    "lightroom*", "indesign", "audition", "animate", "dreamweaver", "ccxprocess", "cclibrary",
    "creative cloud*",
    // Microsoft Office and productivity.
    "office", "officeclicktorun", "officec2r*", "winword", "excel", "powerpnt", "outlook", "olk",
    "onenote*", "teams", "ms-teams*", "skype*", "calculatorapp", "yourphone*", "phoneexperience*",
    "cortana", "onedrive*", "notepad", "notepad++",
    // Editors, terminals, runtimes.
    "cursor", "code", "vscode*", "devenv", "windowsterminal", "pwsh", "powershell*", "cmd", "py",
    "python", "pythonw", "node", "jusched", "jucheck", "java", "javaws", "dotnet", "bash", "sh",
    "zsh", "fish", "mintty", "git", "github*",
    // Chat, social, media.
    "discord*", "spotify*", "slack", "zoom", "telegram*", "whatsapp*", "signal", "twitch*", "vlc",
    "itunes*", "groove*music*",
    // Launchers and their services (not the games).
    "steam", "steamwebhelper", "steamservice", "steamchina", "epicgameslauncher", "epicwebhelper",
    "origin", "originwebhelper*", "eadesktop", "eabackgroundservice", "goggalaxy*",
    "galaxyclient*", "battlenet", "battle.net*", "ubisoft*", "uplay", "uplaywebcore", "upc",
    "gamingservices*", "gameinput*", "googleplaygames*", "hyp", "hyphelper", "playnite*",
    "heroic", "lutris",
    // Recording and streaming.
    "obs", "obs32", "obs64", "streamlabs*",
    // Desktop, input and tuning tools.
    "voicemod*", "wallpaper*", "cloudflare warp", "warp-*", "*vpn*", "powertoys*", "taskbarx",
    "lghub*", "logitech*", "logioptions*", "razer*", "corsair.*", "corsair service*", "icue*",
    "msiafterburner", "*afterburner", "rivatuner*", "rtss*", "fancontrol", "openrgb",
    // Virtual machines.
    "vmware*", "vmnat", "vmnet*", "virtualbox*", "vboxservice", "vboxsvc", "vboxtray",
    "vmcompute", "vmmem*", "vmwp",
    // Antivirus.
    "avp", "avpui", "avast*", "avg", "avgui", "avgsvc*", "kaspersky*", "norton*security*",
    "mcafee*", "malwarebytes*", "eset*service*", "egui", "ekrn", "bitdefender*", "windefend*",
    "*defender", "defender*", "mpdefender*", "sophos*", "webroot*",
    // Downloads and cloud folders.
    "idman", "fdm", "utorrent*", "qbittorrent", "transmission-*", "dropbox*", "googledrive*",
    "synctrayzor", "syncthing*", "backblaze*", "megasync*", "pcloud*", "nextcloud*",
    // Assistants and background tools seen on real computers.
    "sandboxie*", "sbiesvc", "sbcommand*", "ezupdt*", "dipawaymode*", "plugin-nm-server",
    "plugins_nms", "nefarius*", "ss_conn_service*", "ctxsvc", "fg64", "gamesdk*", "kpm*",
    "mbhal*", "dramhal*", "aac3572*", "update", "openvoice", "pulseservice", "wenativehost",
    "helperservice", "claude*", "cowork-svc", "codex", "codex-*", "chatgpt*", "copilot*",
    "ollama*",
    // What runs beside a game: crash reporters, anti-cheat, overlays.
    "unitycrashhandler*", "crashreportclient*", "unrealcefsubprocess", "easyanticheat*",
    "battleye*", "beservice*", "eosoverlayrenderer*", "cefsharp*", "qtwebengineprocess",
    // Linux desktops (3.x had no list for them).
    "systemd*", "(sd-pam)", "dbus-*", "pipewire*", "wireplumber", "pulseaudio", "gvfs*", "gnome-*",
    "gsd-*", "gjs", "kwin*", "plasma*", "kded*", "kdeconnect*", "ksmserver", "xdg-*", "xwayland",
    "xorg", "ibus*", "at-spi*", "ssh-agent", "gpg-agent", "konsole", "wineserver*", "winedevice",
    "plugplay", "rpcss", "pressure-vessel*", "pv-*", "srt-*", "reaper",
];

fn matches(pattern: &str, name: &str) -> bool {
    let (open_start, rest) = match pattern.strip_prefix('*') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let (open_end, text) = match rest.strip_suffix('*') {
        Some(text) => (true, text),
        None => (false, rest),
    };
    // One `*` inside: a beginning and something after it.
    if let Some((first, then)) = text.split_once('*') {
        return name
            .strip_prefix(first)
            .is_some_and(|left| left.contains(then));
    }
    match (open_start, open_end) {
        (true, true) => name.contains(text),
        (true, false) => name.ends_with(text),
        (false, true) => name.starts_with(text),
        (false, false) => name == text,
    }
}

/// Whether the editor leaves this program out of the list.
fn is_hidden(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    stem.is_empty() || NOT_GAMES.iter().any(|pattern| matches(pattern, stem))
}

/// The running programs the user can pick as the game, those using the most
/// memory first (a game is usually the largest). 3.x put the use of the
/// graphics card before the memory: that needs Windows performance counters
/// through unsafe calls, and puts the same games on top.
///
/// # Errors
/// This system has no process list, or it cannot be read.
pub fn pickable_programs(processes: &dyn ProcessList) -> Result<Vec<String>, ServiceError> {
    let mut programs = processes.running_programs()?;
    programs.retain(|program| !is_hidden(&program.name));
    programs.sort_by_key(|program| (Reverse(program.memory), program.name.to_lowercase()));
    Ok(programs.into_iter().map(|program| program.name).collect())
}

/// The program name of the profile's game, when the profile says which it
/// is: its program, the main program of its install folder, or its
/// emulator. Shortcuts give the program they start.
pub(crate) fn detected_process(profile: &Profile) -> Option<String> {
    let path = |key: &str| {
        profile
            .extra
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(PathBuf::from)
    };
    let program = path(GAME_EXECUTABLE)
        .or_else(|| main_program(&path(GAME_INSTALL_DIR)?))
        .or_else(|| path(EMULATOR_EXECUTABLE))?;
    let program = started_program(&program)?;
    let name = program.rsplit(['/', '\\']).next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The program a shortcut starts; any other file is the program itself.
fn started_program(path: &Path) -> Option<String> {
    let extension = path
        .extension()
        .map_or_default(|e| e.to_string_lossy().to_lowercase());
    let environ = Environ::from_process();
    match extension.as_str() {
        "lnk" => Some(ShellLink::read(path).ok()?.target(&environ)).filter(|t| !t.is_empty()),
        "desktop" => exec_program(&parse_desktop_entry(path), &environ),
        _ => Some(path.to_string_lossy().into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ss_platform::process::{ProcessError, RunningProgram};

    use super::*;

    struct Fake(Vec<(&'static str, u64)>);

    impl ProcessList for Fake {
        fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
            unreachable!("the picker needs the memory")
        }

        fn running_programs(&self) -> Result<Vec<RunningProgram>, ProcessError> {
            Ok(self
                .0
                .iter()
                .map(|(name, memory)| RunningProgram {
                    name: (*name).to_owned(),
                    memory: *memory,
                })
                .collect())
        }
    }

    #[test]
    fn the_largest_programs_come_first_and_system_ones_are_left_out() {
        let list = Fake(vec![
            ("explorer.exe", 900),
            ("small.exe", 10),
            ("Hades.exe", 4000),
            ("chrome.exe", 5000),
            ("SteamWebHelper.exe", 700),
            ("ASUSCertService.exe", 5),
            ("ProtonVPN.exe", 30),
            ("OfficeClickToRun.exe", 30),
        ]);
        assert_eq!(
            pickable_programs(&list).expect("list"),
            ["Hades.exe", "small.exe"]
        );
    }

    #[test]
    fn differs_from_3x_a_game_is_not_hidden_by_part_of_its_name() {
        // 3.x hid a program when a word of the list was anywhere in its
        // name: rog, signal, sync, asus, eset, warp, opera, excel.
        for game in [
            "RogueLegacy.exe",
            "Signalis.exe",
            "Synced.exe",
            "Pegasus.exe",
            "Reset.exe",
            "Warpips.exe",
            "OperatorGame.exe",
            "Excellence.exe",
            "Transmissions.exe",
        ] {
            assert!(!is_hidden(game), "{game}");
        }
    }

    #[test]
    fn patterns_match_whole_names_beginnings_ends_and_parts() {
        assert!(matches("abc", "abc") && !matches("abc", "abcd"));
        assert!(matches("abc*", "abcd") && !matches("abc*", "xabc"));
        assert!(matches("*abc", "xabc") && !matches("*abc", "abcd"));
        assert!(matches("*abc*", "xabcd"));
        assert!(matches("a*c*", "abcd") && !matches("a*c*", "abd"));
    }
}
