//! Launcher "stub" shortcuts: shortcuts that start a launcher and pass it a
//! game number instead of starting the game. Only Anker does this today.
//! Same rules as `resolve_launcher_stub_shortcut` in
//! `common/shortcut_utils.py`.
//!
//! Anker's `library.json` is read tolerantly: a game entry with a value of
//! an unexpected type is not found, the shortcut then stays a launcher
//! shortcut. 3.x stopped with an error and said the shortcut could not be
//! read.

use serde_json::Value;

use crate::fsx;
use crate::heroic::read_json_file;
use crate::py::{Environ, Os, text};

const ANKER_LAUNCHER_EXE: &str = "anker-launcher.exe";

/// `_strip_long_path_prefix`: drops a leading `\\?\`.
fn strip_long_path_prefix(path: &str) -> &str {
    path.strip_prefix("\\\\?\\").unwrap_or(path)
}

/// `re.sub(r',\s*-?\d+$', '', icon)`: drops a trailing icon number
/// (`,0`, `, -3`). `\s` and `\d` are Python's Unicode classes, and `$`
/// also matches just before a final line break, which then stays.
fn strip_icon_index(icon: &str) -> String {
    for (at, c) in icon.char_indices() {
        if c != ',' {
            continue;
        }
        let after_space = icon[at + 1..].trim_start_matches(text::is_space);
        let after_sign = after_space.strip_prefix('-').unwrap_or(after_space);
        let digits_len: usize = after_sign
            .chars()
            .take_while(char::is_ascii_digit)
            .map(char::len_utf8)
            .sum();
        if digits_len == 0 {
            continue;
        }
        let tail = &after_sign[digits_len..];
        if tail.is_empty() || tail == "\n" {
            return format!("{}{tail}", &icon[..at]);
        }
    }
    icon.to_owned()
}

/// `resolve_launcher_stub_shortcut`: when `target` is Anker's launcher,
/// the real game executable, from the shortcut icon (when it is an existing
/// `.exe` other than the launcher) or from the game number in the arguments
/// (`--launch-game=3642`) looked up in Anker's library. `None` when the
/// target is not a launcher stub or the game was not found.
///
/// `icon` is the icon as the caller read it: the bare path (3.x single
/// drop, `winshell`) or `path,index` (3.x multiple drop, `WScript.Shell`).
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the icon path is lowercased first"
)]
pub fn resolve_stub_shortcut(
    target: &str,
    icon: &str,
    arguments: &str,
    os: Os,
    environ: &Environ,
) -> Option<String> {
    if target.is_empty() || text::lower(os.basename(target)) != ANKER_LAUNCHER_EXE {
        return None;
    }
    let icon_without_index = strip_icon_index(icon);
    let icon_path = strip_long_path_prefix(&icon_without_index);
    if text::lower(icon_path).ends_with(".exe")
        && fsx::isfile(icon_path)
        && text::lower(os.basename(icon_path)) != ANKER_LAUNCHER_EXE
    {
        return Some(os.normpath(icon_path));
    }
    find_game_exe_in_library(&launch_game_id(arguments)?, os, environ)
}

