//! What happens when the user drops something on the window: the 3.x
//! `dropEvent` (`gui_components/drop_event_logic.py`) and its helpers in
//! `gui_components/drag_drop_handler.py`, without the windows and dialogs.
//!
//! [`handle_drop`] decides; the caller shows the result. A single game ends
//! in a [`DetectionRequest`]: the input of the save-folder search (3.x:
//! the arguments of `DetectionWorkerThread`). Several files end in a list
//! the user reviews ([`DropOutcome::MultiProfile`]); each line then gives a
//! request through [`analysis_request`].
//!
//! Where 4.0 decides differently from 3.x on purpose, the case is listed
//! with its reason in `KNOWN_DIFFERENCES` of `tests/parity.rs`.

use crate::launcher_url::{is_known_launcher_url, is_steam_url, steam_app_id};
use crate::launchers::{self, LauncherError, LauncherLibrary, LauncherStatus};
use crate::left_out::{self, LeftOut};
use crate::lnk::{ShellLink, expand_windows_vars};
use crate::names::{
    acronym_to_folder_name, multi_drop_item_name, sanitize_profile_name, single_drop_profile_name,
};
use crate::own_shortcut::is_own_shortcut;
use crate::py::{Environ, Os, text};
use crate::steam::InstalledSteamGames;
use crate::{anker, desktop, fsx, url_file};

/// What was dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DropPayload {
    /// The dragged text, if any (a link dragged from a browser).
    pub text: Option<String>,
    /// The dropped items in order.
    pub items: Vec<DroppedItem>,
}

/// One dropped item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DroppedItem {
    /// A local file or folder (path as the window system gives it).
    Local(String),
    /// A link that is not a local file (`steam://rungameid/70`).
    Url(String),
}

/// What an emulator check says about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmulatorStatus {
    Supported(String),
    Unsupported(String),
    NotFound,
}

/// The emulator rules live in `ss-emulators`; this crate only asks.
pub trait EmulatorProbe {
    /// `emulator_manager.is_known_emulator(path)` (the path as dropped; a
    /// shortcut is resolved by the implementation).
    fn known_emulator(&self, path: &str) -> EmulatorStatus;
    /// `emulator_manager.detect_and_find_profiles(target)`: the emulator key
    /// when `target` is a supported emulator.
    fn detect(&self, target: &str) -> Option<String>;
}

/// No emulator is known (tests, and callers without `ss-emulators`).
pub struct NoEmulators;

impl EmulatorProbe for NoEmulators {
    fn known_emulator(&self, _path: &str) -> EmulatorStatus {
        EmulatorStatus::NotFound
    }

    fn detect(&self, _target: &str) -> Option<String> {
        None
    }
}

/// Everything a drop needs to know besides the payload.
pub struct DropContext<'a> {
    /// 3.x `installed_steam_games_dict`.
    pub steam_games: &'a InstalledSteamGames,
    pub emulators: &'a dyn EmulatorProbe,
    pub environ: &'a Environ,
    pub os: Os,
}

/// The input of the save-folder search for one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectionRequest {
    /// Install folder (`None`: unknown; 3.x passed `None`).
    pub game_install_dir: Option<String>,
    /// Name given to the search.
    pub profile_name: String,
    /// The Steam game list goes with the request (3.x passed
    /// `installed_steam_games_dict` instead of `None`).
    pub with_steam_games: bool,
    pub steam_app_id: Option<String>,
    /// The executable (for its icon), or the dropped file.
    pub game_executable: Option<String>,
}

/// One line of the multi-file list: its name and the dropped file (or, for
/// a launcher library, the install folder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileItem {
    pub name: String,
    pub path: String,
}

