//! The Linux engine: a line-by-line port of 3.x `save_path_finder_linux.py`.
//!
//! Every function keeps the name of its 3.x original (without the leading
//! underscore) and does the same reads in the same order: the order decides
//! which folder is met first, when the cancel checks happen and what a
//! folder budget cuts.
//!
//! 3.x could raise one exception out of this engine: `int()` of a name
//! made of digits that are not decimal digits (`❶`, Ethiopic digits), in
//! `_version_tokens` and in the compatdata sort. 4.0 fixes it on purpose
//! (bug b of `detect-notes.md`, decision of Matteo, 2026-12-20): those two
//! places check `isdecimal()` instead of `isdigit()`, so `int()` always
//! succeeds. The [`Raised`] plumbing stays, caught exactly where 3.x
//! catches `Exception`, but this engine no longer produces it.
//!
//! The other fixed 3.x bugs (d and e of `detect-notes.md`, same decision)
//! are marked "Differs from 3.x on purpose" where they happen. Bug c (an
//! order that was random in 3.x) is deterministic here, see
//! `search_xdg_locations`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::config;
use crate::fsx::{self, Walk};
use crate::fuzz;
use crate::paths::posix as pp;
use crate::py;
use crate::reads::game_folder;
use crate::{Cancel, Candidate, DetectEnv, Phase, Raised, SteamGame, ini_scan};

pub use crate::windows::Request;

type R<T> = Result<T, Raised>;

// =============================================================================
// SCORING CONSTANTS
// =============================================================================

const SCORE_COMPANY_NAME_MATCH: i64 = 150;
const SCORE_SAVE_DIR_MATCH: i64 = 800;
const SCORE_SPECIFIC_SAVE_DIR_BONUS: i64 = 700;
const SCORE_HAS_SAVE_FILES: i64 = 1500;
const SCORE_PERFECT_MATCH_BONUS: i64 = 600;
const SCORE_XDG_DATA_HOME_BONUS: i64 = 500;
const SCORE_XDG_CONFIG_HOME_BONUS: i64 = 600;

const DATA_FOLDER_PENALTY: i64 = -800;
const GENERIC_FOLDER_PENALTY: i64 = -400;
const INSTALL_DIR_NO_SAVES_PENALTY: i64 = -800;
const INSTALL_DIR_GENERIC_PENALTY: i64 = -600;
const INSTALL_DIR_MCC_PENALTY: i64 = -1000;
const BACKUP_DIRECTORY_PENALTY: i64 = -9999;

/// `ROMAN_TO_ARABIC` (`ARABIC_TO_ROMAN` is the same table read backwards).
const ROMAN_TO_ARABIC: &[(&str, &str)] = &[
    ("I", "1"),
    ("II", "2"),
    ("III", "3"),
    ("IV", "4"),
    ("V", "5"),
    ("VI", "6"),
    ("VII", "7"),
    ("VIII", "8"),
    ("IX", "9"),
    ("X", "10"),
    ("XI", "11"),
    ("XII", "12"),
    ("XIII", "13"),
    ("XIV", "14"),
    ("XV", "15"),
    ("XVI", "16"),
    ("XVII", "17"),
    ("XVIII", "18"),
    ("XIX", "19"),
    ("XX", "20"),
];

fn roman_to_arabic(upper: &str) -> Option<&'static str> {
    ROMAN_TO_ARABIC
        .iter()
        .find(|(r, _)| *r == upper)
        .map(|(_, a)| *a)
}

fn arabic_to_roman(token: &str) -> Option<&'static str> {
    ROMAN_TO_ARABIC
        .iter()
        .find(|(_, a)| *a == token)
        .map(|(r, _)| *r)
}

const SPECIFIC_SAVE_FOLDERS: &[&str] = &[
    "save",
    "saves",
    "savegame",
    "savegames",
    "save_data",
    "savedata",
    "saved",
    "gamesave",
    "gamesaves",
    "saved games",
    "gamedata",
    "profiles",
    "slots",
];

const GENERIC_CONTAINER_FOLDERS: &[&str] = &[
    "",
    ".",
    "home",
    ".config",
    ".local",
    "share",
    ".var",
    "app",
    "data",
    "config",
    "pfx",
    "drive_c",
    "users",
    "steamuser",
    "user",
    "default",
    "appdata",
    "local",
    "locallow",
    "roaming",
    "documents",
    "my documents",
    "program files",
    "program files (x86)",
    "steamapps",
    "compatdata",
    "common",
    "games",
    "snap",
    "current",
];

const ENGINE_CONTAINER_FOLDERS: &[&str] = &[
    "unity3d",
    "unreal",
    "unrealengine",
    "godot",
    "gamemaker",
    "construct",
];

const MANDATORY_TITLE_QUALIFIERS: &[&str] = &[
    "edition",
    "ultimate",
    "complete",
    "remastered",
    "remaster",
    "remake",
    "definitive",
    "enhanced",
    "deluxe",
    "goty",
    "directors",
    "director",
    "cut",
];

const GRAMMATICAL_TITLE_WORDS: &[&str] = &["a", "an", "the", "of", "and"];

const OPTIONAL_ON_DISK_VARIANT_SUFFIXES: &[&str] = &["afterbirth"];

const DATABASE_SAVE_KEYWORDS: &[&str] =
    &["save", "state", "profile", "progress", "player", "world"];

const NON_SAVE_FILENAME_EXTENSIONS: &[&str] = &[
    "log", "ini", "cfg", "txt", "html", "htm", "css", "js", "dll", "exe", "so", "pak", "cache",
    "tmp", "vdf", "png", "jpg", "jpeg", "webp", "bmp", "gif", "svg", "ogg", "wav", "mp3", "mp4",
    "mkv", "ttf", "otf", "md", "yaml", "yml",
];

fn is_in(list: &[&str], s: &str) -> bool {
    list.contains(&s)
}

// =============================================================================
// HELPER FUNCTIONS
// =============================================================================

/// `os.path.join(a, b)`.
fn join(a: &str, b: &str) -> String {
    pp::join2(a, b)
}

/// `os.path.join(a, b, c, ...)`.
fn join_all(a: &str, rest: &[&str]) -> String {
    pp::join(a, rest)
}

/// `_normalise_path_text`.
fn normalise_path_text(path: &str) -> String {
    pp::normpath(path).replace('\\', "/")
}

/// `os.path.basename(os.path.normpath(path))`.
fn norm_basename(path: &str) -> String {
    pp::basename(&pp::normpath(path)).to_owned()
}

/// `str.count(os.sep)` of `os.path.normpath(path)`.
fn sep_count(path: &str) -> i64 {
    i64::try_from(pp::normpath(path).matches('/').count()).unwrap_or(i64::MAX)
}

/// `_similarity_ignore_words()`.
fn similarity_ignore_words() -> &'static HashSet<String> {
    static WORDS: OnceLock<HashSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        config::SIMILARITY_IGNORE_WORDS
            .iter()
            .map(|w| py::casefold(w))
            .chain(MANDATORY_TITLE_QUALIFIERS.iter().map(|w| (*w).to_owned()))
            .collect()
    })
}

/// `_path_key`: `normcase(realpath(abspath(path)))` (`normcase` does
/// nothing on Linux).
fn path_key(path: &str) -> String {
    pp::realpath(&pp::abspath(path))
}

/// `_path_parts`.
fn path_parts(path: &str) -> Vec<String> {
    normalise_path_text(path)
        .split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `_is_path_within`.
fn is_path_within(path: &str, parent: &str) -> bool {
    if path.is_empty() || parent.is_empty() {
        return false;
    }
    let path_key = path_key(path);
    let parent_key = path_key_of(parent);
    pp::commonpath2(&path_key, &parent_key) == parent_key
}

fn path_key_of(path: &str) -> String {
    path_key(path)
}

/// The token regex of `_tokenize_name` on an ASCII chunk:
/// `re.findall(r'[A-Z]+(?=[A-Z][a-z]|\d|$)|[A-Z]?[a-z]+|[A-Za-z]+(?=\d)|\d+', chunk)`.
#[allow(clippy::many_single_char_names)]
fn token_findall(chunk: &str) -> Vec<String> {
    let c: Vec<char> = chunk.chars().collect();
    let n = c.len();
    let up = |i: usize| i < n && c[i].is_ascii_uppercase();
    let lo = |i: usize| i < n && c[i].is_ascii_lowercase();
    let dg = |i: usize| i < n && c[i].is_ascii_digit();
    let letter = |i: usize| up(i) || lo(i);
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let mut end = None;
        // [A-Z]+(?=[A-Z][a-z]|\d|$), greedy then giving back.
        let mut k = i;
        while up(k) {
            k += 1;
        }
        let mut e = k;
        while e > i {
            if (up(e) && lo(e + 1)) || dg(e) || e == n {
                end = Some(e);
                break;
            }
            e -= 1;
        }
        // [A-Z]?[a-z]+
        if end.is_none() {
            let start = if up(i) && lo(i + 1) {
                Some(i + 1)
            } else if lo(i) {
                Some(i)
            } else {
                None
            };
            if let Some(mut e) = start {
                while lo(e) {
                    e += 1;
                }
                end = Some(e);
            }
        }
        // [A-Za-z]+(?=\d)
        if end.is_none() {
            let mut k = i;
            while letter(k) {
                k += 1;
            }
            if k > i && dg(k) {
                end = Some(k);
            }
        }
        // \d+
        if end.is_none() && dg(i) {
            let mut e = i;
            while dg(e) {
                e += 1;
            }
            end = Some(e);
        }
        match end {
            Some(e) => {
                out.push(c[i..e].iter().collect());
                i = e;
            }
            None => i += 1,
        }
    }
    out
}

/// `_tokenize_name`.
///
/// Differs from 3.x on purpose (bug d of `detect-notes.md`, decision of
/// Matteo, 2026-12-20): `™`, `®` and `©` are removed before NFKC. 3.x
/// removed them after, when NFKC had already turned `™` into `TM`, so
/// `Celeste™` gave the tokens `Celeste` and `TM`.
fn tokenize_name(name: &str) -> Vec<String> {
    let cleaned = py::nfkc(&strip_marks(name));
    let cleaned: String = cleaned
        .chars()
        .filter(|c| !matches!(c, '\'' | '’'))
        .collect();
    let mut tokens = Vec::new();
    for chunk in cleaned.split(|c: char| !py::is_word(c)) {
        if chunk.is_empty() {
            continue;
        }
        let split = if chunk.is_ascii() {
            token_findall(chunk)
        } else {
            vec![chunk.to_owned()]
        };
        if split.is_empty() {
            tokens.push(chunk.to_owned());
        } else {
            tokens.extend(split);
        }
    }
    tokens
}

/// `_normalised_name_tokens`.
fn normalised_name_tokens(name: &str) -> Vec<String> {
    let mut result = Vec::new();
    for token in tokenize_name(name) {
        let upper = py::upper(&token);
        let normalized =
            roman_to_arabic(&upper).map_or_else(|| py::casefold(&token), str::to_owned);
        if normalized == "dont" {
            result.push("do".to_owned());
            result.push("not".to_owned());
        } else {
            result.push(normalized);
        }
    }
    result
}

/// `_version_tokens`.
///
/// Differs from 3.x on purpose (bug b of `detect-notes.md`, decision of
/// Matteo, 2026-12-20): a token is a number only if it is made of decimal
/// digits (`isdecimal()`), the ones `int()` accepts. 3.x checked
/// `isdigit()`, so a name with `❶` made `int()` raise and stopped the whole
/// search; now `❶` is an ordinary word.
fn version_tokens(name: &str) -> R<HashSet<String>> {
    let mut versions = HashSet::new();
    for token in tokenize_name(name) {
        let upper = py::upper(&token);
        if let Some(arabic) = roman_to_arabic(&upper) {
            versions.insert(arabic.to_owned());
        } else if py::str_isdecimal(&token) {
            let n = py::len(&token);
            let keep = if n <= 2 {
                true
            } else if n == 4 {
                let value = int(&token)?;
                value.len() == 4 && ("1900"..="2099").contains(&value.as_str())
            } else {
                false
            };
            if keep {
                versions.insert(int(&token)?);
            }
        }
    }
    Ok(versions)
}

/// `str(int(s))` for a string of decimal digits (it fails only for other
/// digits, which the callers no longer pass).
fn int(s: &str) -> R<String> {
    py::int_of_digits(s).map_err(Raised)
}

/// `_compact_name`.
fn compact_name(name: &str) -> String {
    normalised_name_tokens(name).concat()
}

/// `_add_alias`.
fn add_alias(aliases: &mut HashSet<String>, value: &str) {
    if value.is_empty() {
        return;
    }
    let value = py::strip(&py::collapse_spaces(value)).to_owned();
    let alphanumeric: String = value.chars().filter(|&c| py::is_alnum(c)).collect();
    if py::len(&alphanumeric) < 2 {
        return;
    }
    aliases.insert(py::remove_spaces(&value));
    aliases.insert(value);
    aliases.insert(alphanumeric);
}

/// `_acronym_variants`.
fn acronym_variants<S: AsRef<str>>(tokens: &[S]) -> HashSet<String> {
    let token_list: Vec<&str> = tokens
        .iter()
        .map(AsRef::as_ref)
        .filter(|t| !t.is_empty())
        .collect();
    if token_list.len() < 2 {
        return HashSet::new();
    }
    let mut raw_parts = String::new();
    let mut numeric_parts = String::new();
    let mut roman_parts = String::new();
    for token in token_list {
        let upper = py::upper(token);
        if let Some(arabic) = roman_to_arabic(&upper) {
            raw_parts.push_str(&upper);
            numeric_parts.push_str(arabic);
            roman_parts.push_str(&upper);
        } else if py::str_isdigit(token) {
            raw_parts.push_str(token);
            numeric_parts.push_str(token);
            roman_parts.push_str(arabic_to_roman(token).unwrap_or(token));
        } else {
            let first: String = token.chars().take(1).collect();
            let initial = py::upper(&first);
            raw_parts.push_str(&initial);
            numeric_parts.push_str(&initial);
            roman_parts.push_str(&initial);
        }
    }
    [raw_parts, numeric_parts, roman_parts]
        .into_iter()
        .filter(|p| py::len(p) >= 2)
        .collect()
}

