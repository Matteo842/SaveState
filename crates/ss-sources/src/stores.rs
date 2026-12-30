//! The installed games of the stores that 3.x only knew by name: GOG
//! Galaxy, Epic Games, Ubisoft Connect, the EA app and Xbox (Game Pass).
//! New in 4.1. Each reader gives what the store itself wrote on this
//! computer; no program is started and nothing is asked online.
//!
//! These stores exist on Windows only: on Linux their games come from
//! Heroic. Reading the registry is the caller's job (`ss-platform`), which
//! fills a [`LauncherPlaces`]; tests and sandboxes give their own.
//!
//! Whether the folder of a game is still there is checked by
//! [`crate::installed`], for every store in the same way.

use serde_json::Value;

use crate::fsx;
use crate::heroic::read_json_file;
use crate::left_out::{self, LeftOut};
use crate::py::host;

/// One registry key: its name (the last part of its path) and its text
/// values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryKey {
    pub name: String,
    pub values: Vec<(String, String)>,
}

impl RegistryKey {
    /// A value that is not empty; Windows does not look at the case of the
    /// names (GOG writes both `path` and `PATH`).
    fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
    }
}

/// Where the launchers of this computer wrote their games.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherPlaces {
    /// `HKLM\SOFTWARE\GOG.com\Games\*`.
    pub gog: Vec<RegistryKey>,
    /// `HKLM\SOFTWARE\Ubisoft\Launcher\Installs\*`.
    pub ubisoft: Vec<RegistryKey>,
    /// `HKLM\SOFTWARE\EA Games\*`.
    pub ea: Vec<RegistryKey>,
    /// The list of installed programs of Windows.
    pub uninstall: Vec<RegistryKey>,
    /// The `Data` folder of the Epic Games Launcher.
    pub epic_data: Option<String>,
    /// The Playnite program, wherever it is.
    pub playnite: Option<String>,
    /// The drives (`C:\`), for the Xbox games.
    pub drives: Vec<String>,
}

/// A game as its store lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoreGame {
    pub id: String,
    pub name: String,
    pub path: String,
}

/// GOG: one key for each game and each add-on. An add-on names its game in
/// `dependsOn`.
pub(crate) fn gog(places: &LauncherPlaces, out: &mut LeftOut) -> Vec<StoreGame> {
    let mut games = Vec::new();
    for key in &places.gog {
        let (Some(name), Some(path)) = (key.get("gameName"), key.get("path")) else {
            continue;
        };
        if key.get("dependsOn").is_some() {
            out.add(name, left_out::ADD_ON);
            continue;
        }
        games.push(StoreGame {
            id: key.get("gameID").unwrap_or(&key.name).to_owned(),
            name: name.to_owned(),
            path: path.to_owned(),
        });
    }
    games
}

/// Ubisoft Connect: a key has only the folder. The name is in the list of
/// installed programs (`Uplay Install <id>`), else it is the folder's.
pub(crate) fn ubisoft(places: &LauncherPlaces) -> Vec<StoreGame> {
    let name_of = |id: &str| {
        let key = format!("Uplay Install {id}");
        places
            .uninstall
            .iter()
            .find(|program| program.name.eq_ignore_ascii_case(&key))?
            .get("DisplayName")
    };
    places
        .ubisoft
        .iter()
        .filter_map(|key| {
            let path = host::normpath(key.get("InstallDir")?);
            Some(StoreGame {
                id: key.name.clone(),
                name: name_of(&key.name).map_or_else(|| folder_name(&path), str::to_owned),
                path,
            })
        })
        .collect()
}

/// The EA app (and Origin): the `EA Games` keys, then the installed programs
/// that the EA installer removes. The same game is often in both. The keys
/// `Origin Games\<id>` have no folder and stay after the game is removed:
/// they are not read.
pub(crate) fn ea(places: &LauncherPlaces) -> Vec<StoreGame> {
    let listed = places.ea.iter().map(|key| (key, "Install Dir"));
    let programs = places
        .uninstall
        .iter()
        .filter(|program| {
            program
                .get("UninstallString")
                .is_some_and(|command| command.to_ascii_lowercase().contains("eainstaller"))
        })
        .map(|key| (key, "InstallLocation"));
    let mut games: Vec<StoreGame> = Vec::new();
    for (key, folder) in listed.chain(programs) {
        let Some(path) = key.get(folder).map(host::normpath) else {
            continue;
        };
        if games
            .iter()
            .any(|game| game.path.eq_ignore_ascii_case(&path))
        {
            continue;
        }
        games.push(StoreGame {
            id: key.name.clone(),
            name: key
                .get("DisplayName")
                .map_or_else(|| folder_name(&path), str::to_owned),
            path,
        });
    }
    games
}

