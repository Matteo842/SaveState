//! `RetroArch` (the libretro front end: every system, one "core" per
//! emulator).
//!
//! What `RetroArch` itself does (github.com/libretro/RetroArch, `master`
//! of 2026-12-19, `b94500d`, read on 2026-12-20):
//! - the settings are `retroarch.cfg` (`configuration.c`,
//!   `open_default_config_file`): Windows the executable's folder, then
//!   `%APPDATA%\retroarch.cfg` (directly in `%APPDATA%`,
//!   `fill_pathname_application_data`), none: created next to the
//!   executable; Linux `$XDG_CONFIG_HOME/retroarch` (default
//!   `~/.config/retroarch`), then `~/.retroarch.cfg`; the Flatpak
//!   `org.libretro.RetroArch` has its own `~/.var/app/.../config/retroarch`,
//!   the Steam build keeps it next to the executable; macOS
//!   `~/Library/Application Support/RetroArch/config`, or `config` next to
//!   `RetroArch.app` when `portable.txt` is there;
//! - the file (`libretro-common/file/config_file.c`): one `key = value`
//!   per line, the value in quotes (a quote after an odd run of `\` is
//!   part of it; older files end a Windows folder with `\"`) or up to the
//!   first space; `#` starts a comment outside quotes; the first line of a
//!   key wins; `#include` files add keys after the main ones (not
//!   followed here: `RetroArch` itself writes none);
//! - folders (`configuration.c` `config_load_file`, `config_get_path`): a
//!   leading `:` is the executable's folder, a leading `~` the `HOME`
//!   variable; `default`, an empty value or a folder that does not exist
//!   is the default (`frontend_*_get_env`): Windows `:\saves`,
//!   `:\states`, `:\system`; Linux the same names in the config folder
//!   (`~/.config/retroarch/saves`, ...); macOS `~/Documents/RetroArch/...`
//!   (the folder next to the app when portable);
//! - where a save goes (`runloop.c` `runloop_path_set_redirect`): with
//!   `savefiles_in_content_dir = "true"` **next to the ROM**; else the
//!   saves folder, then the ROM's folder name when
//!   `sort_savefiles_by_content_enable` (default off), then the core's
//!   name (`library_name`: `Snes9x`, `mGBA`, `Beetle PSX HW`, ...) when
//!   `sort_savefiles_enable` (default on). The file is the ROM name
//!   without its last extension plus `.srm`, and `.rtc` for the clock
//!   (`save.c`); the core writes its own files in the same folder
//!   (`<ROM>.1.mcr`, `<ROM>_1.mcd`, `<ROM>.A1.bin`, a `User` folder, ...).
//!   Save states follow the same rules with `savestate_directory`,
//!   `sort_savestates_*` and `savestates_in_content_dir`
//!   (`<ROM>.state`, `.state1`..., `.state.auto`, `.png` thumbnails).
//!
//! Cores that keep saves elsewhere: LRPS2 (PS2) puts the shared memory
//! cards in `<system>/pcsx2/memcards` (`libretro/main.c`, per-game cards in
//! the saves folder); Flycast (Dreamcast) the shared VMUs in
//! `<system>/dc/vmu_save_<port>.bin`.
//!
//! A game in the list is every file of one ROM name in one core folder,
//! save files and save states (3.x backed up the states too). The same
//! game in two cores is one row with a folder choice per core (newest
//! first), as for yuzu folders. A folder the core makes in its folder
//! (`User`, `PSP`) is one entry with the whole folder. Each game on a PS2
//! memory card is its own entry (only its folder on the card is backed
//! up). The profile name is the 3.x one: `<core> - <game>`
//! (`RetroArch - <game>` for files not sorted by core, `PCSX2 - <game>`
//! for memory card games).
//!
//! **Saves next to the ROMs** (`savefiles_in_content_dir`): ROM folders
//! are never scanned (with melonDS in 3.x that froze the PC); the answer
//! is [`EmulatorScan::SavesNextToRoms`] and the GUI asks the user to
//! change the setting.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use ss_model::{EmulatorKey, EmulatorSave};
use ss_ps2mc::MemoryCard;
use ss_sources::py::Os;

use crate::flycast::SHARED_VMU;
use crate::toolbox::{names, notes, places, rom_folder, saves, vmu};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan, RomSaves, Roms};

/// The `RetroArch` adapter of the registry.
pub struct RetroArch;

pub static RETROARCH: RetroArch = RetroArch;

/// The settings file.
pub const CONFIG: &str = "retroarch.cfg";
/// The Flatpak app id (Flathub).
const FLATPAK_ID: &str = "org.libretro.RetroArch";
/// The label (and profile name start) of files not sorted by core, as
/// 3.x named their profiles.
pub const UNSORTED: &str = "RetroArch";
/// The profile name start of games on PS2 memory cards (3.x).
const PS2_PREFIX: &str = "PCSX2";
/// The Flycast core (its folder name, `library_name`).
const FLYCAST: &str = "Flycast";
/// Files that are never saves.
const NOT_SAVES: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];
/// Memory card files whose name ends with the card number
/// (`<ROM>.1.mcr`, `<ROM>_1.mcd`, `<ROM>.A1.bin`).
const CARD_EXTENSIONS: [&str; 5] = ["mcr", "mcd", "bin", "vmu", "vms"];