/// The result of a drop.
#[derive(Debug, Clone, PartialEq)]
pub enum DropOutcome {
    /// Nothing to do, nothing to say.
    Ignored,
    /// A Steam link without a game number ("Invalid Steam URL").
    SteamInvalidUrl,
    /// A Steam link to a game that is not installed ("Steam Game Not Found").
    SteamGameNotInstalled { app_id: String },
    /// "Emulator Recognized": known but not supported.
    UnsupportedEmulator { name: String },
    /// "Launcher Recognized": known but its library is not read.
    UnsupportedLauncher { name: String },
    /// The launcher's database is locked ("Please close Playnite").
    LauncherLocked { launcher: String, db_path: String },
    /// A launcher's games, shown in the list (empty: "No games were found").
    LauncherLibrary(LauncherLibrary),
    /// A supported emulator: `ss-emulators` takes over.
    Emulator {
        key: String,
        file: String,
        target: String,
    },
    /// "Folder Shortcut Not Supported".
    FolderShortcutNotSupported,
    /// "No Executable Found" in the dropped folder.
    NoExecutableInFolder { folder: String },
    /// Several files, all filtered out (emulators, Steam games not
    /// installed).
    NoValidFiles,
    /// "Shortcut Error": the target is empty or missing.
    ShortcutUnresolved { target: String },
    /// "Shortcut Error": the shortcut file cannot be read.
    ShortcutUnreadable { error: String },
    /// "Desktop File Error": no program in `Exec=`, or it does not exist.
    DesktopExecMissing { exec: Option<String> },
    /// "File Type Not Supported".
    FileTypeNotSupported { file_name: String },
    /// A `.url` file that holds no launcher link (a website, or no link at
    /// all). New in 4.0: 3.x made a profile of any `.url` file and
    /// searched saves next to it (test
    /// `differs_from_3x_website_link_is_refused`).
    NotALauncherLink { file_name: String },
    /// Only backup shortcuts made by `SaveState` itself (3.x or 4.0): they
    /// are not games. New in 4.0: 3.x searched the saves of `SaveState`
    /// (test `differs_from_3x_own_shortcuts_are_refused`).
    OwnShortcut { file_names: Vec<String> },
    /// "Path Error": the dropped item or its target does not exist.
    PathNotFound { path: String },
    /// "Profile Name Error": nothing left of the name.
    ProfileNameEmpty,
    /// One game: start the save-folder search.
    Detect(DetectionRequest),
    /// Several files: the list the user reviews.
    MultiProfile { items: Vec<ProfileItem> },
}

/// The extensions a folder scan keeps (3.x `valid_extensions`).
const SCAN_EXTENSIONS: &[&str] = &[
    ".exe",
    ".bat",
    ".com",
    ".lnk",
    ".url",
    ".msi",
    ".appx",
    ".appxbundle",
    ".msix",
    ".msixbundle",
];

fn lower_ends_with(path: &str, suffix: &str) -> bool {
    text::lower(path).ends_with(suffix)
}

fn is_windows_link(path: &str, os: Os) -> bool {
    os == Os::Windows && lower_ends_with(path, ".lnk")
}

/// A shortcut's 4.0 target (see [`ShellLink::target`]).
fn link_target(path: &str, environ: &Environ) -> Option<(ShellLink, String)> {
    let link = ShellLink::read(std::path::Path::new(path)).ok()?;
    let target = link.target(environ);
    Some((link, target))
}

/// The URL inside a `.url` file, `None` when it has none or cannot be read.
fn url_in_file(path: &str) -> Option<String> {
    url_file::read_url_file(std::path::Path::new(path))
}

/// A `.url` file holding the link of a known launcher (Steam, Epic, GOG,
/// Ubisoft, Battle.net, EA). Links to websites are not games.
fn is_launcher_link_file(path: &str) -> bool {
    url_in_file(path).is_some_and(|url| is_known_launcher_url(&url))
}

/// `handle_steam_url_drop`.
fn steam_link_outcome(url: &str, ctx: &DropContext<'_>) -> DropOutcome {
    let Some(app_id) = steam_app_id(url) else {
        return DropOutcome::SteamInvalidUrl;
    };
    match ctx.steam_games.get(&app_id) {
        Some(game) => DropOutcome::Detect(DetectionRequest {
            game_install_dir: Some(game.install_dir.clone()),
            profile_name: game.name.clone(),
            with_steam_games: !ctx.steam_games.is_empty(),
            steam_app_id: Some(app_id),
            game_executable: None,
        }),
        None => DropOutcome::SteamGameNotInstalled { app_id },
    }
}

