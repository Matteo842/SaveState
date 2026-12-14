//! Parity with SaveState 3.x.
//!
//! `cargo xtask parity-sources` ran the 3.x Python code on the fixture trees
//! of `rust/tests/fixtures/sources/cases.json` and saved what it did in
//! `rust/tests/parity/sources/<world>.json`. These tests build the same
//! trees, run the Rust port on them and compare, item by item.
//!
//! Where 4.0 answers differently on purpose, the item is listed in
//! [`KNOWN_DIFFERENCES`] with the reason and the exact 4.0 answer; the test
//! fails if such an item gives anything else, or if it stops differing (the
//! list must stay true).
//!
//! The tables (URL rules, names, VDF, path helpers) run on every system.
//! The trees use Windows paths and shortcuts, so the rest runs on Windows.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ss_sources::launcher_url::{is_known_launcher_url, is_steam_url, steam_app_id};
use ss_sources::names::sanitize_profile_name;
use ss_sources::py::{Environ, ntpath, posixpath};
use ss_sources::vdf::{self, VdfMap, VdfValue};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn load_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn cases() -> Value {
    load_json(&workspace().join("tests/fixtures/sources/cases.json"))
}

fn expected(world: &str) -> Value {
    load_json(&workspace().join(format!("tests/parity/sources/{world}.json")))
}

fn world<'a>(cases: &'a Value, name: &str) -> &'a Value {
    cases["worlds"]
        .as_array()
        .and_then(|worlds| worlds.iter().find(|w| w["name"] == name))
        .unwrap_or_else(|| panic!("no world {name} in cases.json"))
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// One item where 4.0 differs from 3.x on purpose: its key, why, and the
/// 4.0 answer (JSON, `<SANDBOX>` for the tree's root).
struct Known {
    key: &'static str,
    reason: &'static str,
    answer: &'static str,
}