/// Epic: one `Manifests\*.item` file (JSON) for each installed thing: games,
/// add-ons, Unreal Engine and its plugins.
pub(crate) fn epic(places: &LauncherPlaces, out: &mut LeftOut) -> Vec<StoreGame> {
    let Some(folder) = &places.epic_data else {
        return Vec::new();
    };
    let manifests = host::join2(folder, "Manifests");
    let mut names = fsx::listdir(&manifests).unwrap_or_default();
    names.retain(|name| name.to_ascii_lowercase().ends_with(".item"));
    names.sort();
    names
        .iter()
        .filter_map(|name| read_json_file(&host::join2(&manifests, name)))
        .filter_map(|item| epic_game(&item, out))
        .collect()
}

fn epic_game(item: &Value, out: &mut LeftOut) -> Option<StoreGame> {
    let text = |key: &str| item.get(key)?.as_str().filter(|text| !text.is_empty());
    let name = text("DisplayName")?;
    let path = text("InstallLocation")?;
    let id = text("AppName").unwrap_or(name);
    if text("MainGameAppName").is_some_and(|main| main != id) {
        out.add(name, left_out::ADD_ON);
        return None;
    }
    // Without the list it is taken: the user sees it before anything is made.
    let is_game = item
        .get("AppCategories")
        .and_then(Value::as_array)
        .is_none_or(|kinds| kinds.iter().any(|kind| kind.as_str() == Some("games")));
    if !is_game {
        out.add(name, left_out::NOT_A_GAME);
        return None;
    }
    if item.get("bIsIncompleteInstall").and_then(Value::as_bool) == Some(true) {
        out.add(name, left_out::NOT_FINISHED);
        return None;
    }
    Some(StoreGame {
        id: id.to_owned(),
        name: name.to_owned(),
        path: path.to_owned(),
    })
}

/// Programs of the Xbox app that are not games.
const XBOX_NOT_GAMES: &[&str] = &["Minecraft Launcher"];

/// Xbox: each drive with games has a `.GamingRoot` file that names their
/// folder; a game is a folder of it with `Content\MicrosoftGame.Config`.
pub(crate) fn xbox(places: &LauncherPlaces, out: &mut LeftOut) -> Vec<StoreGame> {
    let mut games = Vec::new();
    for drive in &places.drives {
        let Ok(root) = std::fs::read(host::join2(drive, ".GamingRoot")) else {
            continue;
        };
        for library in gaming_root(&root) {
            let library = host::join2(drive, &library);
            let mut folders = fsx::listdir(&library).unwrap_or_default();
            folders.sort();
            for folder in folders {
                let path = host::join2(&library, &folder);
                let config = host::join(&path, &["Content", "MicrosoftGame.Config"]);
                let Ok(config) = std::fs::read(config) else {
                    continue;
                };
                let name =
                    xbox_name(&String::from_utf8_lossy(&config)).unwrap_or_else(|| folder.clone());
                if XBOX_NOT_GAMES.contains(&&*name) {
                    out.add(&name, left_out::NOT_A_GAME);
                    continue;
                }
                games.push(StoreGame {
                    id: folder,
                    name,
                    path,
                });
            }
        }
    }
    games
}

/// The folders in a `.GamingRoot` file: `RGBX`, how many they are (u32),
/// then each one in UTF-16 with a zero at the end.
fn gaming_root(bytes: &[u8]) -> Vec<String> {
    let Some(([b'R', b'G', b'B', b'X'], rest)) = bytes.split_first_chunk() else {
        return Vec::new();
    };
    let Some((count, text)) = rest.split_first_chunk() else {
        return Vec::new();
    };
    let count = usize::try_from(u32::from_le_bytes(*count)).unwrap_or(usize::MAX);
    let units: Vec<u16> = text
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    units
        .split(|unit| *unit == 0)
        .take(count)
        .map(String::from_utf16_lossy)
        .filter(|folder| !folder.is_empty())
        .collect()
}