/// `dropEvent`.
pub fn handle_drop(payload: &DropPayload, ctx: &DropContext<'_>) -> DropOutcome {
    // Steam links first: the dragged text, then each item (a link, or a
    // local `.url` file holding a Steam link).
    let mut steam_url = payload
        .text
        .as_deref()
        .filter(|t| is_steam_url(t))
        .map(str::to_owned);
    if steam_url.is_none() {
        for item in &payload.items {
            match item {
                DroppedItem::Url(url) if is_steam_url(url) => {
                    steam_url = Some(url.clone());
                    break;
                }
                DroppedItem::Url(_) => {}
                DroppedItem::Local(path) => {
                    // 3.x: `url_str.endswith(".url")`, so `GAME.URL` was not
                    // read here (parity: `url-upper-extension`).
                    if lower_ends_with(path, ".url")
                        && let Some(url) = url_in_file(path).filter(|u| is_steam_url(u))
                    {
                        steam_url = Some(url);
                        break;
                    }
                }
            }
        }
    }
    if let Some(url) = steam_url
        && payload.items.len() <= 1
    {
        return steam_link_outcome(&url, ctx);
    }

    let mut files = Vec::new();
    // The backup shortcuts of SaveState among what was dropped.
    let mut own = Vec::new();
    if let [DroppedItem::Local(path)] = payload.items.as_slice() {
        if is_own_shortcut(path) {
            return DropOutcome::OwnShortcut {
                file_names: vec![ctx.os.basename(path).to_owned()],
            };
        }
        if is_windows_link(path, ctx.os)
            && let Some((_, target)) = link_target(path, ctx.environ)
            && fsx::isdir(&target)
        {
            return DropOutcome::FolderShortcutNotSupported;
        }
        if fsx::isdir(path) {
            (files, own) = scan(path, ctx);
            if files.is_empty() && own.is_empty() {
                return DropOutcome::NoExecutableInFolder {
                    folder: path.clone(),
                };
            }
        } else {
            files.push(path.clone());
        }
    } else {
        let mut out = LeftOut::default();
        for item in &payload.items {
            let path = match item {
                DroppedItem::Local(path) => path,
                DroppedItem::Url(url) => {
                    out.add(url, left_out::LINK_WITH_OTHERS);
                    continue;
                }
            };
            if fsx::isdir(path) {
                out.add(path, left_out::FOLDER_WITH_OTHERS);
                continue;
            }
            if is_own_shortcut(path) {
                out.add(path, left_out::OWN_SHORTCUT);
                own.push(ctx.os.basename(path).to_owned());
                continue;
            }
            if is_windows_link(path, ctx.os)
                && let Some((_, target)) = link_target(path, ctx.environ)
                && fsx::isdir(&target)
            {
                out.add(path, left_out::LINK_TO_FOLDER);
                continue;
            }
            files.push(path.clone());
        }
        out.log();
    }
    match files.as_slice() {
        [] if !own.is_empty() => DropOutcome::OwnShortcut { file_names: own },
        [] => DropOutcome::Ignored,
        [file] => single_file(file, ctx),
        _ => multi_files(&files, ctx),
    }
}

/// `_scan_directory_for_executables`: the files at the top of the folder
/// that can start a game.
pub fn scan_folder(folder: &str, ctx: &DropContext<'_>) -> Vec<String> {
    scan(folder, ctx).0
}