const KNOWN_DIFFERENCES: &[Known] = &[
    Known {
        key: "tables/url_files/url/epic.url",
        reason: "configparser read `%` as a variable: Epic links could not be read",
        answer: r#"{"url": "com.epicgames.launcher://apps/fn%3A4fe75bbc%3AFortnite?action=launch&silent=true"}"#,
    },
    Known {
        key: "tables/url_files/url/bom.url",
        reason: "a UTF-8 byte-order mark made the file unreadable",
        answer: r#"{"url": "steam://rungameid/70"}"#,
    },
    Known {
        key: "tables/url_files/url/utf8.url",
        reason: "UTF-8 text was decoded as Windows-1252 (é became Ã©)",
        answer: r#"{"url": "https://store.steampowered.com/app/70/Café"}"#,
    },
    Known {
        key: "tables/url_files/url/duplicate-key.url",
        reason: "configparser refused a repeated key; Windows takes the first one",
        answer: r#"{"url": "steam://rungameid/1"}"#,
    },
    Known {
        key: "tables/url_files/url/duplicate-section.url",
        reason: "configparser refused a repeated section; Windows takes the first one",
        answer: r#"{"url": "steam://rungameid/1"}"#,
    },
    Known {
        key: "tables/url_files/url/default-section.url",
        reason: "[DEFAULT] shared with every section is a Python rule; Windows does not have it",
        answer: r#"{"url": null}"#,
    },
    Known {
        key: "tables/url_files/url/continued.url",
        reason: "configparser glued the indented line to the link; for Windows a value ends with its line",
        answer: r#"{"url": "steam://rungameid/70"}"#,
    },
    Known {
        key: "tables/url_files/url/case-section.url",
        reason: "Windows section names ignore case; configparser's do not",
        answer: r#"{"url": "steam://rungameid/70"}"#,
    },
    Known {
        key: "heroic-malformed/heroic",
        reason: "a library file of the wrong shape gives no games from that file; 3.x stopped the whole read (the user sees the same empty list)",
        answer: r#"{"games": []}"#,
    },
    Known {
        key: "heroic-bad-path-type/heroic",
        reason: "a game whose folder is not text is skipped alone; 3.x dropped the whole library",
        answer: r#"{"games": [{"id": "a", "name": "Good", "path": "<SANDBOX>\\HeroicGames\\Game", "runner": "nile"}]}"#,
    },
    Known {
        key: "windows-drops/heroic",
        reason: "Number Exe has a valid folder and a number as executable: 3.x skipped it, 4.0 does not need the executable",
        answer: r#"{"games": [{"id": "side1", "name": "Sideload Game", "path": "<SANDBOX>\\HeroicGames\\Sideload Game", "runner": "sideload"}, {"id": "side2", "name": "From Exe", "path": "<SANDBOX>\\HeroicGames\\Epic Game", "runner": "sideload"}, {"id": "epic1", "name": "Epic Game", "path": "<SANDBOX>\\HeroicGames\\Epic Game", "runner": "legendary"}, {"id": "epic4", "name": "Number Exe", "path": "<SANDBOX>\\HeroicGames\\Epic Game", "runner": "legendary"}, {"id": "1207658924", "name": "GOG Game", "path": "<SANDBOX>\\HeroicGames\\GOG Game", "runner": "gog"}, {"id": "amzn1", "name": "Amazon Game", "path": "<SANDBOX>\\HeroicGames\\Amazon Game", "runner": "nile"}]}"#,
    },
    Known {
        key: "windows-drops/drops/lnk-heroic",
        reason: "same Number Exe game, now in the list",
        answer: r#"[{"kind": "dialog", "launcher": true, "items": [["Sideload Game", "<SANDBOX>\\HeroicGames\\Sideload Game"], ["From Exe", "<SANDBOX>\\HeroicGames\\Epic Game"], ["Epic Game", "<SANDBOX>\\HeroicGames\\Epic Game"], ["Number Exe", "<SANDBOX>\\HeroicGames\\Epic Game"], ["GOG Game", "<SANDBOX>\\HeroicGames\\GOG Game"], ["Amazon Game", "<SANDBOX>\\HeroicGames\\Amazon Game"]], "title": "Heroic Games Launcher Library"}]"#,
    },
    Known {
        key: "windows-drops/analysis/lnk-heroic/Number Exe",
        reason: "same Number Exe game: its line is searched like the others",
        answer: r#"{"kind": "detect", "game_install_dir": "<SANDBOX>\\HeroicGames\\Epic Game", "profile_name": "Number Exe", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>\\HeroicGames\\Epic Game"}"#,
    },
    Known {
        key: "windows-drops/drops/lnk-witcher-named-launcher",
        reason: "witcher3.exe contains \"itch\": 3.x refused the game as the itch.io launcher",
        answer: r#"[{"kind": "detect", "game_install_dir": "<SANDBOX>\\Games\\The Witcher 3", "profile_name": "The Witcher 3", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>\\Games\\The Witcher 3\\witcher3.exe"}]"#,
    },
    Known {
        key: "windows-drops/drops/url-website",
        reason: "Matteo's decision (2026-12-14): only launcher links make a profile; 3.x searched saves next to a website link",
        answer: r#"[{"kind": "message", "title": "Not A Launcher Link", "args": ["Website.url"]}]"#,
    },
    Known {
        key: "windows-drops/links/Desktop/Upper.LNK",
        reason: "winshell did not open a shortcut named .LNK: it made a new one pointing at itself",
        answer: r#"{"path": "<SANDBOX>\\Games\\Celeste\\Celeste.exe", "working_directory": "", "arguments": "", "icon_location": ["", 0]}"#,
    },
    Known {
        key: "windows-drops/drops/lnk-upper-extension",
        reason: "same .LNK bug: 3.x searched the saves of the shortcut file itself, on the Desktop",
        answer: r#"[{"kind": "detect", "game_install_dir": "<SANDBOX>\\Games\\Celeste", "profile_name": "Upper", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>\\Games\\Celeste\\Celeste.exe"}]"#,
    },
    Known {
        key: "windows-drops/drops/lnk-link-info-only",
        reason: "winshell gave no target for a shortcut that keeps its target only in the LinkInfo block; 4.0 reads it",
        answer: r#"[{"kind": "detect", "game_install_dir": "<SANDBOX>\\Games\\Hollow Knight", "profile_name": "LinkInfoOnly", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>\\Games\\Hollow Knight\\hollow_knight.exe"}]"#,
    },
    Known {
        key: "windows-drops/drops/url-upper-extension",
        reason: "3.x looked for Steam links only in files ending in lowercase .url",
        answer: r#"[{"kind": "detect", "game_install_dir": "<SANDBOX>\\Steam\\steamapps\\common\\Half-Life", "profile_name": "Half-Life", "with_steam_games": true, "steam_app_id": "70", "game_executable": null}]"#,
    },
    Known {
        key: "windows-drops/drops/file-missing-exe",
        reason: "3.x crashed (UnboundLocalError) on a dropped file that no longer exists",
        answer: r#"[{"kind": "message", "title": "Path Error", "args": ["<SANDBOX>/Desktop/gone.exe"]}]"#,
    },
    Known {
        key: "windows-drops/scans/Games/Scan",
        reason: "the Epic link (epic.url) could not be read by configparser and was skipped",
        answer: r#"["<SANDBOX>\\Games\\Scan\\epic.url", "<SANDBOX>\\Games\\Scan\\game.exe", "<SANDBOX>\\Games\\Scan\\gog.url", "<SANDBOX>\\Games\\Scan\\link-missing.lnk", "<SANDBOX>\\Games\\Scan\\link-to-exe.lnk", "<SANDBOX>\\Games\\Scan\\link-txt.lnk", "<SANDBOX>\\Games\\Scan\\setup.msi", "<SANDBOX>\\Games\\Scan\\steam70.url"]"#,
    },
    Known {
        key: "windows-drops/drops/folder-scan",
        reason: "same Epic link, now in the list",
        answer: r#"[{"kind": "dialog", "launcher": false, "items": [["epic", "<SANDBOX>/Games/Scan\\epic.url"], ["game", "<SANDBOX>/Games/Scan\\game.exe"], ["gog", "<SANDBOX>/Games/Scan\\gog.url"], ["link-missing", "<SANDBOX>/Games/Scan\\link-missing.lnk"], ["link-to-exe", "<SANDBOX>/Games/Scan\\link-to-exe.lnk"], ["link-txt", "<SANDBOX>/Games/Scan\\link-txt.lnk"], ["setup", "<SANDBOX>/Games/Scan\\setup.msi"], ["steam70", "<SANDBOX>/Games/Scan\\steam70.url"]]}]"#,
    },
    Known {
        key: "windows-drops/analysis/folder-scan/epic",
        reason: "same Epic link: its line is searched like any other .url",
        answer: r#"{"kind": "detect", "game_install_dir": "<SANDBOX>\\Games\\Scan", "profile_name": "epic", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>/Games/Scan\\epic.url"}"#,
    },
    Known {
        key: "windows-drops/analysis/multi-mixed/Unicode ゲーム",
        reason: "WScript.Shell lost the characters outside the Windows code page, so the target was not found",
        answer: r#"{"kind": "detect", "game_install_dir": "<SANDBOX>\\Games\\ゲーム Ünïcode", "profile_name": "Unicode ゲーム", "with_steam_games": false, "steam_app_id": null, "game_executable": "<SANDBOX>\\Games\\ゲーム Ünïcode\\game.exe"}"#,
    },
    // The VDF texts below are not real Steam files: they test the edges of
    // the format. 4.0 reads them token by token, as Steam's own KeyValues
    // reader does; the `vdf` library of 3.x read line by line.
    Known {
        key: "pure/vdf_texts/1",
        reason: "tokens, not lines: `a \"1\" \"ignored\"` is key a then key ignored; a repeated key keeps its first value",
        answer: r#"{"value": {"root": {"a": "1", "ignored": "b", "bare": "value", "c": {}, "d": "x"}}}"#,
    },
    Known {
        key: "pure/vdf_texts/6",
        reason: "a key and its value may sit on two lines",
        answer: r#"{"value": {"a": "b"}}"#,
    },
    Known {
        key: "pure/vdf_texts/10",
        reason: "a comment starts with two slashes, a single one is text",
        answer: r#"{"value": {"/": "comment", "a": "1"}}"#,
    },
    Known {
        key: "pure/vdf_texts/12",
        reason: "a bare word ends at a space, not at a slash",
        answer: r#"{"value": {"key/with/slash": "value"}}"#,
    },
    Known {
        key: "pure/vdf_texts/13",
        reason: "two slashes inside a bare word are not a comment",
        answer: r#"{"value": {"k": "a//b"}}"#,
    },
    Known {
        key: "pure/vdf_texts/15",
        reason: "a repeated key keeps its first value, as in Steam (3.x kept the last)",
        answer: r#"{"value": {"x": {"y": "1"}}}"#,
    },
    Known {
        key: "pure/vdf_texts/16",
        reason: "same rule: the first `x` wins",
        answer: r#"{"value": {"x": "2"}}"#,
    },
    Known {
        key: "tables/registry/2",
        reason: "a number under SteamPath made 3.x give up on the whole hive; 4.0 tries InstallPath next",
        answer: r#""<SANDBOX>\\Steam""#,
    },
    Known {
        key: "windows-drops/steam",
        reason: "StateFlags is read as bits (game 710 being updated, flags 1030), .ACF counts as .acf (730), a bad manifest no longer hides the rest of its library (2)",
        answer: r#"{"libraries": ["<SANDBOX>\\Steam", "<SANDBOX>\\SteamLibrary", "<SANDBOX>\\BadLib", "<SANDBOX>\\OldLib"], "games": [["400", "Portal", "<SANDBOX>\\Steam\\steamapps\\common\\Portal"], ["610", "Flagged Two", "<SANDBOX>\\Steam\\steamapps\\common\\Flagged Two"], ["70", "Half-Life", "<SANDBOX>\\Steam\\steamapps\\common\\Half-Life"], ["700", "Marks Edition", "<SANDBOX>\\Steam\\steamapps\\common\\Marks"], ["710", "Updating", "<SANDBOX>\\Steam\\steamapps\\common\\Half-Life"], ["730", "Upper Ext", "<SANDBOX>\\Steam\\steamapps\\common\\Half-Life"], ["800", "Lib Game", "<SANDBOX>\\SteamLibrary\\steamapps\\common\\Lib Game"], ["2", "Second", "<SANDBOX>\\BadLib\\steamapps\\common\\Second"], ["900", "Old", "<SANDBOX>\\OldLib\\steamapps\\common\\Old"]], "userdata": {"userdata_path": "<SANDBOX>\\Steam\\userdata", "likely_id": "67890", "users": [["12345", "Alice", 4102444800.0], ["67890", "ID: 67890", 4102531200.0]]}}"#,
    },
];

