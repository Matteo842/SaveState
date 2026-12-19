//! TOML settings files, read only as far as emulators need: one string
//! value of one table. What the writers produce: toml11 (shadPS4
//! `config.toml`, `[GUI] saveDataPath = "C:\\Games"`) and toml++ (xemu
//! `xemu.toml`, `[sys.files] hdd_path = 'C:\xemu\xbox_hdd.qcow2'`): a
//! `[table]` header line, then `key = value` lines; basic strings
//! (`"..."`, with escapes) and literal strings (`'...'`).

/// The string `key` of table `table` (`GUI`, `sys.files`) in a TOML file.
/// `None` when the table or the key is missing or the value is not a
/// one-line string.
pub fn string(text: &str, table: &str, key: &str) -> Option<String> {
    let mut in_table = false;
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

/// A TOML basic (`"..."`, with escapes) or literal (`'...'`) string.
fn value_text(value: &str) -> Option<String> {
    if let Some(rest) = value.strip_prefix('\'') {
        return rest.split_once('\'').map(|(text, _)| text.to_owned());
    }
    let mut chars = value.strip_prefix('"')?.chars();
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'e' => out.push('\u{1b}'),
                'u' => out.push(hex_char(&mut chars, 4)?),
                'U' => out.push(hex_char(&mut chars, 8)?),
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
}