/// [`scan_folder`], and the names of the backup shortcuts of `SaveState`:
/// they are not games.
fn scan(folder: &str, ctx: &DropContext<'_>) -> (Vec<String>, Vec<String>) {
    let mut own = Vec::new();
    let Some(names) = fsx::listdir(folder) else {
        tracing::warn!("The folder {folder} cannot be read");
        return (Vec::new(), own);
    };
    let total = names.len();
    let mut out = LeftOut::default();
    let mut found = Vec::new();
    for name in names {
        let item = ctx.os.join(folder, &[&name]);
        ss_log::looking_in(std::path::Path::new(&item));
        if fsx::isdir(&item) {
            out.add(&item, left_out::FOLDER);
            continue;
        }
        if is_own_shortcut(&item) {
            out.add(&item, left_out::OWN_SHORTCUT);
            own.push(name);
            continue;
        }
        let extension = text::lower(ctx.os.splitext(&item).1);
        if ctx.os != Os::Windows {
            if (fsx::is_executable(&item) && fsx::isfile(&item))
                || SCAN_EXTENSIONS.contains(&extension.as_str())
            {
                found.push(item);
            } else {
                out.add(&item, left_out::NOT_A_PROGRAM);
            }
            continue;
        }
        if !SCAN_EXTENSIONS.contains(&extension.as_str()) {
            out.add(&item, left_out::NOT_A_PROGRAM);
            continue;
        }
        if extension == ".lnk" {
            let Some((_, target)) = link_target(&item, ctx.environ) else {
                out.add(&item, left_out::UNREADABLE_LINK);
                continue;
            };
            if fsx::isdir(&target) {
                out.add(&item, left_out::LINK_TO_FOLDER);
                continue;
            }
            let target_extension = text::lower(ctx.os.splitext(&target).1);
            if !SCAN_EXTENSIONS.contains(&target_extension.as_str()) && !fsx::is_executable(&target)
            {
                out.add(&item, left_out::TARGET_NOT_A_PROGRAM);
                continue;
            }
        }
        if extension == ".url" {
            // 3.x could not read links with `%` (Epic) and skipped them
            // (parity: `scans/Games/Scan`).
            let Some(url) = url_in_file(&item) else {
                out.add(&item, left_out::WEBSITE);
                continue;
            };
            if !is_known_launcher_url(&url) {
                out.add(&item, left_out::WEBSITE);
                continue;
            }
            if is_steam_url(&url) {
                let installed = steam_app_id(&url)
                    .and_then(|id| ctx.steam_games.get(&id))
                    .is_some_and(|game| fsx::isdir(&game.install_dir));
                if !installed {
                    out.add(&item, left_out::STEAM_NOT_INSTALLED);
                    continue;
                }
            }
        }
        if ctx.emulators.known_emulator(&item) != EmulatorStatus::NotFound {
            out.add(&item, left_out::EMULATOR);
            continue;
        }
        found.push(item);
    }
    tracing::info!(
        "The folder has {}, {} can start a game",
        ss_log::count(total, "item"),
        found.len()
    );
    out.log();
    (found, own)
}

/// `is_known_launcher` for a dropped file (a shortcut is followed).
fn launcher_status(file: &str, ctx: &DropContext<'_>) -> LauncherStatus {
    if !fsx::exists(file) {
        return LauncherStatus::NotFound;
    }
    let mut target = file.to_owned();
    if is_windows_link(file, ctx.os) {
        match link_target(file, ctx.environ) {
            Some((_, resolved)) if fsx::exists(&resolved) => target = resolved,
            _ => return LauncherStatus::NotFound,
        }
    }
    launchers::known_launcher(&target, ctx.os)
}

/// The target `_check_if_launcher` and `_check_if_emulator` look at: the
/// shortcut's target when it exists, else the file itself.
fn checked_target(file: &str, ctx: &DropContext<'_>) -> String {
    if is_windows_link(file, ctx.os)
        && let Some((_, resolved)) = link_target(file, ctx.environ)
        && fsx::exists(&resolved)
    {
        return resolved;
    }
    file.to_owned()
}

/// Python `str.capitalize()` for the launcher keys (ASCII).
fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