/// Compares Rust and 3.x item by item and panics with every problem.
#[derive(Default)]
struct Report {
    problems: Vec<String>,
    seen_known: Vec<&'static str>,
}

impl Report {
    fn check(&mut self, key: &str, rust: &Value, python: &Value) {
        let known = KNOWN_DIFFERENCES.iter().find(|k| k.key == key);
        match known {
            None if rust == python => {}
            None => self
                .problems
                .push(format!("{key}\n  3.x:  {python}\n  Rust: {rust}")),
            Some(k) => {
                self.seen_known.push(k.key);
                let answer: Value = serde_json::from_str(k.answer)
                    .unwrap_or_else(|e| panic!("{}: bad answer JSON: {e}", k.key));
                if rust == python {
                    self.problems.push(format!(
                        "{key}: listed as a difference ({}) but Rust now answers like 3.x",
                        k.reason
                    ));
                } else if *rust != answer {
                    self.problems.push(format!(
                        "{key}: known difference ({})\n  expected 4.0: {answer}\n  Rust:         {rust}",
                        k.reason
                    ));
                }
            }
        }
    }

    fn finish(self, prefix: &str) {
        let mut problems = self.problems;
        for k in KNOWN_DIFFERENCES
            .iter()
            .filter(|k| k.key.starts_with(prefix))
        {
            if !self.seen_known.contains(&k.key) {
                problems.push(format!("{}: known difference never checked", k.key));
            }
        }
        assert!(
            problems.is_empty(),
            "{} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    }
}

/// The map as JSON. A repeated key keeps its first value, the one
/// [`VdfMap::get`] returns.
fn vdf_json(map: &VdfMap) -> Value {
    let mut out = serde_json::Map::new();
    for (key, value) in map.iter() {
        out.entry(key).or_insert_with(|| match value {
            VdfValue::Str(text) => Value::String(text.clone()),
            VdfValue::Map(inner) => vdf_json(inner),
        });
    }
    Value::Object(out)
}

/// The tables that need no file: they run on every system.
#[test]
fn tables_match_3x() {
    let cases = cases();
    let tables = &world(&cases, "tables")["tables"];
    let python = &expected("tables")["tables"];
    let mut report = Report::default();

    for (i, url) in strings(&tables["urls"]).enumerate() {
        let rust = json!([
            is_steam_url(url),
            is_known_launcher_url(url),
            steam_app_id(url)
        ]);
        report.check(&format!("pure/urls/{url}"), &rust, &python["urls"][i]);
    }
    for (i, name) in strings(&tables["names"]).enumerate() {
        let rust = json!(sanitize_profile_name(name));
        report.check(&format!("pure/names/{name}"), &rust, &python["names"][i]);
    }
    for (i, text) in strings(&tables["vdf_texts"]).enumerate() {
        let rust = match vdf::loads(text) {
            Ok(map) => json!({ "value": vdf_json(&map) }),
            Err(_) => json!({ "error": "SyntaxError" }),
        };
        report.check(
            &format!("pure/vdf_texts/{i}"),
            &rust,
            &python["vdf_texts"][i],
        );
    }
    for (i, p) in strings(&tables["ntpaths"]).enumerate() {
        let (stem, ext) = ntpath::splitext(p);
        let (drive, root, tail) = ntpath::splitroot(p);
        let rust = json!([
            ntpath::normpath(p),
            ntpath::basename(p),
            ntpath::dirname(p),
            [stem, ext],
            ntpath::isabs(p),
            [drive, root, tail]
        ]);
        report.check(&format!("pure/ntpaths/{p}"), &rust, &python["ntpaths"][i]);
    }
    for (i, parts) in tables["ntjoins"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let parts: Vec<&str> = strings(parts).collect();
        let rust = json!(ntpath::join(parts[0], &parts[1..]));
        report.check(&format!("pure/ntjoins/{i}"), &rust, &python["ntjoins"][i]);
    }
    let environ = Environ::from_pairs([("HOME", "/home/tester")]);
    for (i, p) in strings(&tables["posixpaths"]).enumerate() {
        let (stem, ext) = posixpath::splitext(p);
        let rust = json!([
            posixpath::normpath(p),
            posixpath::basename(p),
            posixpath::dirname(p),
            [stem, ext],
            posixpath::isabs(p),
            posixpath::expanduser(p, &environ),
            posixpath::expandvars(p, &environ)
        ]);
        report.check(
            &format!("pure/posixpaths/{p}"),
            &rust,
            &python["posixpaths"][i],
        );
    }
    report.finish("pure/");
}

#[cfg(windows)]
mod windows {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;
    use ss_sources::drop::{DropContext, DropPayload, DroppedItem, handle_drop, scan_folder};
    use ss_sources::fixture::{
        StubEmulators, analysis_json, build_world, outcome_json, substitute, unreadable_shortcut,
        unsubstitute_value,
    };
    use ss_sources::launchers::LauncherGame;
    use ss_sources::lnk::ShellLink;
    use ss_sources::py::Os;
    use ss_sources::steam::{self, InstalledSteamGames, SteamRegistryKey, steam_path_windows};
    use ss_sources::url_file::read_url_file;
    use ss_sources::{anker, heroic, playnite};

    /// Builds the world's tree in a fresh folder.
    fn tree(world: &Value) -> PathBuf {
        let name = world["name"].as_str().expect("world name");
        // The oracle used the real path of its tree: no `/`, no `..`.
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("ss-sources-parity")
            .join(name);
        let root = PathBuf::from(ntpath::normpath(&base.to_string_lossy()));
        if root.exists() {
            std::fs::remove_dir_all(&root).expect("clear old tree");
        }
        build_world(world, &root).expect("build tree");
        root
    }

    fn native(root: &Path, relative: &str) -> String {
        format!("{}\\{}", root.display(), relative.replace('/', "\\"))
    }

    /// A registry value as `ss-platform` will hand it over: the text, or
    /// `None` for a value of another type.
    fn registry_value(entry: &Value, root: &Path) -> Option<String> {
        match (entry[0].as_str(), &entry[1]) {
            (Some("text"), Value::String(text)) => Some(substitute(text, root)),
            (_, Value::Number(_)) => None,
            other => panic!("bad registry entry {other:?}"),
        }
    }

    fn registry_key(case: &Value, hive: &str, root: &Path) -> Option<SteamRegistryKey> {
        let values = case.get(hive)?;
        Some(SteamRegistryKey {
            steam_path: values
                .get("SteamPath")
                .and_then(|v| registry_value(v, root)),
            install_path: values
                .get("InstallPath")
                .and_then(|v| registry_value(v, root)),
        })
    }

    fn link_files(root: &Path) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).expect("list tree").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
                    let relative = path.strip_prefix(root).expect("inside tree");
                    found.push(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut found = Vec::new();
        walk(root, root, &mut found);
        found.sort();
        found
    }

    fn link_json(path: &str) -> Value {
        match ShellLink::read(Path::new(path)) {
            Ok(link) => json!({
                "path": link.target_3x(),
                "working_directory": link.working_dir,
                "arguments": link.arguments,
                "icon_location": [link.icon_location, link.icon_index],
            }),
            Err(_) => json!({ "error": true }),
        }
    }

    fn games_json(games: &[LauncherGame]) -> Value {
        Value::Array(
            games
                .iter()
                .map(|g| json!({ "id": g.id, "name": g.name, "path": g.path, "runner": g.runner }))
                .collect(),
        )
    }

    /// 3.x error names cannot be told apart in Rust: any error is `true`.
    fn any_error(mut value: Value) -> Value {
        if let Some(error) = value.get_mut("error") {
            *error = Value::Bool(true);
        }
        value
    }

    fn payload(drop: &Value, root: &Path) -> DropPayload {
        DropPayload {
            text: drop["text"].as_str().map(|t| substitute(t, root)),
            items: drop["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| {
                    let value = substitute(item[1].as_str().expect("item value"), root);
                    match item[0].as_str() {
                        // Qt's toLocalFile() gives forward slashes.
                        Some("local") => DroppedItem::Local(value.replace('\\', "/")),
                        _ => DroppedItem::Url(value),
                    }
                })
                .collect(),
        }
    }

