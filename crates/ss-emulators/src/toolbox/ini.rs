//! Plain INI files as Dolphin's `IniFile` writes and reads them
//! (`Source/Core/Common/IniFile.cpp`): `[Section]` lines, `Key = Value`
//! lines, `#` comments. Unlike Qt's `QSettings` ([`super::qt_ini`]) there is
//! no escaping: the value is the text after the first `=`, white space
//! trimmed and one pair of surrounding quotes removed. Section and key
//! names ignore case; a key written twice keeps the last value; a UTF-8 BOM
//! at the start is skipped. mGBA's `config.ini` (`src/util/configuration.c`:
//! `key=value` lines written with no escaping, read back with inih, `;` and
//! `#` comments) reads the same way; its keys before any section are in the
//! section `""`.

use std::path::Path;

/// A parsed INI file.
#[derive(Debug, Default, Clone)]
pub struct Ini {
    /// `(section, key, value)` in file order.
    entries: Vec<(String, String, String)>,
}

/// `StripWhitespace` of Dolphin: spaces, tabs and line breaks at the ends.
fn strip(text: &str) -> &str {
    text.trim_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
}

/// `StripQuotes` of Dolphin: one `"` at both ends.
fn strip_quotes(text: &str) -> &str {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

impl Ini {
    /// Reads `path`; `None` when it cannot be read.
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        super::notes::settings(path);
        Some(Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut entries = Vec::new();
        let mut section: Option<String> = None;
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.starts_with('[') {
                if let Some(end) = line.find(']') {
                    section = Some(line[1..end].to_owned());
                }
                continue;
            }
            // Comments and raw lines (`$`, `+`, `*`: Dolphin cheat codes)
            // are not settings. Keys before the first section belong to
            // the section `""` (mGBA's root keys; Dolphin never asks for it).
            let section = section.as_deref().unwrap_or("");
            if line.is_empty() || line.starts_with(['#', ';', '$', '+', '*']) {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                entries.push((
                    section.to_owned(),
                    strip(key).to_owned(),
                    strip_quotes(strip(value)).to_owned(),
                ));
            }
        }
        Self { entries }
    }

    /// The value of `key` in `section`, both compared without case.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find(|(s, k, _)| s.eq_ignore_ascii_case(section) && k.eq_ignore_ascii_case(key))
            .map(|(_, _, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_dolphin() {
        let ini = Ini::parse(
            "\u{feff}Orphan = 1\r\n[General]\r\nNANDRootPath = D:/Wii NAND \r\n\
             # NANDRootPath = commented\r\n[core]\r\nGCIFolderAPath = \"E:\\GC Saves\"\r\n\
             SlotA = 8\r\nSlotA = 1\r\n$Cheat = 0\r\n",
        );
        assert_eq!(ini.get("general", "nandrootpath"), Some("D:/Wii NAND"));
        assert_eq!(ini.get("Core", "GCIFolderAPath"), Some(r"E:\GC Saves"));
        assert_eq!(ini.get("Core", "SlotA"), Some("1"));
        assert_eq!(ini.get("Core", "$Cheat"), None);
        assert_eq!(ini.get("General", "Orphan"), None);
        assert_eq!(ini.get("", "Orphan"), Some("1"));
    }
}