/// `retroarch.cfg` as `RetroArch` reads it: key → value, the first line of
/// a key wins.
pub fn parse_config(text: &str) -> HashMap<String, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim_start_matches([' ', '\t', '\r']);
        if line.starts_with('#') {
            continue;
        }
        let key_end = line
            .find(|c: char| !c.is_ascii_graphic())
            .unwrap_or(line.len());
        let (key, rest) = line.split_at(key_end);
        if key.is_empty() {
            continue;
        }
        let Some(rest) = rest.trim_start_matches([' ', '\t', '\r']).strip_prefix('=') else {
            continue;
        };
        out.entry(key.to_owned())
            .or_insert_with(|| parse_value(rest));
    }
    out
}

/// The value after `=` (`config_file_extract_value`, with the comment
/// rule of `config_file_strip_comment`).
fn parse_value(rest: &str) -> String {
    let rest = rest.trim_start_matches([' ', '\t', '\r']);
    if let Some(literal) = rest.strip_prefix('"') {
        let (end, escaped) = literal_end(literal);
        let text = &literal[..end.unwrap_or(literal.len())];
        return if escaped {
            unescape(text)
        } else {
            text.to_owned()
        };
    }
    // Not quoted: a `#` ends the line, the value ends at the first space.
    let rest = rest.split('#').next().unwrap_or_default();
    rest.chars().take_while(char::is_ascii_graphic).collect()
}

/// `config_file_literal_end`: the closing quote (a quote after an even
/// run of `\`) and whether there is escaping to undo. A line where every
/// quote is escaped was written before values were escaped (a folder
/// ending in `\`): its first quote closes it, the `\` kept.
fn literal_end(text: &str) -> (Option<usize>, bool) {
    let bytes = text.as_bytes();
    let mut first = None;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'"' {
            continue;
        }
        let run = bytes[..index]
            .iter()
            .rev()
            .take_while(|b| **b == b'\\')
            .count();
        if run % 2 == 0 {
            return (Some(index), first.is_some() || run > 0);
        }
        first.get_or_insert(index);
    }
    (first, false)
}

/// `config_file_unescape`: a run of `\` before a quote or at the end is
/// halved.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut run = 1;
        while chars.peek() == Some(&'\\') {
            chars.next();
            run += 1;
        }
        let keep = if matches!(chars.peek(), None | Some('"')) {
            run / 2
        } else {
            run
        };
        out.extend(std::iter::repeat_n('\\', keep));
    }
    out
}

/// A boolean setting (`config_get_bool`: `true`/`1`, `false`/`0`; any
/// other value keeps the default).
fn flag(config: &HashMap<String, String>, key: &str, default: bool) -> bool {
    match config.get(key).map(String::as_str) {
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        _ => default,
    }
}

/// A `retroarch.cfg` that may be the one in use, and the folder its
/// default `saves`, `states` and `system` are in.
struct Candidate {
    file: PathBuf,
    base: Option<PathBuf>,
}

/// The executable's folder (`:`) of a dropped `RetroArch.app` folder is
/// `Contents/MacOS` inside it.
fn program_dir(exe_dir: Option<&Path>) -> Option<PathBuf> {
    let dir = exe_dir?;
    if dir
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
    {
        return Some(dir.join("Contents").join("MacOS"));
    }
    Some(dir.to_path_buf())
}