/// `re.sub(<pattern>$, '', s)` for a pattern that only matches at the end:
/// `$` also matches before a final newline, which stays.
fn split_final_newline(s: &str) -> (&str, &str) {
    match s.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (s, ""),
    }
}

/// `_strip_executable_suffix`.
fn strip_executable_suffix(stem: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "-Win64-Shipping",
        "-Win32-Shipping",
        "-Linux-Shipping",
        "-Shipping",
        ".x86_64",
        ".x86",
    ];
    let mut result = stem.to_owned();
    for suffix in SUFFIXES {
        if py::lower(&result).ends_with(&py::lower(suffix)) {
            result = py::drop_last(&result, py::len(suffix)).to_owned();
            break;
        }
    }
    // re.sub(r'(?i)(launcher|server|client|editor)$', '', result)
    let (body, tail) = split_final_newline(&result);
    let mut stripped = None;
    for word in ["launcher", "server", "client", "editor"] {
        if let Some(head) = py::ci_strip_suffix(body, word) {
            stripped = Some(format!("{head}{tail}"));
            break;
        }
    }
    if let Some(s) = stripped {
        result = s;
    }
    // re.sub(r'[-_]+$', '', result).strip()
    let (body, tail) = split_final_newline(&result);
    let trimmed = format!("{}{tail}", body.trim_end_matches(['-', '_']));
    py::strip(&trimmed).to_owned()
}

/// The loop state of `_iter_install_name_hints`.
struct Hints {
    base_depth: i64,
    files_seen: usize,
    by_name: Vec<(String, u64)>,
}

/// `_iter_install_name_hints`: the executable names of the install folder
/// (at most three).
fn iter_install_name_hints(game_install_dir: Option<&str>) -> Vec<String> {
    let Some(game_install_dir) = game_install_dir.filter(|d| !d.is_empty()) else {
        return Vec::new();
    };
    if !fsx::isdir(game_install_dir) || is_unsafe_install_root(game_install_dir) {
        return Vec::new();
    }
    let mut hints = Hints {
        base_depth: sep_count(game_install_dir),
        files_seen: 0,
        by_name: Vec::new(),
    };
    fsx::walk(
        game_install_dir,
        join,
        &mut hints,
        |h, root, dirs, files| {
            let relative_depth = sep_count(root) - h.base_depth;
            if relative_depth >= 2 {
                dirs.clear();
            }
            dirs.retain(|d| {
                !matches!(
                    py::lower(d).as_str(),
                    "engine" | "redist" | "_commonredist" | "thirdparty"
                )
            });
            dirs.truncate(40);
            for filename in files.iter().take(80) {
                h.files_seen += 1;
                let lower = py::lower(filename);
                let is_executable = [
                    ".exe",
                    ".x86",
                    ".x86_64",
                    ".bin",
                    ".run",
                    ".sh",
                    ".appimage",
                ]
                .iter()
                .any(|s| lower.ends_with(s))
                    || (!filename.contains('.')
                        && ss_sources::fsx::is_executable(&join(root, filename)));
                if is_executable {
                    let stem = pp::splitext(filename).0;
                    let hint = strip_executable_suffix(stem);
                    let hint_lower = py::lower(&hint);
                    if py::len(&hint) >= 3
                        && !matches!(
                            hint_lower.as_str(),
                            "launcher" | "start" | "steam" | "proton" | "unitycrashhandler64"
                        )
                        && ![
                            "anticheat",
                            "crashhandler",
                            "unins",
                            "setup",
                            "installer",
                            "prerequisite",
                            "redistributable",
                        ]
                        .iter()
                        .any(|m| hint_lower.contains(m))
                    {
                        let size = fsx::getsize(&join(root, filename)).unwrap_or(0);
                        match h.by_name.iter_mut().find(|(k, _)| *k == hint) {
                            Some(entry) => entry.1 = entry.1.max(size),
                            None => h.by_name.push((hint, size)),
                        }
                    }
                }
                if h.files_seen >= 160 {
                    dirs.clear();
                    break;
                }
            }
            if h.files_seen >= 160 {
                Walk::Stop
            } else {
                Walk::Continue
            }
        },
    );
    let mut items = hints.by_name;
    items.sort_by_cached_key(|(hint, size)| (std::cmp::Reverse(*size), py::casefold(hint)));
    items.into_iter().take(3).map(|(hint, _)| hint).collect()
}

/// `™`, `®` and `©` removed (`re.sub(r'[™®©]', '', name)`).
fn strip_marks(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .collect()
}

/// `clean_for_comparison`.
///
/// Differs from 3.x on purpose (bug d, see [`tokenize_name`]): `™`, `®`
/// and `©` are removed before NFKC, so `Celeste™` gives `celeste`, not
/// `celestetm`.
pub fn clean_for_comparison(name: &str) -> String {
    let cleaned = py::nfkc(&strip_marks(name));
    let cleaned: String = cleaned
        .chars()
        .filter(|c| *c != ':')
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .collect();
    py::casefold(py::strip(&py::collapse_spaces(&cleaned)))
}

/// `re.sub(r'^(Play |Launch )', '', name, flags=re.IGNORECASE)`.
fn strip_play_launch(name: &str) -> &str {
    py::ci_strip_prefix(name, "Play ")
        .or_else(|| py::ci_strip_prefix(name, "Launch "))
        .unwrap_or(name)
}

/// `generate_abbreviations`.
pub fn generate_abbreviations(
    game_name_raw: &str,
    game_install_dir_raw: Option<&str>,
) -> Vec<String> {
    let mut abbreviations: HashSet<String> = HashSet::new();
    if game_name_raw.is_empty() {
        return Vec::new();
    }
    let display_name = strip_marks(strip_play_launch(game_name_raw));
    let display_name = py::strip(&display_name).to_owned();
    add_alias(&mut abbreviations, &display_name);

    let raw_tokens = tokenize_name(&display_name);
    let normalised_tokens: Vec<String> = raw_tokens
        .iter()
        .map(|t| roman_to_arabic(&py::upper(t)).map_or_else(|| t.clone(), str::to_owned))
        .collect();
    if normalised_tokens != raw_tokens {
        add_alias(&mut abbreviations, &normalised_tokens.join(" "));
    }
    let inverse_tokens: Vec<String> = raw_tokens
        .iter()
        .map(|t| arabic_to_roman(t).map_or_else(|| t.clone(), str::to_owned))
        .collect();
    if inverse_tokens != raw_tokens {
        add_alias(&mut abbreviations, &inverse_tokens.join(" "));
    }

    let ignore_words = similarity_ignore_words();
    let significant_tokens: Vec<&String> = raw_tokens
        .iter()
        .filter(|t| !ignore_words.contains(&py::lower(t)) && (py::len(t) > 1 || py::str_isdigit(t)))
        .collect();
    abbreviations.extend(acronym_variants(&raw_tokens));
    abbreviations.extend(acronym_variants(&significant_tokens));

    for (index, token) in raw_tokens.iter().enumerate() {
        if roman_to_arabic(&py::upper(token)).is_some() || py::str_isdigit(token) {
            let prefix_tokens = &raw_tokens[..=index];
            if prefix_tokens.len() >= 2 {
                add_alias(&mut abbreviations, &prefix_tokens.join(" "));
                abbreviations.extend(acronym_variants(prefix_tokens));
                let numeric_prefix: Vec<String> = prefix_tokens
                    .iter()
                    .map(|p| {
                        roman_to_arabic(&py::upper(p)).map_or_else(|| p.clone(), str::to_owned)
                    })
                    .collect();
                add_alias(&mut abbreviations, &numeric_prefix.join(" "));
                abbreviations.extend(acronym_variants(&numeric_prefix));
            }
            break;
        }
    }

    if let Some((before, _)) = display_name.split_once(':') {
        let before_colon = py::strip(before);
        if tokenize_name(before_colon).len() >= 2 {
            add_alias(&mut abbreviations, before_colon);
        }
    }

    for hint in iter_install_name_hints(game_install_dir_raw) {
        add_alias(&mut abbreviations, &hint);
    }

    let mut final_abbreviations: Vec<String> = abbreviations
        .into_iter()
        .filter(|a| {
            !a.is_empty()
                && a.chars().filter(|&c| py::is_alnum(c)).count() >= 2
                && !is_in(GENERIC_CONTAINER_FOLDERS, &clean_for_comparison(a))
        })
        .collect();
    final_abbreviations
        .sort_by_cached_key(|v| (std::cmp::Reverse(py::len(v)), py::lower(v), v.clone()));
    final_abbreviations
}

/// `matches_initial_sequence`.
pub fn matches_initial_sequence(folder_name: &str, game_title_words: &[String]) -> bool {
    if folder_name.is_empty() || game_title_words.is_empty() {
        return false;
    }
    let expected: String = game_title_words
        .iter()
        .filter_map(|w| w.chars().next())
        .filter(char::is_ascii)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    py::upper(folder_name) == expected
}

/// `are_names_similar` (thefuzz is always there in 3.x builds).
#[allow(clippy::too_many_lines)]
fn are_names_similar(
    name1_game_variant: &str,
    name2_path_component: &str,
    fuzzy_threshold: i64,
    game_title_sig_words_for_seq: Option<&[String]>,
) -> R<bool> {
    let tokens1 = normalised_name_tokens(name1_game_variant);
    let tokens2 = normalised_name_tokens(name2_path_component);
    if tokens1.is_empty() || tokens2.is_empty() {
        return Ok(false);
    }
    let compact1 = tokens1.concat();
    let compact2 = tokens2.concat();
    if compact1 == compact2 {
        return Ok(true);
    }

    let versions1 = version_tokens(name1_game_variant)?;
    let versions2 = version_tokens(name2_path_component)?;
    let version_mismatch =
        versions1 != versions2 && (!versions1.is_empty() || !versions2.is_empty());

    let ignore_words = similarity_ignore_words();
    let significant = |tokens: &[String]| -> Vec<String> {
        tokens
            .iter()
            .filter(|t| !ignore_words.contains(*t) && (py::len(t) > 1 || py::str_isdigit(t)))
            .cloned()
            .collect()
    };
    let significant1 = significant(&tokens1);
    let significant2 = significant(&tokens2);
    let grammatical = |tokens: &[String]| -> Vec<String> {
        tokens
            .iter()
            .filter(|t| !is_in(GRAMMATICAL_TITLE_WORDS, t))
            .cloned()
            .collect()
    };
    let grammatical1 = grammatical(&tokens1);
    let grammatical2 = grammatical(&tokens2);

    if !version_mismatch && !grammatical1.is_empty() && grammatical1 == grammatical2 {
        return Ok(true);
    }

    let on_disk_suffix = grammatical2.get(grammatical1.len()..).unwrap_or(&[]);
    if !version_mismatch
        && grammatical1.len() >= 2
        && grammatical2
            .get(..grammatical1.len())
            .unwrap_or(&grammatical2[..])
            == &grammatical1[..]
        && !on_disk_suffix.is_empty()
        && on_disk_suffix
            .iter()
            .all(|t| is_in(OPTIONAL_ON_DISK_VARIANT_SUFFIXES, t))
    {
        return Ok(true);
    }

    if !version_mismatch && py::len(&compact2) >= 5 && compact1.starts_with(&compact2) {
        let version_anchored = !versions1.is_empty() && versions1 == versions2;
        let token_prefix = tokens1.get(..tokens2.len()).unwrap_or(&tokens1[..]) == &tokens2[..];
        let omitted_tokens: &[String] = if token_prefix {
            tokens1.get(tokens2.len()..).unwrap_or(&[])
        } else {
            &[]
        };
        let edition_only_suffix =
            !omitted_tokens.is_empty() && omitted_tokens.iter().all(|t| ignore_words.contains(t));
        if version_anchored || edition_only_suffix {
            return Ok(true);
        }
    }

    if !version_mismatch
        && significant2.len() == 1
        && significant1.len() >= 3
        && py::len(&significant2[0]) >= 4
        && significant1[1..significant1.len() - 1].contains(&significant2[0])
    {
        return Ok(true);
    }

    if let Some(words) = game_title_sig_words_for_seq.filter(|w| !w.is_empty())
        && py::len(&compact2) <= 6
        && matches_initial_sequence(name2_path_component, words)
    {
        return Ok(true);
    }

    let expected_for_folder: HashSet<String> = acronym_variants(&tokenize_name(name1_game_variant))
        .into_iter()
        .chain(acronym_variants(&significant1))
        .map(|a| py::casefold(&a))
        .collect();
    if expected_for_folder.contains(&py::casefold(&compact2)) {
        return Ok(true);
    }
    let expected_for_game: HashSet<String> = acronym_variants(&tokenize_name(name2_path_component))
        .into_iter()
        .chain(acronym_variants(&significant2))
        .map(|a| py::casefold(&a))
        .collect();
    if expected_for_game.contains(&py::casefold(&compact1)) {
        return Ok(true);
    }

    if !version_mismatch && 0 < fuzzy_threshold && fuzzy_threshold <= 100 {
        let clean1 = tokens1.join(" ");
        let clean2 = tokens2.join(" ");
        if fuzz::token_sort_ratio(&clean1, &clean2) >= fuzzy_threshold {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The `game` group of
/// `re.match(r'^(?P<game>.+?)\s+by\s+(?P<publisher>.+)$', component, re.IGNORECASE)`.
fn unity_product_game(component: &str) -> Option<String> {
    let chars: Vec<char> = component.chars().collect();
    let n = chars.len();
    let space = |i: usize| i < n && py::is_space(chars[i]);
    // `.+$`: one or more characters other than a newline, up to the end
    // or up to a final newline.
    let dot_plus_end = |from: usize| -> bool {
        let m = chars[from..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(n, |p| from + p);
        m > from && (m == n || m == n - 1)
    };
    for g in 1..=n {
        if chars[g - 1] == '\n' {
            return None;
        }
        let mut w = g;
        while space(w) {
            w += 1;
        }
        if w == g || w + 1 >= n || !py::ci_eq(chars[w], 'b') || !py::ci_eq(chars[w + 1], 'y') {
            continue;
        }
        let r = w + 2;
        let mut w2 = r;
        while space(w2) {
            w2 += 1;
        }
        for k in (r + 1..=w2).rev() {
            if k < n && dot_plus_end(k) {
                let game: String = chars[..g].iter().collect();
                return Some(py::strip(&game).to_owned());
            }
        }
    }
    None
}

/// `re.sub(r'[-_ ]\d{5,}$', '', component).strip()`.
fn strip_renpy_identifier(component: &str) -> String {
    let chars: Vec<char> = component.chars().collect();
    let n = chars.len();
    let e = if component.ends_with('\n') { n - 1 } else { n };
    let mut s = e;
    while s > 0 && py::is_decimal(chars[s - 1]) {
        s -= 1;
    }
    let out: String = if e - s >= 5 && s >= 1 && matches!(chars[s - 1], '-' | '_' | ' ') {
        chars[..s - 1].iter().chain(chars[e..].iter()).collect()
    } else {
        component.to_owned()
    };
    py::strip(&out).to_owned()
}

/// `_is_flatpak_app_base`.
fn is_flatpak_app_base(path: &str) -> bool {
    let parts: Vec<String> = path_parts(path).iter().map(|p| py::casefold(p)).collect();
    parts.len() >= 2 && parts[parts.len() - 2] == ".var" && parts[parts.len() - 1] == "app"
}

/// `_is_renpy_base`.
fn is_renpy_base(path: &str) -> bool {
    py::casefold(&norm_basename(path)) == ".renpy"
}

/// `_is_generic_container`.
fn is_generic_container(path: &str) -> bool {
    is_in(GENERIC_CONTAINER_FOLDERS, &py::lower(&norm_basename(path)))
}

/// `_is_unsafe_install_root`.
fn is_unsafe_install_root(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    let normalized =
        py::casefold(normalise_path_text(&pp::realpath(&pp::abspath(path))).trim_end_matches('/'));
    let basename = py::casefold(&norm_basename(path));
    if matches!(
        basename.as_str(),
        "bin" | "sbin" | "lib" | "lib64" | "usr" | "etc"
    ) {
        return true;
    }
    matches!(
        normalized.as_str(),
        "/bin"
            | "/sbin"
            | "/usr"
            | "/usr/bin"
            | "/usr/sbin"
            | "/usr/lib"
            | "/usr/lib64"
            | "/lib"
            | "/lib64"
            | "/etc"
            | "/var"
            | "/boot"
            | "/dev"
            | "/proc"
            | "/sys"
            | "/run"
    )
}

/// `sorted(names, key=str.casefold)`.
fn sorted_casefold(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_cached_key(|n| py::casefold(n));
    names
}

/// `_has_named_save_subdir`.
fn has_named_save_subdir(path: &str) -> bool {
    const MAX_DEPTH: i64 = 2;
    let base_depth = sep_count(path);
    let mut found = false;
    fsx::walk(path, join, &mut found, |found, root, dirs, _| {
        let relative_depth = sep_count(root) - base_depth;
        if relative_depth >= MAX_DEPTH {
            dirs.clear();
            return Walk::Continue;
        }
        let sorted = sorted_casefold(std::mem::take(dirs));
        *dirs = sorted.into_iter().take(60).collect();
        if dirs
            .iter()
            .any(|d| is_in(SPECIFIC_SAVE_FOLDERS, &py::lower(d)))
        {
            *found = true;
            return Walk::Stop;
        }
        Walk::Continue
    });
    found
}

/// `re.match(r'^(?:user|profile|slot|save|player)\d*\.(?:dat|bin)$', name)`.
fn is_numbered_save_dat(name: &str) -> bool {
    for word in ["user", "profile", "slot", "save", "player"] {
        let Some(rest) = name.strip_prefix(word) else {
            continue;
        };
        let rest = rest.trim_start_matches(py::is_decimal);
        let Some(rest) = rest.strip_prefix('.') else {
            continue;
        };
        for ext in ["dat", "bin"] {
            if let Some(end) = rest.strip_prefix(ext)
                && (end.is_empty() || end == "\n")
            {
                return true;
            }
        }
    }
    false
}

/// The extension of `os.path.splitext(name)` without its dot.
fn ext_nodot(name: &str) -> &str {
    let ext = pp::splitext(name).1;
    ext.trim_start_matches('.')
}

fn strict_exts() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        config::LINUX_STRICT_SAVE_EXTENSIONS
            .iter()
            .map(|e| py::lower(e).trim_start_matches('.').to_owned())
            .collect()
    })
}

fn strict_keywords() -> &'static Vec<String> {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| {
        config::LINUX_STRICT_SAVE_FILENAME_KEYWORDS
            .iter()
            .map(|k| py::casefold(k))
            .collect()
    })
}

