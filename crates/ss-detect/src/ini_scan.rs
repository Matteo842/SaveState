//! The detection of 3.x `DetectionWorkerThread.run()` (`gui/gui_utils.py`):
//! the INI scan of the game folder, then the heuristic engine of the
//! system, merged.
//!
//! Order of 3.x, kept here:
//! 1. walk the game folder; every whitelisted INI file (not blacklisted) is
//!    read as UTF-8, then cp1252, then Latin-1; the keys `SavePath`,
//!    `AppDataPath`, `Dir_0` and `UserDataFolder` of a few sections (and of
//!    `[DEFAULT]`) give folders with score 1000. Each file starts from an
//!    empty parser: see `Scan::read_ini` for the one difference from 3.x;
//! 2. the files read go through a second pass, `steam_emu.ini` first, for
//!    lines starting with a known prefix (`### Game data is stored at `,
//!    `Dir_0=`, ...);
//! 3. the heuristic engine (`windows::guess_save_path` or
//!    `linux::guess_save_path`) adds its folders that are not there yet;
//! 4. the list is sorted by score (stable).
//!
//! The three stop signals of 3.x are kept with their own effects:
//! `cancellation_requested` (checked once, at the start: nothing is
//! reported), `is_running` (checked at many points: the result is
//! "interrupted") and the cancellation manager (checked at the same points
//! as 3.x: the scan returns what it has, as a normal result).

use crate::configparser::{ConfigParser, DEFAULTSECT};
use crate::fsx::{self, Walk};
use crate::paths::{nt, posix};
use crate::py::{self, Environ};
use crate::reads::game_folder;
use crate::{Cancel, DetectEnv, Phase, Raised, SteamGame, is_cancelled, windows};

/// Score of a folder found in an INI file (`INI_SCORE_BONUS`).
pub const INI_SCORE_BONUS: i64 = 1000;

/// Which 3.x system the scan follows: its `os.path` and its heuristic
/// engine (`core_logic.guess_save_path`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Windows,
    Linux,
}

/// What 3.x passed to `DetectionWorkerThread`.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub game_install_dir: Option<String>,
    pub profile_name_suggestion: String,
    /// `current_settings["ini_whitelist"]`.
    pub ini_whitelist: Vec<String>,
    /// `current_settings["ini_blacklist"]`.
    pub ini_blacklist: Vec<String>,
    /// `installed_steam_games_dict` (`None` becomes empty in 3.x).
    pub installed_steam_games: Vec<SteamGame>,
    pub steam_app_id: Option<String>,
}

/// The three stop signals of 3.x.
#[derive(Clone, Copy)]
pub struct Control<'a> {
    /// `request_cancellation()` / `request_stop()` happened: looked at
    /// once, before anything starts.
    pub cancellation_requested: bool,
    /// `self.is_running` (`cancel()` makes it false), read at each 3.x
    /// check point.
    pub is_running: &'a dyn Fn() -> bool,
    /// `cancellation_manager`.
    pub manager: Option<&'a dyn Cancel>,
}

impl Control<'_> {
    fn running(&self) -> bool {
        (self.is_running)()
    }

    fn cancelled(&self) -> bool {
        is_cancelled(self.manager)
    }
}

/// The progress messages of 3.x (`self.progress.emit(...)`), for the GUI
/// to translate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// "Starting search for '{0}'...".
    Starting(String),
    /// "Scanning INI files...".
    ScanningIni,
    /// "Checking INI files for fallback paths...".
    CheckingFallback,
    /// "Performing heuristic search...".
    Heuristic,
    /// "Performing additional heuristic search...".
    AdditionalHeuristic,
}

/// One found folder. `has_saves` is `None` for a folder from an INI file
/// (3.x stores a 2-tuple there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathEntry {
    pub path: String,
    pub score: i64,
    pub has_saves: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Found,
    NotFound,
    Error,
}

/// The message of the result, for the GUI to translate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// "Error during heuristic search: {0}".
    HeuristicError(String),
    /// "Search interrupted by user.".
    Interrupted,
}

/// What 3.x emitted with `finished` (or nothing at all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// `cancellation_requested` was set before the start: 3.x returns
    /// without emitting `finished`.
    NotStarted,
    /// `finished(success, results_dict)`.
    Finished {
        success: bool,
        status: Status,
        path_data: Vec<PathEntry>,
        message: Option<Message>,
    },
}

/// The `os.path` functions of the engine's system.
struct OsPath {
    engine: Engine,
}

