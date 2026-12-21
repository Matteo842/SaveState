//! The text 3.x writes for shortcuts, launcher scripts and autostart,
//! recorded by `cargo xtask parity-platform` in
//! `rust/tests/parity/platform/platform.json`, against what ss-platform
//! writes for the same program paths and names.
//!
//! Every case must be identical, except the ones listed in `DIFFERS`: there
//! 4.0 escapes or cleans on purpose (each has a `differs_from_3x_*` test in
//! `src/` with the reason), and this file checks that they really differ.
//! The tests never run Python.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_platform::autostart::{desktop_autostart_file, windows_command};
use ss_platform::scripts::{ScriptOs, heroic_script, playnite_script};
use ss_platform::shortcut::{
    BackupShortcut, ShortcutIcon, default_description, desktop_entry, sanitize_shortcut_filename,
};

/// (what, profile name, the `differs_from_3x_*` test that gives the reason).
const DIFFERS: &[(&str, &str, &str)] = &[
    (
        "names",
        "Tab\tName",
        "differs_from_3x_control_characters_are_left_out_of_file_names",
    ),
    (
        "playnite",
        "Baldur's Gate 3",
        "differs_from_3x_playnite_quotes_are_escaped",
    ),
    (
        "playnite",
        "Say \"hi\"",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "playnite",
        "<>:\"/\\|?*",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "heroic-windows",
        "Pokémon Rosso",
        "differs_from_3x_heroic_batch_percent_and_non_ascii",
    ),
    (
        "heroic-windows",
        "100% Orange Juice",
        "differs_from_3x_heroic_batch_percent_and_non_ascii",
    ),
    (
        "heroic-windows",
        "Say \"hi\"",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "heroic-windows",
        "<>:\"/\\|?*",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "heroic-unix",
        "A & B $HOME",
        "differs_from_3x_heroic_shell_characters_are_escaped",
    ),
    (
        "heroic-unix",
        "Back`tick",
        "differs_from_3x_heroic_shell_characters_are_escaped",
    ),
    (
        "heroic-unix",
        "Say \"hi\"",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "heroic-unix",
        "<>:\"/\\|?*",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "desktop",
        "100% Orange Juice",
        "differs_from_3x_desktop_exec_is_quoted_by_the_specification",
    ),
    (
        "desktop",
        "A & B $HOME",
        "differs_from_3x_desktop_exec_is_quoted_by_the_specification",
    ),
    (
        "desktop",
        "Back`tick",
        "differs_from_3x_desktop_exec_is_quoted_by_the_specification",
    ),
    (
        "desktop",
        "Say \"hi\"",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
    (
        "desktop",
        "<>:\"/\\|?*",
        "differs_from_3x_quote_inside_the_name_is_escaped",
    ),
];

/// Program paths 4.0 quotes in `Exec=` where 3.x did not (a space).
const DESKTOP_EXE_DIFFERS: &str = "/home/me/Apps/Save State.AppImage";

fn oracle() -> Value {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parity/platform/platform.json");
    let text = std::fs::read_to_string(&file).expect("platform.json (cargo xtask parity-platform)");
    serde_json::from_str(&text).expect("json")
}

fn cases<'a>(oracle: &'a Value, key: &str) -> &'a Vec<Value> {
    oracle[key].as_array().expect("array")
}

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {case}"))
}

fn listed(what: &str, name: &str) -> bool {
    DIFFERS.iter().any(|(w, n, _)| *w == what && *n == name)
}

/// Collects the cases that are not as expected, so one run shows them all.
#[derive(Default)]
struct Check {
    wrong: Vec<String>,
    same: usize,
    differ: usize,
}

impl Check {
    fn compare(&mut self, what: &str, name: &str, expected_differ: bool, ours: &str, theirs: &str) {
        match (expected_differ, ours == theirs) {
            (false, true) => self.same += 1,
            (true, false) => self.differ += 1,
            (false, false) => self.wrong.push(format!(
                "{what} {name:?}: 4.0 differs from 3.x\n  4.0: {ours:?}\n  3.x: {theirs:?}"
            )),
            (true, true) => self.wrong.push(format!(
                "{what} {name:?}: listed in DIFFERS but 4.0 writes the same as 3.x"
            )),
        }
    }