/// The single-file part of `dropEvent`.
fn single_file(file: &str, ctx: &DropContext<'_>) -> DropOutcome {
    if let EmulatorStatus::Unsupported(name) = ctx.emulators.known_emulator(file) {
        return DropOutcome::UnsupportedEmulator { name };
    }
    match launcher_status(file, ctx) {
        LauncherStatus::Unsupported(name) => {
            return DropOutcome::UnsupportedLauncher {
                name: name.to_owned(),
            };
        }
        LauncherStatus::Supported(name) if fsx::exists(file) => {
            let target = checked_target(file, ctx);
            match launchers::detect_and_find_profiles(&target, ctx.os, ctx.environ) {
                Ok(Some(library)) => return DropOutcome::LauncherLibrary(library),
                Ok(None) => {}
                Err(LauncherError::PlayniteLocked { db_path }) => {
                    return DropOutcome::LauncherLocked {
                        launcher: capitalize(name),
                        db_path,
                    };
                }
            }
        }
        LauncherStatus::Supported(_) | LauncherStatus::NotFound => {}
    }
    if fsx::exists(file) {
        let target = checked_target(file, ctx);
        if let Some(key) = ctx.emulators.detect(&target) {
            return DropOutcome::Emulator {
                key,
                file: file.to_owned(),
                target,
            };
        }
    }
    resolve_single_file(file, ctx)
}

/// The `.lnk` part of [`resolve_single_file`]: the shortcut's target (an
/// Anker stub replaced by the game) and the install folder (the working
/// folder when it exists, else the target's folder).
fn resolve_link(
    file: &str,
    ctx: &DropContext<'_>,
) -> Result<(String, Option<String>), DropOutcome> {
    let os = ctx.os;
    let link = ShellLink::read(std::path::Path::new(file)).map_err(|error| {
        DropOutcome::ShortcutUnreadable {
            error: error.to_string(),
        }
    })?;
    let mut resolved = link.target(ctx.environ);
    if resolved.is_empty() || !fsx::exists(&resolved) {
        return Err(DropOutcome::ShortcutUnresolved { target: resolved });
    }
    let mut working_dir = link.working_dir.as_str();
    let icon = expand_windows_vars(&link.icon_location, ctx.environ);
    if let Some(exe) =
        anker::resolve_stub_shortcut(&resolved, &icon, &link.arguments, os, ctx.environ)
    {
        tracing::info!("The shortcut starts a launcher, the game is {exe}");
        resolved = exe;
        working_dir = "";
    }
    let install_dir = link_install_dir(working_dir, &resolved, os, ctx.environ);
    Ok((resolved, install_dir))
}

/// The install folder of a shortcut: its working folder when that exists,
/// else the target's folder, else the target when it is a folder.
///
/// `%VARIABLES%` in the working folder are expanded, as Windows does when
/// it starts the shortcut; 3.x took the text as written, did not find such
/// a folder and fell back to the target's folder.
fn link_install_dir(working_dir: &str, target: &str, os: Os, environ: &Environ) -> Option<String> {
    let working_dir = expand_windows_vars(working_dir, environ);
    if !working_dir.is_empty() && fsx::isdir(&working_dir) {
        Some(os.normpath(&working_dir))
    } else if fsx::isfile(target) {
        Some(os.normpath(&os.dirname(target)))
    } else if fsx::isdir(target) {
        Some(os.normpath(target))
    } else {
        // A target that exists but is neither a file nor a folder (such as
        // a device): 3.x crashed with UnboundLocalError a few lines later;
        // 4.0 goes on without an install folder. No test: such a target
        // cannot be made in a test folder.
        None
    }
}

