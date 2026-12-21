//! Release tags and their order: the 3.x rules (`_parse_tag`,
//! `_compare_tags`, `_compare_at` in `managers/update_manager.py`), which
//! follow Matteo's version scheme, plus pre-releases.
//!
//! Matteo's scheme (from the 3.x code):
//! - `X.Y` base release, `X.Y<letter>` small hotfix on top of it (`b`, `c`, …),
//! - `X.Y.Z` bigger fix that comes after every `X.Y<letter>`,
//! - so `2.6 < 2.6b < 2.6c < 2.6.1 < 2.6.1b < 2.6.2 < 2.7`, and `2.6 == 2.6.0`.
//!
//! Difference from 3.x (a real bug): 3.x reads `4.0.0-beta.1` as
//! `4.0.0.1`, which sorts *after* `4.0.0`, so a beta user would never be
//! offered the stable 4.0.0. Here a `-<pre-release>` part sorts before the
//! same version without it, with the semver rules between pre-releases
//! (`alpha.0 < alpha.1 < beta < beta.2 < rc.1`). A `+build` part is
//! ignored, as semver says (3.x ignored it too, by accident).

use std::cmp::Ordering;

/// One dotted part of a tag: its number and the hotfix letters after it
/// (`6c` = `(6, "c")`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    number: u64,
    letters: String,
}

/// One dot-separated identifier of a pre-release (`beta.2` = `beta`, `2`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Number(u64),
    Text(String),
}

/// A parsed release tag. Compare with [`Version::compare`] (`2.6` and
/// `2.6.0` are the same version, so there is no `Eq`).
#[derive(Debug, Clone)]
pub struct Version {
    parts: Vec<Part>,
    /// `Some` for a pre-release (`-beta.1`); never empty.
    pre: Option<Vec<PreId>>,
}

impl Version {
    /// Reads a tag such as `v3.4`, `2.6c`, `3.4.1` or `4.0.0-beta.1`.
    /// `None` when it is not a version (3.x: "I don't know how to compare
    /// this").
    pub fn parse(tag: &str) -> Option<Self> {
        // 3.x: `tag.strip().lstrip("vV").strip()`.
        let text = tag.trim().trim_start_matches(['v', 'V']).trim();
        if text.is_empty() {
            return None;
        }
        // semver: build metadata after `+` takes no part in the order.
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(parse_pre(pre)?)),
            None => (text, None),
        };
        let parts = core
            .split('.')
            .map(parse_part)
            .collect::<Option<Vec<_>>>()?;
        if parts.is_empty() {
            return None;
        }
        Some(Self { parts, pre })
    }

    /// True for a pre-release (`4.0.0-beta.1`).
    pub fn is_pre_release(&self) -> bool {
        self.pre.is_some()
    }

    /// The order of two versions (3.x `_compare_tags`, plus pre-releases).
    pub fn compare(&self, other: &Self) -> Ordering {
        match compare_at(&self.parts, &other.parts, 0) {
            Ordering::Equal => compare_pre(self.pre.as_deref(), other.pre.as_deref()),
            different => different,
        }
    }
}

/// [`Version::compare`] of two tags; `None` when one is not a version.
pub fn compare_tags(a: &str, b: &str) -> Option<Ordering> {
    Some(Version::parse(a)?.compare(&Version::parse(b)?))
}

/// 3.x `re.match(r"(\d*)([A-Za-z]*)", component)`: leading digits, then
/// letters (lower-cased); whatever follows is ignored, as in 3.x. Empty
/// digits count as 0; nothing at all is not a version.
fn parse_part(component: &str) -> Option<Part> {
    let digits_end = component
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(component.len());
    let (digits, rest) = component.split_at(digits_end);
    let letters_end = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let letters = &rest[..letters_end];
    if digits.is_empty() && letters.is_empty() {
        return None;
    }
    let number = if digits.is_empty() {
        0
    } else {
        // Python has no overflow; a number this large is not a version.
        digits.parse().ok()?
    };
    Some(Part {
        number,
        letters: letters.to_ascii_lowercase(),
    })
}

/// The identifiers after `-`; an empty one (`4.0-`, `4.0-beta..1`) is not
/// a version.
fn parse_pre(pre: &str) -> Option<Vec<PreId>> {
    pre.split('.')
        .map(|id| {
            if id.is_empty() {
                None
            } else if id.bytes().all(|b| b.is_ascii_digit()) {
                id.parse().ok().map(PreId::Number)
            } else {
                Some(PreId::Text(id.to_ascii_lowercase()))
            }
        })
        .collect()
}

/// 3.x `_all_default`: every part from `start` on is `(0, "")`.
fn all_default(parts: &[Part], start: usize) -> bool {
    parts
        .iter()
        .skip(start)
        .all(|part| part.number == 0 && part.letters.is_empty())
}