    fn finish(self) -> (usize, usize) {
        assert!(self.wrong.is_empty(), "{}", self.wrong.join("\n"));
        (self.same, self.differ)
    }
}

#[test]
fn shortcut_file_names_as_3x() {
    let oracle = oracle();
    let mut check = Check::default();
    for case in cases(&oracle, "names") {
        let name = text(case, "name");
        check.compare(
            "names",
            name,
            listed("names", name),
            &sanitize_shortcut_filename(name),
            text(case, "shortcut_file_name"),
        );
    }
    let (same, _) = check.finish();
    assert!(same >= 10);
}

#[test]
fn playnite_line_as_3x() {
    let oracle = oracle();
    let mut check = Check::default();
    for case in cases(&oracle, "playnite") {
        let name = text(case, "name");
        let ours = playnite_script(Path::new(text(case, "exe")), name);
        check.compare(
            "playnite",
            name,
            listed("playnite", name),
            &ours,
            text(case, "script"),
        );
    }
    let (same, _) = check.finish();
    assert!(same >= 20);
}

#[test]
fn heroic_scripts_as_3x() {
    let oracle = oracle();
    let mut check = Check::default();
    for case in cases(&oracle, "heroic") {
        let name = text(case, "name");
        let (what, os) = match text(case, "os") {
            "windows" => ("heroic-windows", ScriptOs::Windows),
            _ => ("heroic-unix", ScriptOs::Unix),
        };
        let script = heroic_script(Path::new(text(case, "exe")), name, os);
        // The file name is the same for every case (same cleaning).
        assert_eq!(script.file_name, text(case, "file_name"), "{what} {name:?}");
        let ours = String::from_utf8(script.bytes).expect("utf-8");
        check.compare(what, name, listed(what, name), &ours, text(case, "text"));
    }
    let (same, _) = check.finish();
    assert!(same >= 30);
}

fn desktop_icon(case: &Value) -> ShortcutIcon {
    match case["icon"].as_str() {
        Some(path) => ShortcutIcon::File(PathBuf::from(path)),
        None => ShortcutIcon::Theme("document-save".to_owned()),
    }
}

#[test]
fn desktop_shortcuts_as_3x() {
    let oracle = oracle();
    let mut check = Check::default();
    for case in cases(&oracle, "desktop_shortcut") {
        let name = text(case, "name");
        let exe = text(case, "exe");
        let shortcut = BackupShortcut {
            exe: PathBuf::from(exe),
            profile: name.to_owned(),
            description: default_description(name),
            icon: desktop_icon(case),
        };
        let file_name = format!(
            "SaveState-Backup-{}.desktop",
            sanitize_shortcut_filename(name)
        );
        assert_eq!(file_name, text(case, "file_name"), "{name:?}");
        // 3.x ends without a newline (see the test below); the rest compares.
        let theirs = format!("{}\n", text(case, "text"));
        let differ = listed("desktop", name) || exe == DESKTOP_EXE_DIFFERS;
        check.compare("desktop", name, differ, &desktop_entry(&shortcut), &theirs);
    }
    let (same, differ) = check.finish();
    assert!(same >= 10, "{same} same, {differ} different");
}

#[test]
fn differs_from_3x_desktop_shortcut_ends_with_a_newline() {
    // 3.x joined the lines with "\n" and wrote no final newline; the
    // specification's files (and every desktop that writes one) end with it.
    let oracle = oracle();
    let case = &cases(&oracle, "desktop_shortcut")[0];
    assert!(!text(case, "text").ends_with('\n'));
    let shortcut = BackupShortcut {
        exe: PathBuf::from(text(case, "exe")),
        profile: text(case, "name").to_owned(),
        description: default_description(text(case, "name")),
        icon: desktop_icon(case),
    };
    assert!(desktop_entry(&shortcut).ends_with('\n'));
}

#[test]
fn autostart_entries_as_3x() {
    let oracle = oracle();
    let mut compared = 0;
    for case in cases(&oracle, "autostart") {
        let exe = Path::new(text(case, "exe"));
        if let Some(command) = case["windows_command"].as_str() {
            assert_eq!(windows_command(exe), command);
        } else {
            assert_eq!(desktop_autostart_file(exe), text(case, "desktop_file"));
        }
        compared += 1;
    }
    assert_eq!(compared, 4);
}
