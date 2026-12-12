//! Turning engine values into lines for the terminal.

use jiff::civil::DateTime;
use ss_engine::{ProfileError, Skipped};

/// `512 B`, `1.5 KB`, `3.2 MB`, `1.1 GB` (1 KB = 1024 bytes, as 3.x shows).
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut unit = 1024u64;
    let mut name = UNITS[0];
    for next in &UNITS[1..] {
        if bytes < unit.saturating_mul(1024) {
            break;
        }
        unit = unit.saturating_mul(1024);
        name = next;
    }
    let tenths = u128::from(bytes) * 10 / u128::from(unit);
    format!("{}.{} {name}", tenths / 10, tenths % 10)
}

pub fn time(time: DateTime) -> String {
    time.strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// The reason, then one indented line per path or file it is about.
pub fn problem(problem: &ProfileError) -> Vec<String> {
    let mut lines = vec![problem.to_string()];
    match problem {
        ProfileError::PathsMissing(paths) => {
            lines.extend(paths.iter().map(|path| format!("    {}", path.display())));
        }
        ProfileError::Unreadable(files) => lines.extend(
            files
                .iter()
                .map(|file| format!("    {}: {}", file.path.display(), file.error)),
        ),
        _ => {}
    }
    lines
}

/// `Name: reason` plus the detail lines, for a profile left out.
pub fn skipped(skipped: &Skipped) -> Vec<String> {
    let name = skipped
        .profile_name
        .clone()
        .unwrap_or_else(|| format!("profile {}", skipped.profile_id));
    let mut lines = problem(&skipped.problem);
    lines[0] = format!("{name}: {}", lines[0]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short_and_exact_to_one_decimal() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024 - 1), "4.9 MB");
        assert_eq!(size(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(size(u64::MAX), "16777215.9 TB");
    }
}