/// The "fallback" part of the single-file drop: from the file to the
/// target, the install folder and the name.
fn resolve_single_file(file: &str, ctx: &DropContext<'_>) -> DropOutcome {
    let os = ctx.os;
    let mut desktop_name = None;
    let target: String;
    let mut install_dir: Option<String>;
    if is_windows_link(file, os) {
        match resolve_link(file, ctx) {
            Ok((resolved, dir)) => {
                target = resolved;
                install_dir = dir;
            }
            Err(outcome) => return outcome,
        }
    } else if os == Os::Linux && lower_ends_with(file, ".desktop") {
        let entry = desktop::parse_desktop_entry(std::path::Path::new(file));
        desktop_name.clone_from(&entry.name);
        let exec = desktop::exec_program(&entry, ctx.environ);
        let Some(exec) = exec.filter(|e| fsx::exists(e)) else {
            return DropOutcome::DesktopExecMissing {
                exec: desktop::exec_program(&entry, ctx.environ),
            };
        };
        install_dir = desktop::install_dir(&entry, &exec, ctx.environ);
        target = exec;
    } else if os == Os::Linux && fsx::isfile(file) && fsx::is_executable(file) {
        target = file.to_owned();
        install_dir = Some(os.dirname(file));
    } else if lower_ends_with(file, ".url") {
        if !is_launcher_link_file(file) {
            return DropOutcome::NotALauncherLink {
                file_name: os.basename(file).to_owned(),
            };
        }
        target = file.to_owned();
        install_dir = Some(os.normpath(&os.dirname(file)));
    } else if fsx::isfile(file) {
        return DropOutcome::FileTypeNotSupported {
            file_name: os.basename(file).to_owned(),
        };
    } else if fsx::isdir(file) {
        target = file.to_owned();
        install_dir = Some(os.normpath(file));
    } else {
        // The file vanished: 3.x crashed (UnboundLocalError; parity:
        // `file-missing-exe`).
        return DropOutcome::PathNotFound {
            path: file.to_owned(),
        };
    }

    if install_dir.as_deref().is_none_or(str::is_empty) && fsx::exists(&target) {
        if fsx::isfile(&target) {
            let parent = os.dirname(&target);
            if fsx::isdir(&parent) {
                install_dir = Some(os.normpath(&parent));
            }
        } else if fsx::isdir(&target) {
            install_dir = Some(os.normpath(&target));
        }
    }
    if !fsx::exists(&target) {
        return DropOutcome::PathNotFound { path: target };
    }
    if let Some(key) = ctx.emulators.detect(&target) {
        return DropOutcome::Emulator {
            key,
            file: file.to_owned(),
            target,
        };
    }
    let profile_name = single_drop_profile_name(file, desktop_name.as_deref());
    if profile_name.is_empty() {
        return DropOutcome::ProfileNameEmpty;
    }
    DropOutcome::Detect(DetectionRequest {
        game_install_dir: install_dir,
        profile_name,
        with_steam_games: false,
        steam_app_id: None,
        game_executable: Some(target),
    })
}

/// The multi-file part of `dropEvent`.
fn multi_files(files: &[String], ctx: &DropContext<'_>) -> DropOutcome {
    let mut kept = Vec::new();
    let mut out = LeftOut::default();
    for file in files {
        if ctx.emulators.known_emulator(file) != EmulatorStatus::NotFound {
            out.add(file, left_out::EMULATOR);
            continue;
        }
        if lower_ends_with(file, ".url") {
            if !is_launcher_link_file(file) {
                out.add(file, left_out::WEBSITE);
                continue;
            }
            if let Some(app_id) = url_in_file(file).and_then(|url| steam_app_id(&url))
                && ctx.steam_games.get(&app_id).is_none()
            {
                out.add(file, left_out::STEAM_NOT_INSTALLED);
                continue;
            }
        }
        kept.push(ProfileItem {
            name: multi_drop_item_name(file),
            path: file.clone(),
        });
    }
    out.log();
    if kept.is_empty() {
        DropOutcome::NoValidFiles
    } else {
        DropOutcome::MultiProfile { items: kept }
    }
}