impl OsPath {
    fn join(&self, a: &str, b: &str) -> String {
        match self.engine {
            Engine::Windows => nt::join2(a, b),
            Engine::Linux => posix::join2(a, b),
        }
    }

    fn normpath(&self, p: &str) -> String {
        match self.engine {
            Engine::Windows => nt::normpath(p),
            Engine::Linux => posix::normpath(p),
        }
    }

    fn isabs(&self, p: &str) -> bool {
        match self.engine {
            Engine::Windows => nt::isabs(p),
            Engine::Linux => posix::isabs(p),
        }
    }

    fn expandvars(&self, p: &str, environ: &Environ) -> String {
        match self.engine {
            Engine::Windows => nt::expandvars(p, environ),
            Engine::Linux => posix::expandvars(p, environ),
        }
    }

    fn basename<'a>(&self, p: &'a str) -> &'a str {
        match self.engine {
            Engine::Windows => nt::basename(p),
            Engine::Linux => posix::basename(p),
        }
    }

    /// `len(os.path.splitdrive(p)[1])`.
    fn tail_len(&self, p: &str) -> usize {
        match self.engine {
            Engine::Windows => py::len(nt::splitdrive(p).1),
            Engine::Linux => py::len(p),
        }
    }

    /// The INI validation: an existing folder that is not a drive root.
    fn valid_folder(&self, p: &str) -> bool {
        fsx::isdir(p) && self.tail_len(p) > 1
    }
}

/// The keys looked for, with their sections, in 3.x order.
const KEYS_TO_CHECK: &[(&str, &[&str])] = &[
    ("SavePath", &["Settings", "Storage", "Game"]),
    ("AppDataPath", &["Settings", "Storage"]),
    ("Dir_0", &["Settings", "Directories", "Paths", "Location"]),
    ("UserDataFolder", &["Settings", "Storage"]),
];

/// Folders the INI walk does not enter.
const SKIPPED_DIRS: &[&str] = &[
    "__pycache__",
    ".git",
    ".svn",
    "engine",
    "binaries",
    "intermediates",
    "logs",
];

/// The line prefixes of the fallback pass, in 3.x order.
const FALLBACK_PREFIXES: &[&str] = &[
    "### Game data is stored at ",
    "# SavesDir = ",
    "; SavesDir = ",
    "Dir_0=",
    "Save Path = ",
];

/// The encodings tried, in order.
#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Cp1252,
    Latin1,
}

/// `open(path, 'r', encoding=enc).read()`: `Ok(None)` on
/// `UnicodeDecodeError`, `Err` when the file cannot be read. Newlines are
/// translated as text mode does (`\r\n` and `\r` become `\n`).
fn read_text(path: &str, encoding: Encoding) -> Result<Option<String>, std::io::Error> {
    let bytes = std::fs::read(path)?;
    let text = match encoding {
        Encoding::Utf8 => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return Ok(None),
        },
        Encoding::Cp1252 => {
            let mut text = String::with_capacity(bytes.len());
            for b in bytes {
                match cp1252(b) {
                    Some(c) => text.push(c),
                    None => return Ok(None),
                }
            }
            text
        }
        Encoding::Latin1 => bytes.into_iter().map(char::from).collect(),
    };
    Ok(Some(text.replace("\r\n", "\n").replace('\r', "\n")))
}

/// Python's `cp1252` codec (five bytes are undefined and fail).
fn cp1252(b: u8) -> Option<char> {
    const HIGH: [u32; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) {
        let code = HIGH[usize::from(b - 0x80)];
        if code == 0 {
            None
        } else {
            char::from_u32(code)
        }
    } else {
        Some(char::from(b))
    }
}

/// The scan state shared by the two passes.
struct Scan<'a> {
    request: &'a Request,
    install_dir: String,
    environ: &'a Environ,
    os: OsPath,
    control: Control<'a>,
    final_path_data: Vec<PathEntry>,
    paths_already_added: Vec<String>,
    path_found_via_ini: bool,
}

/// How the scan ended before the heuristic.
enum ScanEnd {
    /// Went to the end (or `is_running` became false).
    Done,
    /// The cancellation manager stopped it: 3.x `return`s.
    Returned,
}

