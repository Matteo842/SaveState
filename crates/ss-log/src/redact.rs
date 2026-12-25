//! The secrets filter. Every line goes through [`clean`] before it reaches
//! the memory, the file or the panel: there is no way to log around it.
//!
//! Two nets:
//!
//! 1. The exact secrets this program holds right now (a cloud password, a
//!    Google token): the code that reads one calls [`remember`], and the
//!    text is hidden wherever it turns up, also percent-encoded in a URL.
//! 2. Shapes: values next to a name such as `password` or `access_token`
//!    (JSON, `Debug` output, `key=value`, URL queries), `Authorization`
//!    headers, options of a program (`-password x`, `--token x`, Steam's
//!    `-login user password`: a shortcut dropped on the window may hold
//!    one), user and password inside a URL, tokens recognizable on their own
//!    (Google, GitHub, JWT) and e-mail addresses.
//!
//! When in doubt a value is hidden: a log that says too little is better
//! than one the user posts on a forum with a password in it.

use std::sync::{LazyLock, PoisonError, RwLock};

use regex::{Captures, Regex};

/// What replaces a secret.
pub const HIDDEN: &str = "***";

/// A shorter text is not hidden wherever it appears: a one-letter password
/// would turn the log into stars and tell its letter by that.
const SHORTEST: usize = 4;
/// More secrets than any session has (a few passwords, a new Google token
/// every hour): the oldest go first.
const MOST: usize = 64;

static KNOWN: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Hides this exact text from now on.
pub fn remember(secret: &str) {
    if secret.chars().count() < SHORTEST {
        return;
    }
    let encoded = percent_encoded(secret);
    let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
    for text in [secret.to_owned(), encoded] {
        if !known.contains(&text) {
            known.push(text);
        }
    }
    let extra = known.len().saturating_sub(MOST);
    known.drain(..extra);
}

fn percent_encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Names whose value is a secret. Found anywhere inside a name, so also
/// `webdav_password`, `client_secret`, `clientSecret`, `x-api-key`.
const NAMES: &str = r"(?:passw(?:or)?d|passwd|passphrase|pwd|secret|token|api[_-]?key|private[_-]?key|credential|authorization|cookie|code[_-]?verifier|code[_-]?challenge|auth[_-]?code|signature)";

struct Shapes {
    /// `scheme://user:password@host`, `scheme://token@host`.
    url_login: Regex,
    /// `?code=…&state=…`: names too common to look for outside a query.
    query: Regex,
    /// `Bearer x`, `Basic x`.
    scheme: Regex,
    /// `Digest username="…", response="…"` up to the end of the line.
    digest: Regex,
    /// `password: "…"`, `"password": "…"`, `password=Some("…")`.
    quoted: Regex,
    /// `password=…`, `password: …` without quotes.
    bare: Regex,
    /// `-password x`, `--ticket "x y"`, `+token x`: options of a program,
    /// with a space before the value.
    option: Regex,
    /// `-login user password` (Steam).
    login: Regex,
    /// Tokens known by their own shape.
    tokens: Regex,
    /// `user@example.com`, also as it is in a URL (`user%40example.com`).
    /// Not a secret, but it says who the user is.
    email: Regex,
}