/// 3.x `_compare_at`, the same steps.
fn compare_at(a: &[Part], b: &[Part], start: usize) -> Ordering {
    let mut i = start;
    loop {
        match (a.get(i), b.get(i)) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => {
                return if all_default(b, i) {
                    Ordering::Equal
                } else {
                    Ordering::Less
                };
            }
            (Some(_), None) => {
                return if all_default(a, i) {
                    Ordering::Equal
                } else {
                    Ordering::Greater
                };
            }
            (Some(pa), Some(pb)) => {
                if pa.number != pb.number {
                    return pa.number.cmp(&pb.number);
                }
                if pa.letters == pb.letters {
                    i += 1;
                    continue;
                }
                // Same number, different letters. A deeper part beats a
                // letter hotfix (".1 beats c"); otherwise the letter wins
                // ("c beats nothing").
                if pa.letters.is_empty() {
                    return if i + 1 < a.len() && !all_default(a, i + 1) {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    };
                }
                if pb.letters.is_empty() {
                    return if i + 1 < b.len() && !all_default(b, i + 1) {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                return pa.letters.cmp(&pb.letters);
            }
        }
    }
}

/// semver §11: a pre-release sorts before the release; between two,
/// identifier by identifier (numbers by value and before words, words
/// alphabetically), and fewer identifiers first when all match.
fn compare_pre(a: Option<&[PreId]>, b: Option<&[PreId]>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            for (x, y) in a.iter().zip(b) {
                let order = match (x, y) {
                    (PreId::Number(x), PreId::Number(y)) => x.cmp(y),
                    (PreId::Number(_), PreId::Text(_)) => Ordering::Less,
                    (PreId::Text(_), PreId::Number(_)) => Ordering::Greater,
                    (PreId::Text(x), PreId::Text(y)) => x.cmp(y),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
            a.len().cmp(&b.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmp(a: &str, b: &str) -> Option<i8> {
        compare_tags(a, b).map(|order| match order {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        })
    }

    #[test]
    fn the_3x_docstring_order() {
        let order = ["2.6", "2.6b", "2.6c", "2.6.1", "2.6.1b", "2.6.2", "2.7"];
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                let expected = i.cmp(&j) as i8;
                assert_eq!(cmp(a, b), Some(expected), "{a} vs {b}");
            }
        }
    }

    #[test]
    fn the_3x_parse_examples() {
        // `_parse_tag` docstring: v2.6, v2.6.0, v2.6c, v2.6.b, v2.7.
        assert_eq!(cmp("v2.6", "v2.6.0"), Some(0));
        assert_eq!(cmp("v2.6c", "v2.6"), Some(1));
        assert_eq!(cmp("v2.6.b", "v2.6"), Some(1));
        assert_eq!(cmp("v2.6.b", "v2.6.1"), Some(-1));
        assert_eq!(cmp("v2.7", "v2.6.b"), Some(1));
    }

    #[test]
    fn prefix_case_and_spaces_as_in_3x() {
        assert_eq!(cmp(" V3.4 ", "3.4"), Some(0));
        assert_eq!(cmp("vv3.4", "3.4"), Some(0));
        assert_eq!(cmp("3.4C", "3.4c"), Some(0));
        assert_eq!(cmp("v3.4", "v3.4.1"), Some(-1));
        assert_eq!(cmp("v3.10", "v3.9"), Some(1));
        assert_eq!(cmp("4.0", "3.99z"), Some(1));
    }

    #[test]
    fn unreadable_tags_compare_to_nothing() {
        for bad in ["", "v", "  ", "3..4", ".3", "3.", "-beta"] {
            assert_eq!(cmp(bad, "3.4"), None, "{bad:?}");
            assert_eq!(cmp("3.4", bad), None, "{bad:?}");
        }
        // 3.x `re.match` reads only the start of a part: the rest is ignored.
        assert_eq!(cmp("3.4 (hotfix)", "3.4"), Some(0));
        assert_eq!(cmp("latest", "3.4"), Some(-1));
    }

    #[test]
    fn differs_from_3x_pre_release_sorts_before_the_release() {
        // 3.x: "4.0.0-beta.1" -> [4, 0, 0, 1] > 4.0.0, so a beta never saw
        // the stable 4.0.0 as newer.
        assert_eq!(cmp("4.0.0-beta.1", "4.0.0"), Some(-1));
        assert_eq!(cmp("v4.0.0", "4.0.0-rc.1"), Some(1));
        assert_eq!(cmp("4.0-beta.1", "4.0.0"), Some(-1));
        assert_eq!(cmp("4.0.0-alpha.0", "3.4.1"), Some(1));
        assert_eq!(cmp("4.0.0-alpha.0", "4.0.1"), Some(-1));
        let order = [
            "4.0.0-alpha",
            "4.0.0-alpha.0",
            "4.0.0-alpha.1",
            "4.0.0-alpha.beta",
            "4.0.0-beta",
            "4.0.0-beta.2",
            "4.0.0-beta.11",
            "4.0.0-rc.1",
            "4.0.0",
        ];
        for pair in order.windows(2) {
            assert_eq!(cmp(pair[0], pair[1]), Some(-1), "{pair:?}");
        }
        assert!(Version::parse("4.0.0-beta.1").is_some_and(|v| v.is_pre_release()));
        assert!(Version::parse("4.0.0").is_some_and(|v| !v.is_pre_release()));
    }

    #[test]
    fn differs_from_3x_empty_pre_release_is_not_a_version() {
        // 3.x read "4.0-" as 4.0 (the "-" was dropped with the rest of the part).
        assert_eq!(cmp("4.0-", "4.0"), None);
        assert_eq!(cmp("4.0-beta..1", "4.0"), None);
    }

    #[test]
    fn build_metadata_is_ignored() {
        assert_eq!(cmp("4.0.0+win64", "4.0.0"), Some(0));
        assert_eq!(cmp("4.0.0-beta.1+abc", "4.0.0-beta.1"), Some(0));
    }

    #[test]
    fn differs_from_3x_only_ascii_digits_and_no_huge_numbers() {
        // Python's `\d` and `int()` accept other scripts' digits ("٣" = 3)
        // and numbers of any size. No SaveState tag uses either.
        assert_eq!(cmp("\u{663}.4", "3.4"), None);
        assert_eq!(cmp("99999999999999999999999.1", "1.0"), None);
    }
}