impl Scan<'_> {
    fn add_ini_path(&mut self, value: &str) {
        let expanded = self.os.expandvars(value, self.environ);
        let resolved = if self.os.isabs(&expanded) {
            self.os.normpath(&expanded)
        } else {
            self.os
                .normpath(&self.os.join(&self.install_dir, &expanded))
        };
        let exists = self.os.valid_folder(&resolved);
        tracing::debug!(
            "A settings file of the game names the folder {resolved}{}",
            if exists { "" } else { ": it does not exist" }
        );
        if exists {
            let norm_path = self.os.normpath(&resolved);
            if !self.paths_already_added.contains(&norm_path) {
                self.final_path_data.push(PathEntry {
                    path: norm_path.clone(),
                    score: INI_SCORE_BONUS,
                    has_saves: None,
                });
                self.paths_already_added.push(norm_path);
                self.path_found_via_ini = true;
            }
        }
    }

    /// The whitelist pass; `decoded` gets the files read, with their text.
    fn whitelist_pass(&mut self, decoded: &mut Vec<(String, String)>) -> ScanEnd {
        let whitelist: Vec<String> = self
            .request
            .ini_whitelist
            .iter()
            .map(|n| py::lower(n))
            .collect();
        let blacklist: Vec<String> = self
            .request
            .ini_blacklist
            .iter()
            .map(|n| py::lower(n))
            .collect();
        let mut end = ScanEnd::Done;
        let install_dir = self.install_dir.clone();
        let join: fn(&str, &str) -> String = match self.os.engine {
            Engine::Windows => nt::join2,
            Engine::Linux => posix::join2,
        };
        fsx::walk(&install_dir, join, self, |this, root, dirs, files| {
            if !this.control.running() {
                return Walk::Stop;
            }
            if this.control.cancelled() {
                end = ScanEnd::Returned;
                return Walk::Stop;
            }
            dirs.retain(|d| !SKIPPED_DIRS.contains(&py::lower(d).as_str()));
            for filename in files {
                if !this.control.running() {
                    break;
                }
                if this.control.cancelled() {
                    end = ScanEnd::Returned;
                    return Walk::Stop;
                }
                let filename_lower = py::lower(filename);
                if blacklist.contains(&filename_lower) || !whitelist.contains(&filename_lower) {
                    continue;
                }
                if this.control.cancelled() {
                    end = ScanEnd::Returned;
                    return Walk::Stop;
                }
                let ini_path = join(root, filename);
                tracing::debug!("Reads the settings file {ini_path}");
                match this.read_ini(&ini_path) {
                    FileRead::Returned => {
                        end = ScanEnd::Returned;
                        return Walk::Stop;
                    }
                    FileRead::Skipped => {}
                    FileRead::Parsed(content, parser) => {
                        decoded.push((ini_path, content));
                        this.check_keys(&parser);
                    }
                }
            }
            if !this.control.running() {
                return Walk::Stop;
            }
            Walk::Continue
        });
        end
    }

    /// One whitelisted file: the encodings in turn.
    ///
    /// Differs from 3.x on purpose (bug a of `detect-notes.md`, fixed by
    /// decision of Matteo, 2026-12-20): every attempt uses a new, empty
    /// parser. 3.x kept one `ConfigParser` for the whole scan and called
    /// `clear()`, which keeps `[DEFAULT]`, so a `SavePath` in the
    /// `[DEFAULT]` of one file (even a file that then failed to parse)
    /// also applied to every file read after it.
    fn read_ini(&self, ini_path: &str) -> FileRead {
        let mut parsed = None;
        for encoding in [Encoding::Utf8, Encoding::Cp1252, Encoding::Latin1] {
            if !self.control.running() {
                break;
            }
            if self.control.cancelled() {
                return FileRead::Returned;
            }
            // (3.x checks the manager twice here, before reading.)
            if self.control.cancelled() {
                return FileRead::Returned;
            }
            let mut parser = ConfigParser::new();
            let content = match read_text(ini_path, encoding) {
                Ok(Some(content)) => content,
                Ok(None) => continue,
                // Not a decode error: the generic handler skips the file.
                Err(_) => return FileRead::Skipped,
            };
            if self.control.cancelled() {
                return FileRead::Returned;
            }
            match parser.read_string(&content) {
                Ok(()) => {
                    parsed = Some((content, parser));
                    break;
                }
                Err(_) => break,
            }
        }
        match parsed {
            Some((content, parser)) => FileRead::Parsed(content, parser),
            None => FileRead::Skipped,
        }
    }

    /// The standard keys of the file just parsed.
    fn check_keys(&mut self, parser: &ConfigParser) {
        for (key, sections) in KEYS_TO_CHECK {
            if !self.control.running() {
                break;
            }
            let mut possible_value = None;
            for section in *sections {
                if parser.has_section(section) && parser.has_option(section, key) {
                    possible_value = parser.get(section, key);
                    break;
                }
            }
            if possible_value.as_deref().is_none_or(str::is_empty)
                && parser.has_option(DEFAULTSECT, key)
            {
                possible_value = parser.get(DEFAULTSECT, key);
            }
            if let Some(value) = possible_value.filter(|v| !v.is_empty()) {
                self.add_ini_path(py::strip_chars(&value, "\"' "));
            }
        }
    }

    /// The fallback pass on the files read, `steam_emu.ini` first.
    fn fallback_pass(&mut self, decoded: &[(String, String)]) -> ScanEnd {
        let mut sorted: Vec<&(String, String)> = decoded.iter().collect();
        sorted.sort_by_key(|(path, _)| py::lower(self.os.basename(path)) != "steam_emu.ini");
        for (_, content) in sorted {
            if !self.control.running() {
                break;
            }
            if self.control.cancelled() {
                return ScanEnd::Returned;
            }
            for line in py::splitlines(content) {
                if !self.control.running() {
                    break;
                }
                if self.control.cancelled() {
                    return ScanEnd::Returned;
                }
                let cleaned_line = py::strip(line);
                if cleaned_line.is_empty() || cleaned_line.starts_with('[') {
                    continue;
                }
                for prefix in FALLBACK_PREFIXES {
                    if let Some(rest) = cleaned_line.strip_prefix(prefix) {
                        self.add_ini_path(py::strip_chars(rest, "\"' "));
                    }
                }
            }
        }
        ScanEnd::Done
    }
}