static SHAPES: LazyLock<Shapes> = LazyLock::new(|| {
    let make = |pattern: &str| Regex::new(pattern).expect("the pattern is fixed and tested");
    Shapes {
        // Up to the last `@` before the path: a password may hold an `@`.
        url_login: make(r#"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s?#"'<>]*@"#),
        query: make(
            r#"(?i)([?&#;](?:code|state|key|sig|sid|auth|login_hint|assertion|nonce)=)[^&#\s"'<>]+"#,
        ),
        scheme: make(r"(?i)\b(bearer|basic)(\s+)[a-z0-9+/=._~-]{6,}"),
        digest: make(r#"(?i)\bdigest\s+[a-z]+\s*=\s*"?[^\r\n]*"#),
        quoted: make(&format!(
            r#"(?i)([a-z0-9_.-]*{NAMES}[a-z0-9_.-]*\\?["']?\s*(?:=>|[:=])\s*(?:Some\(|Secret\(|\[)*\\?)("(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?)"#
        )),
        bare: make(&format!(
            r#"(?i)([a-z0-9_.-]*{NAMES}[a-z0-9_.-]*["']?\s*(?:=>|[:=])\s*(?:Some\()?)([^\s"'&,;)\]}}\\][^\s&,;)\]}}]*)"#
        )),
        option: make(&format!(
            r#"(?i)((?:^|[\s"'\[])(?:--?|[+/])[a-z0-9_-]*(?:{NAMES}|ticket|exchange[_-]?code|session[_-]?id|otp)[a-z0-9_-]*["']?\s+)("[^"]*"?|'[^']*'?|[^\s"']+)"#
        )),
        login: make(
            r#"(?i)((?:^|[\s"'\[])(?:--?|[+/])login["']?\s+)("[^"]*"?|[^\s"]+)(?:\s+(?:"[^"]*"?|[^\s"+/-][^\s"]*))?"#,
        ),
        email: make(
            r"(?i)[a-z0-9][a-z0-9._%+-]*(?:@|%40)[a-z0-9-]{2,}(?:\.[a-z0-9-]+)*\.[a-z]{2,}\b",
        ),
        tokens: make(concat!(
            // Google: access token, refresh token, sign-in code, client secret, API key.
            r"\bya29\.[A-Za-z0-9_.-]+",
            r"|\b1//[A-Za-z0-9_-]{10,}",
            r"|\b4/[A-Za-z0-9_-]{20,}",
            r"|\bGOCSPX-[A-Za-z0-9_-]+",
            r"|\bAIza[A-Za-z0-9_-]{20,}",
            // GitHub.
            r"|\bgh[pousr]_[A-Za-z0-9]{16,}",
            r"|\bgithub_pat_[A-Za-z0-9_]{16,}",
            // JSON Web Token.
            r"|\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]*)?",
        )),
    }
});

/// `text` without the secrets in it.
pub fn clean(text: &str) -> String {
    let mut out = text.to_owned();
    {
        let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
        // The longest first: one may be a piece of another.
        let mut found: Vec<&String> = known.iter().filter(|s| out.contains(s.as_str())).collect();
        found.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        for secret in found {
            out = out.replace(secret.as_str(), HIDDEN);
        }
    }
    let shapes = &*SHAPES;
    out = replace(&shapes.url_login, out, |c| format!("{}{HIDDEN}@", &c[1]));
    out = replace(&shapes.query, out, |c| format!("{}{HIDDEN}", &c[1]));
    out = replace(&shapes.digest, out, |_| format!("Digest {HIDDEN}"));
    out = replace(&shapes.scheme, out, |c| {
        format!("{}{}{HIDDEN}", &c[1], &c[2])
    });
    out = replace(&shapes.quoted, out, |c| format!("{}\"{HIDDEN}\"", &c[1]));
    out = replace(&shapes.bare, out, |c| {
        // `Authorization: Bearer ***`: already done, keep which scheme.
        let word = c[2].to_ascii_lowercase();
        if ["bearer", "basic", "digest"].contains(&word.as_str()) || &c[2] == HIDDEN {
            c[0].to_owned()
        } else {
            format!("{}{HIDDEN}", &c[1])
        }
    });
    out = replace(&shapes.option, out, |c| format!("{}{HIDDEN}", &c[1]));
    out = replace(&shapes.login, out, |c| format!("{}{HIDDEN}", &c[1]));
    out = replace(&shapes.email, out, |_| HIDDEN.to_owned());
    replace(&shapes.tokens, out, |_| HIDDEN.to_owned())
}

/// The text as it is when nothing matches (almost always): no copy.
fn replace(shape: &Regex, text: String, with: impl Fn(&Captures<'_>) -> String) -> String {
    match shape.replace_all(&text, with) {
        std::borrow::Cow::Borrowed(_) => text,
        std::borrow::Cow::Owned(changed) => changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line holds `hunter2Secret` (or a token) in a shape a real
    /// error message, header or `Debug` output has.
    #[test]
    fn secrets_disappear_in_every_shape() {
        let lines = [
            "connect https://matteo:hunter2Secret@nas.local:5006/dav failed",
            "connect ftp://hunter2Secret@nas.local/ failed",
            "connect smb://DOMAIN;user:hunter2Secret@nas/share",
            "connect https://user:pa@ss:hunter2Secret@nas.local/x",
            r#"{"provider":"webdav","password":"hunter2Secret","user":"m"}"#,
            r#"{"webdav_password" : "hunter2Secret \" more hunter2Secret"}"#,
            r#""{\"password\":\"hunter2Secret\",\"user\":\"m\"}""#,
            r#"FtpOptions { user: "m", password: Some("hunter2Secret"), tls: true }"#,
            r#"Secret { client_secret: Secret("hunter2Secret") }"#,
            "password=hunter2Secret user=m",
            "Password: hunter2Secret",
            "ftp_password => hunter2Secret",
            "PASSWD='hunter2Secret'",
            "passphrase: hunter2Secret, next",
            "Authorization: Bearer hunter2Secret",
            "authorization: Basic aHVudGVyMlNlY3JldA==hunter2Secret",
            r#"Authorization: Digest username="m", realm="r", response="hunter2Secret""#,
            "GET /cb?state=hunter2Secret&code=4/hunter2Secret&scope=drive HTTP/1.1",
            "https://oauth2.example/token?refresh_token=hunter2Secret&x=1",
            "https://acc.example/auth?client_id=1&code_challenge=hunter2Secret",
            "code_verifier=hunter2Secret&grant_type=authorization_code",
            "https://host/file?sig=hunter2Secret",
            "Set-Cookie: hunter2Secret",
            "x-api-key: hunter2Secret",
            r#"clientSecret: "hunter2Secret""#,
            "token hunter: access_token=hunter2Secret",
        ];
        for line in lines {
            let cleaned = clean(line);
            assert!(!cleaned.contains("hunter2Secret"), "{line}\n  -> {cleaned}");
            assert!(cleaned.contains(HIDDEN), "{line}\n  -> {cleaned}");
        }
    }

    #[test]
    fn tokens_disappear_without_a_name_next_to_them() {
        let tokens = [
            "ya29.a0AfH6SMBx-Yz_123",
            "1//0gLongRefreshToken_abc-DEF",
            "4/0AeanS0bLongSignInCode_abc-DEF12",
            "GOCSPX-abcDEF_123-xyz",
            "AIzaSyA1234567890abcdefghijklmnop",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "github_pat_11ABCDEFG0abcdefghijkl_mnop",
            "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0In0.c2lnbmF0dXJl",
        ];
        for token in tokens {
            let cleaned = clean(&format!("the server refused {token} (401)"));
            assert_eq!(cleaned, "the server refused *** (401)");
        }
    }

    #[test]
    fn a_remembered_secret_disappears_wherever_it_is() {
        remember("p4ss wörd/with&signs");
        for line in [
            "550 login p4ss wörd/with&signs refused",
            "PROPFIND /p4ss%20w%C3%B6rd%2Fwith%26signs/x",
        ] {
            assert!(clean(line).contains(HIDDEN), "{line}");
            assert!(!clean(line).contains("p4ss"), "{line}");
        }
        // Too short to be looked for everywhere.
        remember("abc");
        assert_eq!(clean("abc of abc"), "abc of abc");
    }

    #[test]
    fn ordinary_lines_stay_as_they_are() {
        for line in [
            r"Backup of 'Elden Ring' done: D:\GameSaveBackups\Elden Ring\Backup_20261212.zip (3 files)",
            r"C:\Users\matteo\AppData\Local\SaveState\settings.json: not valid JSON at line 3",
            "GET https://api.github.com/repos/Matteo842/SaveState/releases: 200",
            "the scheduler woke up: 3 profiles, next in 60 s",
            "Sonic & Knuckles: state=idle, key=F5, code 404",
            r"Shortcut: target D:\Emu\ryujinx.exe, arguments -r D:\Emu -fullscreen --login-screen off +map de_dust2",
            r"Icon C:\x\button@2.png, folder D:\Saves\me@home",
            "- password reset asked by nobody",
            "The Secret of Monkey Island: 2 backups kept",
        ] {
            assert_eq!(clean(line), line);
        }
    }

    /// What a shortcut dropped on the window may start its program with.
    #[test]
    fn secrets_disappear_from_the_arguments_of_a_shortcut() {
        for line in [
            "arguments: -AUTH_LOGIN=unused -AUTH_PASSWORD=hunter2Secret -AUTH_TYPE=exchangecode",
            "arguments: -login gordon hunter2Secret -applaunch 220",
            r#"arguments: +login "gordon" "hunter2 hunter2Secret" +quit"#,
            "arguments: --password hunter2Secret --windowed",
            r#"arguments: "-steam_token" "hunter2Secret more""#,
            "-pwd hunter2Secret",
            "arguments: /ticket hunter2Secret -exchangecode hunter2Secret --session-id hunter2Secret",
        ] {
            let cleaned = clean(line);
            assert!(!cleaned.contains("hunter2Secret"), "{line}\n  -> {cleaned}");
            assert_eq!(clean(&cleaned), cleaned);
        }
        assert_eq!(
            clean("arguments: -login gordon hunter2Secret -applaunch 220"),
            "arguments: -login *** -applaunch 220"
        );
    }

    #[test]
    fn e_mail_addresses_disappear() {
        for (line, cleaned) in [
            ("user@example.com signed in", "*** signed in"),
            ("account 'Gordon.F+x@mail.example.co.uk'", "account '***'"),
            (
                "GET https://x.example/dav/user%40example.com/a",
                "GET https://x.example/dav/***/a",
            ),
            (r"C:\Saves\user@example.com\slot1", r"C:\Saves\***\slot1"),
        ] {
            assert_eq!(clean(line), cleaned);
        }
    }

    #[test]
    fn cleaning_twice_changes_nothing_more() {
        for line in [
            "connect https://a:hunter2Secret@nas/x password=hunter2Secret",
            r#"{"password":"hunter2Secret"} Authorization: Bearer hunter2Secret"#,
        ] {
            let once = clean(line);
            assert_eq!(clean(&once), once);
        }
    }
}