/// The folder holding `RetroArch.app` (macOS), from the executable's
/// folder inside it.
fn app_parent(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .ancestors()
        .find(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

/// The Linux config folder `RetroArch` uses when there is no file
/// (`$XDG_CONFIG_HOME/retroarch`, default `~/.config/retroarch`).
fn linux_config_dir(ctx: &EmuContext) -> Option<PathBuf> {
    places::xdg_config_home(ctx).map(|dir| dir.join("retroarch"))
}

/// The macOS data folder: next to `RetroArch.app` with `portable.txt`,
/// else `~/Library/Application Support/RetroArch`; and the base of the
/// default folders (`~/Documents/RetroArch` when not portable).
fn macos_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> (Option<PathBuf>, Option<PathBuf>) {
    let portable = exe_dir
        .and_then(app_parent)
        .filter(|dir| dir.join("portable.txt").is_file());
    if let Some(dir) = portable {
        return (Some(dir.clone()), Some(dir));
    }
    let home = ctx.environ.get_non_empty("HOME").map(PathBuf::from);
    (
        home.as_ref().map(|h| {
            h.join("Library")
                .join("Application Support")
                .join("RetroArch")
        }),
        home.map(|h| h.join("Documents").join("RetroArch")),
    )
}

/// The `retroarch.cfg` files `RetroArch` may use, best first, then the
/// places 3.x also looked in.
fn candidates(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<Candidate> {
    let program = program_dir(exe_dir);
    let mut out = Vec::new();
    let mut push = |file: PathBuf, base: Option<PathBuf>| out.push(Candidate { file, base });
    let home = ctx.environ.get_non_empty("HOME").map(PathBuf::from);
    match ctx.os {
        Os::Windows => {
            if let Some(dir) = &program {
                push(dir.join(CONFIG), Some(dir.clone()));
            }
            if let Some(appdata) = ctx.environ.get_non_empty("APPDATA") {
                push(Path::new(appdata).join(CONFIG), program.clone());
            }
        }
        Os::Linux => {
            let flatpak = home.as_ref().map(|h| {
                h.join(".var")
                    .join("app")
                    .join(FLATPAK_ID)
                    .join("config")
                    .join("retroarch")
            });
            // A dropped Flatpak: its own folder first.
            let dropped_flatpak = exe_dir.is_some_and(|d| d.to_string_lossy().contains(FLATPAK_ID));
            if dropped_flatpak && let Some(dir) = &flatpak {
                push(dir.join(CONFIG), Some(dir.clone()));
            }
            // The Steam build: next to the executable.
            if let Some(dir) = &program {
                push(dir.join(CONFIG), Some(dir.clone()));
            }
            let config = linux_config_dir(ctx);
            if let Some(dir) = &config {
                push(dir.join(CONFIG), Some(dir.clone()));
            }
            if let Some(h) = &home {
                push(h.join(format!(".{CONFIG}")), config.clone());
            }
            if let Some(dir) = &flatpak {
                push(dir.join(CONFIG), Some(dir.clone()));
            }
            if let Some(h) = &home {
                let snap = h
                    .join("snap")
                    .join("retroarch")
                    .join("current")
                    .join(".config")
                    .join("retroarch");
                push(snap.join(CONFIG), Some(snap));
            }
        }
        Os::MacOs => {
            let (data, base) = macos_dirs(exe_dir, ctx);
            if let Some(data) = &data {
                push(data.join("config").join(CONFIG), base.clone());
            }
        }
    }
    // 3.x also looked here (its defaults then next to the file).
    if let Some(dir) = &program {
        for rel in ["config", "config/retroarch"] {
            let folder = places::join_rel(dir, rel);
            push(folder.join(CONFIG), Some(folder));
        }
        if let Some(parent) = dir.parent() {
            push(parent.join(CONFIG), Some(parent.to_path_buf()));
            push(
                parent.join("config").join(CONFIG),
                Some(parent.join("config")),
            );
        }
    }
    match ctx.os {
        Os::Windows => {
            for (var, rel) in [
                ("APPDATA", "RetroArch"),
                ("LOCALAPPDATA", "RetroArch"),
                ("LOCALAPPDATA", "Packages/RetroArch/LocalState"),
            ] {
                if let Some(root) = ctx.environ.get_non_empty(var) {
                    let folder = places::join_rel(Path::new(root), rel);
                    push(folder.join(CONFIG), Some(folder));
                }
            }
        }
        Os::MacOs => {
            if let Some(h) = &home {
                let folder = h
                    .join("Library")
                    .join("Application Support")
                    .join("RetroArch");
                push(folder.join(CONFIG), Some(folder));
            }
        }
        Os::Linux => {}
    }
    out
}

/// The default folders' base when no `retroarch.cfg` exists.
fn default_base(exe_dir: Option<&Path>, ctx: &EmuContext) -> Option<PathBuf> {
    match ctx.os {
        Os::Windows => program_dir(exe_dir),
        Os::Linux => linux_config_dir(ctx),
        Os::MacOs => macos_dirs(exe_dir, ctx).1,
    }
}

/// A folder value as `RetroArch` reads it (`config_get_path`): `:` is
/// the executable's folder, `~` the `HOME` variable; a relative value is
/// taken from the executable's folder (where `RetroArch` starts).
fn expand(ctx: &EmuContext, value: &str, exe_dir: Option<&Path>) -> Option<PathBuf> {
    let (anchor, rest) = if let Some(rest) = value.strip_prefix(':') {
        (program_dir(exe_dir), rest)
    } else if let Some(rest) = value.strip_prefix('~') {
        (ctx.environ.get_non_empty("HOME").map(PathBuf::from), rest)
    } else {
        (None, value)
    };
    let rest = rest.strip_prefix(['/', '\\']).unwrap_or(rest);
    if let Some(anchor) = anchor {
        return Some(places::join_rel(&anchor, &rest.replace('\\', "/")));
    }
    places::path_from_config(ctx, value).or_else(|| {
        program_dir(exe_dir).map(|dir| places::join_rel(&dir, &value.replace('\\', "/")))
    })
}

/// The folder of a `*_directory` setting: the value when it is a folder,
/// else `<base>/<default>`.
fn folder(
    ctx: &EmuContext,
    config: &HashMap<String, String>,
    key: &str,
    default: &str,
    base: Option<&Path>,
    exe_dir: Option<&Path>,
) -> Option<PathBuf> {
    let set = config
        .get(key)
        .filter(|value| !value.is_empty() && value.as_str() != "default")
        .and_then(|value| expand(ctx, value, exe_dir))
        .filter(|dir| dir.is_dir())
        .inspect(|dir| notes::named_in_settings(dir));
    set.or_else(|| base.map(|b| b.join(default)))
}

/// The sorting settings of saves or save states: a folder per core
/// (`sort_*_enable`), per ROM folder (`sort_*_by_content_enable`).
#[derive(Debug, Default, Clone, Copy)]
struct Sorting {
    by_core: bool,
    by_content: bool,
}

impl Sorting {
    fn read(config: &HashMap<String, String>, kind: &str) -> Self {
        Self {
            by_core: flag(config, &format!("sort_{kind}_enable"), true),
            by_content: flag(config, &format!("sort_{kind}_by_content_enable"), false),
        }
    }
}

/// Where `RetroArch` writes, as its settings say.
#[derive(Debug, Default)]
struct Layout {
    /// The saves folder; `None`: next to the ROMs.
    saves: Option<PathBuf>,
    saves_sorting: Sorting,
    /// The save states folder; `None`: next to the ROMs (not looked at).
    states: Option<PathBuf>,
    states_sorting: Sorting,
    /// The system folder (shared PS2 memory cards, Dreamcast VMUs).
    system: Option<PathBuf>,
}

fn layout(exe_dir: Option<&Path>, ctx: &EmuContext) -> Layout {
    let found = candidates(exe_dir, ctx)
        .into_iter()
        .find(|c| c.file.is_file());
    let file = found.as_ref().map(|c| c.file.clone());
    let (config, base) = match found {
        Some(c) => {
            let text = std::fs::read(&c.file).map_or_else(
                |_| String::new(),
                |bytes| String::from_utf8_lossy(&bytes).into_owned(),
            );
            (parse_config(&text), c.base)
        }
        None => (HashMap::new(), default_base(exe_dir, ctx)),
    };
    if let Some(file) = &file {
        notes::settings(file);
    }
    let base = base.as_deref();
    let saves = (!flag(&config, "savefiles_in_content_dir", false))
        .then(|| folder(ctx, &config, "savefile_directory", "saves", base, exe_dir))
        .flatten();
    let states = (!flag(&config, "savestates_in_content_dir", false))
        .then(|| folder(ctx, &config, "savestate_directory", "states", base, exe_dir))
        .flatten();
    let system = (!flag(&config, "systemfiles_in_content_dir", false))
        .then(|| folder(ctx, &config, "system_directory", "system", base, exe_dir))
        .flatten();
    for dir in [&saves, &states].into_iter().flatten() {
        notes::is_dir(dir);
    }
    Layout {
        saves,
        saves_sorting: Sorting::read(&config, "savefiles"),
        states,
        states_sorting: Sorting::read(&config, "savestates"),
        system,
    }
}

/// The ROM name of a file of a game (`Zelda (USA).srm`, `.state1`,
/// `.state.auto`, `.state1.png`, `Crash_1.mcd`, `Sonic.A1.bin` →
/// the name before them); `None` for files that are never saves.
pub fn game_stem(file_name: &str) -> Option<&str> {
    let lower = file_name.to_ascii_lowercase();
    if file_name.starts_with('.') || NOT_SAVES.contains(&lower.as_str()) {
        return None;
    }
    let split = |name: &str| -> Option<(usize, String)> {
        let dot = name.rfind('.').filter(|d| *d > 0)?;
        Some((dot, name[dot + 1..].to_ascii_lowercase()))
    };
    let mut stem = file_name;
    let Some((dot, mut ext)) = split(stem) else {
        return Some(stem);
    };
    stem = &stem[..dot];
    // Thumbnails, backups and auto states wrap the name of another file.
    while matches!(ext.as_str(), "png" | "bak" | "auto")
        && let Some((dot, inner)) = split(stem)
    {
        stem = &stem[..dot];
        ext = inner;
    }
    if CARD_EXTENSIONS.contains(&ext.as_str()) {
        stem = strip_card_number(stem);
    }
    Some(stem)
}

/// `Crash_1` → `Crash`, `Tekken.2` → `Tekken`, `Sonic.A1` → `Sonic`.
fn strip_card_number(stem: &str) -> &str {
    let Some(cut) = stem.rfind(['.', '_']).filter(|c| *c > 0) else {
        return stem;
    };
    let tail = &stem.as_bytes()[cut + 1..];
    // One digit (`Super_Mario_64` keeps its `64`), or a Dreamcast port and
    // slot.
    let number = match tail {
        [digit] => digit.is_ascii_digit(),
        [port, slot] => {
            matches!(port.to_ascii_uppercase(), b'A'..=b'D') && matches!(slot, b'1' | b'2')
        }
        _ => false,
    };
    if number { &stem[..cut] } else { stem }
}

/// One game of one core folder while the list is made.
#[derive(Default)]
struct Found {
    /// The ROM name (from the first file found).
    stem: String,
    files: Vec<PathBuf>,
    /// A whole folder the core made, not files of a ROM.
    whole_folder: bool,
}

/// Games by `(label, lower-case stem)`.
type Games = BTreeMap<(String, String), Found>;

/// The files (and folders) right inside `dir`, sorted.
fn entries(dir: &Path) -> (Vec<PathBuf>, Vec<(String, PathBuf)>) {
    ss_log::looking_in(dir);
    let Ok(read) = std::fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
    };
    let mut files: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    (files, saves::subdirs(dir))
}

/// Adds the files of `dir` to the games of `label`; with `folders`, each
/// folder inside is one entry (a core's own folder: `User`, `PSP`).
fn add_dir(games: &mut Games, cards: &mut Vec<PathBuf>, dir: &Path, label: &str, folders: bool) {
    let (files, subdirs) = entries(dir);
    for file in files {
        let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ps2"))
        {
            cards.push(file);
            continue;
        }
        let Some(stem) = game_stem(name) else {
            continue;
        };
        let found = games
            .entry((label.to_owned(), stem.to_lowercase()))
            .or_default();
        if found.files.is_empty() {
            stem.clone_into(&mut found.stem);
        }
        found.files.push(file);
    }
    if !folders {
        return;
    }
    for (name, path) in subdirs {
        if name.starts_with('.') {
            continue;
        }
        let key = (label.to_owned(), format!("/{}", name.to_lowercase()));
        let found = games.entry(key).or_default();
        found.stem = name;
        found.whole_folder = true;
        found.files = vec![path];
    }
}

/// The core folders of a saves or states folder as `(label, folder,
/// with its own folders)`, for the sorting settings: the folder itself
/// (files from before sorting: label `RetroArch`), then `<core>` or
/// `<ROM folder>`, then `<ROM folder>/<core>`. Folders starting with `.`
/// (`.netplay`) are not games.
fn core_dirs(root: &Path, sorting: Sorting) -> Vec<(String, PathBuf, bool)> {
    let Sorting {
        by_core,
        by_content,
    } = sorting;
    let mut out = vec![(UNSORTED.to_owned(), root.to_path_buf(), false)];
    for (name, path) in saves::subdirs(root) {
        if name.starts_with('.') {
            continue;
        }
        if by_content && by_core {
            // `<ROM folder>/<core>`; files right in the ROM folder are
            // from before sorting by core.
            out.push((UNSORTED.to_owned(), path.clone(), false));
            for (core, core_path) in saves::subdirs(&path) {
                if !core.starts_with('.') {
                    out.push((core, core_path, true));
                }
            }
        } else if by_content {
            out.push((UNSORTED.to_owned(), path, false));
        } else {
            out.push((name, path, true));
        }
    }
    out
}

/// The games on one PS2 memory card (label: the card's file name).
fn card_games(card: &Path) -> Vec<EmulatorGame> {
    let Ok(image) = std::fs::read(card) else {
        return Vec::new();
    };
    let Ok(folders) = MemoryCard::open(image).and_then(|mc| mc.save_folders()) else {
        notes::left_out(card, "it is not a readable memory card");
        return Vec::new();
    };
    let label = card
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    folders
        .into_iter()
        .map(|folder| EmulatorGame {
            emulator: RETROARCH.key(),
            game_name: folder.display_name(),
            title_id: folder.name,
            folder_label: label.clone(),
            label_in_name: false,
            save_folder: card.to_path_buf(),
            extra_folders: Vec::new(),
        })
        .collect()
}

/// Makes the names of different ROMs unique: the name without the
/// language list (3.x), else the whole ROM name.
fn unique_names(games: &mut [EmulatorGame], stems: &[String]) {
    let mut ids_by_name: HashMap<String, Vec<&str>> = HashMap::new();
    for game in games.iter() {
        let ids = ids_by_name
            .entry(game.game_name.to_lowercase())
            .or_default();
        if !ids.contains(&game.title_id.as_str()) {
            ids.push(&game.title_id);
        }
    }
    let clashing: Vec<bool> = games
        .iter()
        .map(|g| ids_by_name[&g.game_name.to_lowercase()].len() > 1)
        .collect();
    for ((game, stem), clash) in games.iter_mut().zip(stems).zip(clashing) {
        if clash {
            game.game_name.clone_from(stem);
        }
    }
}

impl RetroArch {
    /// The games found for `RetroArch`.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let layout = layout(exe_dir, ctx);
        let Some(saves) = &layout.saves else {
            return EmulatorScan::SavesNextToRoms;
        };
        let mut found = Games::new();
        let mut cards = Vec::new();
        for (label, dir, folders) in core_dirs(saves, layout.saves_sorting) {
            add_dir(&mut found, &mut cards, &dir, &label, folders);
        }
        if let Some(states) = &layout.states {
            // States only add files: a core's own folders are in saves.
            let mut no_cards = Vec::new();
            for (label, dir, _) in core_dirs(states, layout.states_sorting) {
                add_dir(&mut found, &mut no_cards, &dir, &label, false);
            }
        }
        if let Some(system) = &layout.system {
            // LRPS2 shared memory cards.
            cards.extend(saves::files_with_extensions(
                &system.join("pcsx2").join("memcards"),
                &["ps2"],
            ));
            // Flycast shared VMUs.
            let mut no_cards = Vec::new();
            let mut vmus = Games::new();
            add_dir(&mut vmus, &mut no_cards, &system.join("dc"), FLYCAST, false);
            for (key, vmu) in vmus {
                if key.1.starts_with(SHARED_VMU) {
                    let entry = found.entry(key).or_default();
                    if entry.files.is_empty() {
                        entry.stem = vmu.stem;
                    }
                    entry.files.extend(vmu.files);
                }
            }
        }
        let mut games = Vec::new();
        let mut stems = Vec::new();
        for ((label, _), entry) in found {
            // Shared VMUs: the games on them (as the Flycast emulator).
            let on_vmus = (entry.stem == SHARED_VMU)
                .then(|| vmu::shared_name(&entry.files))
                .flatten();
            let mut files = entry.files.into_iter();
            let Some(first) = files.next() else {
                continue;
            };
            games.push(EmulatorGame {
                emulator: RETROARCH.key(),
                title_id: if entry.whole_folder {
                    format!("{}/", entry.stem)
                } else {
                    entry.stem.clone()
                },
                game_name: if let Some(games) = on_vmus {
                    games
                } else if entry.whole_folder {
                    entry.stem.clone()
                } else {
                    names::strip_language_list(&entry.stem)
                },
                folder_label: label,
                label_in_name: false,
                save_folder: first,
                extra_folders: files.collect(),
            });
            stems.push(entry.stem);
        }
        unique_names(&mut games, &stems);
        let mut seen = std::collections::HashSet::new();
        for card in cards {
            if seen.insert(places::same_folder_key(&card)) {
                games.extend(card_games(&card));
            }
        }
        games.sort_by(|a, b| {
            (a.game_name.to_lowercase(), &a.title_id, &a.folder_label).cmp(&(
                b.game_name.to_lowercase(),
                &b.title_id,
                &b.folder_label,
            ))
        });
        EmulatorScan::Games(games)
    }
}

/// True when `path` is a PS2 memory card file.
fn is_card(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ps2"))
}

impl EmulatorAdapter for RetroArch {
    fn key(&self) -> &'static str {
        "retroarch"
    }

    fn display_name(&self) -> &'static str {
        "RetroArch"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// Plain files, or one save folder (`title_id`) of a PS2 memory card.
    fn save(&self, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
        if paths.len() == 1 && is_card(&paths[0]) {
            let save_dir = title_id.trim_end_matches('/');
            return (!save_dir.is_empty()).then(|| EmulatorSave::Pcsx2Memcard {
                card: paths[0].clone(),
                save_dir: save_dir.to_owned(),
            });
        }
        Some(EmulatorSave::Plain {
            emulator: EmulatorKey::new(self.key()),
            paths,
        })
    }

    /// 3.x: the core (`Snes9x - <game>`), `RetroArch` for files not
    /// sorted by core, `PCSX2` for memory card games.
    fn profile_prefix(&self, label: &str, first_path: &Path) -> Option<String> {
        if is_card(first_path) {
            return Some(PS2_PREFIX.to_owned());
        }
        Some(if label.is_empty() {
            UNSORTED.to_owned()
        } else {
            label.to_owned()
        })
    }

    /// The core, as in the profile name.
    fn list_page(&self, game: &EmulatorGame) -> Option<String> {
        self.profile_prefix(&game.folder_label, &game.save_folder)
    }

    /// `<ROM name>.srm` (and `.rtc`) next to the ROM, or in a core folder
    /// beside it when saves are sorted by core. `RetroArch` runs ROMs of
    /// every kind, so every such file is kept.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem: rom_folder_save_stem,
            roms: Roms::Any,
            consoles: &[],
            name: names::strip_language_list,
        })
    }
}