/// `_handle_profile_analysis` for one line of the list: `name` is the
/// line's name, `file` its dropped file (or install folder for a launcher
/// library).
pub fn analysis_request(name: &str, file: &str, ctx: &DropContext<'_>) -> DetectionRequest {
    let os = ctx.os;
    let mut detection_name = name.to_owned();
    let mut install_dir: Option<String> = None;
    if os == Os::Linux && lower_ends_with(file, ".desktop") && fsx::isfile(file) {
        let entry = desktop::parse_desktop_entry(std::path::Path::new(file));
        let name = entry.name.as_deref().map(sanitize_profile_name);
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            detection_name = name;
        }
        install_dir = desktop::exec_program(&entry, ctx.environ)
            .and_then(|program| desktop::install_dir(&entry, &program, ctx.environ));
    }
    if install_dir.is_none() {
        if fsx::isfile(file) {
            install_dir = Some(os.normpath(&os.dirname(file)));
        } else if fsx::isdir(file) {
            install_dir = Some(os.normpath(file));
        }
    }
    let mut target = String::new();
    if is_windows_link(file, os) {
        // 3.x read these with WScript.Shell, which lost the characters
        // outside the system code page (parity: `multi-mixed/Unicode ゲーム`).
        if let Ok(link) = ShellLink::read(std::path::Path::new(file)) {
            target = link.target(ctx.environ);
            let icon = expand_windows_vars(&link.icon_location, ctx.environ);
            let icon = format!("{icon},{}", link.icon_index);
            if let Some(exe) =
                anker::resolve_stub_shortcut(&target, &icon, &link.arguments, os, ctx.environ)
            {
                target = exe;
            }
        }
    }
    if !target.is_empty() && fsx::exists(&target) {
        install_dir = Some(os.dirname(&target));
    }
    let mut is_steam = false;
    let mut app_id = None;
    if lower_ends_with(file, ".url")
        && let Some(url) = url_in_file(file)
        && is_steam_url(&url)
    {
        is_steam = true;
        app_id = steam_app_id(&url);
    }
    let mut with_steam_games = false;
    if is_steam
        && let Some(id) = &app_id
        && !ctx.steam_games.is_empty()
    {
        with_steam_games = true;
        if let Some(game) = ctx.steam_games.get(id) {
            install_dir = Some(game.install_dir.clone());
            detection_name.clone_from(&game.name);
        }
    }
    if !is_steam && !detection_name.is_empty() {
        detection_name = acronym_to_folder_name(&detection_name, install_dir.as_deref());
    }
    DetectionRequest {
        game_install_dir: install_dir,
        profile_name: detection_name,
        with_steam_games,
        steam_app_id: if is_steam { app_id } else { None },
        game_executable: Some(if target.is_empty() {
            file.to_owned()
        } else {
            target
        }),
    }
}