enum FileRead {
    Returned,
    Skipped,
    /// The text read and the parser that read it.
    Parsed(String, ConfigParser),
}

/// `DetectionWorkerThread.run()`.
pub fn detect(
    request: &Request,
    env: &DetectEnv,
    engine: Engine,
    control: Control<'_>,
    progress: &mut dyn FnMut(Progress),
) -> Outcome {
    if control.cancellation_requested {
        return Outcome::NotStarted;
    }
    let profile_name = request.profile_name_suggestion.clone();
    let mut scan = Scan {
        request,
        install_dir: request.game_install_dir.clone().unwrap_or_default(),
        environ: &env.environ,
        os: OsPath { engine },
        control,
        final_path_data: Vec::new(),
        paths_already_added: Vec::new(),
        path_found_via_ini: false,
    };
    let mut status = Status::NotFound;
    let mut message = None;

    progress(Progress::Starting(profile_name.clone()));
    let mut returned = false;
    if !scan.install_dir.is_empty() {
        progress(Progress::ScanningIni);
        let turn = game_folder(&scan.install_dir);
        let phase = Phase::start("the settings files in the game folder");
        let mut decoded = Vec::new();
        if let ScanEnd::Returned = scan.whitelist_pass(&mut decoded) {
            returned = true;
        } else if scan.control.running() {
            progress(Progress::CheckingFallback);
            if let ScanEnd::Returned = scan.fallback_pass(&decoded) {
                returned = true;
            }
        }
        phase.end(scan.final_path_data.len());
        drop(turn);
    }

    if returned {
        // 3.x `return`s: straight to `finally`.
    } else if scan.control.running() {
        progress(if scan.path_found_via_ini {
            Progress::AdditionalHeuristic
        } else {
            Progress::Heuristic
        });
        match heuristic(request, env, engine, control.manager) {
            Ok(guesses) => {
                for (path, score, has_saves) in guesses {
                    let norm_path = scan.os.normpath(&path);
                    if !scan.paths_already_added.contains(&norm_path)
                        && scan.os.valid_folder(&norm_path)
                    {
                        scan.final_path_data.push(PathEntry {
                            path: norm_path.clone(),
                            score,
                            has_saves: Some(has_saves),
                        });
                        scan.paths_already_added.push(norm_path);
                    }
                }
                if !scan.final_path_data.is_empty() {
                    status = Status::Found;
                    scan.final_path_data
                        .sort_by_key(|b| std::cmp::Reverse(b.score));
                } else if !scan.path_found_via_ini {
                    status = Status::NotFound;
                }
            }
            Err(Raised(error)) => message = Some(Message::HeuristicError(error)),
        }
    } else if scan.install_dir.is_empty() && scan.control.running() {
        // `elif not self.game_install_dir and self.is_running` (reads the
        // flag once more, as 3.x does).
        status = Status::NotFound;
    }

    if scan.control.running() {
        Outcome::Finished {
            success: true,
            status,
            path_data: scan.final_path_data,
            message,
        }
    } else {
        Outcome::Finished {
            success: false,
            status: Status::Error,
            path_data: Vec::new(),
            message: Some(Message::Interrupted),
        }
    }
}

