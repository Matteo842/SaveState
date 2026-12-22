//! Numbers as a person reads them, the same in every line of the log.

use std::fmt::Write as _;
use std::time::Duration;

/// `340 ms`, `3.2 s`, `2 min 5 s`, `1 h 3 min`.
pub fn took(time: Duration) -> String {
    let ms = time.as_millis();
    let seconds = time.as_secs();
    if ms < 1000 {
        format!("{ms} ms")
    } else if seconds < 60 {
        format!("{seconds}.{} s", time.subsec_millis() / 100)
    } else if seconds < 3600 {
        format!("{} min {} s", seconds / 60, seconds % 60)
    } else {
        format!("{} h {} min", seconds / 3600, seconds % 3600 / 60)
    }
}

/// `12 KB`, `3.4 MB`, `1.2 GB`: never a long row of bytes.
pub fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    const GB: u64 = MB * KB;
    let tenths = |unit: u64| {
        let all = u128::from(bytes) * 10 / u128::from(unit);
        format!("{}.{}", all / 10, all % 10)
    };
    if bytes == 0 {
        "0 KB".to_owned()
    } else if bytes < MB {
        format!("{} KB", bytes.div_ceil(KB))
    } else if bytes < GB {
        format!("{} MB", tenths(MB))
    } else {
        format!("{} GB", tenths(GB))
    }
}

/// `1 folder`, `3 folders`, `12,345 folders`: `one` is the word for one, an
/// `s` makes it many.
pub fn count(number: impl TryInto<u64>, one: &str) -> String {
    let number: u64 = number.try_into().unwrap_or(u64::MAX);
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + one.len() + 6);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    let _ = write!(out, " {one}");
    if number != 1 {
        out.push('s');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_sizes_and_counts_are_short() {
        for (ms, text) in [
            (0, "0 ms"),
            (340, "340 ms"),
            (3_260, "3.2 s"),
            (125_000, "2 min 5 s"),
            (3_780_000, "1 h 3 min"),
        ] {
            assert_eq!(took(Duration::from_millis(ms)), text);
        }
        for (bytes, text) in [
            (0, "0 KB"),
            (1, "1 KB"),
            (12 * 1024, "12 KB"),
            (3_565_159, "3.4 MB"),
            (1_300_000_000, "1.2 GB"),
            (u64::MAX, "17179869183.9 GB"),
        ] {
            assert_eq!(size(bytes), text);
        }
        assert_eq!(count(1_u32, "folder"), "1 folder");
        assert_eq!(count(0_usize, "folder"), "0 folders");
        assert_eq!(count(1_234_567_u64, "file"), "1,234,567 files");
    }
}