/// A save `RetroArch` writes next to the ROM (`save.c`: `.srm`, `.rtc`).
fn rom_folder_save_stem(name: &str) -> Option<&str> {
    rom_folder::strip_ending(name, &[".srm", ".rtc"])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    fn ctx(os: Os, pairs: &[(&str, &Path)]) -> EmuContext {
        EmuContext {
            os,
            environ: Environ::from_pairs(
                pairs.iter().map(|(k, v)| (*k, v.to_str().expect("utf-8"))),
            ),
        }
    }

    /// `(label, name, files)` of every game.
    fn found(scan: EmulatorScan) -> Vec<(String, String, Vec<PathBuf>)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("no game list: {scan:?}");
        };
        games
            .into_iter()
            .map(|g| {
                let files = g.folders().cloned().collect();
                (g.folder_label, g.game_name, files)
            })
            .collect()
    }

    #[test]
    fn config_read_as_retroarch_reads_it() {
        let cfg = parse_config(
            "# comment\nsavefile_directory = \":\\saves\"\n\
             savefile_directory = \"D:\\other\"\n\
             sort_savefiles_enable = \"false\"  # trailing\n\
             system_directory = \"C:\\RA\\system\\\"\n\
             new_style = \"C:\\\\RA\\\\\"\n\
             hash = \"a#b\"\n\
             bare = value more\n\
             empty = \"\"\n\
             noequals \"x\"\n",
        );
        assert_eq!(cfg["savefile_directory"], ":\\saves");
        assert_eq!(cfg["sort_savefiles_enable"], "false");
        // Older files: `\"` ends the folder, the `\` kept.
        assert_eq!(cfg["system_directory"], "C:\\RA\\system\\");
        // Escaped: a run of `\` before the quote is halved.
        assert_eq!(cfg["new_style"], "C:\\\\RA\\");
        assert_eq!(cfg["hash"], "a#b");
        assert_eq!(cfg["bare"], "value");
        assert_eq!(cfg["empty"], "");
        assert!(!cfg.contains_key("noequals"));
    }

    #[test]
    fn stems_of_save_files() {
        assert_eq!(game_stem("Zelda (USA).srm"), Some("Zelda (USA)"));
        assert_eq!(game_stem("Zelda (USA).rtc"), Some("Zelda (USA)"));
        assert_eq!(
            game_stem("Super Mario Bros. 3.srm"),
            Some("Super Mario Bros. 3")
        );
        assert_eq!(game_stem("Game v1.1.state12"), Some("Game v1.1"));
        assert_eq!(game_stem("Game.state.auto"), Some("Game"));
        assert_eq!(game_stem("Game.state1.png"), Some("Game"));
        assert_eq!(game_stem("Game.srm.bak"), Some("Game"));
        assert_eq!(game_stem("Crash_1.mcd"), Some("Crash"));
        assert_eq!(game_stem("Tekken 3.1.mcr"), Some("Tekken 3"));
        assert_eq!(game_stem("Sonic.A1.bin"), Some("Sonic"));
        assert_eq!(game_stem("vmu_save_B2.bin"), Some("vmu_save"));
        assert_eq!(game_stem("Final Fantasy 7.srm"), Some("Final Fantasy 7"));
        assert_eq!(game_stem("desktop.ini"), None);
        assert_eq!(game_stem(".hidden"), None);
    }

    #[test]
    fn folders_expanded_as_retroarch_does() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("RetroArch");
        let home = tmp.path().join("home");
        let c = ctx(Os::Windows, &[("HOME", &home)]);
        assert_eq!(expand(&c, ":\\saves", Some(&exe)), Some(exe.join("saves")));
        assert_eq!(expand(&c, ":", Some(&exe)), Some(exe.clone()));
        assert_eq!(expand(&c, "~/saves", Some(&exe)), Some(home.join("saves")));
        assert_eq!(expand(&c, "saves", Some(&exe)), Some(exe.join("saves")));
        assert_eq!(expand(&c, ":\\saves", None), None);
    }

    #[test]
    fn games_of_the_default_layout() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("RetroArch-Win64");
        write(&exe.join(CONFIG), b"savefile_directory = \":\\saves\"\n");
        let saves = exe.join("saves");
        let states = exe.join("states");
        write(&saves.join("Gambatte/Pokemon Gold (USA).srm"), b"x");
        write(&saves.join("Gambatte/Pokemon Gold (USA).rtc"), b"x");
        write(&saves.join("SameBoy/Pokemon Gold (USA).srm"), b"x");
        write(&saves.join("Snes9x/Zelda (En,Fr,De).srm"), b"x");
        write(&saves.join("Snes9x/Zelda (En,Es).srm"), b"x");
        write(&saves.join("dolphin-emu/User/GC/card.raw"), b"x");
        write(&saves.join("Old.srm"), b"x");
        write(&saves.join(".netplay/Net.srm"), b"x");
        write(&states.join("Gambatte/Pokemon Gold (USA).state1"), b"x");
        write(&states.join("Gambatte/Pokemon Gold (USA).state1.png"), b"x");
        write(&states.join("Snes9x/Mario.state"), b"x");
        let got = found(RetroArch::find_games(Some(&exe), &ctx(Os::Windows, &[])));
        let rows: Vec<(&str, &str, usize)> = got
            .iter()
            .map(|(l, n, f)| (l.as_str(), n.as_str(), f.len()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Snes9x", "Mario", 1),
                ("RetroArch", "Old", 1),
                ("Gambatte", "Pokemon Gold (USA)", 4),
                ("SameBoy", "Pokemon Gold (USA)", 1),
                ("dolphin-emu", "User", 1),
                ("Snes9x", "Zelda (En,Es)", 1),
                ("Snes9x", "Zelda (En,Fr,De)", 1),
            ]
        );
        assert_eq!(
            got[2].2,
            [
                saves.join("Gambatte/Pokemon Gold (USA).rtc"),
                saves.join("Gambatte/Pokemon Gold (USA).srm"),
                states.join("Gambatte/Pokemon Gold (USA).state1"),
                states.join("Gambatte/Pokemon Gold (USA).state1.png"),
            ]
        );
        assert_eq!(got[4].2, [saves.join("dolphin-emu/User")]);
    }

    #[test]
    fn sorted_by_rom_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("ra");
        write(
            &exe.join(CONFIG),
            b"sort_savefiles_by_content_enable = \"true\"\n",
        );
        let saves = exe.join("saves");
        write(&saves.join("SNES/Snes9x/Mario.srm"), b"x");
        write(&saves.join("SNES/Old.srm"), b"x");
        let got = found(RetroArch::find_games(Some(&exe), &ctx(Os::Windows, &[])));
        let rows: Vec<(&str, &str)> = got
            .iter()
            .map(|(l, n, _)| (l.as_str(), n.as_str()))
            .collect();
        assert_eq!(rows, [("Snes9x", "Mario"), ("RetroArch", "Old")]);
    }

    #[test]
    fn saves_next_to_the_roms() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("ra");
        write(&exe.join("saves/Snes9x/Mario.srm"), b"x");
        write(&exe.join(CONFIG), b"savefiles_in_content_dir = \"true\"\n");
        assert_eq!(
            RetroArch::find_games(Some(&exe), &ctx(Os::Windows, &[])),
            EmulatorScan::SavesNextToRoms
        );
        // No settings at all: the default saves folder next to the program.
        fs::remove_file(exe.join(CONFIG)).expect("rm");
        assert_eq!(
            found(RetroArch::find_games(Some(&exe), &ctx(Os::Windows, &[]))).len(),
            1
        );
    }

    #[test]
    fn missing_folder_setting_means_the_default() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("ra");
        write(&exe.join(CONFIG), b"savefile_directory = \"Z:\\gone\"\n");
        write(&exe.join("saves/Snes9x/Mario.srm"), b"x");
        assert_eq!(
            found(RetroArch::find_games(Some(&exe), &ctx(Os::Windows, &[]))).len(),
            1
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn config_places_per_system() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        // Windows: `%APPDATA%\retroarch.cfg`, `:` still the program folder.
        let appdata = root.join("appdata");
        let exe = root.join("ra");
        let custom = root.join("custom");
        write(&custom.join("Snes9x/Mario.srm"), b"x");
        write(
            &appdata.join(CONFIG),
            format!("savefile_directory = \"{}\"\n", custom.display()).as_bytes(),
        );
        let win = ctx(Os::Windows, &[("APPDATA", &appdata)]);
        assert_eq!(found(RetroArch::find_games(Some(&exe), &win)).len(), 1);
        // The file next to the program wins.
        write(&exe.join(CONFIG), b"savefile_directory = \"default\"\n");
        assert_eq!(found(RetroArch::find_games(Some(&exe), &win)).len(), 0);
    }

    #[test]
    fn config_places_per_system_linux_and_macos() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let home = root.join("home");
        // Linux Flatpak: defaults in its config folder.
        let flatpak = home
            .join(".var/app")
            .join(FLATPAK_ID)
            .join("config/retroarch");
        write(&flatpak.join(CONFIG), b"menu_driver = \"xmb\"\n");
        write(&flatpak.join("saves/mGBA/Metroid.srm"), b"x");
        let linux = ctx(Os::Linux, &[("HOME", &home)]);
        let got = found(RetroArch::find_games(None, &linux));
        assert_eq!(got[0].1, "Metroid");
        // macOS: `~/Library/Application Support/RetroArch/config`, saves in
        // `~/Documents/RetroArch`.
        write(
            &home
                .join("Library/Application Support/RetroArch/config")
                .join(CONFIG),
            b"",
        );
        write(&home.join("Documents/RetroArch/saves/mGBA/Zelda.srm"), b"x");
        let mac = ctx(Os::MacOs, &[("HOME", &home)]);
        let inside = root.join("RetroArch.app/Contents/MacOS");
        assert_eq!(
            found(RetroArch::find_games(Some(&inside), &mac))[0].1,
            "Zelda"
        );
    }

    #[test]
    fn linux_save_folder_of_the_config() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let custom = tmp.path().join("custom");
        write(&custom.join("Snes9x/Mario.srm"), b"x");
        write(
            &home.join(".config/retroarch").join(CONFIG),
            format!("savefile_directory = \"{}\"\n", custom.display()).as_bytes(),
        );
        let linux = ctx(Os::Linux, &[("HOME", &home)]);
        let got = found(RetroArch::find_games(None, &linux));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, "Mario");
    }

    #[test]
    fn profile_names_as_3x() {
        let card = Path::new("x/Mcd001.ps2");
        let srm = Path::new("x/Mario.srm");
        assert_eq!(
            RETROARCH.profile_prefix("Snes9x", srm).as_deref(),
            Some("Snes9x")
        );
        assert_eq!(
            RETROARCH.profile_prefix(UNSORTED, srm).as_deref(),
            Some("RetroArch")
        );
        assert_eq!(
            RETROARCH.profile_prefix("Mcd001.ps2", card).as_deref(),
            Some("PCSX2")
        );
        assert_eq!(
            RETROARCH.save("BASLUS-20001", vec![card.to_path_buf()]),
            Some(EmulatorSave::Pcsx2Memcard {
                card: card.to_path_buf(),
                save_dir: "BASLUS-20001".to_owned()
            })
        );
    }
}