/// `core_logic.guess_save_path(...)` as the thread calls it.
fn heuristic(
    request: &Request,
    env: &DetectEnv,
    engine: Engine,
    manager: Option<&dyn Cancel>,
) -> Result<Vec<(String, i64, bool)>, Raised> {
    match engine {
        Engine::Windows => {
            let found = windows::guess_save_path(
                &windows::Request {
                    game_name: request.profile_name_suggestion.clone(),
                    game_install_dir: request.game_install_dir.clone(),
                    appid: request.steam_app_id.clone(),
                    steam_userdata_path: None,
                    steam_id3_to_use: None,
                    is_steam_game: request.steam_app_id.is_some(),
                    installed_steam_games: Some(request.installed_steam_games.clone()),
                },
                env,
                manager,
            )?;
            Ok(found
                .into_iter()
                .map(|c| (c.path, c.score, c.has_saves))
                .collect())
        }
        Engine::Linux => crate::linux::guess_save_path_tuples(request, env, manager),
    }
}

#[cfg(all(test, windows))]
#[path = "parity_ini.rs"]
mod parity;

#[cfg(test)]
mod tests {
    use super::*;

    /// The folder names the whitelist pass finds in a new temp folder with
    /// `files` (relative path, text) and the empty folders `dirs`.
    fn ini_folders(files: &[(&str, &str)], dirs: &[&str]) -> Vec<String> {
        let temp = tempfile::tempdir().expect("tempdir");
        for (path, text) in files {
            let path = temp.path().join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, text).expect("file");
        }
        for dir in dirs {
            std::fs::create_dir_all(temp.path().join(dir)).expect("dir");
        }
        let request = Request {
            game_install_dir: Some(temp.path().to_string_lossy().into_owned()),
            ini_whitelist: vec!["settings.ini".to_owned(), "user.ini".to_owned()],
            ..Request::default()
        };
        let environ = Environ::from_pairs([]);
        let engine = if cfg!(windows) {
            Engine::Windows
        } else {
            Engine::Linux
        };
        let mut scan = Scan {
            request: &request,
            install_dir: request.game_install_dir.clone().unwrap_or_default(),
            environ: &environ,
            os: OsPath { engine },
            control: Control {
                cancellation_requested: false,
                is_running: &|| true,
                manager: None,
            },
            final_path_data: Vec::new(),
            paths_already_added: Vec::new(),
            path_found_via_ini: false,
        };
        let mut decoded = Vec::new();
        assert!(matches!(scan.whitelist_pass(&mut decoded), ScanEnd::Done));
        let mut found: Vec<String> = scan
            .final_path_data
            .iter()
            .map(|entry| scan.os.basename(&entry.path).to_owned())
            .collect();
        found.sort();
        found
    }

    /// Bug a of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20.
    /// The first file (read first: the walk lists a folder's files before
    /// its subfolders) fails to parse, but in 3.x its `[DEFAULT]` stayed in
    /// the shared parser and `sub/user.ini` "found" `persist`. 4.0 reads
    /// each file with a new parser: a file's own `[DEFAULT]` still counts.
    #[test]
    fn differs_from_3x_default_section_stays_in_its_file() {
        let found = ini_folders(
            &[
                (
                    "settings.ini",
                    "[DEFAULT]\nSavePath=persist\n[A]\nk=1\nk=2\n",
                ),
                ("sub/user.ini", "[Settings]\nName = nothing here\n"),
                ("own/user.ini", "[DEFAULT]\nUserDataFolder = kept\n"),
            ],
            &["persist", "kept"],
        );
        assert_eq!(found, ["kept"]);
    }

    /// Bug f of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20:
    /// in 3.x the indented line after `Other` made Python 3.13 raise
    /// `MultilineContinuationError` and the whole file was skipped.
    #[test]
    fn differs_from_3x_file_with_continuation_after_option_without_value() {
        let found = ini_folders(
            &[(
                "settings.ini",
                "[Settings]\nOther\n  more\nSavePath = saves\n",
            )],
            &["saves"],
        );
        assert_eq!(found, ["saves"]);
    }
}
