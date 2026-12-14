//! Name similarity scores identical to the `thefuzz` calls of 3.x.
//!
//! 3.x uses `thefuzz` 0.22, a thin wrapper around `rapidfuzz` (C++): the
//! wrapper runs `full_process` on the strings (for the token functions),
//! calls the rapidfuzz scorer and returns `int(round(score))`. This module
//! repeats each step:
//!
//! - `full_process(s, force_ascii=True)`: drop the characters U+0080..U+00FF,
//!   then rapidfuzz `default_process` (every character that is not kept
//!   becomes a space, the others go to lowercase, spaces trimmed). The
//!   character table comes from the 3.x Python (`py/tables.rs`);
//! - `ratio`: normalized Indel similarity (the longest common subsequence);
//! - `token_sort_ratio`, `token_set_ratio`: the rapidfuzz algorithms on the
//!   space-separated words;
//! - `int(round(x))`: Python rounds halves to the even number.
//!
//! Only the three functions the finders call are here (`ratio`,
//! `token_sort_ratio`, `token_set_ratio`).

use crate::py::tables::{FUZZ_KEEP, FUZZ_LOWER};

/// `thefuzz.fuzz.ratio(s1, s2)` (no preprocessing).
pub fn ratio(s1: &str, s2: &str) -> i64 {
    let a: Vec<char> = s1.chars().collect();
    let b: Vec<char> = s2.chars().collect();
    py_round(raw_ratio(&a, &b))
}

/// `thefuzz.fuzz.token_sort_ratio(s1, s2)` with its defaults
/// (`force_ascii=True`, `full_process=True`).
pub fn token_sort_ratio(s1: &str, s2: &str) -> i64 {
    let p1 = full_process(s1);
    let p2 = full_process(s2);
    py_round(raw_token_sort_ratio(&p1, &p2))
}

/// `thefuzz.fuzz.token_set_ratio(s1, s2)` with its defaults
/// (`force_ascii=True`, `full_process=True`).
pub fn token_set_ratio(s1: &str, s2: &str) -> i64 {
    let p1 = full_process(s1);
    let p2 = full_process(s2);
    py_round(raw_token_set_ratio(&p1, &p2))
}

/// `thefuzz.utils.full_process(s, force_ascii=True)`.
pub fn full_process(s: &str) -> Vec<char> {
    let mut out: Vec<char> = s
        .chars()
        .filter(|&c| !('\u{80}'..='\u{ff}').contains(&c))
        .map(|c| if keep(c) { fuzz_lower(c) } else { ' ' })
        .collect();
    // default_process trims whitespace; only spaces are left at this point.
    while out.last() == Some(&' ') {
        out.pop();
    }
    let start = out.iter().position(|&c| c != ' ').unwrap_or(out.len());
    out.drain(..start);
    out
}

fn keep(c: char) -> bool {
    let c = c as u32;
    FUZZ_KEEP
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                std::cmp::Ordering::Less
            } else if lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn fuzz_lower(c: char) -> char {
    FUZZ_LOWER
        .binary_search_by_key(&(c as u32), |&(k, _)| k)
        .ok()
        .and_then(|i| char::from_u32(FUZZ_LOWER[i].1))
        .unwrap_or(c)
}

/// Python `round(x)` to an integer: halves go to the even number.
fn py_round(x: f64) -> i64 {
    // The scores are between 0 and 100, the conversion is exact.
    #[allow(clippy::cast_possible_truncation)]
    let r = x.round_ties_even() as i64;
    r
}