/// The lines of a launcher library in the multi-file list (name and
/// install folder).
pub fn launcher_items(library: &LauncherLibrary) -> Vec<ProfileItem> {
    library
        .games
        .iter()
        .map(|game| ProfileItem {
            name: game.name.clone(),
            path: game.path.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drop_items(paths: &[&std::path::Path]) -> DropOutcome {
        let games = InstalledSteamGames::default();
        let environ = Environ::from_pairs([]);
        let ctx = DropContext {
            steam_games: &games,
            emulators: &NoEmulators,
            environ: &environ,
            os: Os::HOST,
        };
        let payload = DropPayload {
            text: None,
            items: paths
                .iter()
                .map(|path| DroppedItem::Local(path.to_string_lossy().into_owned()))
                .collect(),
        };
        handle_drop(&payload, &ctx)
    }

    /// 3.x made a profile of any `.url` file, a website included, and
    /// searched saves in the folder of the link.
    #[test]
    fn differs_from_3x_website_link_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let web = dir.path().join("Website.url");
        let epic = dir.path().join("Epic Game.url");
        let empty = dir.path().join("Empty.url");
        std::fs::write(&web, "[InternetShortcut]\nURL=https://example.com/\n").expect("write");
        std::fs::write(
            &epic,
            "[InternetShortcut]\nURL=com.epicgames.launcher://apps/fn%3Aabc?action=launch\n",
        )
        .expect("write");
        std::fs::write(&empty, "").expect("write");
        for (file, name) in [(&web, "Website.url"), (&empty, "Empty.url")] {
            assert_eq!(
                drop_items(&[file]),
                DropOutcome::NotALauncherLink {
                    file_name: name.to_owned()
                }
            );
        }
        assert!(matches!(drop_items(&[&epic]), DropOutcome::Detect(_)));
        // In a multi-file drop the website is left out of the list.
        let DropOutcome::MultiProfile { items } = drop_items(&[&web, &epic, &empty]) else {
            panic!("expected the list");
        };
        let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["Epic Game"]);
    }

    /// 3.x followed the shortcut and searched the saves of `SaveState`.
    #[test]
    fn differs_from_3x_own_shortcuts_are_refused() {
        use crate::lnk::build::{LnkSpec, lnk_bytes};

        let dir = tempfile::tempdir().expect("temp dir");
        let link = |name: &str, target: &str, arguments: &str| {
            let path = dir.path().join(name);
            let bytes = lnk_bytes(&LnkSpec {
                id_list_target: Some(target.to_owned()),
                arguments: Some(arguments.to_owned()),
                ..LnkSpec::default()
            });
            std::fs::write(&path, bytes).expect("write");
            path
        };
        let program = link(
            "Backup - Celeste.lnk",
            r"C:\Tools\SaveState.exe",
            r#"--backup "Celeste""#,
        );
        let sources = link(
            "Backup - Hades.lnk",
            r"C:\Python\pythonw.exe",
            r#""D:\SaveState\main.py" --backup "Hades""#,
        );
        let linux = dir.path().join("SaveState-Backup-Celeste.desktop");
        std::fs::write(
            &linux,
            "[Desktop Entry]\nType=Application\nName=Backup - Celeste\nExec=/opt/SaveState --backup Celeste\n",
        )
        .expect("write");
        let refused = |names: &[&str]| DropOutcome::OwnShortcut {
            file_names: names.iter().map(|&name| name.to_owned()).collect(),
        };
        assert_eq!(drop_items(&[&program]), refused(&["Backup - Celeste.lnk"]));
        assert_eq!(drop_items(&[&sources]), refused(&["Backup - Hades.lnk"]));
        assert_eq!(
            drop_items(&[&linux]),
            refused(&["SaveState-Backup-Celeste.desktop"])
        );
        // Several together, or a folder with nothing else.
        assert_eq!(
            drop_items(&[&program, &sources]),
            refused(&["Backup - Celeste.lnk", "Backup - Hades.lnk"])
        );
        assert!(matches!(
            drop_items(&[dir.path()]),
            DropOutcome::OwnShortcut { file_names } if file_names.len() == 3
        ));
        // Next to games they are left out: a folder, then several items.
        for name in ["One.exe", "Two.exe"] {
            let game = dir.path().join(name);
            std::fs::write(&game, b"").expect("write");
        }
        let names = |outcome| match outcome {
            DropOutcome::MultiProfile { items } => {
                let mut names: Vec<_> = items.into_iter().map(|item| item.name).collect();
                names.sort();
                names
            }
            other => panic!("expected the list: {other:?}"),
        };
        assert_eq!(names(drop_items(&[dir.path()])), ["One", "Two"]);
        let one = dir.path().join("One.exe");
        let two = dir.path().join("Two.exe");
        assert_eq!(names(drop_items(&[&one, &program, &two])), ["One", "Two"]);
    }

    #[test]
    fn differs_from_3x_working_folder_variables_are_expanded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let game = dir.path().join("Hollow");
        let other = dir.path().join("Bin");
        std::fs::create_dir_all(&game).expect("mkdir");
        std::fs::create_dir_all(&other).expect("mkdir");
        let exe = other.join("game.exe");
        std::fs::write(&exe, b"").expect("write");
        let games = dir.path().to_string_lossy().into_owned();
        let environ = Environ::from_pairs([("GAMES", games.as_str())]);
        let found = link_install_dir(
            r"%GAMES%\Hollow",
            &exe.to_string_lossy(),
            Os::Windows,
            &environ,
        );
        if cfg!(windows) {
            assert_eq!(found, Some(Os::Windows.normpath(&game.to_string_lossy())));
        }
        // An unknown variable stays as written: no such folder, so the
        // target's folder is used.
        let found = link_install_dir(
            r"%NOPE%\Hollow",
            &exe.to_string_lossy(),
            Os::Windows,
            &environ,
        );
        if cfg!(windows) {
            assert_eq!(found, Some(Os::Windows.normpath(&other.to_string_lossy())));
        }
    }
}
