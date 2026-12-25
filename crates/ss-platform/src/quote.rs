//! Quoting rules of the formats SaveState writes for other programs: the
//! Windows command line, batch files, PowerShell, POSIX `sh` and the
//! `Exec=` line of a freedesktop `.desktop` file.
//!
//! The rule everywhere: a plain profile name (letters, digits, spaces and
//! the usual punctuation) comes out exactly as 3.x wrote it, so old and new
//! shortcuts and scripts are the same text. Only the characters that 3.x
//! passed through unescaped (and that then broke the command) are escaped.

/// One argument of a Windows command line, always in double quotes, with
/// the rules of `CommandLineToArgvW` and of the Rust/MSVC argument parser:
/// a `"` inside becomes `\"`, and backslashes before a quote are doubled.
/// `Celeste` becomes `"Celeste"`, as 3.x wrote it.
pub fn windows_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(other);
                backslashes = 0;
            }
        }
    }
    // Backslashes before the closing quote would escape it.
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Text for a `.bat` file line: `%` is expanded by `cmd.exe` even inside
/// quotes, so it is doubled (`100% Juice` stays `100% Juice` for the
/// program started).
pub fn batch_text(text: &str) -> String {
    text.replace('%', "%%")
}

/// True when every character is ASCII: `cmd.exe` reads a batch file in the
/// console code page, so other characters need `chcp 65001` first.
pub fn is_ascii(text: &str) -> bool {
    text.is_ascii()
}

/// The inside of a PowerShell single-quoted string: a single quote is
/// doubled. PowerShell also takes the typographic single quotes
/// (U+2018-U+201B) as quote marks, so they are doubled too.
pub fn powershell_single(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out
}

/// The inside of a PowerShell double-quoted string: the backtick, `$` and
/// the double quotes (also the typographic ones PowerShell accepts) get a
/// backtick before them, so nothing is expanded.
pub fn powershell_double(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '`' | '$' | '"' | '\u{201C}' | '\u{201D}' | '\u{201E}') {
            out.push('`');
        }
        out.push(c);
    }
    out
}

/// The inside of a POSIX `sh` double-quoted string: `\`, `$`, `` ` `` and
/// `"` get a backslash before them.
pub fn sh_double(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '$' | '`' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Characters that make an `Exec=` argument need quotes (freedesktop
/// "Desktop Entry Specification", section "The Exec key").
const EXEC_RESERVED: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];

/// One argument of an `Exec=` line, before the string escaping of the file
/// ([`desktop_value`]): `%` becomes `%%` (else it is a field code such as
/// `%f`); an argument with a reserved character goes in double quotes,
/// with `"`, `` ` ``, `$` and `\` escaped by a backslash. With `always`
/// the quotes are added even when not needed (3.x always quoted the
/// profile name).
pub fn desktop_exec_arg(arg: &str, always: bool) -> String {
    let arg = arg.replace('%', "%%");
    if !always && !arg.is_empty() && !arg.contains(EXEC_RESERVED) {
        return arg;
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A value of a `.desktop` file key (type `string`/`localestring`): the
/// backslash and the control characters a line cannot hold are escaped
/// (`\\`, `\n`, `\t`, `\r`). For `Exec=` this comes after
/// [`desktop_exec_arg`], as the specification says, so a backslash inside
/// a quoted argument is written as four.
pub fn desktop_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

/// Undoes [`desktop_value`] (reading a `.desktop` file back).
pub fn desktop_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_args_round_trip_through_the_msvc_rules() {
        assert_eq!(windows_arg("Celeste"), "\"Celeste\"");
        assert_eq!(windows_arg("Hollow Knight"), "\"Hollow Knight\"");
        assert_eq!(windows_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(windows_arg(r"C:\Games\"), r#""C:\Games\\""#);
        assert_eq!(windows_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(windows_arg(r"a\b"), r#""a\b""#);
        assert_eq!(windows_arg(""), "\"\"");
    }

    #[test]
    fn batch_doubles_percent() {
        assert_eq!(batch_text("100% Orange Juice"), "100%% Orange Juice");
        assert_eq!(batch_text("%PATH%"), "%%PATH%%");
        assert_eq!(batch_text("Celeste"), "Celeste");
    }

    #[test]
    fn powershell_quotes() {
        assert_eq!(powershell_single("Assassin's Creed"), "Assassin''s Creed");
        assert_eq!(powershell_single("Don\u{2019}t"), "Don\u{2019}\u{2019}t");
        assert_eq!(powershell_double(r"C:\$Games\a`b"), r"C:\`$Games\a``b");
        assert_eq!(powershell_double("plain"), "plain");
    }

    #[test]
    fn sh_escapes() {
        assert_eq!(
            sh_double("Price $5 `x` \"q\" \\"),
            "Price \\$5 \\`x\\` \\\"q\\\" \\\\"
        );
        assert_eq!(sh_double("Celeste"), "Celeste");
    }

    #[test]
    fn desktop_exec_rules() {
        assert_eq!(desktop_exec_arg("/opt/SaveState", false), "/opt/SaveState");
        assert_eq!(
            desktop_exec_arg("/home/me/My Apps/SaveState", false),
            "\"/home/me/My Apps/SaveState\""
        );
        assert_eq!(desktop_exec_arg("Celeste", true), "\"Celeste\"");
        assert_eq!(desktop_exec_arg("100%", false), "100%%");
        assert_eq!(desktop_exec_arg("a$b", false), "\"a\\$b\"");
        assert_eq!(desktop_exec_arg("", false), "\"\"");
        // The file level then doubles the backslash again: four in the file.
        assert_eq!(
            desktop_value(&desktop_exec_arg("a\\b", false)),
            "\"a\\\\\\\\b\""
        );
    }

    #[test]
    fn desktop_values_escape_and_unescape() {
        let text = "line\none\\two\tend";
        assert_eq!(desktop_value(text), "line\\none\\\\two\\tend");
        assert_eq!(desktop_unescape(&desktop_value(text)), text);
        assert_eq!(desktop_unescape("\\sx"), " x");
    }
}