/// Length of the longest common subsequence.
fn lcs(a: &[char], b: &[char]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut prev = vec![0usize; b.len() + 1];
    let mut cur = vec![0usize; b.len() + 1];
    for &ca in a {
        for (j, &cb) in b.iter().enumerate() {
            cur[j + 1] = if ca == cb {
                prev[j] + 1
            } else {
                cur[j].max(prev[j + 1])
            };
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Indel distance (insertions and deletions only).
fn indel_distance(a: &[char], b: &[char]) -> usize {
    a.len() + b.len() - 2 * lcs(a, b)
}

#[allow(clippy::cast_precision_loss)]
fn as_f64(n: usize) -> f64 {
    n as f64
}

/// rapidfuzz `fuzz.ratio`: `normalized_similarity * 100`, where the
/// normalized similarity is `1 - dist / lensum`.
pub fn raw_ratio(a: &[char], b: &[char]) -> f64 {
    let lensum = a.len() + b.len();
    let norm_dist = if lensum == 0 {
        0.0
    } else {
        as_f64(indel_distance(a, b)) / as_f64(lensum)
    };
    (1.0 - norm_dist) * 100.0
}

/// rapidfuzz `norm_distance<100>`: `100 - 100 * dist / lensum`.
fn norm_distance(dist: usize, lensum: usize) -> f64 {
    if lensum == 0 {
        100.0
    } else {
        100.0 - 100.0 * as_f64(dist) / as_f64(lensum)
    }
}

fn split_tokens(s: &[char]) -> Vec<Vec<char>> {
    s.split(|&c| c == ' ')
        .filter(|t| !t.is_empty())
        .map(<[char]>::to_vec)
        .collect()
}

fn join(tokens: &[Vec<char>]) -> Vec<char> {
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.extend_from_slice(t);
    }
    out
}

/// rapidfuzz `fuzz.token_sort_ratio` on already processed strings.
pub fn raw_token_sort_ratio(a: &[char], b: &[char]) -> f64 {
    let mut ta = split_tokens(a);
    let mut tb = split_tokens(b);
    ta.sort();
    tb.sort();
    raw_ratio(&join(&ta), &join(&tb))
}

/// rapidfuzz `fuzz.token_set_ratio` on already processed strings.
pub fn raw_token_set_ratio(a: &[char], b: &[char]) -> f64 {
    let mut ta = split_tokens(a);
    let mut tb = split_tokens(b);
    ta.sort();
    ta.dedup();
    tb.sort();
    tb.dedup();
    // In FuzzyWuzzy this returns 0; rapidfuzz keeps that.
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let intersect: Vec<Vec<char>> = ta.iter().filter(|t| tb.contains(t)).cloned().collect();
    let diff_ab: Vec<Vec<char>> = ta.iter().filter(|t| !tb.contains(t)).cloned().collect();
    let diff_ba: Vec<Vec<char>> = tb.iter().filter(|t| !ta.contains(t)).cloned().collect();

    // One sentence is part of the other one.
    if !intersect.is_empty() && (diff_ab.is_empty() || diff_ba.is_empty()) {
        return 100.0;
    }
    let diff_ab_joined = join(&diff_ab);
    let diff_ba_joined = join(&diff_ba);
    let ab_len = diff_ab_joined.len();
    let ba_len = diff_ba_joined.len();
    let sect_len = join(&intersect).len();
    let has_sect = usize::from(sect_len != 0);
    let sect_ab_len = sect_len + has_sect + ab_len;
    let sect_ba_len = sect_len + has_sect + ba_len;

    let dist = indel_distance(&diff_ab_joined, &diff_ba_joined);
    let result = norm_distance(dist, sect_ab_len + sect_ba_len);
    if sect_len == 0 {
        return result;
    }
    let sect_ab_ratio = norm_distance(has_sect + ab_len, sect_len + sect_ab_len);
    let sect_ba_ratio = norm_distance(has_sect + ba_len, sect_len + sect_ba_len);
    result.max(sect_ab_ratio).max(sect_ba_ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(ratio("this is a test", "this is a test!"), 97);
        assert_eq!(
            token_sort_ratio("fuzzy wuzzy was a bear", "wuzzy fuzzy was a bear"),
            100
        );
        assert_eq!(
            token_set_ratio("fuzzy was a bear", "fuzzy fuzzy was a bear"),
            100
        );
        assert_eq!(
            token_set_ratio(
                "fuzzy was a bear but not a dog",
                "fuzzy was a bear but not a cat"
            ),
            92
        );
        assert_eq!(token_set_ratio("", "x"), 0);
        assert_eq!(
            full_process("  A_b-C  é"),
            "a b c".chars().collect::<Vec<_>>()
        );
    }
}
