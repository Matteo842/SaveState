//! Dates on a memory card ("time of day"): second, minute, hour, day,
//! month, year, in Japan time (UTC+9) whatever the console's country, as
//! the PS2 clock keeps them.

/// Japan time is 9 hours ahead of UTC, all year.
const JST_OFFSET_SECONDS: i64 = 9 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tod {
    pub second: u8,
    pub minute: u8,
    pub hour: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
}

impl Tod {
    /// The date on a card for a moment given as seconds since 1970-01-01
    /// UTC (Unix time).
    pub fn from_unix_seconds(seconds: i64) -> Self {
        let local = seconds.saturating_add(JST_OFFSET_SECONDS);
        let days = local.div_euclid(86_400);
        let in_day = local.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let small = |value: i64| u8::try_from(value).unwrap_or(0);
        Self {
            second: small(in_day % 60),
            minute: small(in_day / 60 % 60),
            hour: small(in_day / 3600),
            day: small(day),
            month: small(month),
            year: u16::try_from(year).unwrap_or(if year < 0 { 0 } else { u16::MAX }),
        }
    }

    /// The 8 bytes on the card; the first one is unused and written as 0.
    pub(crate) fn to_bytes(self) -> [u8; 8] {
        let [low, high] = self.year.to_le_bytes();
        [
            0,
            self.second,
            self.minute,
            self.hour,
            self.day,
            self.month,
            low,
            high,
        ]
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Self {
        let byte = |at: usize| bytes.get(at).copied().unwrap_or(0);
        Self {
            second: byte(1),
            minute: byte(2),
            hour: byte(3),
            day: byte(4),
            month: byte(5),
            year: u16::from_le_bytes([byte(6), byte(7)]),
        }
    }
}

/// Year, month (1-12) and day (1-31) of a day counted from 1970-01-01, in
/// the proleptic Gregorian calendar (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_time_becomes_japan_time() {
        // 2024-05-01 12:34:56 UTC is 21:34:56 in Japan.
        let tod = Tod::from_unix_seconds(1_714_566_896);
        assert_eq!(
            tod,
            Tod {
                second: 56,
                minute: 34,
                hour: 21,
                day: 1,
                month: 5,
                year: 2024
            }
        );
        assert_eq!(tod.to_bytes(), [0, 56, 34, 21, 1, 5, 0xE8, 0x07]);
        assert_eq!(Tod::from_bytes(&tod.to_bytes()), tod);
    }

    #[test]
    fn the_day_changes_at_15_utc() {
        // 2023-12-31 15:00:00 UTC is midnight of the new year in Japan.
        let tod = Tod::from_unix_seconds(1_704_034_800);
        assert_eq!((tod.year, tod.month, tod.day, tod.hour), (2024, 1, 1, 0));
    }

    #[test]
    fn leap_days_and_times_before_1970() {
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }
}