/// `_scan_dir_for_save_evidence`.
fn scan_dir_for_save_evidence(dir_path: &str) -> (bool, usize) {
    let strict_exts = strict_exts();
    let strict_keywords = strict_keywords();
    let Some(names) = fsx::listdir(dir_path) else {
        return (false, 0);
    };
    let evidence_priority = |item_name: &String| -> (u8, String) {
        let item_lower = py::casefold(item_name);
        let extension = ext_nodot(&item_lower);
        let database_save = extension == "db"
            && DATABASE_SAVE_KEYWORDS
                .iter()
                .any(|k| item_lower.contains(k));
        let shaped_name = item_lower == "steam_autocloud.vdf"
            || is_numbered_save_dat(&item_lower)
            || strict_exts.contains(extension)
            || database_save
            || (!is_in(NON_SAVE_FILENAME_EXTENSIONS, extension)
                && strict_keywords
                    .iter()
                    .any(|k| item_lower.contains(k.as_str())));
        (u8::from(!shaped_name), item_lower)
    };
    let mut names = names;
    names.sort_by_cached_key(evidence_priority);

    let mut has_evidence = false;
    let mut save_file_count = 0;
    let mut files_scanned_count = 0;
    for item_name in &names {
        if files_scanned_count >= config::MAX_FILES_TO_SCAN_IN_DIR_LINUX_HINT {
            break;
        }
        let item_path = join(dir_path, item_name);
        if !fsx::isfile(&item_path) {
            continue;
        }
        files_scanned_count += 1;
        let item_name_lower = py::lower(item_name);
        let ext_lower = ext_nodot(&item_name_lower);
        let is_matching_file = if item_name_lower == "steam_autocloud.vdf"
            || (ext_lower == "db"
                && DATABASE_SAVE_KEYWORDS
                    .iter()
                    .any(|k| item_name_lower.contains(k)))
            || is_numbered_save_dat(&item_name_lower)
        {
            true
        } else if item_name_lower == "remotecache.vdf"
            || is_in(NON_SAVE_FILENAME_EXTENSIONS, ext_lower)
        {
            false
        } else if config::LINUX_STRICT_EVIDENCE_MODE {
            strict_exts.contains(ext_lower)
                || strict_keywords
                    .iter()
                    .any(|kw| item_name_lower.contains(kw.as_str()))
        } else {
            common_save_extensions_nodot().contains(ext_lower)
                || common_save_filenames_lower().contains(&item_name_lower)
        };
        if is_matching_file {
            has_evidence = true;
            save_file_count += 1;
        }
    }
    (has_evidence, save_file_count)
}

fn common_save_extensions_nodot() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        config::COMMON_SAVE_EXTENSIONS
            .iter()
            .map(|e| py::lower(e.trim_start_matches('.')))
            .collect()
    })
}

fn common_save_filenames_lower() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        config::COMMON_SAVE_FILENAMES
            .iter()
            .map(|f| py::lower(f))
            .collect()
    })
}

// =============================================================================
// STATE
// =============================================================================

/// One entry of `state.guesses_data` (the fields the ranking reads).
struct Guess {
    path: String,
    source: String,
    has_saves_hint: bool,
    has_saves_direct: bool,
    explicit_name_match: bool,
    steam_app_id: Option<String>,
}

/// `LinuxSearchState`, plus the cancellation manager every 3.x function
/// receives.
struct State<'a> {
    env: &'a DetectEnv,
    cancel: Option<&'a dyn Cancel>,

    game_name_raw: String,
    game_name_cleaned: String,
    game_install_dir: Option<String>,
    game_abbreviations: Vec<String>,
    game_abbreviations_lower: HashSet<String>,
    game_title_original_sig_words_for_seq: Vec<String>,

    known_companies_lower: HashSet<String>,
    linux_common_save_subdirs_lower: HashSet<String>,
    linux_known_save_locations: Vec<(String, String)>,

    installed_steam_games: &'a [SteamGame],

    current_steam_app_id: Option<String>,
    steam_userdata_path: Option<String>,
    steam_id3_to_use: Option<String>,
    steam_userdata_roots: Vec<String>,

    is_exploring_install_dir: bool,
    install_dir_root: Option<String>,
    directories_explored: usize,
    explored_paths: HashSet<String>,

    guesses_data: Vec<Guess>,
    candidate_paths_by_key: HashMap<String, usize>,
}

impl State<'_> {
    fn is_cancelled(&self) -> bool {
        crate::is_cancelled(self.cancel)
    }

    /// `os.path.expanduser('~')`.
    fn home(&self) -> String {
        pp::expanduser("~", &self.env.environ)
    }

    /// `os.getenv(name) or default`.
    fn getenv_or(&self, name: &str, default: String) -> String {
        self.env
            .environ
            .get_non_empty(name)
            .map_or(default, str::to_owned)
    }

    fn xdg_data_home(&self) -> String {
        let home = self.home();
        self.getenv_or("XDG_DATA_HOME", join_all(&home, &[".local", "share"]))
    }

    fn xdg_config_home(&self) -> String {
        let home = self.home();
        self.getenv_or("XDG_CONFIG_HOME", join(&home, ".config"))
    }

    /// `config.get_default_backup_dir()` on Linux.
    fn default_backup_dir(&self) -> String {
        join(&self.home(), "GameSaveBackups")
    }

    fn component_is_common_save_dir(&self, lower: &str) -> bool {
        self.linux_common_save_subdirs_lower.contains(lower) || is_in(SPECIFIC_SAVE_FOLDERS, lower)
    }
}

/// `_build_search_state`.
#[allow(clippy::too_many_lines)]
fn build_search_state<'a>(
    request: &'a Request,
    appid: Option<String>,
    steam_id3_to_use: Option<String>,
    env: &'a DetectEnv,
    cancel: Option<&'a dyn Cancel>,
) -> State<'a> {
    let game_name_raw = request.game_name.clone();
    let game_name_cleaned = clean_for_comparison(&game_name_raw);

    let temp: String = game_name_raw
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©' | ':'))
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .collect();
    let temp = py::strip(&py::collapse_spaces(&temp)).to_owned();
    let ignore = similarity_ignore_words();
    let mut sig_words: Vec<String> = temp
        .split(' ')
        .filter(|w| !w.is_empty() && !ignore.contains(&py::lower(w)))
        .map(str::to_owned)
        .collect();
    if sig_words.is_empty() && !game_name_cleaned.is_empty() {
        sig_words = game_name_cleaned.split(' ').map(str::to_owned).collect();
    }

    let mut game_abbreviations =
        generate_abbreviations(&game_name_raw, request.game_install_dir.as_deref());
    if !game_abbreviations.contains(&game_name_cleaned) {
        game_abbreviations.push(game_name_cleaned.clone());
    }
    let game_abbreviations_lower = game_abbreviations
        .iter()
        .map(|a| clean_for_comparison(a))
        .filter(|a| !a.is_empty())
        .collect();

    let known_companies_lower = config::COMMON_PUBLISHERS
        .iter()
        .map(|kc| py::casefold(py::strip(kc)))
        .filter(|kc| !kc.is_empty())
        .collect();
    let linux_common_save_subdirs_lower = config::LINUX_COMMON_SAVE_SUBDIRS
        .iter()
        .map(|c| py::lower(c))
        .collect();

    // Known save locations: an ordered dict (a key set again keeps its place).
    let environ = &env.environ;
    let home_dir = pp::expanduser("~", environ);
    let xdg_data_home = environ
        .get_non_empty("XDG_DATA_HOME")
        .map_or_else(|| join_all(&home_dir, &[".local", "share"]), str::to_owned);
    let xdg_config_home = environ
        .get_non_empty("XDG_CONFIG_HOME")
        .map_or_else(|| join(&home_dir, ".config"), str::to_owned);
    let mut locations: Vec<(String, String)> = Vec::new();
    let mut set_location = |desc: String, path: String| {
        if let Some(entry) = locations.iter_mut().find(|(d, _)| *d == desc) {
            entry.1 = path;
        } else {
            locations.push((desc, path));
        }
    };
    set_location(
        "XDG Data".to_owned(),
        pp::expanduser(&xdg_data_home, environ),
    );
    set_location(
        "XDG Config".to_owned(),
        pp::expanduser(&xdg_config_home, environ),
    );
    set_location(
        "Godot App Userdata".to_owned(),
        join_all(
            &pp::expanduser(&xdg_data_home, environ),
            &["godot", "app_userdata"],
        ),
    );
    for item in config::LINUX_KNOWN_SAVE_LOCATIONS {
        let desc = item
            .replace('~', "Home")
            .replace("/.", "/")
            .trim_matches('/')
            .replace('/', "_");
        let desc = if desc.is_empty() {
            "UnknownLocation".to_owned()
        } else {
            desc
        };
        set_location(desc, pp::expanduser(item, environ));
    }

    let steam_userdata_roots = request
        .steam_userdata_path
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| pp::normpath(&pp::abspath(p)))
        .collect();

    State {
        env,
        cancel,
        game_name_raw,
        game_name_cleaned,
        game_install_dir: request.game_install_dir.clone(),
        game_abbreviations,
        game_abbreviations_lower,
        game_title_original_sig_words_for_seq: sig_words,
        known_companies_lower,
        linux_common_save_subdirs_lower,
        linux_known_save_locations: locations,
        installed_steam_games: request.installed_steam_games.as_deref().unwrap_or(&[]),
        current_steam_app_id: appid,
        steam_userdata_path: request.steam_userdata_path.clone(),
        steam_id3_to_use,
        steam_userdata_roots,
        is_exploring_install_dir: false,
        install_dir_root: None,
        directories_explored: 0,
        explored_paths: HashSet::new(),
        guesses_data: Vec::new(),
        candidate_paths_by_key: HashMap::new(),
    }
}

