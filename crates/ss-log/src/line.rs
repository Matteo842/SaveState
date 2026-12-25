//! One line of the log, and how it is written.

use jiff::ZonedDateTime;
use serde::Serialize;

/// Only what SaveState uses: 3.x has no line below `DEBUG`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

impl Level {
    /// The word in the file, as 3.x writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

impl From<&tracing::Level> for Level {
    fn from(level: &tracing::Level) -> Self {
        match *level {
            tracing::Level::ERROR => Self::Error,
            tracing::Level::WARN => Self::Warning,
            tracing::Level::INFO => Self::Info,
            _ => Self::Debug,
        }
    }
}

/// A longer message is cut: one broken file must not fill the log.
const LONGEST: usize = 4000;

/// A line, already without secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// Grows by one for each line of this program.
    pub number: u64,
    /// `2026-12-12 23:24:05,718`, local time.
    pub time: String,
    pub level: Level,
    pub text: String,
}

impl Line {
    /// `text` is cleaned and cut here, so no `Line` holds a raw text.
    pub(crate) fn new(number: u64, level: Level, text: &str) -> Self {
        // First the secrets, then the cut: half a password has no shape.
        let mut text = crate::redact::clean(text.trim_end());
        if text.len() > LONGEST {
            let end = (0..=LONGEST)
                .rev()
                .find(|at| text.is_char_boundary(*at))
                .unwrap_or(0);
            text.truncate(end);
            text.push_str(" [...]");
        }
        // A text from outside must not look like a line of its own, nor
        // move the cursor of a terminal that prints the file.
        if text.contains(|c: char| c.is_control()) {
            text = text
                .replace("\r\n", "\n")
                .chars()
                .map(|c| if c != '\n' && c.is_control() { ' ' } else { c })
                .collect::<String>()
                .replace('\n', "\n    ");
        }
        Self {
            number,
            time: now(),
            level,
            text,
        }
    }

    /// As written in the file; `who` is the program (`window 4242`).
    pub(crate) fn in_file(&self, who: &str) -> String {
        format!(
            "{} - {} - [{who}] {}\n",
            self.time,
            self.level.name(),
            self.text
        )
    }
}

fn now() -> String {
    let now = ZonedDateTime::now();
    format!(
        "{},{:03}",
        now.strftime("%Y-%m-%d %H:%M:%S"),
        now.millisecond()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_looks_like_3x_with_the_program_in_the_file() {
        let line = Line::new(1, Level::Warning, "No space left\n");
        let written = line.in_file("window 42");
        let (time, rest) = written.split_once(" - ").expect("time");
        assert_eq!(rest, "WARNING - [window 42] No space left\n");
        assert_eq!(time.len(), "2026-12-12 23:24:05,718".len());
        assert_eq!(&time[19..20], ",");
    }

    #[test]
    fn a_text_from_outside_cannot_add_a_line_of_its_own() {
        let line = Line::new(
            1,
            Level::Info,
            "a\r\n2026-12-12 23:24:05,718 - ERROR - fake\x1b[31m",
        );
        let written = line.in_file("cli 1");
        assert!(
            written
                .lines()
                .nth(1)
                .is_some_and(|l| l.starts_with("    "))
        );
        assert!(!written.contains('\x1b'));
    }

    #[test]
    fn a_long_text_is_cut_after_its_secrets_are_hidden() {
        let filler = "è".repeat(LONGEST / 2 - 5);
        let line = Line::new(
            1,
            Level::Info,
            &format!("{filler} password=hunter2Secret{}", "x".repeat(9000)),
        );
        assert!(line.text.len() < LONGEST + 20);
        assert!(!line.text.contains("hunt"));
    }
}