    /// One world: its tree, the oracle's results and what the checks need.
    struct World<'a> {
        name: &'a str,
        spec: &'a Value,
        python: Value,
        root: PathBuf,
        environ: Environ,
        steam_root: Option<String>,
    }

    impl World<'_> {
        /// A Rust result with the tree's root replaced by `<SANDBOX>`.
        fn ours(&self, value: &Value) -> Value {
            unsubstitute_value(value, &self.root)
        }
    }

    /// `.url` files and Steam registry lookups of the "tables" world.
    fn check_file_tables(world: &World<'_>, report: &mut Report) {
        let Some(tables) = world.spec.get("tables") else {
            return;
        };
        let expected = &world.python["tables"];
        for (i, file) in strings(&tables["url_files"]).enumerate() {
            let rust = json!({ "url": read_url_file(Path::new(&native(&world.root, file))) });
            // 4.0 has no read errors: a file 3.x could not parse counts
            // here as a file without a link. What the drop does with it is
            // checked by the drop tests.
            let python = &expected["url_files"][i];
            let python = if python.get("error").is_some() {
                &json!({ "url": null })
            } else {
                python
            };
            report.check(&format!("tables/url_files/{file}"), &rust, python);
        }
        for (i, case) in tables["registry"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let found = steam_path_windows(
                registry_key(case, "hkcu", &world.root).as_ref(),
                registry_key(case, "hklm", &world.root).as_ref(),
            );
            let rust = world.ours(&json!(found));
            report.check(
                &format!("tables/registry/{i}"),
                &rust,
                &expected["registry"][i],
            );
        }
    }

    /// What winshell read from every `.lnk` file of the tree.
    fn check_links(world: &World<'_>, report: &mut Report) {
        for (i, file) in link_files(&world.root).iter().enumerate() {
            let expected = &world.python["links"][i];
            assert_eq!(
                expected["file"],
                json!(file),
                "{}: list of .lnk files",
                world.name
            );
            let rust = world.ours(&link_json(&native(&world.root, file)));
            report.check(
                &format!("{}/links/{file}", world.name),
                &rust,
                &expected["winshell"],
            );
        }
    }

    fn steam_json(steam_root: Option<&str>) -> Value {
        let libraries = steam_root.map_or_else(Vec::new, steam::find_libraries);
        let games = steam::find_installed_games(&libraries);
        let userdata = steam_root.and_then(steam::find_userdata).map_or_else(
            || json!({ "userdata_path": null, "likely_id": null, "users": [] }),
            |u| {
                let users: Vec<Value> = u
                    .users
                    .iter()
                    .map(|user| json!([user.id3, user.display_name, user.mtime]))
                    .collect();
                json!({ "userdata_path": u.userdata_path, "likely_id": u.likely_id, "users": users })
            },
        );
        let games: Vec<Value> = games
            .games
            .iter()
            .map(|g| json!([g.app_id, g.name, g.install_dir]))
            .collect();
        json!({ "libraries": libraries, "games": games, "userdata": userdata })
    }

    /// Steam, Heroic, Playnite, the folder scan and the Anker shortcuts.
    fn check_sources(world: &World<'_>, ctx: &DropContext<'_>, report: &mut Report) {
        let (name, checks, python) = (world.name, &world.spec["checks"], &world.python);
        let os = Os::Windows;
        if checks["steam"] == json!(true) {
            let rust = world.ours(&steam_json(world.steam_root.as_deref()));
            report.check(&format!("{name}/steam"), &rust, &python["steam"]);
        }
        if checks["heroic"] == json!(true) {
            let rust = json!({ "games": games_json(&heroic::find_profiles(os, &world.environ)) });
            let expected = any_error(python["heroic"].clone());
            report.check(&format!("{name}/heroic"), &world.ours(&rust), &expected);
        }
        for (i, exe) in strings(&checks["playnite"]).enumerate() {
            let exe = substitute(exe, &world.root);
            let rust = match playnite::find_profiles(Some(&exe), os, &world.environ) {
                Ok(games) => json!({ "games": games_json(&games) }),
                Err(playnite::PlayniteError::Locked { .. }) => json!({ "locked": true }),
            };
            let expected = any_error(python["playnite"][i].clone());
            report.check(
                &format!("{name}/playnite/{i}"),
                &world.ours(&rust),
                &expected,
            );
        }
        for (i, folder) in strings(&checks["scans"]).enumerate() {
            let rust = json!(scan_folder(&native(&world.root, folder), ctx));
            report.check(
                &format!("{name}/scans/{folder}"),
                &world.ours(&rust),
                &python["scans"][i],
            );
        }
        for (i, case) in checks["anker"].as_array().into_iter().flatten().enumerate() {
            let text =
                |key: &str| substitute(case[key].as_str().expect("anker field"), &world.root);
            let found = anker::resolve_stub_shortcut(
                &text("target"),
                &text("icon"),
                &text("arguments"),
                os,
                &world.environ,
            );
            let rust = json!({ "value": found });
            report.check(
                &format!("{name}/anker/{i}"),
                &world.ours(&rust),
                &python["anker"][i],
            );
        }
    }

    /// The lines of a list analysis, one check per line keyed by its name,
    /// so a known difference names only the line that differs.
    fn check_analysis(key: &str, rust: &Value, python: &Value, report: &mut Report) {
        let by_name = |list: &Value| -> Vec<(String, Value)> {
            list.as_array()
                .into_iter()
                .flatten()
                .map(|e| {
                    (
                        e["profile_name"].as_str().unwrap_or("").to_owned(),
                        e.clone(),
                    )
                })
                .collect()
        };
        let (rust, python) = (by_name(rust), by_name(python));
        let mut names: Vec<&String> = python.iter().map(|(n, _)| n).collect();
        for (n, _) in &rust {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        let find = |list: &[(String, Value)], n: &str| {
            list.iter()
                .find(|(m, _)| m == n)
                .map_or(Value::Null, |(_, v)| v.clone())
        };
        for n in names {
            report.check(&format!("{key}/{n}"), &find(&rust, n), &find(&python, n));
        }
    }

    /// Every drop of the world, and the list analysis where 3.x ran one.
    fn check_drops(world: &World<'_>, ctx: &DropContext<'_>, report: &mut Report) {
        let name = world.name;
        for (i, drop) in world.spec["drops"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let expected = &world.python["drops"][i];
            let drop_name = drop["name"].as_str().expect("drop name");
            assert_eq!(expected["name"], json!(drop_name), "{name}: order of drops");
            let outcome = handle_drop(&payload(drop, &world.root), ctx);
            let rust = world.ours(&outcome_json(&outcome));
            let python_outcome = unreadable_shortcut(expected["outcome"].clone(), &outcome);
            report.check(&format!("{name}/drops/{drop_name}"), &rust, &python_outcome);
            if let Some(python_analysis) = expected.get("analysis") {
                let rust = analysis_json(&outcome, ctx).map_or(Value::Null, |v| world.ours(&v));
                let key = format!("{name}/analysis/{drop_name}");
                check_analysis(&key, &rust, python_analysis, report);
            }
        }
    }

    /// Runs every check of one world and compares with the oracle.
    fn check_world(name: &str) {
        let cases = cases();
        let spec = world(&cases, name);
        let root = tree(spec);
        // Files held open without sharing, like a running Playnite holds
        // its database; closed when the checks end.
        let _locks: Vec<std::fs::File> = strings(&spec["lock"])
            .map(|file| {
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(native(&root, file))
                    .expect("lock file")
            })
            .collect();
        let mut environ = Environ::from_pairs([]);
        for (key, value) in spec["env"].as_object().into_iter().flatten() {
            environ.set(key, &substitute(value.as_str().expect("env text"), &root));
        }
        let world = World {
            name,
            spec,
            python: expected(name),
            steam_root: spec["steam_root"].as_str().map(|s| substitute(s, &root)),
            root,
            environ,
        };
        let steam_games: InstalledSteamGames =
            steam::installed_games_for(world.steam_root.as_deref());
        let ctx = DropContext {
            steam_games: &steam_games,
            emulators: &StubEmulators,
            environ: &world.environ,
            os: Os::Windows,
        };

        let mut report = Report::default();
        check_file_tables(&world, &mut report);
        check_links(&world, &mut report);
        check_sources(&world, &ctx, &mut report);
        check_drops(&world, &ctx, &mut report);
        report.finish(&format!("{name}/"));
    }

    #[test]
    fn tables_with_files_match_3x() {
        check_world("tables");
    }

    #[test]
    fn windows_drops_match_3x() {
        check_world("windows-drops");
    }

    #[test]
    fn steam_without_games_matches_3x() {
        check_world("steam-empty");
    }

    #[test]
    fn no_steam_matches_3x() {
        check_world("no-steam");
    }

    #[test]
    fn running_playnite_matches_3x() {
        check_world("playnite-locked");
    }

    #[test]
    fn malformed_heroic_matches_3x() {
        check_world("heroic-malformed");
    }

    #[test]
    fn heroic_path_types_match_3x() {
        check_world("heroic-bad-path-type");
    }
}