// =============================================================================
// NAME AND PATH MATCHING
// =============================================================================

impl State<'_> {
    /// `_component_matches_game`.
    fn component_matches_game(&self, component: &str) -> R<bool> {
        if component.is_empty() {
            return Ok(false);
        }
        let cleaned_component = clean_for_comparison(component);
        let stripped_component = cleaned_component.trim_start_matches('.');
        if stripped_component.is_empty() || is_in(GENERIC_CONTAINER_FOLDERS, stripped_component) {
            return Ok(false);
        }
        let mut comparison_components = vec![component.to_owned()];
        if let Some(game) = unity_product_game(component) {
            comparison_components.push(game);
        }
        for comparison_component in &comparison_components {
            let cleaned_comparison = clean_for_comparison(comparison_component);
            let stripped_comparison = cleaned_comparison.trim_start_matches('.');
            let compact_component = compact_name(comparison_component);
            for abbreviation in &self.game_abbreviations {
                let cleaned_abbreviation = clean_for_comparison(abbreviation);
                if cleaned_comparison == cleaned_abbreviation
                    || stripped_comparison == cleaned_abbreviation
                    || compact_component == compact_name(abbreviation)
                {
                    return Ok(true);
                }
            }
            if are_names_similar(
                &self.game_name_raw,
                comparison_component,
                config::FUZZY_THRESHOLD_BASENAME_MATCH,
                Some(&self.game_title_original_sig_words_for_seq),
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `_component_matches_company`.
    fn component_matches_company(&self, component: &str) -> bool {
        let cleaned = py::casefold(py::strip(component));
        !cleaned.is_empty()
            && (self.known_companies_lower.contains(&cleaned)
                || self
                    .known_companies_lower
                    .contains(cleaned.trim_start_matches('.')))
    }

    /// `_flatpak_package_matches_game`.
    fn flatpak_package_matches_game(&self, component: &str) -> R<bool> {
        let package_parts: Vec<&str> = component.split('.').filter(|p| !p.is_empty()).collect();
        if package_parts.len() < 3 {
            return Ok(false);
        }
        self.component_matches_game(package_parts[package_parts.len() - 1])
    }

    /// `_renpy_directory_matches_game`.
    fn renpy_directory_matches_game(&self, component: &str) -> R<bool> {
        let without_identifier = strip_renpy_identifier(component);
        Ok(without_identifier != component && self.component_matches_game(&without_identifier)?)
    }

    /// `_contains_direct_game_child`.
    fn contains_direct_game_child(&self, directory: &str) -> R<bool> {
        let Some(names) = fsx::listdir(directory) else {
            return Ok(false);
        };
        for child_name in sorted_casefold(names).iter().take(200) {
            let child_path = join(directory, child_name);
            if !fsx::isdir(&child_path) {
                continue;
            }
            if self.component_matches_game(child_name)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `_path_has_game_context`.
    fn path_has_game_context(&self, path: &str) -> R<bool> {
        let mut parts = path_parts(path);
        let mut proton_scope_found = false;
        if let Some(appid) = self
            .current_steam_app_id
            .as_deref()
            .filter(|a| !a.is_empty())
        {
            for index in 0..parts.len().saturating_sub(2) {
                if py::casefold(&parts[index]) == "compatdata"
                    && parts[index + 1] == appid
                    && py::casefold(&parts[index + 2]) == "pfx"
                {
                    parts = parts[index + 3..].to_vec();
                    proton_scope_found = true;
                    break;
                }
            }
        }
        if !proton_scope_found {
            let mut scope_candidates = vec![self.home()];
            scope_candidates.extend(
                self.linux_known_save_locations
                    .iter()
                    .map(|(_, p)| p.clone()),
            );
            if let Some(dir) = self.game_install_dir.as_deref().filter(|d| !d.is_empty()) {
                scope_candidates.push(pp::dirname(&pp::abspath(dir)).to_owned());
            }
            let containing: Vec<&String> = scope_candidates
                .iter()
                .filter(|s| !s.is_empty() && is_path_within(path, s))
                .collect();
            if !containing.is_empty() {
                // max() keeps the first of the longest.
                let mut scope = containing[0];
                let mut best = py::len(&normalise_path_text(scope));
                for candidate in &containing[1..] {
                    let len = py::len(&normalise_path_text(candidate));
                    if len > best {
                        best = len;
                        scope = candidate;
                    }
                }
                parts = path_parts(&pp::relpath(path, scope));
                if is_flatpak_app_base(scope)
                    && !parts.is_empty()
                    && self.flatpak_package_matches_game(&parts[0])?
                {
                    return Ok(true);
                }
                if is_renpy_base(scope)
                    && !parts.is_empty()
                    && self.renpy_directory_matches_game(&parts[0])?
                {
                    return Ok(true);
                }
            }
        }
        for component in parts.iter().rev() {
            if self.component_matches_game(component)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `_path_has_appid_context`.
    fn path_has_appid_context(&self, path: &str) -> bool {
        match self
            .current_steam_app_id
            .as_deref()
            .filter(|a| !a.is_empty())
        {
            Some(appid) => path_parts(path).iter().any(|p| p == appid),
            None => false,
        }
    }

    /// `_deep_scan_save_evidence`.
    fn deep_scan_save_evidence(&self, path: &str) -> (bool, usize) {
        const MAX_DEPTH: i64 = 3;
        let base_depth = sep_count(path);
        let mut found = 0usize;
        fsx::walk(path, join, &mut found, |found, root, dirs, _| {
            if self.is_cancelled() {
                return Walk::Stop;
            }
            let relative_depth = sep_count(root) - base_depth;
            if relative_depth > MAX_DEPTH {
                dirs.clear();
                return Walk::Continue;
            }
            let kept: Vec<String> = std::mem::take(dirs)
                .into_iter()
                .filter(|d| {
                    !matches!(
                        py::lower(d).as_str(),
                        ".cache"
                            | "cache"
                            | "logs"
                            | "log"
                            | "shadercache"
                            | "gpucache"
                            | "screenshots"
                    )
                })
                .collect();
            *dirs = sorted_casefold(kept).into_iter().take(60).collect();
            let (has_saves, count) = scan_dir_for_save_evidence(root);
            if has_saves {
                *found += count;
                if *found >= 5 {
                    return Walk::Stop;
                }
            }
            Walk::Continue
        });
        (found > 0, found)
    }

    /// `_is_potential_save_dir`.
    fn is_potential_save_dir(&self, dir_path: &str) -> R<(bool, bool)> {
        let basename = norm_basename(dir_path);
        let basename_lower = py::lower(&basename);
        let name_matches_game = self.component_matches_game(&basename)?;
        let is_common_save_dir = self.component_is_common_save_dir(&basename_lower);
        let (has_evidence, count) = scan_dir_for_save_evidence(dir_path);
        let has_actual = has_evidence && count >= config::MIN_SAVE_FILES_FOR_BONUS_LINUX;
        Ok((
            name_matches_game || is_common_save_dir || has_evidence,
            has_actual,
        ))
    }
}

// =============================================================================
// GUESS MANAGEMENT
// =============================================================================

impl State<'_> {
    /// `_add_guess`.
    #[allow(clippy::too_many_lines)] // One list of checks, as in 3.x.
    fn add_guess(
        &mut self,
        path_found: &str,
        source_description: &str,
        has_saves_hint_from_scan: bool,
    ) -> R<bool> {
        if path_found.is_empty() {
            return Ok(false);
        }
        let normalized_path = pp::normpath(&pp::abspath(path_found));
        let canonical_key = path_key(&normalized_path);
        if !fsx::isdir(&normalized_path) {
            return Ok(false);
        }
        if let Some(&index) = self.candidate_paths_by_key.get(&canonical_key) {
            let existing = &mut self.guesses_data[index];
            existing.has_saves_hint = existing.has_saves_hint || has_saves_hint_from_scan;
            existing.has_saves_direct = existing.has_saves_direct || has_saves_hint_from_scan;
            return Ok(false);
        }
        let backup_base_dir = self.default_backup_dir();
        if !backup_base_dir.is_empty() && is_path_within(&normalized_path, &backup_base_dir) {
            tracing::debug!(
                "Rejected {normalized_path}: inside the backups folder ({source_description})"
            );
            return Ok(false);
        }

        let basename = pp::basename(&normalized_path).to_owned();
        let basename_lower = py::lower(&basename);
        let source_lower = py::lower(source_description);
        let basename_matches_game = self.component_matches_game(&basename)?;
        let path_has_game_context = self.path_has_game_context(&normalized_path)?;
        let path_has_appid_context = self.path_has_appid_context(&normalized_path);
        let is_common_save_dir = self.component_is_common_save_dir(&basename_lower);
        let is_specific_save_dir = is_in(SPECIFIC_SAVE_FOLDERS, &basename_lower);

        let (scanned_has_saves, _) = scan_dir_for_save_evidence(&normalized_path);
        let has_saves = has_saves_hint_from_scan || scanned_has_saves;
        let has_save_structure = has_named_save_subdir(&normalized_path);

        let current_app_id_text = self.current_steam_app_id.as_deref().unwrap_or("None");
        let is_steam_userdata_candidate = source_lower.starts_with("steam userdata/")
            && path_has_appid_context
            && (basename == current_app_id_text
                || basename_lower == "remote"
                || is_common_save_dir
                || has_saves);
        let is_proton_scope = path_has_appid_context
            && (source_lower.contains("proton")
                || py::lower(&normalise_path_text(&normalized_path)).contains("/compatdata/"));
        let is_related_wine_scope = source_lower.contains("relatedwineprefix");
        let is_install_scope = source_lower.contains("installdirwalk");

        let in_scope = path_has_game_context || is_proton_scope || is_related_wine_scope;
        let mut accepted = is_steam_userdata_candidate
            || (has_saves && in_scope)
            || (is_specific_save_dir && in_scope)
            || (is_common_save_dir
                && path_has_game_context
                && !is_generic_container(&normalized_path))
            || (has_save_structure && in_scope)
            || (basename_matches_game
                && !is_install_scope
                && !is_generic_container(&normalized_path));

        if is_generic_container(&normalized_path) && !has_saves && !is_steam_userdata_candidate {
            accepted = false;
        }
        if !accepted {
            tracing::debug!(
                "Rejected {normalized_path}: neither its name nor its files say it is of this game ({source_description})"
            );
        }

        if accepted
            && !self.installed_steam_games.is_empty()
            && !py::str_isdigit(&basename)
            && !is_common_save_dir
            && config::LINUX_ENABLE_FUZZY_FILTER_OTHER_GAMES
        {
            let cleaned_folder = clean_for_comparison(&basename);
            for other in self.installed_steam_games {
                if other.appid == current_app_id_text {
                    continue;
                }
                if other.name.is_empty() {
                    continue;
                }
                if fuzz::token_set_ratio(&clean_for_comparison(&other.name), &cleaned_folder) >= 95
                    && !are_names_similar(&self.game_name_raw, &basename, 88, None)?
                {
                    tracing::debug!(
                        "Rejected {normalized_path}: it is of another Steam game, '{}' ({source_description})",
                        other.name
                    );
                    accepted = false;
                    break;
                }
            }
        }

        if !accepted {
            return Ok(false);
        }
        tracing::debug!(
            "Possible save folder {normalized_path}: {} ({source_description})",
            if has_saves {
                "saves inside"
            } else {
                "no saves seen inside"
            }
        );
        let index = self.guesses_data.len();
        self.guesses_data.push(Guess {
            path: normalized_path,
            source: source_description.to_owned(),
            has_saves_hint: has_saves,
            has_saves_direct: has_saves,
            explicit_name_match: basename_matches_game,
            steam_app_id: self.current_steam_app_id.clone().filter(|a| !a.is_empty()),
        });
        self.candidate_paths_by_key.insert(canonical_key, index);
        Ok(true)
    }
}

// =============================================================================
// RECURSIVE SEARCH
// =============================================================================

impl State<'_> {
    /// `_search_recursive`.
    #[allow(clippy::too_many_lines)]
    fn search_recursive(&mut self, start_dir: &str, depth: i64) -> R<()> {
        if self.is_cancelled() {
            return Ok(());
        }
        if depth > config::MAX_SEARCH_DEPTH_LINUX {
            return Ok(());
        }
        if !fsx::isdir(start_dir) {
            return Ok(());
        }
        let canonical_key = path_key(start_dir);
        if self.explored_paths.contains(&canonical_key) {
            return Ok(());
        }
        if self.directories_explored >= config::LINUX_MAX_DIRECTORIES_TO_EXPLORE {
            return Ok(());
        }
        self.directories_explored += 1;
        self.explored_paths.insert(canonical_key);

        let basename_raw = norm_basename(start_dir);
        let basename_lower = py::lower(&basename_raw);
        let (is_potential_current, has_saves_hint_current) =
            self.is_potential_save_dir(start_dir)?;
        let current_name_match_game = self.component_matches_game(&basename_raw)?
            || (is_renpy_base(pp::dirname(start_dir))
                && self.renpy_directory_matches_game(&basename_raw)?);
        let current_name_match_company = self.component_matches_company(&basename_raw);
        let current_is_common_save_dir = self.component_is_common_save_dir(&basename_lower);
        let path_has_context = self.path_has_game_context(start_dir)?;
        let path_has_appid = self.path_has_appid_context(start_dir);

        let mut should_add = current_name_match_game
            || (current_is_common_save_dir && (path_has_context || path_has_appid))
            || (has_saves_hint_current
                && (path_has_context || path_has_appid || self.is_exploring_install_dir));
        if self.is_exploring_install_dir && !(current_is_common_save_dir || has_saves_hint_current)
        {
            should_add = false;
        }

        if should_add && is_potential_current {
            let mut desc = if self.is_exploring_install_dir {
                let rel = match self.install_dir_root.as_deref().filter(|r| !r.is_empty()) {
                    Some(root) => pp::relpath(start_dir, root),
                    None => start_dir.to_owned(),
                };
                format!("InstallDirWalk/{rel} (Depth={depth})")
            } else {
                format!("{start_dir} (Depth={depth})")
            };
            if current_name_match_game {
                desc.push_str(" (GameMatch)");
            } else if current_name_match_company {
                desc.push_str(" (CompanyMatch)");
            } else if current_is_common_save_dir {
                desc.push_str(" (CommonSaveDir)");
            } else if has_saves_hint_current {
                desc.push_str(" (PotentialDirEvidence)");
            }
            self.add_guess(start_dir, &desc, has_saves_hint_current)?;
        }

        let Some(dir_contents) = fsx::listdir(start_dir) else {
            return Ok(());
        };
        let filtered: Vec<String> = dir_contents
            .into_iter()
            .filter(|name| {
                !is_in(config::LINUX_SKIP_DIRECTORIES, &py::lower(name))
                    && fsx::isdir(&join(start_dir, name))
            })
            .collect();
        let current_is_engine_container = is_in(ENGINE_CONTAINER_FOLDERS, &basename_lower);
        let mut engine_child_matches: HashMap<String, bool> = HashMap::new();
        if current_is_engine_container || depth < config::MAX_SHALLOW_EXPLORE_DEPTH_LINUX {
            for name in sorted_casefold(filtered.clone()).into_iter().take(200) {
                let value = self.contains_direct_game_child(&join(start_dir, &name))?;
                engine_child_matches.insert(name, value);
            }
        }

        // sorted(..., key=traversal_priority): every key first, then the sort.
        let start_is_renpy = is_renpy_base(start_dir);
        let start_is_flatpak = is_flatpak_app_base(start_dir);
        let mut keyed = Vec::with_capacity(filtered.len());
        for name in filtered {
            let lower = py::lower(&name);
            let priority = if self.component_matches_game(&name)?
                || engine_child_matches.get(&name).copied().unwrap_or(false)
                || (start_is_renpy && self.renpy_directory_matches_game(&name)?)
                || (start_is_flatpak && self.flatpak_package_matches_game(&name)?)
            {
                0
            } else if self.component_is_common_save_dir(&lower) {
                1
            } else if self.component_matches_company(&name) {
                2
            } else if matches!(
                lower.as_str(),
                "unity3d" | "unreal" | "unrealengine" | "godot" | "gamemaker"
            ) {
                3
            } else {
                4
            };
            keyed.push(((priority, py::casefold(&name)), name));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let limited: Vec<String> = keyed
            .into_iter()
            .take(config::MAX_SUB_ITEMS_TO_SCAN_LINUX)
            .map(|(_, name)| name)
            .collect();

        for item_name in limited {
            if self.is_cancelled() {
                return Ok(());
            }
            let item_path = join(start_dir, &item_name);
            if !fsx::isdir(&item_path) {
                continue;
            }
            let item_lower = py::lower(&item_name);
            let (sub_is_potential, sub_has_saves) = self.is_potential_save_dir(&item_path)?;
            let item_is_game_match = self.component_matches_game(&item_name)?
                || (start_is_renpy && self.renpy_directory_matches_game(&item_name)?);
            let item_is_flatpak_package_match =
                start_is_flatpak && self.flatpak_package_matches_game(&item_name)?;
            let item_contains_direct_game_child = engine_child_matches
                .get(&item_name)
                .copied()
                .unwrap_or(false);
            let item_is_company_match = self.component_matches_company(&item_name);
            let item_is_common_save_dir = self.component_is_common_save_dir(&item_lower);
            let item_is_container_dir = is_in(ENGINE_CONTAINER_FOLDERS, &item_lower);
            let shallow = depth < config::MAX_SHALLOW_EXPLORE_DEPTH_LINUX;

            let should_recurse = shallow
                || item_is_game_match
                || item_is_flatpak_package_match
                || item_contains_direct_game_child
                || item_is_company_match
                || item_is_common_save_dir
                || item_is_container_dir
                || sub_has_saves
                || path_has_context
                || current_name_match_company
                || current_is_engine_container;
            if should_recurse
                && (sub_is_potential
                    || shallow
                    || item_is_flatpak_package_match
                    || item_contains_direct_game_child
                    || item_is_company_match
                    || item_is_container_dir
                    || path_has_context
                    || current_name_match_company
                    || current_is_engine_container)
            {
                self.search_recursive(&item_path, depth + 1)?;
            }
        }
        Ok(())
    }
}

// =============================================================================
// PROTON SEARCH FUNCTIONS
// =============================================================================

/// The loop state of the `os.walk` in `_discover_related_heroic_prefixes`.
struct HeroicWalk {
    discovered: Vec<(String, String)>,
    visited: usize,
    error: Option<Raised>,
}

impl State<'_> {
    /// `_search_proton_prefix_deep` (every exception is caught and logged).
    fn search_proton_prefix_deep(
        &mut self,
        compatdata_path: &str,
        appid: &str,
        trusted_game_scope: bool,
    ) {
        let _ = self.search_proton_prefix_deep_body(compatdata_path, appid, trusted_game_scope);
    }

    fn search_proton_prefix_deep_body(
        &mut self,
        compatdata_path: &str,
        appid: &str,
        trusted_game_scope: bool,
    ) -> R<()> {
        let source_scope = if trusted_game_scope {
            "RelatedWinePrefix".to_owned()
        } else {
            format!("Proton AppID {appid}")
        };
        let users_root = join_all(compatdata_path, &["drive_c", "users"]);
        let mut user_dirs = Vec::new();
        if fsx::isdir(&users_root) {
            // os.listdir failing here raises out of the whole function.
            let Some(names) = fsx::listdir(&users_root) else {
                return Ok(());
            };
            for name in sorted_casefold(names) {
                let path = join(&users_root, &name);
                if fsx::isdir(&path) && !matches!(py::lower(&name).as_str(), "public" | "all users")
                {
                    user_dirs.push(path);
                }
            }
        }
        for user_dir in &user_dirs {
            if self.is_cancelled() {
                return Ok(());
            }
            let relative_roots = [
                join("AppData", "Local"),
                join("AppData", "LocalLow"),
                join("AppData", "Roaming"),
                "Documents".to_owned(),
                "My Documents".to_owned(),
                "Saved Games".to_owned(),
                "My Games".to_owned(),
                join("Documents", "My Games"),
                join("My Documents", "My Games"),
            ];
            for relative_root in &relative_roots {
                if self.is_cancelled() {
                    return Ok(());
                }
                let save_root = join(user_dir, relative_root);
                if !fsx::isdir(&save_root) {
                    continue;
                }
                let source_root = format!(
                    "{source_scope}/{}",
                    pp::relpath(&save_root, compatdata_path)
                );
                for alias in self.game_abbreviations.clone() {
                    let direct_path = join(&save_root, &alias);
                    if fsx::isdir(&direct_path) {
                        self.add_guess(
                            &direct_path,
                            &format!("{source_root}/Direct/{alias}"),
                            false,
                        )?;
                        self.search_recursive(&direct_path, 0)?;
                    }
                }
                self.directories_explored = 0;
                self.search_recursive(&save_root, 0)?;
                if py::lower(relative_root).contains("appdata") {
                    self.search_appdata_deep(
                        &save_root,
                        &pp::relpath(&save_root, compatdata_path),
                        appid,
                        trusted_game_scope,
                    )?;
                }
            }
        }

        let program_data_root = join_all(compatdata_path, &["drive_c", "ProgramData"]);
        if fsx::isdir(&program_data_root) {
            let source_root = format!("{source_scope}/ProgramData");
            for alias in self.game_abbreviations.clone() {
                let direct_path = join(&program_data_root, &alias);
                if fsx::isdir(&direct_path) {
                    self.add_guess(
                        &direct_path,
                        &format!("{source_root}/Direct/{alias}"),
                        false,
                    )?;
                }
            }
            self.directories_explored = 0;
            self.search_recursive(&program_data_root, 0)?;
        }
        Ok(())
    }

    /// `_search_appdata_deep` (catches only `OSError`).
    fn search_appdata_deep(
        &mut self,
        appdata_path: &str,
        path_variant: &str,
        appid: &str,
        trusted_game_scope: bool,
    ) -> R<()> {
        let source_scope = if trusted_game_scope {
            "RelatedWinePrefix AppData"
        } else {
            "Proton AppData"
        };
        let Some(names) = fsx::listdir(appdata_path) else {
            return Ok(());
        };
        for folder_name in sorted_casefold(names).into_iter().take(250) {
            if self.is_cancelled() {
                return Ok(());
            }
            let folder_path = join(appdata_path, &folder_name);
            if !fsx::isdir(&folder_path) {
                continue;
            }
            let folder_lower = py::lower(&folder_name);
            let is_known_publisher = self.known_companies_lower.contains(&folder_lower);
            let matches_game = self.component_matches_game(&folder_name)?;
            if matches_game {
                self.add_guess(
                    &folder_path,
                    &format!("{source_scope}/{path_variant}/{folder_name} ({appid})"),
                    false,
                )?;
                self.search_recursive(&folder_path, 0)?;
            }
            let saved_path = join(&folder_path, "Saved");
            if fsx::isdir(&saved_path) {
                let savegames_path = join(&saved_path, "SaveGames");
                if fsx::isdir(&savegames_path) {
                    let (savegames_has_saves, _) = scan_dir_for_save_evidence(&savegames_path);
                    self.add_guess(
                        &savegames_path,
                        &format!("{source_scope}/{path_variant}/{folder_name}/Saved/SaveGames (Unreal) ({appid})"),
                        savegames_has_saves,
                    )?;
                    self.search_recursive(&savegames_path, 0)?;
                    self.add_guess(
                        &saved_path,
                        &format!(
                            "{source_scope}/{path_variant}/{folder_name}/Saved (Unreal) ({appid})"
                        ),
                        false,
                    )?;
                }
            }
            if is_known_publisher || !matches_game {
                let Some(subfolders) = fsx::listdir(&folder_path) else {
                    continue;
                };
                for subfolder in sorted_casefold(subfolders).into_iter().take(100) {
                    if self.is_cancelled() {
                        return Ok(());
                    }
                    let subfolder_path = join(&folder_path, &subfolder);
                    if !fsx::isdir(&subfolder_path) {
                        continue;
                    }
                    if self.component_matches_game(&subfolder)? {
                        self.add_guess(
                            &subfolder_path,
                            &format!(
                                "{source_scope}/{path_variant}/{folder_name}/{subfolder} ({appid})"
                            ),
                            false,
                        )?;
                        self.search_recursive(&subfolder_path, 0)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// `_search_snap_games` (every exception is caught and logged).
    fn search_snap_games(&mut self) {
        let _ = self.search_snap_games_body();
    }

    fn search_snap_games_body(&mut self) -> R<()> {
        let snap_base = join(&self.home(), "snap");
        if !fsx::isdir(&snap_base) {
            return Ok(());
        }
        let Some(names) = fsx::listdir(&snap_base) else {
            return Ok(());
        };
        let snap_dirs: Vec<String> = sorted_casefold(names)
            .into_iter()
            .filter(|d| fsx::isdir(&join(&snap_base, d)))
            .collect();
        for snap_dir in snap_dirs {
            if self.is_cancelled() {
                return Ok(());
            }
            if !self.component_matches_game(&snap_dir)? {
                continue;
            }
            let snap_game_path = join(&snap_base, &snap_dir);
            for scope_name in ["common", "current"] {
                let scope_path = join(&snap_game_path, scope_name);
                if !fsx::isdir(&scope_path) {
                    continue;
                }
                let search_roots = [
                    scope_path.clone(),
                    join_all(&scope_path, &[".local", "share"]),
                    join(&scope_path, ".config"),
                    join(&scope_path, "data"),
                ];
                for search_root in &search_roots {
                    if !fsx::isdir(search_root) {
                        continue;
                    }
                    self.directories_explored = 0;
                    self.search_recursive(search_root, 0)?;
                }
            }
        }
        Ok(())
    }

    /// `_discover_related_heroic_prefixes`.
    fn discover_related_heroic_prefixes(&self) -> R<Vec<String>> {
        let Some(install_dir) = self.game_install_dir.as_deref().filter(|d| !d.is_empty()) else {
            return Ok(Vec::new());
        };
        if !fsx::isdir(install_dir) {
            return Ok(Vec::new());
        }
        let mut heroic_root = None;
        let mut current = pp::abspath(install_dir);
        for _ in 0..8 {
            if py::casefold(pp::basename(&current)) == "heroic" {
                heroic_root = Some(current.clone());
                break;
            }
            let parent = pp::dirname(&current).to_owned();
            if parent.is_empty() || parent == current {
                break;
            }
            current = parent;
        }
        let Some(heroic_root) = heroic_root else {
            return Ok(Vec::new());
        };
        let Some(names) = fsx::listdir(&heroic_root) else {
            return Ok(Vec::new());
        };
        let Some(prefixes_name) = names
            .into_iter()
            .find(|name| py::casefold(name) == "prefixes" && fsx::isdir(&join(&heroic_root, name)))
        else {
            return Ok(Vec::new());
        };
        let prefixes_root = join(&heroic_root, &prefixes_name);

        let mut w = HeroicWalk {
            discovered: Vec::new(),
            visited: 0,
            error: None,
        };
        let base_depth = sep_count(&prefixes_root);
        fsx::walk(&prefixes_root, join, &mut w, |w, root, dirs, _| {
            let relative_depth = sep_count(root) - base_depth;
            if relative_depth > 3 || w.visited >= 250 {
                dirs.clear();
                return Walk::Continue;
            }
            w.visited += 1;
            match self.heroic_walk_step(&prefixes_root, root, dirs, &mut w.discovered) {
                Ok(()) => Walk::Continue,
                Err(e) => {
                    w.error = Some(e);
                    Walk::Stop
                }
            }
        });
        if let Some(e) = w.error {
            return Err(e);
        }
        Ok(w.discovered.into_iter().map(|(_, p)| p).collect())
    }

    /// The body of the `os.walk` loop of `_discover_related_heroic_prefixes`
    /// after the depth and budget checks.
    fn heroic_walk_step(
        &self,
        prefixes_root: &str,
        root: &str,
        dirs: &mut Vec<String>,
        discovered: &mut Vec<(String, String)>,
    ) -> R<()> {
        let mut keyed = Vec::with_capacity(dirs.len());
        for name in dirs.iter() {
            let matches = self.component_matches_game(name)?;
            keyed.push(((u8::from(!matches), py::casefold(name)), name.clone()));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        *dirs = keyed.into_iter().take(100).map(|(_, n)| n).collect();
        if root != prefixes_root && self.component_matches_game(&norm_basename(root))? {
            let prefix = if fsx::isdir(&join(root, "drive_c")) {
                Some(root.to_owned())
            } else if fsx::isdir(&join_all(root, &["pfx", "drive_c"])) {
                Some(join(root, "pfx"))
            } else {
                None
            };
            if let Some(prefix) = prefix {
                let key = path_key(&prefix);
                match discovered.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = prefix,
                    None => discovered.push((key, prefix)),
                }
                dirs.clear();
            }
        }
        Ok(())
    }

    /// `_discover_unowned_compatdata_prefixes`: (prefix, appid folder name).
    #[allow(clippy::too_many_lines)]
    fn discover_unowned_compatdata_prefixes(&self) -> R<Vec<(String, String)>> {
        let home_dir = self.home();
        let xdg_data_home = self.xdg_data_home();
        let mut compatdata_roots = vec![
            join_all(&home_dir, &[".steam", "steam", "steamapps", "compatdata"]),
            join_all(&home_dir, &[".steam", "root", "steamapps", "compatdata"]),
            join_all(
                &home_dir,
                &[".steam", "debian-installation", "steamapps", "compatdata"],
            ),
            join_all(
                &home_dir,
                &[".local", "share", "Steam", "steamapps", "compatdata"],
            ),
            join_all(&xdg_data_home, &["Steam", "steamapps", "compatdata"]),
            join_all(
                &home_dir,
                &[
                    ".var",
                    "app",
                    "com.valvesoftware.Steam",
                    ".local",
                    "share",
                    "Steam",
                    "steamapps",
                    "compatdata",
                ],
            ),
            join_all(
                &home_dir,
                &[
                    ".var",
                    "app",
                    "com.valvesoftware.Steam",
                    "data",
                    "Steam",
                    "steamapps",
                    "compatdata",
                ],
            ),
            join_all(
                &home_dir,
                &[
                    "snap",
                    "steam",
                    "common",
                    ".local",
                    "share",
                    "Steam",
                    "steamapps",
                    "compatdata",
                ],
            ),
        ];
        for (_, known_location) in &self.linux_known_save_locations {
            if !known_location.is_empty()
                && py::casefold(&norm_basename(known_location)) == "compatdata"
            {
                compatdata_roots.push(known_location.clone());
            }
        }

        let mut roots_by_key: Vec<(String, String)> = Vec::new();
        for root in compatdata_roots {
            if fsx::isdir(&root) {
                let key = path_key(&root);
                match roots_by_key.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = root,
                    None => roots_by_key.push((key, root)),
                }
            }
        }

        let mut prefixes_by_key: Vec<(String, (String, String))> = Vec::new();
        for (_, root) in &roots_by_key {
            let Some(names) = fsx::listdir(root) else {
                continue;
            };
            for appid_name in sorted_casefold(names) {
                // Differs from 3.x on purpose (bug b, see `version_tokens`):
                // `isdecimal()`, not `isdigit()`. In 3.x a folder like `❶`
                // passed here, then `int()` raised in the sort below and the
                // whole Proton search for non-Steam games was skipped.
                if !py::str_isdecimal(&appid_name) {
                    continue;
                }
                let prefix = join_all(root, &[&appid_name, "pfx"]);
                if !fsx::isdir(&join(&prefix, "drive_c")) {
                    continue;
                }
                let key = path_key(&prefix);
                let value = (prefix, appid_name);
                match prefixes_by_key.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = value,
                    None => prefixes_by_key.push((key, value)),
                }
            }
        }

        let prefixes: Vec<(String, String)> = prefixes_by_key.into_iter().map(|(_, v)| v).collect();
        let mut relevance: HashMap<String, bool> = HashMap::new();
        for (prefix, _) in &prefixes {
            let value = self.has_title_signal(prefix)?;
            relevance.insert(path_key(prefix), value);
        }
        // The sort key of every item first, then the sort.
        let mut keyed = Vec::with_capacity(prefixes.len());
        for item in prefixes {
            let relevant = relevance.get(&path_key(&item.0)).copied().unwrap_or(false);
            let number = int(&item.1)?;
            let key = (
                u8::from(!relevant),
                number.len(),
                number,
                py::casefold(&item.0),
            );
            keyed.push((key, item));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(keyed
            .into_iter()
            .take(config::LINUX_MAX_COMPATDATA_APPIDS_NONSTEAM)
            .map(|(_, item)| item)
            .collect())
    }

    /// `has_title_signal` inside `_discover_unowned_compatdata_prefixes`.
    fn has_title_signal(&self, prefix: &str) -> R<bool> {
        let users_root = join_all(prefix, &["drive_c", "users"]);
        let Some(user_names) = fsx::listdir(&users_root) else {
            return Ok(false);
        };
        let relative_roots = [
            join("AppData", "Local"),
            join("AppData", "LocalLow"),
            join("AppData", "Roaming"),
            "Documents".to_owned(),
            "Saved Games".to_owned(),
            join("Documents", "My Games"),
        ];
        for user_name in sorted_casefold(user_names).iter().take(20) {
            let user_dir = join(&users_root, user_name);
            if !fsx::isdir(&user_dir)
                || matches!(py::casefold(user_name).as_str(), "public" | "all users")
            {
                continue;
            }
            for relative_root in &relative_roots {
                let search_root = join(&user_dir, relative_root);
                let Some(names) = fsx::listdir(&search_root) else {
                    continue;
                };
                for name in sorted_casefold(names).iter().take(250) {
                    let path = join(&search_root, name);
                    if !fsx::isdir(&path) {
                        continue;
                    }
                    if self.component_matches_game(name)?
                        || self.contains_direct_game_child(&path)?
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// `_search_proton_for_non_steam_games` (every exception is caught and
    /// logged).
    fn search_proton_for_non_steam_games(&mut self) {
        let _ = self.search_proton_for_non_steam_games_body();
    }

    fn search_proton_for_non_steam_games_body(&mut self) -> R<()> {
        // key -> (path, trusted), an ordered dict.
        let mut prefixes: Vec<(String, (String, bool))> = Vec::new();
        let remember_prefix =
            |prefixes: &mut Vec<(String, (String, bool))>, path: String, trusted: bool| {
                let key = path_key(&path);
                match prefixes.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => {
                        let was_trusted = entry.1.1;
                        entry.1 = (path, trusted || was_trusted);
                    }
                    None => prefixes.push((key, (path, trusted))),
                }
            };
        let is_dedicated_prefix = |state: &Self, path: &str| -> R<bool> {
            let normalized = pp::normpath(path);
            for component in [
                pp::basename(&normalized),
                pp::basename(pp::dirname(&normalized)),
            ] {
                if state.component_matches_game(component)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };

        if let Some(install_dir) = self.game_install_dir.clone().filter(|d| !d.is_empty())
            && fsx::isdir(&install_dir)
        {
            {
                let mut current = pp::abspath(&install_dir);
                for _ in 0..8 {
                    if fsx::isdir(&join(&current, "drive_c")) {
                        let dedicated = is_dedicated_prefix(self, &current)?;
                        remember_prefix(&mut prefixes, current.clone(), dedicated);
                    }
                    if py::lower(pp::basename(&current)) == "drive_c" {
                        let parent = pp::dirname(&current).to_owned();
                        let dedicated = is_dedicated_prefix(self, &parent)?;
                        remember_prefix(&mut prefixes, parent, dedicated);
                    }
                    let parent = pp::dirname(&current).to_owned();
                    if parent.is_empty() || parent == current {
                        break;
                    }
                    current = parent;
                }
            }
        }

        for heroic_prefix in self.discover_related_heroic_prefixes()? {
            remember_prefix(&mut prefixes, heroic_prefix, true);
        }

        let default_wine = join(&self.home(), ".wine");
        if fsx::isdir(&default_wine) {
            remember_prefix(&mut prefixes, default_wine, false);
        }

        let discovered_compatdata = self.discover_unowned_compatdata_prefixes()?;
        let compatdata_appids: HashMap<String, String> = discovered_compatdata
            .iter()
            .map(|(prefix, appid)| (path_key(prefix), appid.clone()))
            .collect();
        for (compat_prefix, _) in discovered_compatdata {
            remember_prefix(&mut prefixes, compat_prefix, false);
        }

        for (_, (prefix, trusted_game_scope)) in prefixes {
            if self.is_cancelled() {
                return Ok(());
            }
            let prefix_appid = compatdata_appids
                .get(&path_key(&prefix))
                .cloned()
                .unwrap_or_else(|| "nonsteam".to_owned());
            self.directories_explored = 0;
            self.search_proton_prefix_deep(&prefix, &prefix_appid, trusted_game_scope);
        }
        Ok(())
    }
}

// =============================================================================
// SCORING AND SORTING
// =============================================================================

impl State<'_> {
    /// `_score_location_bonus`.
    fn score_location_bonus(&self, path: &str, source_description: &str) -> i64 {
        let xdg_config_home = self.xdg_config_home();
        let xdg_data_home = self.xdg_data_home();
        let path_text = py::lower(&normalise_path_text(path));
        let slashed = format!("{path_text}/");
        if is_path_within(path, &xdg_config_home) {
            SCORE_XDG_CONFIG_HOME_BONUS
        } else if is_path_within(path, &xdg_data_home) {
            SCORE_XDG_DATA_HOME_BONUS
        } else if path_text.contains("steamapps/compatdata") && slashed.contains("/pfx/") {
            600
        } else if slashed.contains("/userdata/") {
            500
        } else if slashed.contains("/documents/") {
            200
        } else if py::lower(source_description).contains("installdirwalk") {
            -500
        } else {
            100
        }
    }

    /// `_score_name_match_bonus`.
    fn score_name_match_bonus(&self, basename_lower: &str, parent_basename_lower: &str) -> i64 {
        let mut score = 0;
        let mut awarded_parent_bonus = false;
        let parent_stripped = parent_basename_lower.trim_start_matches('.');
        let parent_is_game = self
            .game_abbreviations_lower
            .contains(parent_basename_lower)
            || self.game_abbreviations_lower.contains(parent_stripped);
        if self
            .linux_common_save_subdirs_lower
            .contains(basename_lower)
        {
            score += SCORE_SAVE_DIR_MATCH;
            if is_in(SPECIFIC_SAVE_FOLDERS, basename_lower) {
                score += SCORE_SPECIFIC_SAVE_DIR_BONUS;
            }
            if parent_is_game {
                score += SCORE_PERFECT_MATCH_BONUS;
                awarded_parent_bonus = true;
            } else if self.known_companies_lower.contains(parent_basename_lower) {
                score += SCORE_COMPANY_NAME_MATCH;
                awarded_parent_bonus = true;
            }
        }
        if self.game_abbreviations_lower.contains(basename_lower) {
            score += 350;
        }
        if self.known_companies_lower.contains(basename_lower) {
            score += 200;
        }
        if !awarded_parent_bonus && self.known_companies_lower.contains(parent_basename_lower) {
            score += 100;
        }
        if !awarded_parent_bonus && parent_is_game {
            score += 150;
        }
        score
    }

    /// `_score_fuzzy_similarity`.
    fn score_fuzzy_similarity(&self, basename: &str) -> R<i64> {
        let cleaned_folder = clean_for_comparison(basename);
        if self.component_matches_game(basename)? {
            return Ok(400);
        }
        let game_versions = version_tokens(&self.game_name_raw)?;
        let folder_versions = version_tokens(basename)?;
        let mismatch = game_versions != folder_versions
            && (!game_versions.is_empty() || !folder_versions.is_empty());
        if !mismatch {
            let ratio = fuzz::ratio(&self.game_name_cleaned, &cleaned_folder);
            if ratio > 85 {
                return Ok(300);
            } else if ratio > 70 {
                return Ok(150);
            }
        }
        Ok(0)
    }

    /// `_identify_path_type`: (`is_steam_remote`, `is_steam_base`,
    /// `is_prime_location`, `is_install_dir_walk`).
    fn identify_path_type(
        &self,
        path: &str,
        source_lower: &str,
        in_userdata: bool,
    ) -> (bool, bool, bool, bool) {
        let path_check = py::lower(&normalise_path_text(path));
        let source_check = py::lower(&source_lower.replace('\\', "/"));
        let mut is_steam_remote =
            source_check.contains("steam userdata") && source_check.contains("/remote");
        if in_userdata {
            is_steam_remote = is_steam_remote || path_check.contains("/remote");
        }
        let mut is_steam_base = source_check.contains("steam userdata") && !is_steam_remote;
        if in_userdata {
            is_steam_base = is_steam_base || !is_steam_remote;
        }
        let home_dir = self.home();
        let prime_roots = [
            self.xdg_data_home(),
            self.xdg_config_home(),
            join_all(&home_dir, &[".var", "app"]),
        ];
        let is_prime_location = prime_roots.iter().any(|r| is_path_within(path, r));
        let is_user_data = prime_roots
            .iter()
            .chain([home_dir.clone(), join(&home_dir, "snap")].iter())
            .any(|r| !r.is_empty() && is_path_within(path, r));
        let mut is_install_dir_walk =
            source_check.contains("installdirwalk") || path_check.contains("steamapps/common");
        if !is_install_dir_walk && !is_user_data {
            is_install_dir_walk = [
                "/opt",
                "/snap",
                "/usr/local",
                "/usr/share",
                "/var/games",
                "/var/lib",
            ]
            .iter()
            .any(|r| is_path_within(path, r));
        }
        (
            is_steam_remote,
            is_steam_base,
            is_prime_location,
            is_install_dir_walk,
        )
    }

    /// `_get_penalties`.
    fn get_penalties(
        &self,
        basename_lower: &str,
        contains_saves: bool,
        path_type: (bool, bool, bool, bool),
        path: &str,
    ) -> i64 {
        let (is_steam_remote, _, is_prime_location, is_install_dir_walk) = path_type;
        let mut penalty = 0;
        // Differs from 3.x on purpose (bug e of `detect-notes.md`, decision
        // of Matteo, 2026-12-20): the path keeps its case. 3.x passed
        // `path.lower()` and Linux paths are case-sensitive, so with a home
        // like `/home/Mario` the check never matched.
        if !path.is_empty() {
            let backup_base_dir = self.default_backup_dir();
            if !backup_base_dir.is_empty() && is_path_within(path, &backup_base_dir) {
                return BACKUP_DIRECTORY_PENALTY;
            }
        }
        let plain = !contains_saves && !is_prime_location && !is_steam_remote;
        if basename_lower == "data" && plain {
            penalty += DATA_FOLDER_PENALTY;
        } else if matches!(basename_lower, "settings" | "config" | "cache" | "logs") && plain {
            penalty += GENERIC_FOLDER_PENALTY;
        }
        if is_install_dir_walk {
            penalty += -500;
            if !contains_saves {
                penalty += INSTALL_DIR_NO_SAVES_PENALTY;
            }
            if matches!(basename_lower, "data" | "config" | "settings" | "cache") {
                penalty += INSTALL_DIR_GENERIC_PENALTY;
            }
            if matches!(basename_lower, "mcc" | "halo" | "minecraft") {
                penalty += INSTALL_DIR_MCC_PENALTY;
            }
        }
        penalty
    }

    /// `_final_sort_key_linux`, as the score (3.x returns `-score`).
    fn final_score(&self, guess: &Guess) -> R<i64> {
        let path = guess.path.as_str();
        let source = guess.source.as_str();
        let has_saves = guess.has_saves_hint;
        let path_lower = py::lower(path);
        let basename = pp::basename(path);
        let basename_lower = py::lower(basename);
        let parent_basename_lower = pp::basename(&py::lower(pp::dirname(path))).to_owned();

        let mut score = self.score_location_bonus(path, source);
        if has_saves {
            score += SCORE_HAS_SAVE_FILES;
        }
        score += self.score_name_match_bonus(&basename_lower, &parent_basename_lower);
        score += self.score_fuzzy_similarity(basename)?;
        if guess.explicit_name_match || self.path_has_game_context(path)? {
            score += 250;
        }
        if let Some(appid) = guess.steam_app_id.as_deref()
            && path_parts(path).iter().any(|p| p == appid)
        {
            score += 300;
        }

        let mut userdata_roots = self.steam_userdata_roots.clone();
        if let Some(p) = self
            .steam_userdata_path
            .as_deref()
            .filter(|p| !p.is_empty())
        {
            userdata_roots.push(p.to_owned());
        }
        let in_userdata = userdata_roots.iter().any(|root| is_path_within(path, root));
        let path_type = self.identify_path_type(path, &py::lower(source), in_userdata);
        score += self.get_penalties(&basename_lower, has_saves, path_type, path);
        score += calculate_penalties(path, source, has_saves);
        score += score_proton_bonus(&path_lower, source);
        let (is_steam_remote, is_steam_base, _, _) = path_type;
        if is_steam_remote || is_steam_base || in_userdata {
            score = score.min(config::MAX_USERDATA_SCORE);
        }
        Ok(score)
    }
}

/// `_calculate_penalties`.
fn calculate_penalties(path: &str, source_description: &str, has_saves: bool) -> i64 {
    let mut penalty = 0;
    if source_description.contains("InstallDirWalk") && !has_saves {
        penalty -= 300;
    }
    let path_text = format!(
        "/{}/",
        py::lower(&normalise_path_text(path)).trim_matches('/')
    );
    if !has_saves {
        const IRRELEVANT: &[&str] = &[
            "steamapps/shadercache",
            "steamapps/temp",
            "steamapps/downloading",
            "/.cache/",
            "/logs/",
            "/gpucache/",
            "/code cache/",
        ];
        if IRRELEVANT.iter().any(|b| path_text.contains(b)) {
            penalty -= 1000;
        }
    }
    if is_generic_container(path) && !has_saves {
        penalty -= 1000;
    }
    let length = i64::try_from(py::len(path)).unwrap_or(i64::MAX);
    if length > 200 {
        penalty -= 50 * (length - 200) / 10;
    }
    let depth = i64::try_from(path.matches('/').count()).unwrap_or(i64::MAX);
    if depth > 10 {
        penalty -= 20 * (depth - 10);
    }
    penalty
}

/// `_score_proton_bonus`.
fn score_proton_bonus(path_lower: &str, source_description: &str) -> i64 {
    const WINDOWS_PATHS: &[&str] = &[
        "appdata/local",
        "appdata/roaming",
        "appdata/locallow",
        "documents",
        "saved games",
        "my games",
        "my documents",
    ];
    let mut score = 0;
    let source_lower = py::lower(source_description);
    let path_text = py::lower(&normalise_path_text(path_lower));
    if source_lower.contains("proton") || format!("{path_text}/").contains("/pfx/") {
        score += 200;
        if WINDOWS_PATHS.iter().any(|w| path_text.contains(w)) {
            score += 150;
        }
    }
    if source_description.contains("Proton") {
        score += 100;
    } else if source_description.contains("Steam") {
        score += 80;
    } else if source_description.contains("Manual") {
        score += 50;
    }
    score
}

// =============================================================================
// MAIN SEARCHES
// =============================================================================

impl State<'_> {
    /// `_search_steam_userdata` (every exception is caught and logged).
    fn search_steam_userdata(
        &mut self,
        appid: &str,
        steam_userdata_path: &str,
        steam_id3_to_use: &str,
    ) {
        let _ = self.search_steam_userdata_body(appid, steam_userdata_path, steam_id3_to_use);
    }

    fn search_steam_userdata_body(
        &mut self,
        appid: &str,
        steam_userdata_path: &str,
        steam_id3_to_use: &str,
    ) -> R<()> {
        let normalized_userdata = pp::normpath(&pp::abspath(steam_userdata_path));
        if !self.steam_userdata_roots.contains(&normalized_userdata) {
            self.steam_userdata_roots.push(normalized_userdata);
        }
        let user_data_for_id = join(steam_userdata_path, steam_id3_to_use);
        if !fsx::isdir(&user_data_for_id) {
            return Ok(());
        }
        let app_specific_userdata = join(&user_data_for_id, appid);
        if !fsx::isdir(&app_specific_userdata) {
            return Ok(());
        }
        let remote_path = join(&app_specific_userdata, "remote");
        if fsx::isdir(&remote_path) && config::LINUX_ENABLE_STEAM_USERDATA_REMOTE_SCAN {
            let remote_has_content = fsx::listdir(&remote_path)
                .is_some_and(|names| names.iter().any(|n| py::lower(n) != "remotecache.vdf"));
            let (remote_has_saves, _) = scan_dir_for_save_evidence(&remote_path);
            if remote_has_content {
                self.add_guess(
                    &remote_path,
                    "Steam Userdata/AppID_Base/remote",
                    remote_has_saves,
                )?;
            }
            if !self.is_cancelled() {
                self.directories_explored = 0;
                self.search_recursive(&remote_path, 0)?;
            }
        }
        let base_entries = fsx::listdir(&app_specific_userdata).map_or(0, |names| {
            names
                .iter()
                .filter(|n| !matches!(py::lower(n).as_str(), "remote" | "remotecache.vdf"))
                .count()
        });
        let (base_has_saves, _) = scan_dir_for_save_evidence(&app_specific_userdata);
        if base_entries > 0 || base_has_saves {
            self.add_guess(
                &app_specific_userdata,
                "Steam Userdata/AppID_Base",
                base_has_saves,
            )?;
        }
        Ok(())
    }

    /// `_search_proton_steam`.
    #[allow(clippy::too_many_lines)]
    fn search_proton_steam(&mut self, appid: &str) {
        let home_dir = self.home();
        let xdg_data_home = self.xdg_data_home();
        let mut steam_base_candidates = vec![
            join_all(&home_dir, &[".steam", "steam"]),
            join_all(&home_dir, &[".local", "share", "Steam"]),
            join(&xdg_data_home, "Steam"),
            join_all(&home_dir, &[".steam", "root"]),
            join_all(&home_dir, &[".steam", "debian-installation"]),
            join_all(
                &home_dir,
                &[
                    ".var",
                    "app",
                    "com.valvesoftware.Steam",
                    ".local",
                    "share",
                    "Steam",
                ],
            ),
            join_all(
                &home_dir,
                &[".var", "app", "com.valvesoftware.Steam", "data", "Steam"],
            ),
            join_all(
                &home_dir,
                &["snap", "steam", "common", ".local", "share", "Steam"],
            ),
        ];
        if let Some(userdata) = self
            .steam_userdata_path
            .as_deref()
            .filter(|p| !p.is_empty())
        {
            let normalized = pp::normpath(userdata);
            let userdata_parent = pp::dirname(&normalized).to_owned();
            if py::lower(pp::basename(&normalized)) == "userdata" {
                steam_base_candidates.push(userdata_parent);
            }
        }
        if let Some(install_dir) = self.game_install_dir.as_deref().filter(|d| !d.is_empty()) {
            let mut current = pp::abspath(install_dir);
            for _ in 0..8 {
                if py::lower(pp::basename(&current)) == "steamapps" {
                    steam_base_candidates.push(pp::dirname(&current).to_owned());
                    break;
                }
                let parent = pp::dirname(&current).to_owned();
                if parent.is_empty() || parent == current {
                    break;
                }
                current = parent;
            }
        }

        let mut steam_bases: Vec<(String, String)> = Vec::new();
        for candidate in steam_base_candidates {
            if fsx::isdir(&candidate) {
                let key = path_key(&candidate);
                match steam_bases.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = candidate,
                    None => steam_bases.push((key, candidate)),
                }
            }
        }

        for (_, steam_base) in steam_bases {
            if self.is_cancelled() {
                return;
            }
            let discovered_userdata = join(&steam_base, "userdata");
            if fsx::isdir(&discovered_userdata) {
                let candidate_user_ids =
                    match self.steam_id3_to_use.as_deref().filter(|s| !s.is_empty()) {
                        Some(id3) => Some(vec![id3.to_owned()]),
                        None => fsx::listdir(&discovered_userdata).map(|mut names| {
                            names.sort();
                            names
                        }),
                    };
                let user_ids: Vec<String> = candidate_user_ids
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|name| {
                        py::str_isdigit(name)
                            && fsx::isdir(&join_all(&discovered_userdata, &[name, appid]))
                    })
                    .collect();
                for user_id in user_ids {
                    if self.is_cancelled() {
                        return;
                    }
                    self.search_steam_userdata(appid, &discovered_userdata, &user_id);
                }
            }
            let compatdata_path = join_all(&steam_base, &["steamapps", "compatdata", appid, "pfx"]);
            if !fsx::isdir(&compatdata_path) {
                continue;
            }
            if !config::LINUX_ENABLE_PROTON_DEEP_SCAN_STEAM {
                continue;
            }
            self.directories_explored = 0;
            self.search_proton_prefix_deep(&compatdata_path, appid, false);
        }
    }

    /// `_search_install_directory`.
    fn search_install_directory(&mut self, game_install_dir: Option<&str>) -> R<()> {
        let Some(game_install_dir) = game_install_dir.filter(|d| !d.is_empty()) else {
            return Ok(());
        };
        if !fsx::isdir(game_install_dir) || is_unsafe_install_root(game_install_dir) {
            return Ok(());
        }
        self.is_exploring_install_dir = true;
        self.install_dir_root = Some(pp::normpath(game_install_dir));
        self.directories_explored = 0;
        let result = self.search_recursive(game_install_dir, 0);
        self.is_exploring_install_dir = false;
        self.install_dir_root = None;
        result
    }

    /// `_search_xdg_locations`.
    fn search_xdg_locations(&mut self) -> R<()> {
        let expanded_home = self.home();
        let home_dir = path_key(&expanded_home);
        let install_container_roots = [
            path_key(&join(&expanded_home, "Games")),
            path_key(&join(&expanded_home, "snap")),
        ];
        let mut searched_roots: HashSet<String> = HashSet::new();
        for (loc_desc, base_path) in self.linux_known_save_locations.clone() {
            if self.is_cancelled() {
                break;
            }
            if !fsx::isdir(&base_path) {
                continue;
            }
            let root_key = path_key(&base_path);
            let root_text = py::lower(&normalise_path_text(&base_path));
            if root_key == home_dir
                || install_container_roots.contains(&root_key)
                || root_text.contains("/steamapps/compatdata")
                || format!("{root_text}/").contains("/.wine/")
            {
                continue;
            }
            if !searched_roots.insert(root_key) {
                continue;
            }

            let mut direct_names: Vec<String> = Vec::new();
            let mut push = |name: String| {
                if !direct_names.contains(&name) {
                    direct_names.push(name);
                }
            };
            for abbreviation in &self.game_abbreviations {
                push(abbreviation.clone());
            }
            for abbreviation in &self.game_abbreviations {
                let compact: String = abbreviation.chars().filter(|&c| py::is_alnum(c)).collect();
                if !compact.is_empty() {
                    push(format!(".{}", py::casefold(&compact)));
                }
            }
            // 3.x sorts a set: names equal in length and casefold keep the
            // set's (random) order; here the name itself breaks the tie.
            direct_names.sort_by_cached_key(|v| {
                (std::cmp::Reverse(py::len(v)), py::casefold(v), v.clone())
            });
            for direct_name in direct_names {
                let direct_game_path = join(&base_path, &direct_name);
                if fsx::isdir(&direct_game_path) {
                    self.add_guess(
                        &direct_game_path,
                        &format!("{loc_desc}/DirectGameName/{direct_name}"),
                        false,
                    )?;
                }
            }
            self.directories_explored = 0;
            self.search_recursive(&base_path, 0)?;
        }
        Ok(())
    }

    /// `_search_home_fallback`.
    fn search_home_fallback(&mut self) -> R<()> {
        if config::LINUX_SKIP_HOME_FALLBACK {
            return Ok(());
        }
        let user_home = self.home();
        let Some(entries) = fsx::listdir(&user_home) else {
            return Ok(());
        };
        for entry in sorted_casefold(entries) {
            if self.is_cancelled() {
                return Ok(());
            }
            let path = join(&user_home, &entry);
            if !fsx::isdir(&path) {
                continue;
            }
            let matches_game = self.component_matches_game(&entry)?;
            let matches_company = self.component_matches_company(&entry);
            if !matches_game && !matches_company {
                continue;
            }
            if matches_game {
                self.add_guess(&path, &format!("Home/ExactGameName/{entry}"), false)?;
            }
            self.directories_explored = 0;
            self.search_recursive(&path, 0)?;
        }
        Ok(())
    }

    /// `_rank_and_sort_results`.
    fn rank_and_sort_results(&mut self) -> R<Vec<Candidate>> {
        if self.guesses_data.is_empty() {
            return Ok(Vec::new());
        }
        let mut valid: Vec<usize> = Vec::new();
        let mut seen_keys: HashSet<String> = HashSet::new();
        for index in 0..self.guesses_data.len() {
            if self.is_cancelled() {
                return Ok(Vec::new());
            }
            let path = self.guesses_data[index].path.clone();
            if !fsx::isdir(&path) {
                continue;
            }
            if !seen_keys.insert(path_key(&path)) {
                continue;
            }
            if !self.guesses_data[index].has_saves_direct {
                let (found_deep, _) = self.deep_scan_save_evidence(&path);
                if found_deep {
                    self.guesses_data[index].has_saves_hint = true;
                }
            }
            valid.push(index);
        }

        let mut scored: Vec<(usize, i64)> = Vec::new();
        for index in valid {
            let score = self.final_score(&self.guesses_data[index])?;
            if score > 0 {
                scored.push((index, score));
            } else {
                tracing::debug!("Left out {}: score {score}", self.guesses_data[index].path);
            }
        }

        let mut dominated: HashSet<String> = HashSet::new();
        for &(ancestor, _) in &scored {
            let ancestor_path = &self.guesses_data[ancestor].path;
            let confirmed: Vec<&String> = scored
                .iter()
                .map(|&(d, _)| &self.guesses_data[d])
                .filter(|d| {
                    d.path != *ancestor_path
                        && d.has_saves_direct
                        && is_path_within(&d.path, ancestor_path)
                })
                .map(|d| &d.path)
                .collect();
            if confirmed.is_empty() {
                continue;
            }
            if confirmed.len() == 1 && !self.guesses_data[ancestor].has_saves_direct {
                dominated.insert(ancestor_path.clone());
            } else {
                dominated.extend(confirmed.into_iter().cloned());
            }
        }
        scored.retain(|&(i, _)| !dominated.contains(&self.guesses_data[i].path));
        scored.sort_by_cached_key(|&(i, score)| {
            (
                std::cmp::Reverse(score),
                py::casefold(&self.guesses_data[i].path),
            )
        });
        scored.truncate(config::LINUX_MAX_RESULTS.max(1));
        Ok(scored
            .into_iter()
            .map(|(i, score)| Candidate {
                path: self.guesses_data[i].path.clone(),
                score,
                has_saves: self.guesses_data[i].has_saves_hint,
            })
            .collect())
    }
}

// =============================================================================
// MAIN ENTRY POINT
// =============================================================================

/// `guess_save_path` of `save_path_finder_linux.py`: the save folder
/// candidates, best first, as `(path, score, has_saves)`.
///
/// # Errors
///
/// The exception 3.x lets out of the finder (`int()` of a folder name made
/// of digits that are not decimal digits), as [`Raised`].
pub fn guess_save_path(
    request: &Request,
    env: &DetectEnv,
    cancel: Option<&dyn Cancel>,
) -> Result<Vec<Candidate>, Raised> {
    if py::strip(&request.game_name).is_empty() {
        return Ok(Vec::new());
    }
    if crate::is_cancelled(cancel) {
        return Ok(Vec::new());
    }
    let appid = request.appid.clone();
    let steam_id3_to_use = request.steam_id3_to_use.clone();
    let mut state = build_search_state(
        request,
        appid.clone(),
        steam_id3_to_use.clone(),
        env,
        cancel,
    );
    let appid = appid.filter(|a| !a.is_empty());

    // 1. Steam Userdata (high priority)
    if request.is_steam_game
        && let (Some(appid), Some(userdata), Some(id3)) = (
            appid.as_deref(),
            request
                .steam_userdata_path
                .as_deref()
                .filter(|p| !p.is_empty()),
            steam_id3_to_use.as_deref().filter(|s| !s.is_empty()),
        )
    {
        let phase = Phase::start("Steam userdata");
        state.search_steam_userdata(appid, userdata, id3);
        phase.end(state.guesses_data.len());
    }
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 2. Proton compatdata (Steam games)
    if request.is_steam_game
        && let Some(appid) = appid.as_deref()
    {
        let phase = Phase::start("the Proton folder of the game");
        state.search_proton_steam(appid);
        phase.end(state.guesses_data.len());
    }
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 3. Proton for non-Steam games
    if (!request.is_steam_game || appid.is_none()) && config::LINUX_ENABLE_PROTON_SCAN_NONSTEAM {
        let phase = Phase::start("the Proton and Wine folders");
        state.search_proton_for_non_steam_games();
        phase.end(state.guesses_data.len());
    }
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 4. Snap games
    if config::LINUX_ENABLE_SNAP_SEARCH && !state.is_cancelled() {
        let phase = Phase::start("Snap");
        state.search_snap_games();
        phase.end(state.guesses_data.len());
    }
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 5. Game install directory
    let turn = request.game_install_dir.as_deref().map(game_folder);
    let phase = Phase::start("the game folder");
    state.search_install_directory(request.game_install_dir.as_deref())?;
    phase.end(state.guesses_data.len());
    drop(turn);
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 6. XDG and common Linux paths
    let phase = Phase::start("the known save folders");
    state.search_xdg_locations()?;
    phase.end(state.guesses_data.len());
    if state.is_cancelled() {
        return Ok(Vec::new());
    }

    // 7. The home folder (fallback)
    let phase = Phase::start("the home folder");
    state.search_home_fallback()?;
    phase.end(state.guesses_data.len());

    state.rank_and_sort_results()
}

/// `guess_save_path` as the INI scan calls it (`core_logic.guess_save_path`
/// with the profile name, the install folder and the Steam `AppID`).
pub(crate) fn guess_save_path_tuples(
    request: &ini_scan::Request,
    env: &DetectEnv,
    manager: Option<&dyn Cancel>,
) -> Result<Vec<(String, i64, bool)>, Raised> {
    let found = guess_save_path(
        &Request {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_follow_the_3x_regex() {
        assert_eq!(tokenize_name("DarkSoulsII"), ["Dark", "Souls", "II"]);
        assert_eq!(tokenize_name("HTMLParser2"), ["HTML", "Parser", "2"]);
        assert_eq!(tokenize_name("Baldur's Gate 3"), ["Baldurs", "Gate", "3"]);
        assert_eq!(tokenize_name("_x_"), ["x"]);
        assert_eq!(tokenize_name("Æon Flux"), ["Æon", "Flux"]);
        assert_eq!(
            normalised_name_tokens("Don't Starve"),
            ["do", "not", "starve"]
        );
    }

    #[test]
    fn regex_helpers() {
        assert_eq!(strip_executable_suffix("Game-Win64-Shipping"), "Game");
        assert_eq!(strip_executable_suffix("MyGameLauncher_"), "MyGameLauncher");
        assert_eq!(strip_executable_suffix("MyGameLauncher"), "MyGame");
        assert_eq!(
            unity_product_game("Hollow  by  Team").as_deref(),
            Some("Hollow")
        );
        assert_eq!(unity_product_game("by Team"), None);
        assert_eq!(strip_renpy_identifier("Doki-1507152340"), "Doki");
        assert_eq!(strip_renpy_identifier("Doki-1234"), "Doki-1234");
        assert!(is_numbered_save_dat("save12.dat") && !is_numbered_save_dat("save.dat.bak"));
    }

    #[test]
    fn versions_like_3x() {
        assert_eq!(
            version_tokens("Doom II 2016").ok(),
            Some(["2".to_owned(), "2016".to_owned()].into_iter().collect())
        );
        // Decimal digits of other scripts are numbers, as for int().
        assert_eq!(
            version_tokens("Game \u{663}").ok(),
            Some(["3".to_owned()].into_iter().collect())
        );
    }

    /// Bug b of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20.
    /// `❶` and the Ethiopic digits pass `isdigit()` but `int()` refuses
    /// them: in 3.x `_version_tokens` raised `ValueError` and the search
    /// stopped with "Error during heuristic search". Now they are words.
    #[test]
    fn differs_from_3x_odd_digits_are_words() {
        assert_eq!(version_tokens("Ninja \u{2776}"), Ok(HashSet::new()));
        assert_eq!(version_tokens("\u{1369}\u{136A}"), Ok(HashSet::new()));
        assert_eq!(tokenize_name("Ninja \u{2776}"), ["Ninja", "\u{2776}"]);
        assert_eq!(
            are_names_similar("Ninja \u{2776}", "Ninja", 85, None),
            Ok(false)
        );
        assert_eq!(
            are_names_similar("Ninja \u{2776}", "Ninja \u{2776}", 85, None),
            Ok(true)
        );
    }

    /// Bug b, the compatdata half: a folder `❶` next to the app id folders
    /// made `int()` raise in the sort, and 3.x skipped the whole Proton
    /// search for non-Steam games. Now `❶` is not an app id and prefix
    /// `123` is kept. (Linux only: the engine joins POSIX paths.)
    #[cfg(unix)]
    #[test]
    fn differs_from_3x_odd_digit_compatdata_folder_is_skipped() {
        let home = tempfile::tempdir().expect("tempdir");
        let compatdata = home.path().join(".local/share/Steam/steamapps/compatdata");
        for appid in ["\u{2776}", "123"] {
            let documents = compatdata
                .join(appid)
                .join("pfx/drive_c/users/steamuser/Documents/Ninja");
            std::fs::create_dir_all(&documents).expect("dir");
            std::fs::write(documents.join("save.sav"), b"x").expect("file");
        }
        let home = home.path().to_string_lossy().into_owned();
        let env = DetectEnv {
            environ: py::Environ::from_pairs([("HOME", home.as_str())]),
            steam_install_path: None,
        };
        let request = Request {
            game_name: "Ninja".to_owned(),
            ..Request::default()
        };
        let state = build_search_state(&request, None, None, &env, None);
        let prefixes = state
            .discover_unowned_compatdata_prefixes()
            .expect("no ValueError");
        let appids: Vec<&str> = prefixes.iter().map(|(_, appid)| appid.as_str()).collect();
        assert_eq!(appids, ["123"]);
    }

    /// Bug d of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20.
    /// NFKC turns `™` into `TM`, and 3.x removed `™` only after NFKC, so it
    /// was never removed: `celestetm` and the tokens `Celeste`, `TM`.
    #[test]
    fn differs_from_3x_trademark_is_removed() {
        assert_eq!(clean_for_comparison("Celeste™"), "celeste");
        assert_eq!(
            clean_for_comparison("Ｃｅｌｅｓｔｅ™: Deluxe®©"),
            "celeste deluxe"
        );
        assert_eq!(tokenize_name("Celeste™"), ["Celeste"]);
        assert_eq!(normalised_name_tokens("Ｃｅｌｅｓｔｅ™"), ["celeste"]);
        assert_eq!(compact_name("Celeste™"), "celeste");
        // The abbreviations already removed `™` from the raw name: they
        // agree with the cleaned name now.
        assert_eq!(generate_abbreviations("Celeste™", None), ["Celeste"]);
        let env = DetectEnv {
            environ: py::Environ::from_pairs([("HOME", "/home/player")]),
            steam_install_path: None,
        };
        let request = Request {
            game_name: "Celeste™".to_owned(),
            ..Request::default()
        };
        let state = build_search_state(&request, None, None, &env, None);
        assert_eq!(state.game_name_cleaned, "celeste");
        assert_eq!(state.game_abbreviations, ["Celeste", "celeste"]);
        assert_eq!(are_names_similar("Celeste™", "Celeste", 85, None), Ok(true));
    }

    /// Bug e of `detect-notes.md`, fixed by decision of Matteo, 2026-12-20.
    /// 3.x compared `path.lower()` with the backup folder, so with a home
    /// like `/home/Mario` the backup penalty never applied. Linux paths are
    /// case-sensitive: the exact path matches, a lowercase one does not.
    #[test]
    fn differs_from_3x_backup_check_keeps_case() {
        let env = DetectEnv {
            environ: py::Environ::from_pairs([("HOME", "/home/Mario")]),
            steam_install_path: None,
        };
        let request = Request {
            game_name: "Celeste".to_owned(),
            ..Request::default()
        };
        let state = build_search_state(&request, None, None, &env, None);
        let path_type = (false, false, false, false);
        assert_eq!(
            state.get_penalties(
                "celeste",
                true,
                path_type,
                "/home/Mario/GameSaveBackups/Celeste"
            ),
            BACKUP_DIRECTORY_PENALTY
        );
        assert_eq!(
            state.get_penalties(
                "celeste",
                true,
                path_type,
                "/home/mario/gamesavebackups/celeste"
            ),
            0
        );
        assert_eq!(
            state.get_penalties(
                "celeste",
                true,
                path_type,
                "/home/Mario/.local/share/Celeste"
            ),
            0
        );
    }
}

#[cfg(test)]
#[path = "parity_linux.rs"]
mod parity;
