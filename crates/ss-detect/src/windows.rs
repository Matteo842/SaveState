//! The Windows engine: a line-by-line port of 3.x `save_path_finder.py`.
//!
//! The order of the code follows the Python file: module functions, then
//! `PathScore`, `GameContext`, `SavePathFinder`, `guess_save_path`. Each
//! function names its Python original. Logging is left out; everything
//! else (checks, lists, thresholds, scores, order, cancellation points) is
//! the same, except for the deep check of the best folders (point g of
//! `detect-notes.md`).

use std::collections::HashSet;

use crate::config::{
    BANNED_FOLDER_NAMES_LOWER, COMMON_PUBLISHERS, COMMON_SAVE_EXTENSIONS, COMMON_SAVE_FILENAMES,
    COMMON_SAVE_SUBDIRS, SIMILARITY_IGNORE_WORDS,
};
use crate::fsx::{self, PathRules, Walk};
use crate::paths::nt::{
    self, SEP, basename, dirname, expanduser, join, join2, normpath, relpath, splitdrive, splitext,
};
use crate::py::{self, Environ};
use crate::reads::game_folder;
use crate::{Cancel, Candidate, DetectEnv, Phase, Raised, SteamGame, fuzz, is_cancelled};

// ---------------------------------------------------------------------------
// ScoreWeight and module lists
// ---------------------------------------------------------------------------

/// `ScoreWeight`.
mod weight {
    pub const STEAM_REMOTE: i64 = 1500;
    pub const STEAM_REMOTE_CONFIRMED_SAVE: i64 = 1250;
    pub const STEAM_BASE_NO_SAVES: i64 = 150;
    pub const STEAM_BASE_WITH_SAVES: i64 = 650;
    pub const PRIME_USER_LOCATION: i64 = 1000;
    pub const SAVED_GAMES_BONUS: i64 = 150;
    pub const DOCUMENTS_GENERIC: i64 = 300;
    pub const INSTALL_DIR_WALK: i64 = -500;
    pub const DEFAULT_LOCATION: i64 = 100;
    pub const CONTAINS_SAVES: i64 = 600;
    pub const CONTAINS_SAVES_DEEP: i64 = 800;
    pub const STRONG_SAVE_STRUCTURE: i64 = 900;
    pub const COMMON_SAVE_SUBDIR: i64 = 400;
    pub const SPECIFIC_SAVE_FOLDER: i64 = 700;
    pub const DIRECT_MATCH: i64 = 100;
    pub const EXACT_NAME_MATCH: i64 = 400;
    pub const PERFECT_NAME_MATCH: i64 = 950;
    pub const DATA_FOLDER_PENALTY: i64 = -500;
    pub const GENERIC_FOLDER_PENALTY: i64 = -150;
    pub const SHORT_NAME_PENALTY: i64 = -30;
    pub const INSTALL_DIR_NO_SAVES_PENALTY: i64 = -300;
}

/// `Threshold`.
mod threshold {
    pub const MIN_ABBREVIATION_LENGTH: usize = 2;
    pub const MIN_WORD_LENGTH_FOR_CONTAINMENT: usize = 4;
    pub const MIN_PREFIX_LENGTH: usize = 4;
    pub const FUZZY_MIN_RATIO: i64 = 85;
    pub const FUZZY_TOKEN_SORT_THRESHOLD: i64 = 88;
    pub const FUZZY_TOKEN_SET_THRESHOLD: i64 = 92;
    pub const OTHER_GAME_MATCH_THRESHOLD: i64 = 95;
    pub const MAX_INSTALL_DIR_DEPTH: i64 = 3;
    pub const MAX_PARENT_DIR_LEVELS: usize = 4;
    pub const MIN_EXE_SIZE_BYTES: u64 = 100 * 1024;
    pub const MAX_USERDATA_SCORE: i64 = 1100;
    pub const SHORT_NAME_MAX_LENGTH: usize = 3;
    pub const EXPAND_ABBREV_NAME_LENGTH: usize = 5;
}

/// `SPECIFIC_SAVE_FOLDERS`.
const SPECIFIC_SAVE_FOLDERS: &[&str] = &[
    "saves",
    "save",
    "savegame",
    "savegames",
    "savedata",
    "save_data",
    "saved",
    "gamesave",
    "gamesaves",
    "saved games",
    "gamedata",
];

/// `NON_SAVE_FILENAME_EXTENSIONS`.
const NON_SAVE_FILENAME_EXTENSIONS: &[&str] = &[
    ".pso", ".log", ".ini", ".cfg", ".json", ".xml", ".vdf", ".bak", ".tmp", ".txt", ".html",
    ".htm", ".css", ".js", ".dll", ".exe", ".pak", ".cache",
];

/// `GENERIC_FOLDER_WORDS`.
const GENERIC_FOLDER_WORDS: &[&str] = &[
    "game",
    "games",
    "video",
    "videos",
    "music",
    "pictures",
    "documents",
    "downloads",
    "desktop",
    "data",
    "save",
    "saves",
    "saved",
    "config",
    "settings",
    "cache",
    "logs",
    "temp",
    "user",
    "users",
    "profile",
    "profiles",
    "common",
    "shared",
];

/// `GENERIC_EXECUTABLE_NAMES`.
const GENERIC_EXECUTABLE_NAMES: &[&str] = &[
    "game", "nw", "dosbox", "rpg_rt", "scummvm", "main", "start", "play", "run", "app", "launch",
    "autorun", "java", "javaw", "python", "pythonw", "electron", "love", "renpy",
];

/// The alternatives of `LANGUAGE_SUFFIX_RE`.
const LANGUAGE_SUFFIXES: &[&str] = &[
    "en", "eng", "fr", "de", "ge", "ger", "it", "es", "ja", "jp", "jpn", "na", "eu", "us", "uk",
    "cn", "zh", "kr", "ko", "ru", "pl", "pt", "br",
];

/// `GENERIC_INSTALL_SUBDIRS`.
const GENERIC_INSTALL_SUBDIRS: &[&str] = &[
    "bin", "bin32", "bin64", "binaries", "win32", "win64", "x86", "x64", "x86_64", "system",
    "program", "exe", "release", "retail", "dosbox", "base", "windows", "win", "pc", "game",
];

/// `GENERIC_INSTALL_ROOTS`.
const GENERIC_INSTALL_ROOTS: &[&str] = &[
    "steamapps",
    "common",
    "program files",
    "program files (x86)",
    "games",
    "giochi",
    "steam library",
    "steamlibrary",
    "gog games",
    "epic games",
    "desktop",
    "downloads",
    "documents",
    "onedrive",
    "users",
];

/// `STRICT_SAVE_EXTENSIONS`.
const STRICT_SAVE_EXTENSIONS: &[&str] = &[
    ".sav", ".save", ".slot", ".sl2", ".ess", ".fos", ".lsf", ".lsb", ".profile",
];

/// `ROMAN_TO_ARABIC`.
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

fn roman_to_arabic(word_upper: &str) -> Option<&'static str> {
    ROMAN_TO_ARABIC
        .iter()
        .find(|(r, _)| *r == word_upper)
        .map(|(_, a)| *a)
}

fn arabic_to_roman(word: &str) -> Option<&'static str> {
    ROMAN_TO_ARABIC
        .iter()
        .find(|(_, a)| *a == word)
        .map(|(r, _)| *r)
}

fn contains(list: &[&str], s: &str) -> bool {
    list.contains(&s)
}

// ---------------------------------------------------------------------------
// Module functions
// ---------------------------------------------------------------------------

