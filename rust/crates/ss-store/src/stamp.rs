//! Local date and time in the forms used by file names and `saved_at`.

use std::fs;
use std::io;
use std::path::Path;

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

/// `20261212_170550`: the 3.x `%Y%m%d_%H%M%S` of backup, snapshot and copy names.
pub fn file_stamp(time: &ZonedDateTime) -> String {
    time.strftime("%Y%m%d_%H%M%S").to_string()
}

/// `2026-12-12T17:05:50+01:00` for `saved_at`. 3.x writes the local time
/// without the offset; nothing reads the field back.
pub fn iso_stamp(time: &ZonedDateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// Last change of a file in the local time of this computer (3.x
/// `datetime.fromtimestamp(os.path.getmtime(path))`).
pub fn modified_local(path: &Path) -> io::Result<ZonedDateTime> {
    let modified = fs::metadata(path)?.modified()?;
    let timestamp = jiff::Timestamp::try_from(modified).map_err(io::Error::other)?;
    Ok(timestamp.to_zoned_datetime(TimeZone::system()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_have_the_3x_shape() {
        let time: ZonedDateTime = "2026-12-12T07:05:09+01:00[+01:00]".parse().expect("time");
        assert_eq!(file_stamp(&time), "20261212_070509");
        assert_eq!(iso_stamp(&time), "2026-12-12T07:05:09+01:00");
    }
}