/// `DefaultDisplayName` of the `ShellVisuals` of a `MicrosoftGame.Config`.
/// `None` when it is missing or only points to a resource of the game.
fn xbox_name(config: &str) -> Option<String> {
    let config = without_comments(config);
    let (_, visuals) = config.split_once("<ShellVisuals")?;
    let (_, value) = visuals.split_once("DefaultDisplayName")?;
    let value = value.trim_start().strip_prefix('=')?.trim_start();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (name, _) = value[1..].split_once(quote)?;
    let name = name
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let name = name.trim();
    (!name.is_empty() && !name.starts_with("ms-resource:")).then(|| name.to_owned())
}

/// The examples in the comments of the file have names too.
fn without_comments(xml: &str) -> String {
    let mut text = String::new();
    let mut rest = xml;
    while let Some((before, after)) = rest.split_once("<!--") {
        text.push_str(before);
        rest = after.split_once("-->").map_or("", |(_, after)| after);
    }
    text.push_str(rest);
    text
}

fn folder_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, values: &[(&str, &str)]) -> RegistryKey {
        RegistryKey {
            name: name.to_owned(),
            values: values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    fn names(games: &[StoreGame]) -> Vec<&str> {
        games.iter().map(|game| &*game.name).collect()
    }

    /// The keys as GOG really writes them, old and new installers.
    #[test]
    fn gog_reads_both_ways_of_writing_and_skips_add_ons() {
        let places = LauncherPlaces {
            gog: vec![
                key(
                    "2068474256",
                    &[
                        ("gameName", "Blasphemous"),
                        ("gameID", "2068474256"),
                        ("path", r"E:\Blasphemous"),
                        ("dependsOn", ""),
                    ],
                ),
                key(
                    "1772598132",
                    &[
                        ("gameName", "Blasphemous - Skin"),
                        ("path", r"E:\Blasphemous"),
                        ("dependsOn", "2068474256"),
                    ],
                ),
                key(
                    "1207659118",
                    &[("GAMENAME", "Hotline Miami"), ("PATH", r"E:\Hotline Miami")],
                ),
                key("1", &[("gameName", "No folder")]),
            ],
            ..LauncherPlaces::default()
        };
        let mut out = LeftOut::default();
        let games = gog(&places, &mut out);
        assert_eq!(names(&games), ["Blasphemous", "Hotline Miami"]);
        assert_eq!(games[1].id, "1207659118");
        assert_eq!(
            out.lines(),
            ["Left out 1 item, an add-on of another game: Blasphemous - Skin"]
        );
    }

    #[test]
    fn ubisoft_takes_the_name_from_the_installed_programs() {
        let places = LauncherPlaces {
            ubisoft: vec![
                key("720", &[("InstallDir", "D:/Ubisoft/games/ACU/")]),
                key("46", &[("InstallDir", "D:/Ubisoft/games/Far Cry 3/")]),
                key("5", &[("Language", "en-US")]),
            ],
            uninstall: vec![key(
                "Uplay Install 720",
                &[("DisplayName", "Assassin's Creed Unity")],
            )],
            ..LauncherPlaces::default()
        };
        let games = ubisoft(&places);
        assert_eq!(names(&games), ["Assassin's Creed Unity", "Far Cry 3"]);
    }

    #[test]
    fn ea_joins_its_keys_and_the_installed_programs() {
        let installer =
            r#""C:\Program Files\Common Files\EAInstaller\X\Cleanup.exe" uninstall_app"#;
        let places = LauncherPlaces {
            ea: vec![key(
                "Dead Space",
                &[
                    ("DisplayName", "Dead Space"),
                    ("Install Dir", r"C:\EA\Dead Space"),
                ],
            )],
            uninstall: vec![
                key(
                    "{1}",
                    &[
                        ("DisplayName", "Dead Space Remake"),
                        ("InstallLocation", r"C:\EA\Dead Space"),
                        ("UninstallString", installer),
                    ],
                ),
                key(
                    "{2}",
                    &[
                        ("DisplayName", "Peggle"),
                        ("InstallLocation", r"C:\EA\Peggle"),
                        ("UninstallString", installer),
                    ],
                ),
                key(
                    "{3}",
                    &[
                        ("DisplayName", "Audacity"),
                        ("InstallLocation", r"C:\Audacity"),
                        ("UninstallString", r"C:\Audacity\unins000.exe"),
                    ],
                ),
            ],
            ..LauncherPlaces::default()
        };
        assert_eq!(names(&ea(&places)), ["Dead Space", "Peggle"]);
    }

    #[test]
    fn epic_reads_the_manifests_of_games_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let manifests = dir.path().join("Manifests");
        std::fs::create_dir(&manifests).expect("mkdir");
        let write = |file: &str, json: &str| {
            std::fs::write(manifests.join(file), json).expect("write");
        };
        write(
            "a.item",
            "\u{feff}{\"DisplayName\": \"Hades\", \"InstallLocation\": \"D:\\\\Hades\", \
             \"AppName\": \"Min\", \"MainGameAppName\": \"Min\", \
             \"AppCategories\": [\"public\", \"games\", \"applications\"]}",
        );
        write(
            "b.item",
            r#"{"DisplayName": "Extra", "InstallLocation": "D:\\Hades", "AppName": "X",
                "MainGameAppName": "Min", "AppCategories": ["addons"]}"#,
        );
        write(
            "c.item",
            r#"{"DisplayName": "Unreal Engine", "InstallLocation": "D:\\UE", "AppName": "UE_5.4",
                "AppCategories": ["public", "engines"]}"#,
        );
        write(
            "d.item",
            r#"{"DisplayName": "Half", "InstallLocation": "D:\\Half", "AppName": "H",
                "AppCategories": ["games"], "bIsIncompleteInstall": true}"#,
        );
        write("e.item", "{ broken");
        write("f.mancpn", "{}");
        let places = LauncherPlaces {
            epic_data: Some(dir.path().to_string_lossy().into_owned()),
            ..LauncherPlaces::default()
        };
        let mut out = LeftOut::default();
        let games = epic(&places, &mut out);
        assert_eq!(names(&games), ["Hades"]);
        assert_eq!(games[0].id, "Min");
        assert_eq!(out.lines().len(), 3);
    }

    fn root_file(folders: &[&str]) -> Vec<u8> {
        let mut bytes = b"RGBX".to_vec();
        bytes.extend(u32::try_from(folders.len()).expect("few").to_le_bytes());
        for folder in folders {
            bytes.extend(folder.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        bytes
    }

    #[test]
    fn gaming_root_file() {
        assert_eq!(gaming_root(&root_file(&["XboxGames"])), ["XboxGames"]);
        assert_eq!(gaming_root(&root_file(&["Xbox", "More"])), ["Xbox", "More"]);
        assert_eq!(gaming_root(b"RGBX\x01"), Vec::<String>::new());
        assert_eq!(gaming_root(b"other file"), Vec::<String>::new());
        // More folders announced than written: what is there.
        assert_eq!(gaming_root(b"RGBX\xff\xff\xff\xffA\0"), ["A"]);
    }

    #[test]
    fn xbox_reads_the_name_the_game_shows() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join(".GamingRoot"), root_file(&["XboxGames"])).expect("root");
        let add = |folder: &str, config: &str| {
            let content = dir.path().join("XboxGames").join(folder).join("Content");
            std::fs::create_dir_all(&content).expect("mkdir");
            std::fs::write(content.join("MicrosoftGame.Config"), config).expect("config");
        };
        add(
            "A",
            r#"<Game><!-- <ShellVisuals DefaultDisplayName="Example"/> -->
               <ShellVisuals DefaultDisplayName = "Ori &amp; Friends" Description="x"/></Game>"#,
        );
        add(
            "Sea of Thieves",
            r#"<Game><ShellVisuals DefaultDisplayName="ms-resource:Name"/></Game>"#,
        );
        add(
            "Launcher",
            r#"<Game><ShellVisuals DefaultDisplayName="Minecraft Launcher"/></Game>"#,
        );
        std::fs::create_dir_all(dir.path().join("XboxGames/GameSave/wgs")).expect("mkdir");
        let places = LauncherPlaces {
            drives: vec![dir.path().to_string_lossy().into_owned()],
            ..LauncherPlaces::default()
        };
        let games = xbox(&places, &mut LeftOut::default());
        assert_eq!(names(&games), ["Ori & Friends", "Sea of Thieves"]);
    }
}