/// `normalize_numerals`.
fn normalize_numerals(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    py::split_whitespace(name)
        .into_iter()
        .map(|w| roman_to_arabic(&py::upper(w)).unwrap_or(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `has_version_number`.
fn has_version_number(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    for word in py::split_whitespace(name) {
        if roman_to_arabic(&py::upper(word)).is_some() {
            return true;
        }
        let chars: Vec<char> = word.chars().collect();
        if py::str_isdigit(word) && chars.len() <= 2 {
            return true;
        }
        if chars.len() > 1 && py::is_digit(chars[chars.len() - 1]) {
            let mut i = chars.len() - 1;
            while i > 0 && py::is_digit(chars[i - 1]) {
                i -= 1;
            }
            if chars.len() - i <= 2 {
                return true;
            }
        }
    }
    false
}

/// `get_numeral_variants` (a set in 3.x: the order is not used).
fn get_numeral_variants(name: &str) -> Vec<String> {
    if name.is_empty() {
        return Vec::new();
    }
    let mut variants = vec![name.to_owned()];
    let words: Vec<&str> = py::split_whitespace(name);
    for (i, word) in words.iter().enumerate() {
        let mut new_words: Vec<&str> = words.clone();
        if let Some(arabic) = roman_to_arabic(&py::upper(word)) {
            new_words[i] = arabic;
            variants.push(new_words.join(" "));
        } else if let Some(roman) = arabic_to_roman(word) {
            new_words[i] = roman;
            variants.push(new_words.join(" "));
        }
    }
    variants
}

/// `_split_acronym_word`.
fn split_acronym_word(name: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = name.chars().collect();
    if name.is_empty() || chars.len() < 3 {
        return Vec::new();
    }
    let mut results: Vec<(String, String)> = Vec::new();
    for i in 2..chars.len() {
        let prefix = &chars[..i];
        let suffix = &chars[i..];
        if suffix.is_empty() {
            continue;
        }
        let prefix_is_acronym = prefix.iter().all(|&c| py::is_upper(c) || py::is_digit(c))
            && prefix.iter().any(|&c| py::is_upper(c));
        let suffix_starts_word =
            (suffix.len() >= 2 && py::is_upper(suffix[0]) && py::is_lower(suffix[1]))
                || py::is_digit(suffix[0]);
        if prefix_is_acronym && suffix_starts_word {
            results.push((prefix.iter().collect(), suffix.iter().collect()));
        }
    }
    for i in 2..chars.len() {
        let prefix = &chars[..i];
        let suffix = &chars[i..];
        let suffix_s: String = suffix.iter().collect();
        if py::str_isdigit(&suffix_s)
            && suffix.len() <= 2
            && prefix.iter().all(|&c| py::is_upper(c))
        {
            let pair = (prefix.iter().collect::<String>(), suffix_s);
            if !results.contains(&pair) {
                results.push(pair);
            }
        }
    }
    results
}

/// `re.findall(r'[A-Z][a-z]*|[a-z]+|\d+', word)`.
fn camel_parts(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // An uppercase letter or a lowercase one starts a run of lowercase
        // letters.
        if c.is_ascii_uppercase() || c.is_ascii_lowercase() {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_lowercase() {
                j += 1;
            }
            out.push(chars[i..j].iter().collect());
            i = j;
        } else if py::is_decimal(c) {
            let mut j = i + 1;
            while j < chars.len() && py::is_decimal(chars[j]) {
                j += 1;
            }
            out.push(chars[i..j].iter().collect());
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn first_char(s: &str) -> String {
    s.chars().next().map_or_else(String::new, String::from)
}

/// `_matches_acronym_plus_word`.
fn matches_acronym_plus_word(compact_name: &str, full_name: &str) -> bool {
    if compact_name.is_empty() || full_name.is_empty() {
        return false;
    }
    let splits = split_acronym_word(compact_name);
    if splits.is_empty() {
        return false;
    }
    let clean_full = py::ascii_alnum_space_only(full_name);
    let full_words = py::split_whitespace(&clean_full);
    if full_words.len() < 2 {
        return false;
    }
    for (acronym_part, word_part) in &splits {
        let acronym_upper = py::upper(acronym_part);
        let word_lower = py::lower(word_part);
        let word_part_joined_lower: String = camel_parts(word_part)
            .iter()
            .map(|w| py::lower(w))
            .collect();
        let acr_len = py::len(&acronym_upper);
        if acr_len >= full_words.len() {
            continue;
        }
        let initials: String = full_words[..acr_len]
            .iter()
            .filter(|w| !w.is_empty())
            .map(|w| py::upper(&first_char(w)))
            .collect();
        if initials != acronym_upper {
            continue;
        }
        let remaining_words = &full_words[acr_len..];
        let remaining_joined_lower: String = remaining_words.iter().map(|w| py::lower(w)).collect();
        if word_part_joined_lower == remaining_joined_lower {
            return true;
        }
        if !remaining_words.is_empty()
            && py::lower(remaining_words[0]) == word_lower
            && remaining_words.len() <= 2
        {
            return true;
        }
        if remaining_joined_lower.starts_with(&word_part_joined_lower)
            && py::len(&word_part_joined_lower) >= 3
        {
            return true;
        }
        if py::len(&word_part_joined_lower) >= 4
            && fuzz::ratio(&word_part_joined_lower, &remaining_joined_lower) >= 85
        {
            return true;
        }
    }
    false
}

/// `_generate_folder_abbreviations` (a set in 3.x: only membership is used).
fn generate_folder_abbreviations(folder_name: &str) -> Vec<String> {
    let mut abbreviations = Vec::new();
    if folder_name.is_empty() || py::len(folder_name) < 3 {
        return abbreviations;
    }
    let clean_name = py::ascii_alnum_space_only(folder_name);
    let words = py::split_whitespace(&clean_name);
    if words.len() < 2 {
        return abbreviations;
    }
    let acr: String = words.iter().map(|w| py::upper(&first_char(w))).collect();
    if py::len(&acr) >= 2 {
        abbreviations.push(acr);
    }
    for split_point in 1..words.len() {
        let prefix_acr: String = words[..split_point]
            .iter()
            .map(|w| py::upper(&first_char(w)))
            .collect();
        let suffix_concat: String = words[split_point..].concat();
        if py::len(&prefix_acr) >= 1 && py::len(&suffix_concat) >= 2 {
            let combined = format!("{prefix_acr}{suffix_concat}");
            if py::len(&combined) >= 3 {
                abbreviations.push(combined);
            }
        }
    }
    let no_spaces = clean_name.replace(' ', "");
    if py::len(&no_spaces) >= 3 {
        abbreviations.push(no_spaces);
    }
    abbreviations
}

/// `_compact_title`: `re.sub(r"[^a-z0-9]", "", name.lower())`.
fn compact_title(name: &str) -> String {
    py::lower(name)
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// `_title_version_tokens` (a set of strings).
fn title_version_tokens(name: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut add = |t: String| {
        if !tokens.contains(&t) {
            tokens.push(t);
        }
    };
    let words = py::runs(name, |c| c.is_ascii_alphanumeric());
    for (index, word) in words.iter().enumerate() {
        let word_upper = word.to_ascii_uppercase();
        if index == 0 && word_upper == "I" && words.len() > 1 {
            continue;
        }
        if let Some(arabic) = roman_to_arabic(&word_upper) {
            add(arabic.to_owned());
        } else if py::str_isdigit(word) && word.len() <= 2 {
            add(py::int_text(word));
        } else {
            // re.fullmatch(r"[A-Za-z]+(\d{1,2})", word)
            let digits = word.chars().rev().take_while(char::is_ascii_digit).count();
            let letters = word.len() - digits;
            if (1..=2).contains(&digits)
                && letters >= 1
                && word[..letters].chars().all(|c| c.is_ascii_alphabetic())
            {
                add(py::int_text(&word[letters..]));
            }
        }
    }
    tokens.sort();
    tokens
}

/// `_title_versions_are_compatible`.
fn title_versions_are_compatible(game_name: &str, candidate_name: &str) -> bool {
    let game_versions = title_version_tokens(game_name);
    let candidate_versions = title_version_tokens(candidate_name);
    if game_versions == candidate_versions {
        return true;
    }
    game_versions == ["1"] && candidate_versions.is_empty()
}

/// `_is_numbered_title_acronym_alias`.
fn is_numbered_title_acronym_alias(game_name: &str, candidate_name: &str) -> bool {
    if game_name.is_empty()
        || candidate_name.is_empty()
        || !title_version_tokens(game_name).is_empty()
    {
        return false;
    }
    let title_words = py::runs(game_name, |c| c.is_ascii_alphanumeric());
    if title_words.len() < 3 {
        return false;
    }
    let title_acronym: String = title_words
        .iter()
        .map(|w| first_char(w))
        .collect::<String>()
        .to_ascii_lowercase();
    let candidate_compact = compact_title(candidate_name);
    // re.fullmatch(r"([a-z]+)(\d{1,2})", candidate_compact)
    let digits = candidate_compact
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .count();
    let letters = candidate_compact.len() - digits;
    (1..=2).contains(&digits)
        && letters >= 1
        && candidate_compact[..letters]
            .chars()
            .all(|c| c.is_ascii_lowercase())
        && candidate_compact[..letters] == title_acronym
}

/// `_filter_negative_results_when_enough_positive`.
fn filter_negative_results_when_enough_positive(results: Vec<Candidate>) -> Vec<Candidate> {
    let positive_count = results.iter().filter(|r| r.score > 0).count();
    if positive_count < 3 {
        return results;
    }
    results.into_iter().filter(|r| r.score >= 0).collect()
}

/// `re.findall(r"[a-z0-9]+", s.lower())`.
fn lower_words(s: &str) -> Vec<String> {
    py::runs(&py::lower(s), |c| {
        c.is_ascii_lowercase() || c.is_ascii_digit()
    })
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// `_has_distinctive_title_extension`.
fn has_distinctive_title_extension(name1: &str, name2: &str, ignored: &HashSet<String>) -> bool {
    let words1 = lower_words(name1);
    let words2 = lower_words(name2);
    if words1.len() == words2.len() {
        return false;
    }
    let (shorter, longer) = if words1.len() < words2.len() {
        (&words1, &words2)
    } else {
        (&words2, &words1)
    };
    if longer[..shorter.len()] != shorter[..] {
        return false;
    }
    longer[shorter.len()..].iter().any(|w| !ignored.contains(w))
}

/// `_folder_adds_words_to_name`.
fn folder_adds_words_to_name(
    game_name: &str,
    folder_name: &str,
    ignored: &HashSet<String>,
) -> bool {
    let compact_name = compact_title(game_name);
    let folder_words = lower_words(folder_name);
    let mut joined = String::new();
    for (index, word) in folder_words.iter().enumerate() {
        joined.push_str(word);
        if joined == compact_name {
            return folder_words[index + 1..]
                .iter()
                .any(|w| !ignored.contains(w));
        }
    }
    false
}

/// `LANGUAGE_SUFFIX_RE.sub('', name)`.
fn strip_language_suffix(name: &str) -> String {
    // The match with the leftmost separator wins: the longest code.
    let mut best: Option<&str> = None;
    for code in LANGUAGE_SUFFIXES {
        if let Some(head) = py::ci_strip_suffix(name, code)
            && let Some(sep) = head.chars().last()
            && matches!(sep, '_' | '-')
        {
            let without = &head[..head.len() - 1];
            if best.is_none_or(|b| without.len() < b.len()) {
                best = Some(without);
            }
        }
    }
    best.map_or_else(|| name.to_owned(), str::to_owned)
}

/// One alternative of `SAVE_FOLDER_SUFFIX_RE` against the whole of `s`
/// (IGNORECASE): pieces are ASCII literals, `?` marks an optional
/// character, `~` an optional `\s`.
fn save_suffix_alternative_matches(s: &[char], alternative: &str) -> bool {
    fn go(s: &[char], p: &[char]) -> bool {
        let Some((&first, rest)) = p.split_first() else {
            return s.is_empty();
        };
        let optional = rest.first() == Some(&'?');
        let rest_after = if optional { &rest[1..] } else { rest };
        if first == '~' {
            // \s?
            if s.first().is_some_and(|&c| py::is_space(c)) && go(&s[1..], rest_after) {
                return true;
            }
            return go(s, rest_after);
        }
        let matches_here = s.first().is_some_and(|&c| {
            if first.is_ascii_alphabetic() {
                py::ci_eq(c, first)
            } else {
                c == first
            }
        });
        if matches_here && go(&s[1..], rest_after) {
            return true;
        }
        optional && go(s, rest_after)
    }
    let p: Vec<char> = alternative.chars().collect();
    go(s, &p)
}

/// `SAVE_FOLDER_SUFFIX_RE.sub('', name)`:
/// `[\s_.-]+(game\s?save\s?data|save\s?data|saved?\s?games|saves?|win32|win64)$`.
fn strip_save_folder_suffix(name: &str) -> String {
    const ALTERNATIVES: &[&str] = &[
        "game~save~data",
        "save~data",
        "saved?~games",
        "saves?",
        "win32",
        "win64",
    ];
    let chars: Vec<char> = name.chars().collect();
    let is_sep = |c: char| py::is_space(c) || matches!(c, '_' | '.' | '-');
    for p in 0..chars.len() {
        if !is_sep(chars[p]) {
            continue;
        }
        let mut run_end = p;
        while run_end < chars.len() && is_sep(chars[run_end]) {
            run_end += 1;
        }
        for q in (p + 1..=run_end).rev() {
            if ALTERNATIVES
                .iter()
                .any(|alt| save_suffix_alternative_matches(&chars[q..], alt))
            {
                return chars[..p].iter().collect();
            }
        }
    }
    name.to_owned()
}

/// `_folder_name_variants`.
fn folder_name_variants(folder_name: &str) -> Vec<String> {
    let mut variants = Vec::new();
    let without_language = strip_language_suffix(folder_name);
    if without_language != folder_name {
        variants.push(without_language);
    }
    let without_save_suffix = strip_save_folder_suffix(folder_name);
    if without_save_suffix != folder_name {
        variants.push(without_save_suffix);
    }
    let package_parts: Vec<&str> = folder_name.split('.').collect();
    if package_parts.len() >= 3
        && matches!(
            py::lower(package_parts[0]).as_str(),
            "com" | "net" | "org" | "io"
        )
    {
        variants.push(package_parts[package_parts.len() - 1].to_owned());
    }
    variants.into_iter().filter(|v| py::len(v) >= 3).collect()
}

/// `re.sub(r'\s*[\(\[\{].*?[\)\]\}]', '', s)` (`with_spaces`) or
/// `re.sub(r'[\(\[\{].*?[\)\]\}]', '', s)`.
fn remove_bracketed(s: &str, with_spaces: bool) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    'outer: while i < chars.len() {
        let mut j = i;
        if with_spaces {
            while j < chars.len() && py::is_space(chars[j]) {
                j += 1;
            }
        }
        if j < chars.len() && matches!(chars[j], '(' | '[' | '{') {
            let mut k = j + 1;
            while k < chars.len() && chars[k] != '\n' {
                if matches!(chars[k], ')' | ']' | '}') {
                    i = k + 1;
                    continue 'outer;
                }
                k += 1;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `_install_root`.
fn install_root(install_dir: &str) -> String {
    let mut current = normpath(install_dir);
    for _ in 0..3 {
        if !contains(GENERIC_INSTALL_SUBDIRS, &py::lower(basename(&current))) {
            break;
        }
        current = dirname(&current);
    }
    current
}

/// `_install_folder_name`.
fn install_folder_name(install_dir: &str, environ: &Environ) -> Option<String> {
    let current = install_root(install_dir);
    if fsx::normcase_nt(&current) == fsx::normcase_nt(&expanduser("~", environ)) {
        return None;
    }
    let name = py::strip(&remove_bracketed(basename(&current), true)).to_owned();
    let lower = py::lower(&name);
    if py::len(&name) < 3
        || contains(GENERIC_INSTALL_SUBDIRS, &lower)
        || contains(GENERIC_INSTALL_ROOTS, &lower)
    {
        return None;
    }
    Some(name)
}

/// `clean_for_comparison`.
pub fn clean_for_comparison(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©' | ':'))
        .map(|c| if matches!(c, '-' | '_') { ' ' } else { c })
        .collect();
    py::lower(py::strip(&py::collapse_spaces(&name)))
}

/// `re.sub(r'\((?:tm|r)\)', ' ', name, flags=re.IGNORECASE)`.
fn replace_trademark_marks(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            if i + 3 < chars.len()
                && py::ci_eq(chars[i + 1], 't')
                && py::ci_eq(chars[i + 2], 'm')
                && chars[i + 3] == ')'
            {
                out.push(' ');
                i += 4;
                continue;
            }
            if i + 2 < chars.len() && py::ci_eq(chars[i + 1], 'r') && chars[i + 2] == ')' {
                out.push(' ');
                i += 3;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn nt_rules() -> PathRules {
    PathRules {
        split: nt::split_owned,
        join: join2,
        normcase: fsx::normcase_nt,
    }
}

/// `path.rstrip(os.sep).count(os.sep)`, signed as the 3.x subtractions are.
fn sep_depth(path: &str) -> i64 {
    i64::try_from(path.trim_end_matches(SEP).matches(SEP).count()).unwrap_or(i64::MAX)
}

// ---------------------------------------------------------------------------
// GameContext
// ---------------------------------------------------------------------------

/// What the caller asks: the arguments of 3.x `guess_save_path`.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub game_name: String,
    pub game_install_dir: Option<String>,
    pub appid: Option<String>,
    pub steam_userdata_path: Option<String>,
    pub steam_id3_to_use: Option<String>,
    pub is_steam_game: bool,
    /// `installed_steam_games_dict`; `None` and empty behave the same.
    pub installed_steam_games: Option<Vec<SteamGame>>,
}

/// `GameContext`.
struct GameContext {
    game_name: String,
    game_install_dir: Option<String>,
    appid: Option<String>,
    steam_userdata_path: Option<String>,
    steam_id3_to_use: Option<String>,
    is_steam_game: bool,
    installed_steam_games: Vec<SteamGame>,

    sanitized_name: String,
    ignore_words_lower: HashSet<String>,
    common_save_subdirs_lower: HashSet<String>,
    common_publishers_set: HashSet<String>,
    banned_folder_names_lower: HashSet<String>,
    trusted_numbered_aliases: Vec<String>,
    game_abbreviations: Vec<String>,
    game_abbreviations_upper: HashSet<String>,
    game_abbreviations_compact: HashSet<String>,
    trusted_numbered_aliases_compact: HashSet<String>,
    game_title_sig_words: Vec<String>,
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|v| !v.is_empty())
}

impl GameContext {
    /// `GameContext(...)` and `__post_init__`.
    #[allow(clippy::case_sensitive_file_extension_comparisons)] // compared lowercased, as 3.x
    fn new(request: &Request, environ: &Environ) -> Result<Self, Raised> {
        let mut clean_name = request.game_name.clone();
        if py::lower(&clean_name).ends_with(".exe") {
            clean_name = py::drop_last(&clean_name, 4).to_owned();
        }
        let sanitized_name_base = py::ci_strip_prefix(&clean_name, "Play ")
            .or_else(|| py::ci_strip_prefix(&clean_name, "Launch "))
            .unwrap_or(&clean_name)
            .to_owned();
        let sanitized_name = py::strip(
            &sanitized_name_base
                .chars()
                .filter(|c| !matches!(c, '™' | '®' | '©' | ':'))
                .collect::<String>(),
        )
        .to_owned();

        let mut ctx = Self {
            game_name: request.game_name.clone(),
            game_install_dir: request.game_install_dir.clone(),
            appid: request.appid.clone(),
            steam_userdata_path: request.steam_userdata_path.clone(),
            steam_id3_to_use: request.steam_id3_to_use.clone(),
            is_steam_game: request.is_steam_game,
            installed_steam_games: request.installed_steam_games.clone().unwrap_or_default(),
            sanitized_name,
            ignore_words_lower: SIMILARITY_IGNORE_WORDS
                .iter()
                .map(|w| py::lower(w))
                .collect(),
            common_save_subdirs_lower: COMMON_SAVE_SUBDIRS.iter().map(|s| py::lower(s)).collect(),
            common_publishers_set: COMMON_PUBLISHERS
                .iter()
                .filter(|p| !p.is_empty())
                .map(|p| py::lower(p))
                .collect(),
            banned_folder_names_lower: BANNED_FOLDER_NAMES_LOWER
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            trusted_numbered_aliases: Vec::new(),
            game_abbreviations: Vec::new(),
            game_abbreviations_upper: HashSet::new(),
            game_abbreviations_compact: HashSet::new(),
            trusted_numbered_aliases_compact: HashSet::new(),
            game_title_sig_words: Vec::new(),
        };
        ctx.game_abbreviations = ctx.generate_abbreviations(environ)?;
        ctx.game_abbreviations_upper = ctx
            .game_abbreviations
            .iter()
            .filter(|a| !a.is_empty())
            .map(|a| py::upper(a))
            .collect();
        ctx.game_abbreviations_compact = ctx
            .game_abbreviations
            .iter()
            .map(|a| compact_title(a))
            .filter(|c| !c.is_empty())
            .collect();
        ctx.trusted_numbered_aliases_compact = ctx
            .trusted_numbered_aliases
            .iter()
            .map(|a| compact_title(a))
            .filter(|c| !c.is_empty())
            .collect();
        ctx.game_title_sig_words = ctx.get_significant_words();
        Ok(ctx)
    }

    fn appid(&self) -> Option<&str> {
        non_empty(self.appid.as_ref())
    }

    fn install_dir(&self) -> Option<&str> {
        non_empty(self.game_install_dir.as_ref())
    }

    /// `matches_game_abbreviation`.
    fn matches_game_abbreviation(&self, candidate_name: &str) -> bool {
        if candidate_name.is_empty() {
            return false;
        }
        let candidate_compact = compact_title(candidate_name);
        if self
            .trusted_numbered_aliases_compact
            .contains(&candidate_compact)
        {
            return true;
        }
        if !title_versions_are_compatible(&self.sanitized_name, candidate_name) {
            return false;
        }
        self.game_abbreviations_upper
            .contains(&py::upper(candidate_name))
            || self.game_abbreviations_compact.contains(&candidate_compact)
    }

    /// `_generate_abbreviations`.
    fn generate_abbreviations(&mut self, environ: &Environ) -> Result<Vec<String>, Raised> {
        let mut abbreviations: Vec<String> = Vec::new();
        let add = |set: &mut Vec<String>, value: String| {
            if !set.contains(&value) {
                set.push(value);
            }
        };
        if self.sanitized_name.is_empty() {
            return Ok(Vec::new());
        }
        let sanitized = self.sanitized_name.clone();
        add(&mut abbreviations, sanitized.clone());
        add(&mut abbreviations, py::remove_spaces(&sanitized));
        add(&mut abbreviations, py::ascii_alnum_only(&sanitized));

        let without_possessive = remove_possessive(&sanitized);
        if without_possessive != sanitized {
            add(&mut abbreviations, without_possessive.clone());
            add(
                &mut abbreviations,
                py::ascii_alnum_only(&without_possessive),
            );
        }

        for variant in get_numeral_variants(&sanitized) {
            add(&mut abbreviations, variant.clone());
            add(&mut abbreviations, py::remove_spaces(&variant));
            add(&mut abbreviations, py::ascii_alnum_only(&variant));
        }

        let words = py::word_runs(&self.game_name);
        let acr_full = py::upper(&words.iter().map(|w| first_char(w)).collect::<String>());
        if py::len(&acr_full) >= threshold::MIN_ABBREVIATION_LENGTH {
            add(&mut abbreviations, acr_full.clone());
        }

        let mut acr_sig: Option<String> = None;
        let significant_words: Vec<&&str> = words
            .iter()
            .filter(|w| !self.ignore_words_lower.contains(&py::lower(w)) && py::len(w) > 1)
            .collect();
        if !significant_words.is_empty() {
            let sig = py::upper(
                &significant_words
                    .iter()
                    .map(|w| first_char(w))
                    .collect::<String>(),
            );
            if py::len(&sig) >= threshold::MIN_ABBREVIATION_LENGTH && sig != acr_full {
                add(&mut abbreviations, sig.clone());
            }
            acr_sig = Some(sig);
        }

        let capitalized_words: Vec<&&str> = words
            .iter()
            .filter(|w| w.chars().next().is_some_and(py::is_upper) || py::str_isdigit(w))
            .collect();
        if !capitalized_words.is_empty() {
            let acr_caps = py::upper(
                &capitalized_words
                    .iter()
                    .map(|w| first_char(w))
                    .collect::<String>(),
            );
            let mut existing = vec![acr_full.clone()];
            if let Some(sig) = acr_sig.as_ref().filter(|s| !s.is_empty()) {
                existing.push(sig.clone());
            }
            if py::len(&acr_caps) >= threshold::MIN_ABBREVIATION_LENGTH
                && !existing.contains(&acr_caps)
            {
                add(&mut abbreviations, acr_caps);
            }
        }

        if self.game_name.contains(':') {
            self.add_colon_abbreviations(&mut abbreviations);
        }

        if self.install_dir().is_some() {
            self.add_exe_abbreviations(&mut abbreviations)?;
            self.add_install_folder_alias(&mut abbreviations, environ)?;
        }

        if self.install_dir().is_some()
            && py::len(&self.sanitized_name) <= threshold::EXPAND_ABBREV_NAME_LENGTH
        {
            self.add_install_dir_abbreviations(&mut abbreviations);
        }

        let mut out: Vec<String> = abbreviations
            .into_iter()
            .filter(|x| !x.is_empty() && py::len(x) >= threshold::MIN_ABBREVIATION_LENGTH)
            .collect();
        out.sort_by(|a, b| py::len(b).cmp(&py::len(a)).then_with(|| a.cmp(b)));
        Ok(out)
    }

    /// `_add_colon_abbreviations`.
    fn add_colon_abbreviations(&self, abbreviations: &mut Vec<String>) {
        let add = |set: &mut Vec<String>, value: String| {
            if !set.contains(&value) {
                set.push(value);
            }
        };
        let Some((before, after)) = self.game_name.split_once(':') else {
            return;
        };
        let name_before_colon = py::strip(before);
        if !name_before_colon.is_empty() {
            let words_before = py::word_runs(name_before_colon);
            let caps: Vec<&&str> = words_before
                .iter()
                .filter(|w| w.chars().next().is_some_and(py::is_upper) || py::str_isdigit(w))
                .collect();
            if !caps.is_empty() {
                let acr = py::upper(&caps.iter().map(|w| first_char(w)).collect::<String>());
                if py::len(&acr) >= threshold::MIN_ABBREVIATION_LENGTH {
                    add(abbreviations, acr);
                }
            }
        }
        let name_after_colon = py::strip(after);
        if name_after_colon.is_empty() {
            return;
        }
        let words_after = py::word_runs(name_after_colon);
        let caps_after: Vec<&&str> = words_after
            .iter()
            .filter(|w| {
                w.chars().next().is_some_and(py::is_upper)
                    && !matches!(py::lower(w).as_str(), "the" | "a" | "an")
            })
            .collect();
        let mut acr_caps_after = String::new();
        if !caps_after.is_empty() {
            acr_caps_after =
                py::upper(&caps_after.iter().map(|w| first_char(w)).collect::<String>());
            if py::len(&acr_caps_after) >= threshold::MIN_ABBREVIATION_LENGTH {
                add(abbreviations, acr_caps_after.clone());
            }
        }
        let sig_words: Vec<&&str> = words_after
            .iter()
            .filter(|w| !self.ignore_words_lower.contains(&py::lower(w)) && py::len(w) > 1)
            .collect();
        let sig_words_caps: Vec<&&&str> = sig_words
            .iter()
            .filter(|w| w.chars().next().is_some_and(py::is_upper))
            .collect();
        if !sig_words_caps.is_empty() {
            let acr = py::upper(
                &sig_words_caps
                    .iter()
                    .map(|w| first_char(w))
                    .collect::<String>(),
            );
            if py::len(&acr) >= threshold::MIN_ABBREVIATION_LENGTH && acr != acr_caps_after {
                add(abbreviations, acr);
            }
        }
        if !words_after.is_empty() {
            let acr_all_after = py::upper(
                &words_after
                    .iter()
                    .map(|w| first_char(w))
                    .collect::<String>(),
            );
            if py::len(&acr_all_after) >= threshold::MIN_ABBREVIATION_LENGTH {
                add(abbreviations, acr_all_after);
            }
        }
    }

    /// `_add_exe_abbreviations`.
    fn add_exe_abbreviations(&mut self, abbreviations: &mut Vec<String>) -> Result<(), Raised> {
        let Some(exe_name) = self.find_game_executable()? else {
            return Ok(());
        };
        let mut exe_name = splitext(&exe_name).0.to_owned();
        for suffix in ["-Win64-Shipping", "-Win32-Shipping", "-Shipping"] {
            if py::lower(&exe_name).ends_with(&py::lower(suffix)) {
                exe_name = py::drop_last(&exe_name, py::len(suffix)).to_owned();
                break;
            }
        }
        for keyword in ["launcher", "server", "client", "editor"] {
            if py::lower(&exe_name).ends_with(keyword) {
                exe_name = py::drop_last(&exe_name, keyword.len()).to_owned();
                break;
            }
        }
        let exe_name = py::strip(py::rstrip_chars(&exe_name, "-_")).to_owned();
        if contains(GENERIC_EXECUTABLE_NAMES, &py::lower(&exe_name)) {
            return Ok(());
        }
        if !title_versions_are_compatible(&self.sanitized_name, &exe_name) {
            if is_numbered_title_acronym_alias(&self.sanitized_name, &exe_name) {
                if !self.trusted_numbered_aliases.contains(&exe_name) {
                    self.trusted_numbered_aliases.push(exe_name.clone());
                }
            } else {
                return Ok(());
            }
        }
        if py::len(&exe_name) >= threshold::MIN_ABBREVIATION_LENGTH
            && !abbreviations.contains(&exe_name)
        {
            abbreviations.push(exe_name);
        }
        Ok(())
    }

    /// `_add_install_folder_alias`.
    fn add_install_folder_alias(
        &self,
        abbreviations: &mut Vec<String>,
        environ: &Environ,
    ) -> Result<(), Raised> {
        if self.find_game_executable()?.is_none() {
            return Ok(());
        }
        let Some(install_dir) = self.game_install_dir.as_deref() else {
            return Ok(());
        };
        if let Some(folder_name) = install_folder_name(install_dir, environ)
            && !self
                .banned_folder_names_lower
                .contains(&py::lower(&folder_name))
            && title_versions_are_compatible(&self.sanitized_name, &folder_name)
            && !abbreviations.contains(&folder_name)
        {
            abbreviations.push(folder_name);
        }
        Ok(())
    }

    /// `_add_install_dir_abbreviations`.
    fn add_install_dir_abbreviations(&self, abbreviations: &mut Vec<String>) {
        let Some(install_dir) = self.install_dir() else {
            return;
        };
        if !fsx::isdir(install_dir) {
            return;
        }
        let base = basename(install_dir).to_owned();
        let parent_dir = dirname(install_dir);
        let parent = if parent_dir.is_empty() {
            String::new()
        } else {
            basename(&parent_dir).to_owned()
        };
        let mut candidates: Vec<String> = Vec::new();
        for name in [&base, &parent] {
            if name.is_empty() {
                continue;
            }
            let name_clean = py::strip(&remove_bracketed(name, false)).to_owned();
            let name_clean = py::strip(py::rstrip_chars(&name_clean, "-_")).to_owned();
            if py::len(&name_clean) < 2 {
                continue;
            }
            if matches!(
                py::lower(&name_clean).as_str(),
                "bin"
                    | "binaries"
                    | "win64"
                    | "win32"
                    | "x64"
                    | "x86"
                    | "game"
                    | "games"
                    | "steam"
                    | "steamapps"
                    | "common"
                    | "program files"
                    | "program files (x86)"
            ) {
                continue;
            }
            candidates.push(name_clean);
        }
        let mut add = |value: String| {
            if !abbreviations.contains(&value) {
                abbreviations.push(value);
            }
        };
        for cand in candidates {
            if !title_versions_are_compatible(&self.sanitized_name, &cand) {
                continue;
            }
            add(cand.clone());
            let no_space = cand.replace(' ', "");
            if py::len(&no_space) >= 2 {
                add(no_space);
            }
            let alnum_only = py::ascii_alnum_only(&cand);
            if py::len(&alnum_only) >= 2 {
                add(alnum_only);
            }
        }
    }

    /// `_find_game_executable`.
    fn find_game_executable(&self) -> Result<Option<String>, Raised> {
        let Some(install_dir) = self.install_dir() else {
            return Ok(None);
        };
        if !fsx::isdir(install_dir) {
            return Ok(None);
        }
        let suffixes = ["Win64-Shipping.exe", "Win32-Shipping.exe", ".exe"];
        let mut patterns = Vec::new();
        for suffix in suffixes {
            patterns.push(join(install_dir, &[&format!("*{suffix}")]));
        }
        for suffix in suffixes {
            patterns.push(join(
                install_dir,
                &["Binaries", "Win64", &format!("*{suffix}")],
            ));
        }
        for suffix in suffixes {
            patterns.push(join(install_dir, &["bin", &format!("*{suffix}")]));
        }
        let rules = nt_rules();
        for pattern in patterns {
            let executables = fsx::glob(&pattern, &rules);
            if !executables.is_empty() {
                let mut valid = Vec::new();
                for e in &executables {
                    let size = fsx::getsize(e)
                        .ok_or_else(|| Raised(format!("[WinError] cannot stat '{e}'")))?;
                    if size > threshold::MIN_EXE_SIZE_BYTES {
                        valid.push(e);
                    }
                }
                if let Some(first) = valid.first() {
                    return Ok(Some(basename(first).to_owned()));
                }
                return Ok(Some(basename(&executables[0]).to_owned()));
            }
        }
        Ok(None)
    }

    /// `_get_significant_words`.
    fn get_significant_words(&self) -> Vec<String> {
        py::word_runs(&self.sanitized_name)
            .into_iter()
            .filter(|w| {
                let lower = py::lower(w);
                !self.ignore_words_lower.contains(&lower) || py::str_isdigit(w) || lower == "game"
            })
            .map(str::to_owned)
            .collect()
    }
}

/// `re.sub(r"['’]s\b", '', s)`.
fn remove_possessive(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if matches!(chars[i], '\'' | '’')
            && chars.get(i + 1) == Some(&'s')
            && chars.get(i + 2).is_none_or(|&c| !py::is_word(c))
        {
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// PathScore
// ---------------------------------------------------------------------------

/// The path types `_identify_path_type` computes.
#[allow(clippy::struct_excessive_bools)]
struct PathType {
    is_steam_remote: bool,
    is_steam_base: bool,
    is_in_prime_location: bool,
    is_install_dir_walk: bool,
    is_in_saved_games: bool,
    is_in_documents: bool,
}

/// `PathScore`.
struct PathScore {
    prime_locations: Vec<String>,
    saved_games_lower: String,
    documents_lower: String,
    steam_userdata_lower: Option<String>,
}

impl PathScore {
    fn new(ctx: &GameContext, environ: &Environ) -> Self {
        let user_profile = expanduser("~", environ);
        let compute_path_lower =
            |subfolder: &str| py::lower(&normpath(&join2(&user_profile, subfolder)));
        Self {
            prime_locations: Self::compute_prime_locations(environ),
            saved_games_lower: compute_path_lower("Saved Games"),
            documents_lower: compute_path_lower("Documents"),
            steam_userdata_lower: non_empty(ctx.steam_userdata_path.as_ref())
                .map(|p| py::lower(p).replace('\\', "/")),
        }
    }

    /// `_compute_prime_locations`.
    fn compute_prime_locations(environ: &Environ) -> Vec<String> {
        let user_profile = expanduser("~", environ);
        let mut locations = vec![
            join2(&user_profile, "Saved Games"),
            environ.get("APPDATA").unwrap_or("").to_owned(),
            environ.get("LOCALAPPDATA").unwrap_or("").to_owned(),
            join(&user_profile, &["Documents", "My Games"]),
        ];
        if let Some(local) = environ.get_non_empty("LOCALAPPDATA") {
            locations.push(join(local, &["..", "LocalLow"]));
        }
        locations
            .into_iter()
            .filter(|loc| !loc.is_empty() && fsx::isdir(loc))
            .map(|loc| py::lower(&normpath(&loc)))
            .collect()
    }

    /// `calculate`.
    fn calculate(&self, ctx: &GameContext, path: &str, source: &str, contains_saves: bool) -> i64 {
        let mut score = 0;
        let path_lower = py::lower(path);
        let base = basename(path);
        let basename_lower = py::lower(base);
        let source_lower = py::lower(source);
        let path_type = self.identify_path_type(&path_lower, &source_lower);
        score += Self::get_location_score(&path_type, contains_saves);
        score += self.get_positive_indicators_score(
            ctx,
            base,
            &basename_lower,
            &source_lower,
            contains_saves,
        );
        score += Self::get_name_similarity_score(ctx, &basename_lower);
        score += Self::get_penalties(
            ctx,
            &basename_lower,
            contains_saves,
            path_type.is_in_prime_location,
            path_type.is_steam_remote,
            path_type.is_install_dir_walk,
        );
        if Self::is_in_userdata(ctx, &path_lower) && !path_type.is_steam_remote {
            score = score.min(threshold::MAX_USERDATA_SCORE);
        }
        if path_type.is_steam_remote {
            score = score.min(threshold::MAX_USERDATA_SCORE);
        }
        score
    }

    /// `_identify_path_type`.
    fn identify_path_type(&self, path_lower: &str, source_lower: &str) -> PathType {
        let mut is_steam_remote = false;
        let mut is_steam_base = false;
        if let Some(userdata) = &self.steam_userdata_lower {
            let source_check = source_lower.replace('\\', "/");
            let path_check = path_lower.replace('\\', "/");
            is_steam_remote = (source_check.contains("steam userdata")
                && source_check.contains("/remote"))
                || (path_check.contains(userdata.as_str()) && path_check.contains("/remote"));
            is_steam_base = (source_check.contains("steam userdata")
                && source_check.ends_with("/base"))
                || (path_check.contains(userdata.as_str()) && path_check.ends_with("/base"));
        }
        let is_in_prime_location =
            self.is_prime_location(path_lower) && !(is_steam_remote || is_steam_base);
        let is_install_dir_walk = source_lower.contains("installdirwalk");
        let is_in_saved_games = !self.saved_games_lower.is_empty()
            && path_lower.starts_with(&format!("{}{SEP}", self.saved_games_lower));
        let is_in_documents = !self.documents_lower.is_empty()
            && path_lower.starts_with(&format!("{}{SEP}", self.documents_lower))
            && !is_in_prime_location;
        PathType {
            is_steam_remote,
            is_steam_base,
            is_in_prime_location,
            is_install_dir_walk,
            is_in_saved_games,
            is_in_documents,
        }
    }

    /// `_is_prime_location`.
    fn is_prime_location(&self, path_lower: &str) -> bool {
        self.prime_locations
            .iter()
            .any(|loc| path_lower.starts_with(&format!("{loc}{SEP}")))
    }

    /// `_get_location_score`.
    fn get_location_score(path_type: &PathType, contains_saves: bool) -> i64 {
        if path_type.is_steam_remote {
            weight::STEAM_REMOTE
        } else if path_type.is_steam_base {
            let mut base_score = weight::STEAM_BASE_NO_SAVES;
            if contains_saves {
                base_score += weight::STEAM_BASE_WITH_SAVES - weight::STEAM_BASE_NO_SAVES;
            }
            base_score
        } else if path_type.is_in_prime_location {
            let mut score = weight::PRIME_USER_LOCATION;
            if path_type.is_in_saved_games {
                score += weight::SAVED_GAMES_BONUS;
            }
            score
        } else if path_type.is_in_documents {
            weight::DOCUMENTS_GENERIC
        } else if path_type.is_install_dir_walk {
            weight::INSTALL_DIR_WALK
        } else {
            weight::DEFAULT_LOCATION
        }
    }

    /// `_get_positive_indicators_score`.
    fn get_positive_indicators_score(
        &self,
        ctx: &GameContext,
        base: &str,
        basename_lower: &str,
        source_lower: &str,
        contains_saves: bool,
    ) -> i64 {
        let mut score = 0;
        if contains_saves {
            score += weight::CONTAINS_SAVES;
        }
        if ctx.common_save_subdirs_lower.contains(basename_lower) {
            score += weight::COMMON_SAVE_SUBDIR;
        }
        if contains(SPECIFIC_SAVE_FOLDERS, basename_lower) {
            score += weight::SPECIFIC_SAVE_FOLDER;
        }
        if ctx.matches_game_abbreviation(base)
            || Self::matches_initial_sequence(ctx, base)
            || source_lower.contains("direct")
            || source_lower.contains("gamenamelvl")
        {
            score += weight::DIRECT_MATCH;
        }
        let _ = self;
        score
    }

    /// `_matches_initial_sequence`.
    fn matches_initial_sequence(ctx: &GameContext, folder_name: &str) -> bool {
        if folder_name.is_empty() || ctx.game_title_sig_words.is_empty() {
            return false;
        }
        let expected: String = ctx
            .game_title_sig_words
            .iter()
            .filter(|w| !w.is_empty())
            .map(|w| py::upper(&first_char(w)))
            .collect();
        py::upper(folder_name) == expected
    }

    /// `_get_name_similarity_score`.
    fn get_name_similarity_score(ctx: &GameContext, basename_lower: &str) -> i64 {
        let game_name_lower = py::strip(&py::lower(&ctx.game_name)).to_owned();
        let sanitized_name_lower = py::strip(&py::lower(&ctx.sanitized_name)).to_owned();
        if basename_lower == game_name_lower || basename_lower == sanitized_name_lower {
            return weight::PERFECT_NAME_MATCH;
        }
        let cleaned_folder = clean_for_comparison(basename_lower);
        let cleaned_original = clean_for_comparison(&ctx.game_name);
        if cleaned_folder.is_empty() || cleaned_original.is_empty() {
            return 0;
        }
        if cleaned_folder == cleaned_original {
            return weight::PERFECT_NAME_MATCH;
        }
        if ctx.matches_game_abbreviation(basename_lower) {
            return weight::EXACT_NAME_MATCH;
        }
        if !title_versions_are_compatible(&ctx.sanitized_name, basename_lower) {
            return 0;
        }
        if has_distinctive_title_extension(
            &cleaned_folder,
            &cleaned_original,
            &ctx.ignore_words_lower,
        ) {
            return 0;
        }
        let set_ratio = fuzz::token_set_ratio(&cleaned_original, &cleaned_folder);
        if set_ratio > threshold::FUZZY_MIN_RATIO {
            // int(((set_ratio - 85) / 15) * 300), in floating point as in 3.x.
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let bonus = (((set_ratio - threshold::FUZZY_MIN_RATIO) as f64 / 15.0) * 300.0) as i64;
            return bonus;
        }
        0
    }

    /// `_get_penalties` (the same parameters as 3.x).
    #[allow(clippy::fn_params_excessive_bools)]
    fn get_penalties(
        ctx: &GameContext,
        basename_lower: &str,
        contains_saves: bool,
        is_prime_location: bool,
        is_steam_remote: bool,
        is_install_dir_walk: bool,
    ) -> i64 {
        let mut penalty = 0;
        if basename_lower == "data" && !contains_saves && !is_prime_location && !is_steam_remote {
            penalty += weight::DATA_FOLDER_PENALTY;
        } else if matches!(basename_lower, "settings" | "config" | "cache" | "logs")
            && !contains_saves
            && !is_prime_location
            && !is_steam_remote
        {
            penalty += weight::GENERIC_FOLDER_PENALTY;
        }
        if py::len(basename_lower) <= threshold::SHORT_NAME_MAX_LENGTH
            && !ctx.common_save_subdirs_lower.contains(basename_lower)
            && !contains_saves
        {
            penalty += weight::SHORT_NAME_PENALTY;
        }
        if is_install_dir_walk && !contains_saves {
            penalty += weight::INSTALL_DIR_NO_SAVES_PENALTY;
        }
        penalty
    }

    /// `_is_in_userdata`.
    fn is_in_userdata(ctx: &GameContext, path_lower: &str) -> bool {
        let Some(userdata) = non_empty(ctx.steam_userdata_path.as_ref()) else {
            return false;
        };
        let norm_userdata = py::lower(&normpath(userdata));
        path_lower.starts_with(&format!("{norm_userdata}{SEP}"))
    }
}

// ---------------------------------------------------------------------------
// SavePathFinder
// ---------------------------------------------------------------------------

/// `PathCandidate`.
struct PathCandidate {
    path: String,
    source: String,
    contains_saves: bool,
}

/// What a deep check of a folder found.
#[derive(Clone, Copy, Default)]
struct DeepCheck {
    /// Files with a save extension that hold a game.
    saves: usize,
    /// A file with a save extension that only holds the settings.
    settings: bool,
}

/// `SavePathFinder`.
struct SavePathFinder<'a> {
    context: GameContext,
    environ: &'a Environ,
    cancel: Option<&'a dyn Cancel>,
    path_scorer: PathScore,
    checked_paths: HashSet<String>,
    guesses_data: Vec<PathCandidate>,
    /// Memo of `_get_unreal_project_names` for this one search, as in 3.x.
    unreal_project_names: Option<HashSet<String>>,
    game_name_upper_nospace: String,
}

impl<'a> SavePathFinder<'a> {
    fn new(mut context: GameContext, env: &'a DetectEnv, cancel: Option<&'a dyn Cancel>) -> Self {
        Self::resolve_steam_userdata_path(&mut context, env, cancel);
        let path_scorer = PathScore::new(&context, &env.environ);
        let game_name_upper_nospace = py::upper(&context.sanitized_name).replace(' ', "");
        Self {
            context,
            environ: &env.environ,
            cancel,
            path_scorer,
            checked_paths: HashSet::new(),
            guesses_data: Vec::new(),
            unreal_project_names: None,
            game_name_upper_nospace,
        }
    }

    fn is_cancelled(&self) -> bool {
        is_cancelled(self.cancel)
    }

    /// `_resolve_steam_userdata_path`.
    fn resolve_steam_userdata_path(
        context: &mut GameContext,
        env: &DetectEnv,
        cancel: Option<&dyn Cancel>,
    ) {
        if !(context.is_steam_game && context.appid().is_some())
            || non_empty(context.steam_userdata_path.as_ref()).is_some()
        {
            return;
        }
        if is_cancelled(cancel) {
            return;
        }
        if let Some(steam_path) = non_empty(env.steam_install_path.as_ref()) {
            let userdata_path = join2(steam_path, "userdata");
            if fsx::isdir(&userdata_path) {
                context.steam_userdata_path = Some(userdata_path);
            }
        }
    }

    /// `find_save_paths`.
    fn find_save_paths(&mut self) -> Result<Vec<Candidate>, Raised> {
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        let common_locations = self.get_common_locations();

        let phase = Phase::start("Steam userdata");
        self.check_steam_userdata();
        phase.end(self.guesses_data.len());
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        let phase = Phase::start("folders with the exact name");
        self.perform_direct_path_checks(&common_locations);
        phase.end(self.guesses_data.len());
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        self.perform_exploratory_search(&common_locations);
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        let turn = self.context.install_dir().map(game_folder);
        let phase = Phase::start("the game folder");
        self.search_install_directory()?;
        phase.end(self.guesses_data.len());
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        let phase = Phase::start("the folders around the game folder");
        self.search_parent_directories();
        phase.end(self.guesses_data.len());
        drop(turn);
        if self.is_cancelled() {
            return Ok(Vec::new());
        }
        let phase = Phase::start("inside the possible save folders");
        let results = self.finalize_results();
        phase.end(results.len());
        Ok(results)
    }

    /// `_get_common_locations` (an ordered dict in 3.x).
    fn get_common_locations(&self) -> Vec<(String, String)> {
        common_locations(self.environ)
    }

    /// `_add_guess`.
    fn add_guess(&mut self, path: &str, source_description: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        let norm_path = py::strip(&normpath(path)).to_owned();
        if norm_path.is_empty() {
            return false;
        }
        let norm_path_lower = py::lower(&norm_path);
        if self.checked_paths.contains(&norm_path_lower) {
            return false;
        }
        self.checked_paths.insert(norm_path_lower);
        if !fsx::isdir(&norm_path) {
            return false;
        }
        if Self::should_filter_path(&norm_path) {
            tracing::debug!(
                "Rejected {norm_path}: only Steam's own file in it, or a whole drive ({source_description})"
            );
            return false;
        }
        if !self.check_other_games_match(&norm_path) {
            tracing::debug!(
                "Rejected {norm_path}: it is of another Steam game ({source_description})"
            );
            return false;
        }
        let contains_saves = self.check_save_content(&norm_path);
        tracing::debug!(
            "Possible save folder {norm_path}: {} ({source_description})",
            if contains_saves {
                "saves inside"
            } else {
                "no saves seen inside"
            }
        );
        self.guesses_data.push(PathCandidate {
            path: norm_path,
            source: source_description.to_owned(),
            contains_saves,
        });
        true
    }

    /// `_should_filter_path`.
    fn should_filter_path(path: &str) -> bool {
        if let Some(items) = fsx::listdir(path)
            && items.len() == 1
            && py::lower(&items[0]) == "remotecache.vdf"
        {
            return true;
        }
        let (_, tail) = splitdrive(path);
        tail.is_empty() || tail == "\\"
    }

    /// `_check_other_games_match`.
    fn check_other_games_match(&self, path: &str) -> bool {
        let Some(appid) = self.context.appid() else {
            return true;
        };
        if self.context.installed_steam_games.is_empty() {
            return true;
        }
        let cleaned_folder = clean_for_comparison(basename(path));
        if cleaned_folder.is_empty() {
            return true;
        }
        for other in &self.context.installed_steam_games {
            if other.appid == appid {
                continue;
            }
            if other.name.is_empty() {
                continue;
            }
            let cleaned_other = clean_for_comparison(&other.name);
            if fuzz::token_set_ratio(&cleaned_other, &cleaned_folder)
                > threshold::OTHER_GAME_MATCH_THRESHOLD
            {
                return false;
            }
        }
        true
    }

    /// `_check_save_content`.
    fn check_save_content(&self, path: &str) -> bool {
        if !self.find_nested_save_subdir_names(path, 3).is_empty() {
            return true;
        }
        let Some(items) = fsx::listdir(path) else {
            return false;
        };
        for item in items {
            let item_lower = py::lower(&item);
            let item_path = join2(path, &item);
            if fsx::isfile(&item_path) {
                let ext = splitext(&item_lower).1;
                if contains(COMMON_SAVE_EXTENSIONS, ext) {
                    return true;
                }
                if contains(NON_SAVE_FILENAME_EXTENSIONS, ext) {
                    continue;
                }
                if COMMON_SAVE_FILENAMES
                    .iter()
                    .any(|part| item_lower.contains(part))
                {
                    return true;
                }
            }
        }
        false
    }

    /// `_find_nested_save_subdir_names`.
    fn find_nested_save_subdir_names(&self, path: &str, max_depth: i64) -> HashSet<String> {
        let mut found = HashSet::new();
        let base_depth = sep_depth(path);
        fsx::walk(path, join2, &mut found, |found, root, dirs, _| {
            if self.is_cancelled() {
                return Walk::Stop;
            }
            let rel_depth = sep_depth(root) - base_depth;
            if rel_depth >= max_depth {
                dirs.clear();
                return Walk::Continue;
            }
            dirs.retain(|d| {
                !self
                    .context
                    .banned_folder_names_lower
                    .contains(&py::lower(d))
            });
            for dir_name in dirs.iter() {
                let dir_lower = py::lower(dir_name);
                if contains(SPECIFIC_SAVE_FOLDERS, &dir_lower) {
                    found.insert(dir_lower);
                    if found.len() >= 3 {
                        return Walk::Stop;
                    }
                }
            }
            Walk::Continue
        });
        found
    }

    /// `_has_strong_save_structure`.
    fn has_strong_save_structure(&self, path: &str) -> bool {
        let names = self.find_nested_save_subdir_names(path, 3);
        names.contains("gamedata") && names.contains("savedata")
    }

    /// `_deep_check_save_content`, with two differences from 3.x (point g of
    /// `detect-notes.md`):
    /// - a `Users` folder is looked into and does not count as a level: it
    ///   only holds one folder for each account. 3.x skipped it, because the
    ///   banned names have it for `C:\Users`;
    /// - a file like `UserSettings0.sav` is told apart from the real saves.
    fn deep_check_save_content(&self, path: &str, max_depth: usize) -> DeepCheck {
        let mut check = DeepCheck::default();
        fsx::walk(path, join2, &mut check, |check, root, dirs, files| {
            if self.is_cancelled() {
                return Walk::Stop;
            }
            let rel_path = relpath(root, path).unwrap_or_default();
            let current_depth = if rel_path == "." {
                0
            } else {
                rel_path
                    .split(SEP)
                    .filter(|name| py::lower(name) != "users")
                    .count()
            };
            if current_depth >= max_depth {
                dirs.clear();
                return Walk::Continue;
            }
            dirs.retain(|d| {
                let lower = py::lower(d);
                lower == "users" || !self.context.banned_folder_names_lower.contains(&lower)
            });
            for file_name in files {
                let lower = py::lower(file_name);
                let (stem, ext) = splitext(&lower);
                if !contains(STRICT_SAVE_EXTENSIONS, ext) {
                    continue;
                }
                if stem.contains("settings") {
                    check.settings = true;
                    continue;
                }
                check.saves += 1;
                if check.saves >= 5 {
                    return Walk::Stop;
                }
            }
            Walk::Continue
        });
        check
    }

    /// `_check_steam_userdata`.
    fn check_steam_userdata(&mut self) {
        let Some(appid) = self.context.appid().map(str::to_owned) else {
            return;
        };
        let Some(userdata) =
            non_empty(self.context.steam_userdata_path.as_ref()).map(str::to_owned)
        else {
            return;
        };
        if !self.context.is_steam_game {
            return;
        }
        let account_ids: Vec<String> =
            if let Some(id3) = non_empty(self.context.steam_id3_to_use.as_ref()) {
                vec![id3.to_owned()]
            } else {
                let Some(entries) = fsx::listdir(&userdata) else {
                    return;
                };
                let mut ids: Vec<String> = entries
                    .into_iter()
                    .filter(|e| py::str_isdigit(e) && e != "0")
                    .collect();
                ids.sort();
                ids
            };
        for account_id in account_ids {
            if self.is_cancelled() {
                return;
            }
            let user_folder = join2(&userdata, &account_id);
            if !fsx::isdir(&user_folder) {
                continue;
            }
            let base_path = join2(&user_folder, &appid);
            if !fsx::isdir(&base_path) {
                continue;
            }
            let remote_path = join2(&base_path, "remote");
            if self.add_guess(
                &remote_path,
                &format!("Steam Userdata/{account_id}/{appid}/remote"),
            ) && let Some(entries) = fsx::listdir(&remote_path)
            {
                for entry in entries {
                    let sub_path = join2(&remote_path, &entry);
                    if fsx::isdir(&sub_path) && self.is_relevant_subfolder(&entry) {
                        self.add_guess(&sub_path, &format!("Steam Userdata/.../remote/{entry}"));
                    }
                }
            }
            self.add_guess(
                &base_path,
                &format!("Steam Userdata/{account_id}/{appid}/Base"),
            );
        }
    }

    /// `_is_relevant_subfolder`.
    fn is_relevant_subfolder(&self, folder_name: &str) -> bool {
        let folder_lower = py::lower(folder_name);
        if self
            .context
            .common_save_subdirs_lower
            .contains(&folder_lower)
        {
            return true;
        }
        if ["save", "profile", "user", "slot"]
            .iter()
            .any(|k| folder_lower.contains(k))
        {
            return true;
        }
        if self.are_names_similar(&self.context.sanitized_name, folder_name) {
            return true;
        }
        self.context.matches_game_abbreviation(folder_name)
    }

    /// `_are_names_similar`.
    fn are_names_similar(&self, name1: &str, name2: &str) -> bool {
        let name1 = replace_trademark_marks(name1);
        let name2 = replace_trademark_marks(name2);
        let clean = |n: &str| -> String {
            let c = py::ascii_alnum_space_only(n).to_ascii_lowercase();
            py::strip(&py::collapse_spaces(&c)).to_owned()
        };
        let clean1 = clean(&name1);
        let clean2 = clean(&name2);

        if clean1.replace(' ', "") == clean2.replace(' ', "") {
            return true;
        }
        if contains(GENERIC_FOLDER_WORDS, &clean1) || contains(GENERIC_FOLDER_WORDS, &clean2) {
            return false;
        }
        let has_num1 = has_version_number(&clean1);
        let has_num2 = has_version_number(&clean2);
        let version_mismatch = has_num1 != has_num2;

        let versions1 = title_version_tokens(&clean1);
        let versions2 = title_version_tokens(&clean2);
        if !versions1.is_empty() && !versions2.is_empty() && versions1 != versions2 {
            return false;
        }

        let norm1 = normalize_numerals(&clean1);
        let norm2 = normalize_numerals(&clean2);
        if !version_mismatch && norm1.replace(' ', "") == norm2.replace(' ', "") {
            return true;
        }

        let ignored = &self.context.ignore_words_lower;
        let distinctive_extension = has_distinctive_title_extension(&clean1, &clean2, ignored)
            || folder_adds_words_to_name(&clean1, &clean2, ignored);

        let no_space1 = clean1.replace(' ', "");
        let no_space2 = clean2.replace(' ', "");
        if !version_mismatch
            && py::len(&no_space1) >= threshold::MIN_PREFIX_LENGTH
            && py::len(&no_space2) >= threshold::MIN_PREFIX_LENGTH
            && (no_space1.starts_with(&no_space2) || no_space2.starts_with(&no_space1))
            && !distinctive_extension
        {
            return true;
        }
        if distinctive_extension {
            return false;
        }

        let words1 = py::split_whitespace(&clean1);
        let words2 = py::split_whitespace(&clean2);
        let min_len = threshold::MIN_WORD_LENGTH_FOR_CONTAINMENT;
        if !version_mismatch {
            if words1.len() == 1 && py::len(words1[0]) >= min_len && words2.contains(&words1[0]) {
                return true;
            }
            if words2.len() == 1 && py::len(words2[0]) >= min_len && words1.contains(&words2[0]) {
                return true;
            }
        }

        if matches_acronym_plus_word(&name1, &name2) || matches_acronym_plus_word(&name2, &name1) {
            return true;
        }

        if !version_mismatch {
            if fuzz::token_sort_ratio(&clean1, &clean2) >= threshold::FUZZY_TOKEN_SORT_THRESHOLD {
                return true;
            }
            if fuzz::token_set_ratio(&clean1, &clean2) >= threshold::FUZZY_TOKEN_SET_THRESHOLD {
                return true;
            }
            if (norm1 != clean1 || norm2 != clean2)
                && fuzz::token_sort_ratio(&norm1, &norm2) >= threshold::FUZZY_TOKEN_SORT_THRESHOLD
            {
                return true;
            }
        }
        false
    }

    /// `_perform_direct_path_checks`.
    fn perform_direct_path_checks(&mut self, locations: &[(String, String)]) {
        let mut locations: Vec<(String, String)> = locations.to_vec();
        let profile = expanduser("~", self.environ);
        // dict(locations); locations["User Profile"] = ...: a new key goes
        // at the end, an existing one keeps its place.
        if let Some(entry) = locations.iter_mut().find(|(n, _)| n == "User Profile") {
            entry.1 = profile;
        } else {
            locations.push(("User Profile".to_owned(), profile));
        }
        let abbreviations = self.context.game_abbreviations.clone();
        for (loc_name, base_folder) in &locations {
            if self.is_cancelled() {
                return;
            }
            for variation in &abbreviations {
                if variation.is_empty() {
                    continue;
                }
                if !title_versions_are_compatible(&self.context.sanitized_name, variation)
                    && !self.context.matches_game_abbreviation(variation)
                {
                    continue;
                }
                let direct_path = join2(base_folder, variation);
                self.add_guess(&direct_path, &format!("{loc_name}/Direct/{variation}"));
                for publisher in COMMON_PUBLISHERS {
                    let pub_path = join(base_folder, &[publisher, variation]);
                    self.add_guess(
                        &pub_path,
                        &format!("{loc_name}/{publisher}/Direct/{variation}"),
                    );
                }
                if fsx::isdir(&direct_path) {
                    for save_subdir in COMMON_SAVE_SUBDIRS {
                        let sub_path = join2(&direct_path, save_subdir);
                        self.add_guess(
                            &sub_path,
                            &format!("{loc_name}/Direct/{variation}/{save_subdir}"),
                        );
                    }
                }
            }
        }
    }

    /// `_perform_exploratory_search`.
    fn perform_exploratory_search(&mut self, locations: &[(String, String)]) {
        for (loc_name, base_folder) in locations {
            if self.is_cancelled() {
                return;
            }
            let phase = Phase::start(loc_name);
            self.explore_location(loc_name, base_folder);
            phase.end(self.guesses_data.len());
        }
    }

    /// `_explore_location`.
    fn explore_location(&mut self, loc_name: &str, base_folder: &str) {
        let Some(entries) = fsx::listdir(base_folder) else {
            return;
        };
        for lvl1_name in entries {
            if self
                .context
                .banned_folder_names_lower
                .contains(&py::lower(&lvl1_name))
            {
                continue;
            }
            let lvl1_path = join2(base_folder, &lvl1_name);
            if !fsx::isdir(&lvl1_path) {
                continue;
            }
            let is_lvl1_game_match = self.is_game_match(&lvl1_name);
            if is_lvl1_game_match {
                let source = format!("{loc_name}/GameNameLvl1/{lvl1_name}");
                self.add_guess(&lvl1_path, &source);
                self.check_save_subdirs(&lvl1_path, &source);
            }
            let lvl1_lower = py::lower(&lvl1_name);
            let is_publisher = self.context.common_publishers_set.contains(&lvl1_lower);
            let parent_owns_saves = is_lvl1_game_match
                || (is_publisher && self.get_unreal_project_names().contains(&lvl1_lower));
            self.explore_level2(loc_name, &lvl1_path, &lvl1_name, parent_owns_saves);
            if self.is_cancelled() {
                return;
            }
        }
    }

    /// `_is_game_match`.
    fn is_game_match(&self, folder_name: &str) -> bool {
        if self.context.matches_game_abbreviation(folder_name) {
            return true;
        }
        if self.are_names_similar(&self.context.sanitized_name, folder_name) {
            return true;
        }
        let folder_versions_ok =
            title_versions_are_compatible(&self.context.sanitized_name, folder_name);
        let sanitized_len = py::len(&self.context.sanitized_name);
        for abbrev in &self.context.game_abbreviations {
            if abbrev.is_empty() || py::len(abbrev) <= sanitized_len {
                continue;
            }
            if folder_versions_ok && self.are_names_similar(abbrev, folder_name) {
                return true;
            }
        }
        for folder_abbrev in generate_folder_abbreviations(folder_name) {
            if self.game_name_upper_nospace == py::upper(&folder_abbrev).replace(' ', "") {
                return true;
            }
        }
        if self.share_core_title(&self.context.sanitized_name, folder_name) {
            return true;
        }
        folder_name_variants(folder_name)
            .iter()
            .any(|variant| self.is_game_match(variant))
    }

    /// `_core_words`.
    fn core_words(&self, name: &str) -> Vec<String> {
        if name.is_empty() {
            return Vec::new();
        }
        let cleaned: String = py::lower(name)
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() || py::is_space(c) {
                    c
                } else {
                    ' '
                }
            })
            .collect();
        let mut words = Vec::new();
        for w in py::split_whitespace(&cleaned) {
            if py::str_isdigit(w)
                || (py::len(w) >= 2 && !self.context.ignore_words_lower.contains(w))
            {
                words.push(w.to_owned());
            }
        }
        words
    }

    /// `_version_tokens` (static method).
    fn version_tokens(words: &[String]) -> Vec<String> {
        let mut tokens: Vec<String> = Vec::new();
        for w in words {
            let token = if let Some(arabic) = roman_to_arabic(&py::upper(w)) {
                arabic.to_owned()
            } else if py::str_isdigit(w) {
                w.clone()
            } else {
                continue;
            };
            if !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        tokens.sort();
        tokens
    }

    /// `_share_core_title`.
    fn share_core_title(&self, game_name: &str, folder_name: &str) -> bool {
        let w1 = self.core_words(game_name);
        let w2 = self.core_words(folder_name);
        if w1.len() < 2 || w2.len() < 2 || w1.len() != w2.len() {
            return false;
        }
        let prefix_len = w1.iter().zip(&w2).take_while(|(a, b)| a == b).count();
        if prefix_len < 2 {
            return false;
        }
        if prefix_len != w1.len() - 1 {
            return false;
        }
        if w1[..prefix_len].iter().map(|w| py::len(w)).sum::<usize>() < 8 {
            return false;
        }
        Self::version_tokens(&w1[prefix_len..]) == Self::version_tokens(&w2[prefix_len..])
    }

    /// `_check_save_subdirs`.
    fn check_save_subdirs(&mut self, parent_path: &str, parent_source: &str) {
        let Some(entries) = fsx::listdir(parent_path) else {
            return;
        };
        for subdir in entries {
            if self
                .context
                .common_save_subdirs_lower
                .contains(&py::lower(&subdir))
            {
                let sub_path = join2(parent_path, &subdir);
                if fsx::isdir(&sub_path) {
                    self.add_guess(&sub_path, &format!("{parent_source}/{subdir}"));
                }
            }
        }
    }

    /// `_explore_level2`.
    fn explore_level2(
        &mut self,
        loc_name: &str,
        lvl1_path: &str,
        lvl1_name: &str,
        parent_owns_saves: bool,
    ) {
        let Some(entries) = fsx::listdir(lvl1_path) else {
            return;
        };
        for lvl2_name in entries {
            if self.is_cancelled() {
                return;
            }
            let lvl2_path = join2(lvl1_path, &lvl2_name);
            if !fsx::isdir(&lvl2_path) {
                continue;
            }
            let lvl2_lower = py::lower(&lvl2_name);
            let mut names_to_check = vec![lvl2_name.clone()];
            names_to_check.extend(folder_name_variants(&lvl2_name));
            let is_match = names_to_check.iter().any(|name| {
                self.are_names_similar(&self.context.sanitized_name, name)
                    || self.context.matches_game_abbreviation(name)
            });
            if is_match {
                self.add_guess(
                    &lvl2_path,
                    &format!("{loc_name}/{lvl1_name}/GameNameLvl2/{lvl2_name}"),
                );
                self.check_save_subdirs(
                    &lvl2_path,
                    &format!("{loc_name}/.../GameNameLvl2/{lvl2_name}"),
                );
            } else if self.context.common_save_subdirs_lower.contains(&lvl2_lower)
                && parent_owns_saves
            {
                self.add_guess(
                    &lvl2_path,
                    &format!("{loc_name}/{lvl1_name}/SaveSubdirLvl2/{lvl2_name}"),
                );
            }
        }
    }

    /// `_get_unreal_project_names`.
    fn get_unreal_project_names(&mut self) -> HashSet<String> {
        if let Some(names) = &self.unreal_project_names {
            return names.clone();
        }
        let mut names = HashSet::new();
        if let Some(install_dir) = self.context.install_dir()
            && fsx::isdir(install_dir)
        {
            let install_dir = normpath(install_dir);
            let parts: Vec<&str> = install_dir.split(SEP).collect();
            for i in 0..parts.len().saturating_sub(1) {
                if py::lower(parts[i + 1]) == "binaries" {
                    names.insert(py::lower(parts[i]));
                }
            }
            let mut candidates = vec![install_dir.clone()];
            if let Ok(entries) = fsx::scandir(&install_dir) {
                candidates.extend(
                    entries
                        .into_iter()
                        .filter(|e| e.is_dir)
                        .map(|e| scandir_entry_path(&install_dir, &e.name)),
                );
            }
            for candidate in candidates {
                if ["Binaries", "Content"]
                    .iter()
                    .any(|m| fsx::isdir(&join2(&candidate, m)))
                {
                    names.insert(py::lower(basename(&candidate)));
                }
            }
        }
        self.unreal_project_names = Some(names.clone());
        names
    }

    /// `_get_install_root`.
    fn get_install_root(&self) -> String {
        let install_dir = normpath(self.context.game_install_dir.as_deref().unwrap_or(""));
        let root = install_root(&install_dir);
        if install_folder_name(&root, self.environ).is_some() {
            root
        } else {
            install_dir
        }
    }

    /// `_search_install_directory`.
    fn search_install_directory(&mut self) -> Result<(), Raised> {
        let Some(install_dir) = self.context.install_dir().map(str::to_owned) else {
            return Ok(());
        };
        if !fsx::isdir(&install_dir) {
            return Ok(());
        }
        let is_real_install = self.context.find_game_executable()?.is_some();
        let install_depth = sep_depth(&install_dir);
        fsx::walk(&install_dir, join2, self, |this, root, dirs, _| {
            if this.is_cancelled() {
                return Walk::Stop;
            }
            let relative_depth = sep_depth(root) - install_depth;
            if relative_depth >= threshold::MAX_INSTALL_DIR_DEPTH {
                dirs.clear();
                return Walk::Continue;
            }
            dirs.retain(|d| {
                !this
                    .context
                    .banned_folder_names_lower
                    .contains(&py::lower(d))
            });
            for dir_name in dirs.iter() {
                let dir_path = join2(root, dir_name);
                if !fsx::isdir(&dir_path) {
                    continue;
                }
                let dir_lower = py::lower(dir_name);
                let relative_path = relpath(&dir_path, &install_dir).unwrap_or_default();
                if this.context.common_save_subdirs_lower.contains(&dir_lower) {
                    let source_desc = format!("InstallDirWalk/SaveSubdir/{relative_path}");
                    this.add_guess(&dir_path, &source_desc);
                    this.check_nested_save_subdirs(&dir_path, &source_desc, 2);
                } else if this.is_game_match(dir_name) {
                    let source_desc = format!("InstallDirWalk/GameMatch/{relative_path}");
                    this.add_guess(&dir_path, &source_desc);
                    this.check_nested_save_subdirs(&dir_path, &source_desc, 2);
                } else if is_real_install && Self::has_direct_save_file(&dir_path) {
                    this.add_guess(
                        &dir_path,
                        &format!("InstallDirWalk/SaveFiles/{relative_path}"),
                    );
                }
            }
            Walk::Continue
        });
        Ok(())
    }

    /// `_search_parent_directories`.
    fn search_parent_directories(&mut self) {
        let Some(install_dir) = self.context.install_dir().map(str::to_owned) else {
            return;
        };
        if !fsx::isdir(&install_dir) {
            return;
        }
        if self.is_in_user_shortcuts_folder(&install_dir) {
            return;
        }
        let boundary_dirs = self.get_profile_boundary_dirs();
        let mut current_dir = normpath(&install_dir);
        let game_folder = fsx::normcase_nt(&self.get_install_root());
        let mut levels_searched = 0;
        let generic_roots = [
            "program files",
            "program files (x86)",
            "steamapps",
            "common",
            "games",
            "steam library",
            "game library",
        ];
        while levels_searched < threshold::MAX_PARENT_DIR_LEVELS {
            if self.is_cancelled() {
                return;
            }
            let parent_dir = dirname(&current_dir);
            if parent_dir.is_empty() || parent_dir == current_dir {
                break;
            }
            if boundary_dirs.contains(&py::lower(&normpath(&parent_dir))) {
                break;
            }
            let parent_basename = py::lower(basename(&parent_dir));
            let inside_game_folder =
                fsx::normcase_nt(&parent_dir).starts_with(&format!("{game_folder}{SEP}"));
            if self
                .context
                .banned_folder_names_lower
                .contains(&parent_basename)
                && !inside_game_folder
            {
                break;
            }
            if generic_roots.contains(&parent_basename.as_str()) {
                break;
            }
            if let Some(entries) = fsx::listdir(&parent_dir) {
                for entry in entries {
                    if self.is_cancelled() {
                        return;
                    }
                    let entry_lower = py::lower(&entry);
                    let entry_path = join2(&parent_dir, &entry);
                    if !fsx::isdir(&entry_path) {
                        continue;
                    }
                    if py::lower(&normpath(&entry_path)) == py::lower(&current_dir) {
                        continue;
                    }
                    if self
                        .context
                        .banned_folder_names_lower
                        .contains(&entry_lower)
                    {
                        continue;
                    }
                    if self
                        .context
                        .common_save_subdirs_lower
                        .contains(&entry_lower)
                    {
                        let source_desc = format!("ParentDir/{}/{entry}", basename(&parent_dir));
                        self.add_guess(&entry_path, &source_desc);
                        self.check_nested_save_subdirs(&entry_path, &source_desc, 2);
                    } else if self.is_game_match(&entry) {
                        let source_desc =
                            format!("ParentDir/{}/GameMatch/{entry}", basename(&parent_dir));
                        self.add_guess(&entry_path, &source_desc);
                        self.check_nested_save_subdirs(&entry_path, &source_desc, 2);
                    }
                }
            }
            current_dir = parent_dir;
            levels_searched += 1;
        }
    }

    /// `_check_nested_save_subdirs`.
    fn check_nested_save_subdirs(
        &mut self,
        parent_path: &str,
        parent_source: &str,
        max_depth: i64,
    ) {
        let parent_depth = sep_depth(parent_path);
        fsx::walk(parent_path, join2, self, |this, root, dirs, _| {
            if this.is_cancelled() {
                return Walk::Stop;
            }
            let relative_depth = sep_depth(root) - parent_depth;
            if relative_depth >= max_depth {
                dirs.clear();
                return Walk::Continue;
            }
            dirs.retain(|d| {
                !this
                    .context
                    .banned_folder_names_lower
                    .contains(&py::lower(d))
            });
            for dir_name in dirs.iter() {
                if this
                    .context
                    .common_save_subdirs_lower
                    .contains(&py::lower(dir_name))
                {
                    let dir_path = join2(root, dir_name);
                    let relative_path = relpath(&dir_path, parent_path).unwrap_or_default();
                    this.add_guess(
                        &dir_path,
                        &format!("{parent_source}/Nested/{relative_path}"),
                    );
                }
            }
            Walk::Continue
        });
    }

    /// `_get_profile_boundary_dirs`.
    fn get_profile_boundary_dirs(&self) -> HashSet<String> {
        let mut boundaries = HashSet::new();
        let home = normpath(&expanduser("~", self.environ));
        boundaries.insert(py::lower(&home));
        let users_root = dirname(&home);
        if !users_root.is_empty() {
            boundaries.insert(py::lower(&normpath(&users_root)));
        }
        let appdata = self.environ.get_non_empty("APPDATA");
        let localappdata = self.environ.get_non_empty("LOCALAPPDATA");
        for value in [appdata, localappdata].into_iter().flatten() {
            boundaries.insert(py::lower(&normpath(value)));
            boundaries.insert(py::lower(&normpath(&join2(value, ".."))));
        }
        if let Some(local) = localappdata {
            boundaries.insert(py::lower(&normpath(&join(local, &["..", "LocalLow"]))));
        }
        boundaries
    }

    /// `_is_in_user_shortcuts_folder`.
    fn is_in_user_shortcuts_folder(&self, path: &str) -> bool {
        let path_lower = py::lower(&normpath(path));
        let user_profile = expanduser("~", self.environ);
        let folders = [
            join2(&user_profile, "Desktop"),
            join2(&user_profile, "Documents"),
            join2(&user_profile, "Downloads"),
            join(&user_profile, &["OneDrive", "Desktop"]),
            join(&user_profile, &["OneDrive", "Documents"]),
        ];
        folders.iter().any(|folder| {
            let folder_lower = py::lower(&normpath(folder));
            path_lower.starts_with(&format!("{folder_lower}{SEP}")) || path_lower == folder_lower
        })
    }

    /// `_is_steam_userdata_path`.
    fn is_steam_userdata_path(&self, path: &str) -> bool {
        let Some(userdata) = non_empty(self.context.steam_userdata_path.as_ref()) else {
            return false;
        };
        let path_lower = py::lower(&normpath(path));
        let userdata_lower = py::lower(&normpath(userdata));
        path_lower.starts_with(&format!("{userdata_lower}{SEP}")) || path_lower == userdata_lower
    }

    /// `_has_direct_save_file`.
    fn has_direct_save_file(path: &str) -> bool {
        let entries = match fsx::scandir(path) {
            Ok(entries) | Err(entries) => entries,
        };
        for entry in entries {
            if !entry.is_file {
                continue;
            }
            let lower = py::lower(&entry.name);
            let (stem, extension) = splitext(&lower);
            if contains(STRICT_SAVE_EXTENSIONS, extension) {
                return true;
            }
            if matches!(extension, ".bin" | ".dat")
                && (stem.contains("save") || stem.contains("slot"))
            {
                return true;
            }
        }
        false
    }

    /// `_finalize_results`.
    fn finalize_results(&mut self) -> Vec<Candidate> {
        let appid_text = self
            .context
            .appid
            .clone()
            .unwrap_or_else(|| "None".to_owned());
        let mut results: Vec<Candidate> = self
            .guesses_data
            .iter()
            .map(|c| Candidate {
                path: c.path.clone(),
                score: self.path_scorer.calculate(
                    &self.context,
                    &c.path,
                    &c.source,
                    c.contains_saves,
                ),
                has_saves: c.contains_saves,
            })
            .collect();

        for r in &mut results {
            if r.has_saves
                && self.is_steam_userdata_path(&r.path)
                && py::lower(basename(&r.path)) == "remote"
                && basename(&dirname(&r.path)) == appid_text
                && Self::has_direct_save_file(&r.path)
            {
                r.score += weight::STEAM_REMOTE_CONFIRMED_SAVE;
            }
        }

        for r in &mut results {
            if self.has_strong_save_structure(&r.path) {
                r.score += weight::STRONG_SAVE_STRUCTURE;
                r.has_saves = true;
            }
        }

        let sort = |results: &mut Vec<Candidate>| {
            results.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| py::lower(&a.path).cmp(&py::lower(&b.path)))
            });
        };
        sort(&mut results);

        if results.len() >= 2 {
            let top_candidates: Vec<usize> = results
                .iter()
                .take(3)
                .enumerate()
                .filter(|(_, r)| r.score > 0)
                .map(|(i, _)| i)
                .collect();
            if !top_candidates.is_empty() {
                let mut deep_scan_results: Vec<(usize, DeepCheck, String)> = Vec::new();
                for idx in top_candidates {
                    if self.is_cancelled() {
                        break;
                    }
                    let path = results[idx].path.clone();
                    let check = self.deep_check_save_content(&path, 3);
                    deep_scan_results.push((idx, check, path));
                }
                // The files of the settings count, as in 3.x, only while no
                // other folder has real saves.
                let real_saves = deep_scan_results
                    .iter()
                    .any(|(_, check, path)| check.saves > 0 && !self.is_steam_userdata_path(path));
                let deep_scan_results: Vec<(usize, bool, String)> = deep_scan_results
                    .into_iter()
                    .map(|(i, check, path)| {
                        let found = check.saves > 0 || (check.settings && !real_saves);
                        (i, found, path)
                    })
                    .collect();
                let has_saves: Vec<usize> = deep_scan_results
                    .iter()
                    .filter(|(_, found, path)| *found && !self.is_steam_userdata_path(path))
                    .map(|(i, _, _)| *i)
                    .collect();
                let no_saves = deep_scan_results
                    .iter()
                    .any(|(_, found, path)| !*found && !self.is_steam_userdata_path(path));
                if !has_saves.is_empty() && no_saves {
                    for idx in has_saves {
                        results[idx].score += weight::CONTAINS_SAVES_DEEP;
                        results[idx].has_saves = true;
                    }
                    sort(&mut results);
                }
            }
        }
        let all = results.len();
        let kept = filter_negative_results_when_enough_positive(results);
        if kept.len() < all {
            tracing::debug!(
                "Left out {} with a score below zero: there are enough good ones",
                ss_log::count(all - kept.len(), "folder")
            );
        }
        kept
    }
}

/// The folders of Windows where games save, those that exist, as
/// `(name, path)`: `_get_common_locations` of 3.x.
pub fn common_locations(environ: &Environ) -> Vec<(String, String)> {
    let user_profile = expanduser("~", environ);
    let appdata = environ.get("APPDATA").map(str::to_owned);
    let localappdata = environ.get("LOCALAPPDATA").map(str::to_owned);
    let public = environ.get("PUBLIC").unwrap_or("C:\\Users\\Public");
    let public_docs = join2(public, "Documents");
    let saved_games = join2(&user_profile, "Saved Games");
    let documents = join2(&user_profile, "Documents");
    let mut locations: Vec<(&str, Option<String>)> = vec![
        ("Saved Games", Some(saved_games)),
        ("Documents", Some(documents.clone())),
        ("My Games", Some(join2(&documents, "My Games"))),
        ("AppData/Roaming", appdata),
        ("AppData/Local", localappdata.clone()),
        (
            "AppData/LocalLow",
            localappdata
                .filter(|l| !l.is_empty())
                .map(|l| join(&l, &["..", "LocalLow"])),
        ),
        ("Public Documents", Some(public_docs)),
        (
            "User Profile/My Games",
            Some(join2(&user_profile, "My Games")),
        ),
    ];
    if let Some(programdata) = environ.get_non_empty("ProgramData") {
        locations.push(("ProgramData", Some(programdata.to_owned())));
    }
    let mut valid = Vec::new();
    for (name, path) in locations {
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            let norm_path = normpath(&path);
            if fsx::isdir(&norm_path) {
                valid.push((name.to_owned(), norm_path));
            }
        }
    }
    valid
}

/// `os.scandir(path)` entry `.path`: the folder as given, a separator and
/// the name (`CPython` adds the separator unless the folder ends with one).
fn scandir_entry_path(dir: &str, name: &str) -> String {
    if dir.ends_with(['\\', '/', ':']) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{SEP}{name}")
    }
}

/// `guess_save_path`: the save folder candidates of a game, best first, as
/// `(path, score, has_saves)`.
///
/// # Errors
/// [`Raised`] where 3.x raises out of `guess_save_path` (a file of the game
/// folder that cannot be read while looking for the executable).
pub fn guess_save_path(
    request: &Request,
    env: &DetectEnv,
    cancel: Option<&dyn Cancel>,
) -> Result<Vec<Candidate>, Raised> {
    let context = GameContext::new(request, &env.environ)?;
    let mut finder = SavePathFinder::new(context, env, cancel);
    finder.find_save_paths()
}

#[cfg(all(test, windows))]
#[path = "parity_windows.rs"]
mod parity;

#[cfg(test)]
mod tests {
    use super::*;

    fn ignored() -> HashSet<String> {
        SIMILARITY_IGNORE_WORDS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    #[test]
    fn version_tokens_and_aliases() {
        assert_eq!(title_version_tokens("DOOM II"), vec!["2"]);
        assert_eq!(
            title_version_tokens("I Walk Among Zombies"),
            Vec::<String>::new()
        );
        assert_eq!(title_version_tokens("GTA5 05"), vec!["5"]);
        assert!(title_versions_are_compatible(
            "Hollow Knight 1",
            "Hollow Knight"
        ));
        assert!(is_numbered_title_acronym_alias(
            "Lords of the Fallen",
            "LOTF2"
        ));
        assert!(!is_numbered_title_acronym_alias("DOOM", "DOOM2"));
    }

    #[test]
    fn folder_variants() {
        assert_eq!(
            folder_name_variants("East_Tower_Akio_en"),
            vec!["East_Tower_Akio"]
        );
        assert_eq!(folder_name_variants("MM3_Saves"), vec!["MM3"]);
        assert_eq!(
            folder_name_variants("The Club Game Save Data"),
            vec!["The Club"]
        );
        assert_eq!(
            folder_name_variants("com.hg.deadlydesert"),
            vec!["deadlydesert"]
        );
        assert_eq!(folder_name_variants("it-IT"), Vec::<String>::new());
    }

    #[test]
    fn title_extensions() {
        assert!(has_distinctive_title_extension(
            "hollow knight",
            "hollow knight silksong",
            &ignored()
        ));
        assert!(!has_distinctive_title_extension(
            "hollow knight",
            "hollow knight deluxe edition",
            &ignored()
        ));
        assert!(folder_adds_words_to_name(
            "CrashBandicoot",
            "Crash Bandicoot N. Sane Trilogy",
            &ignored()
        ));
    }

    #[test]
    fn brackets_and_marks() {
        assert_eq!(remove_bracketed("Leon (La cruzada) x", true), "Leon x");
        assert_eq!(remove_bracketed("a (b", true), "a (b");
        assert_eq!(replace_trademark_marks("Crash(TM) x(r)"), "Crash  x ");
        assert_eq!(
            remove_possessive("Hirotonfa's American"),
            "Hirotonfa American"
        );
        assert_eq!(clean_for_comparison("  The_Game: X™ "), "the game x");
    }

    #[test]
    fn acronym_plus_word() {
        assert!(matches_acronym_plus_word(
            "ACMirage",
            "Assassin's Creed Mirage"
        ));
        assert!(matches_acronym_plus_word(
            "REVillage",
            "Resident Evil Village"
        ));
        assert!(matches_acronym_plus_word("GTA5", "Grand Theft Auto 5"));
        assert!(!matches_acronym_plus_word("ACMirage", "Mirage"));
    }

    /// The folders found for "Professor Layton and the New World of Steam"
    /// with these files in its folder: name, score, saves inside.
    #[cfg(windows)]
    fn layton(files: &[&str]) -> Vec<(String, i64, bool)> {
        const GAME: &str = "Professor Layton and the New World of Steam";
        let home = tempfile::tempdir().expect("tempdir");
        let home = home.path();
        let game = home.join("AppData/LocalLow/LEVEL5 Inc_").join(GAME);
        for file in files {
            let file = game.join(file);
            std::fs::create_dir_all(file.parent().expect("parent")).expect("folder");
            std::fs::write(file, b"x").expect("file");
        }
        // Another game, so that one of the three best folders has no saves.
        let other = home.join("Documents/My Games/FINAL FANTASY PR/Steam");
        std::fs::create_dir_all(other).expect("folder");
        for folder in ["AppData/Local", "AppData/Roaming"] {
            std::fs::create_dir_all(home.join(folder)).expect("folder");
        }
        let text = |path: std::path::PathBuf| path.to_string_lossy().replace('/', "\\");
        let env = DetectEnv {
            environ: Environ::from_pairs([
                ("USERPROFILE", text(home.to_owned()).as_str()),
                ("APPDATA", text(home.join("AppData/Roaming")).as_str()),
                ("LOCALAPPDATA", text(home.join("AppData/Local")).as_str()),
                ("PUBLIC", text(home.join("Public")).as_str()),
            ]),
            steam_install_path: None,
        };
        let request = Request {
            game_name: GAME.to_owned(),
            ..Request::default()
        };
        guess_save_path(&request, &env, None)
            .expect("search")
            .into_iter()
            .map(|c| (basename(&c.path).to_owned(), c.score, c.has_saves))
            .collect()
    }

    #[cfg(windows)]
    fn row(name: &str, score: i64, has_saves: bool) -> (String, i64, bool) {
        (name.to_owned(), score, has_saves)
    }

    /// Point g of `detect-notes.md`, found by Matteo on 2026-12-28: the
    /// saves are in `Remote\Users\<id>`, and `Users` only has the settings.
    /// 3.x put `Users` first and saw no saves in the other two.
    #[cfg(windows)]
    #[test]
    fn differs_from_3x_saves_below_a_users_folder() {
        assert_eq!(
            layton(&[
                "Remote/Users/76561197960271872/Auto0.sav",
                "Remote/Users/76561197960271872/Slot0.sav",
                "Users/ffffffcce75affe7/UserSettings0.sav",
            ]),
            [
                row("Professor Layton and the New World of Steam", 2850, true),
                row("Remote", 2300, true),
                row("Users", 1500, false),
                row("Steam", 1400, false),
            ]
        );
    }

    /// Point g: a file of the settings still counts when it is all there is.
    #[cfg(windows)]
    #[test]
    fn settings_count_when_no_folder_has_real_saves() {
        assert_eq!(
            layton(&["Users/ffffffcce75affe7/UserSettings0.sav"]),
            [
                row("Professor Layton and the New World of Steam", 2850, true),
                row("Users", 2300, true),
                row("Steam", 1400, false),
            ]
        );
    }
}