/// The number after `--launch-game=` or `--launch-game ` (ASCII digits:
/// 3.x's `\d` also took the digits of other scripts, which Anker never writes).
fn launch_game_id(arguments: &str) -> Option<String> {
    let mut rest = arguments;
    while let Some(at) = rest.find("--launch-game") {
        let after = &rest[at + "--launch-game".len()..];
        let separators = after
            .char_indices()
            .find(|(_, c)| !(*c == '=' || text::is_space(*c)))
            .map_or(after.len(), |(i, _)| i);
        if separators > 0 {
            let digits: String = after[separators..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }
        rest = &rest[at + 1..];
    }
    None
}

/// `_find_anker_game_exe_in_library`: the game's `root` folder (a `\\?\`
/// prefix dropped), then its `executable` and each text of its
/// `launch_options`, each tried as a path under `root` and then as a file
/// name searched in `root`.
fn find_game_exe_in_library(game_id: &str, os: Os, environ: &Environ) -> Option<String> {
    let appdata = environ.get_non_empty("APPDATA")?;
    let library_file = os.join(appdata, &["net.ankergames.launcher", "library.json"]);
    let library = read_json_file(&library_file)?;
    let game = library.get("games")?.get(game_id)?;
    let root = strip_long_path_prefix(game.get("root")?.as_str()?);
    if root.is_empty() || !fsx::isdir(root) {
        return None;
    }
    let executable = game.get("executable").and_then(Value::as_str);
    let options = game.get("launch_options").and_then(Value::as_array);
    let candidates = executable
        .into_iter()
        .chain(options.into_iter().flatten().filter_map(Value::as_str))
        .filter(|relative| !relative.is_empty());
    for relative in candidates {
        let direct = os.normpath(&os.join(root, &[relative]));
        if fsx::isfile(&direct) {
            return Some(direct);
        }
        let exe_name = text::lower(os.basename(relative));
        if let Some(found) = walk_for_file(root, &exe_name, os) {
            return Some(found);
        }
    }
    None
}

/// The `os.walk(root)` search of 3.x: folders top-down in listing order,
/// three levels below `root` at most, first file whose lowercase name is
/// `exe_name`. Linked folders are listed but not entered.
fn walk_for_file(root: &str, exe_name: &str, os: Os) -> Option<String> {
    let sep = os.sep();
    let root_depth = root.trim_end_matches(['\\', '/']).matches(sep).count();
    let mut stack = vec![root.to_owned()];
    while let Some(dirpath) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dirpath) else {
            continue;
        };
        let mut dirnames = Vec::new();
        let mut filenames = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir());
            if is_dir {
                dirnames.push(name);
            } else {
                filenames.push(name);
            }
        }
        if dirpath.matches(sep).count().saturating_sub(root_depth) >= 3 {
            dirnames.clear();
        }
        for name in &filenames {
            if text::lower(name) == exe_name {
                return Some(os.normpath(&os.join(&dirpath, &[name])));
            }
        }
        for name in dirnames.iter().rev() {
            let path = os.join(&dirpath, &[name]);
            let is_link =
                std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
            if !is_link {
                stack.push(path);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_index_is_dropped() {
        assert_eq!(strip_icon_index(r"C:\g\game.exe,0"), r"C:\g\game.exe");
        assert_eq!(strip_icon_index(r"C:\g\game.exe, -3"), r"C:\g\game.exe");
        assert_eq!(strip_icon_index(r"C:\g\game.exe"), r"C:\g\game.exe");
        assert_eq!(strip_icon_index(r"C:\g\x,5,0"), r"C:\g\x,5");
        assert_eq!(strip_icon_index("a,1\n"), "a\n");
    }

    #[test]
    fn launch_game_numbers() {
        assert_eq!(launch_game_id("--launch-game=3642"), Some("3642".into()));
        assert_eq!(launch_game_id("-x --launch-game  77 -y"), Some("77".into()));
        assert_eq!(
            launch_game_id("--launch-game=abc --launch-game=5"),
            Some("5".into())
        );
        assert_eq!(launch_game_id("--launch-game5"), None);
    }

    #[test]
    fn walk_finds_nested_exe_but_not_too_deep() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("Game");
        let deep = root.join("a").join("b").join("c");
        std::fs::create_dir_all(deep.join("d")).expect("mkdir");
        std::fs::write(deep.join("Found.EXE"), b"").expect("write");
        std::fs::write(deep.join("d").join("deeper.exe"), b"").expect("write");
        let root = root.to_string_lossy().into_owned();
        let found = walk_for_file(&root, "found.exe", Os::HOST).expect("found");
        assert!(found.ends_with("Found.EXE"));
        assert_eq!(walk_for_file(&root, "deeper.exe", Os::HOST), None);
    }
}
