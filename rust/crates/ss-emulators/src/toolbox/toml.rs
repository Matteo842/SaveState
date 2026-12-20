//! TOML settings files, read only as far as emulators need: one string
//! value, or one array of strings, of one table. What the writers
//! produce: toml11 (shadPS4 `config.toml`, `[GUI] saveDataPath =
//! "C:\\Games"`; melonDS `melonDS.toml`, whose long arrays have one value
//! per line) and toml++ (xemu `xemu.toml`, `[sys.files] hdd_path =
//! 'C:\xemu\xbox_hdd.qcow2'`): a `[table]` header line, then `key = value`
//! lines; basic strings (`"..."`, with escapes) and literal strings
//! (`'...'`). The table `""` is the root table: the keys before the first
//! header.

/// The string `key` of table `table` (`GUI`, `sys.files`, `""` for the
/// root table) in a TOML file. `None` when the table or the key is
/// missing or the value is not a one-line string.
pub fn string(text: &str, table: &str, key: &str) -> Option<String> {
    let mut in_table = table.is_empty();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_table = line.trim_start_matches('[').trim_end_matches(']').trim() == table;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim().trim_matches('"') != key {
            continue;
        }
        return value_text(value.trim());
    }
    None
}

/// The array of strings `key` of table `table` (`""` for the root table)
/// in a TOML file; the array may go on over several lines (toml11 writes
/// long arrays one value per line), `#` comments between the values are
/// skipped. `None` when the table or the key is missing or the value is
/// not an array of one-line strings.
pub fn string_array(text: &str, table: &str, key: &str) -> Option<Vec<String>> {
    let mut in_table = table.is_empty();
    let lines: Vec<&str> = text.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            in_table = line.trim_start_matches('[').trim_end_matches(']').trim() == table;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim().trim_matches('"') != key {
            continue;
        }
        let mut rest = value.trim().strip_prefix('[')?.to_owned();
        for next in &lines[index + 1..] {
            rest.push('\n');
            rest.push_str(next);
        }
        return array_items(&rest);
    }
    None
}

/// The strings of an array, from the text after its `[`.
fn array_items(text: &str) -> Option<Vec<String>> {
    let mut chars = text.chars();
    let mut items = Vec::new();
    loop {
        match chars.next()? {
            ']' => return Some(items),
            c if c.is_whitespace() || c == ',' => {}
            '#' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            quote @ ('"' | '\'') => items.push(read_string(quote, &mut chars)?),
            _ => return None,
        }
    }
}

/// A TOML basic (`"..."`, with escapes) or literal (`'...'`) string.
fn value_text(value: &str) -> Option<String> {
    let mut chars = value.chars();
    match chars.next()? {
        quote @ ('"' | '\'') => read_string(quote, &mut chars),
        _ => None,
    }
}

/// The rest of a string whose opening `quote` was just read; `chars` is
/// left after the closing quote. `None` when it does not end on the line.
fn read_string(quote: char, chars: &mut std::str::Chars<'_>) -> Option<String> {
    let mut out = String::new();
    if quote == '\'' {
        loop {
            match chars.next()? {
                '\'' => return Some(out),
                '\n' => return None,
                c => out.push(c),
            }
        }
    }
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\n' => return None,
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'e' => out.push('\u{1b}'),
                'u' => out.push(hex_char(chars, 4)?),
                'U' => out.push(hex_char(chars, 8)?),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

fn hex_char(chars: &mut std::str::Chars<'_>, digits: usize) -> Option<char> {
    let hex: String = chars.by_ref().take(digits).collect();
    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_toml11_and_tomlplusplus_write() {
        let shadps4 = "[General]\nx = 1\n\n[GUI]\nsaveDataPath = \"C:\\\\Games\\\\PS4\"\n";
        assert_eq!(
            string(shadps4, "GUI", "saveDataPath").as_deref(),
            Some(r"C:\Games\PS4")
        );
        let xemu = "[sys]\nmem_limit = '64'\n\n[sys.files]\n\
                    bootrom_path = 'C:\\xemu\\mcpx.bin'\nhdd_path = 'C:\\xemu\\xbox_hdd.qcow2'\n";
        assert_eq!(
            string(xemu, "sys.files", "hdd_path").as_deref(),
            Some(r"C:\xemu\xbox_hdd.qcow2")
        );
        assert_eq!(string(xemu, "sys", "hdd_path"), None);
        assert_eq!(string("[a]\nk = 3\n", "a", "k"), None);
        assert_eq!(
            string("[a]\nk = \"\\u00e8\"\n", "a", "k").as_deref(),
            Some("è")
        );
    }

    #[test]
    fn root_keys_and_arrays_as_toml11_writes_them() {
        // melonDS `melonDS.toml`: root keys first, then the tables; a long
        // array one value per line, a short one on one line.
        let melonds = "LastROMFolder = \"D:/DS\"\nRecentROM = [\n    \"D:/DS/a.nds\",\n    \
                       'D:\\DS\\b.zip|b.nds', # comment\n]\nShort = [\"x\", \"y\"]\n\
                       Empty = []\nNumbers = [1, 2]\n\n[Instance0]\nSaveFilePath = \"E:\\\\Saves\"\n\
                       RecentROM = [\"other\"]\n";
        assert_eq!(
            string(melonds, "", "LastROMFolder").as_deref(),
            Some("D:/DS")
        );
        assert_eq!(
            string(melonds, "Instance0", "SaveFilePath").as_deref(),
            Some(r"E:\Saves")
        );
        assert_eq!(string(melonds, "", "SaveFilePath"), None);
        assert_eq!(
            string_array(melonds, "", "RecentROM"),
            Some(vec![
                "D:/DS/a.nds".to_owned(),
                r"D:\DS\b.zip|b.nds".to_owned()
            ])
        );
        assert_eq!(
            string_array(melonds, "", "Short"),
            Some(vec!["x".to_owned(), "y".to_owned()])
        );
        assert_eq!(string_array(melonds, "", "Empty"), Some(Vec::new()));
        assert_eq!(string_array(melonds, "", "Numbers"), None);
        assert_eq!(string_array(melonds, "", "LastROMFolder"), None);
        assert_eq!(
            string_array(melonds, "Instance0", "RecentROM"),
            Some(vec!["other".to_owned()])
        );
        // Not closed: not an array.
        assert_eq!(string_array("A = [\"x\",\n", "", "A"), None);
    }
}
