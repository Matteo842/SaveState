//! Xenia and Xenia Canary (Xbox 360): one fork family, the differences are
//! data ([`VARIANTS`]).
//!
//! Where Xenia keeps its data, as it decides itself (`xenia_main.cc`,
//! `config.cc`, `filesystem_*.cc`):
//! - the storage root: the executable's folder when `portable.txt` is next
//!   to it (Canary on Windows: always, its `--portable` flag defaults to
//!   true there), else `Documents\Xenia` on Windows (the real `Documents`,
//!   then `~\Documents`) and `$XDG_DATA_HOME/Xenia` (default
//!   `~/.local/share/Xenia`) on Linux. Xenia does not run on macOS. The
//!   executable's folder counts here when it has `portable.txt`, a settings
//!   file or a `content` folder (Canary writes its settings file there on
//!   the first start);
//! - the settings file in the storage root: `xenia.config.toml` (Xenia) or
//!   `xenia-canary.config.toml` (Canary); `[Storage] content_root` moves the
//!   saves (relative: to the storage root), and Canary also honours
//!   `[Storage] storage_root` there;
//! - the saves: `content` in the storage root (always looked at too, saves
//!   left there).
//!
//! 3.x looked at `content` next to the executable, then
//! `%APPDATA%\Xenia\content` (Linux and macOS `$XDG_CONFIG_HOME/xenia`):
//! those places stay in the list, after Xenia's own.
//!
//! Inside a content folder (`content_manager.cc`):
//! - Canary: `<XUID>/<title id>/<content type>/<save>`, one `<XUID>` (16
//!   hex digits) per Xbox profile; `0000000000000000` holds the content of
//!   no profile (downloads, title updates) and is skipped, as in 3.x. Canary
//!   lists a save only when its header file
//!   `<title id>/Headers/<content type>/<save>.header` exists, so `Headers`
//!   is backed up too;
//! - Xenia: `<title id>/<content type>/<save>` (no profiles, no headers).
//!
//! A game is one `<title id>` folder of one profile: its saves
//! (`00000001`, saved games) and `Headers`. Downloads, title updates and
//! the other content types are not saves and are left out. The Xbox 360
//! profile itself (title `FFFE07D1`, the dashboard, type `00010000`:
//! gamertag, achievements) is left out too, as 3.x did on purpose (it
//! skipped the folder named like the profile).
//!
//! Names: the Xbox 360 title database (converted from 3.x), else the
//! title name in a save's header file (Canary writes the game's name
//! there), else the title id (as in 3.x). The same title in more than one
//! place (two profiles, two content folders) gives one entry each, labelled
//! with the profile's XUID, so the GUI shows them as one game with folders
//! to choose from. The user reads which Xenia the folder is of and, when
//! Canary has more than one profile, its number: the gamertag is only in
//! the profile's `Account` file, encrypted with a key of the console.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{names, notes, places, saves, titles, toml, win_registry};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan, Place};

/// The Xenia adapter of the registry (Xenia and Xenia Canary share the key
/// `xenia`).
pub struct Xenia;

pub static XENIA: Xenia = Xenia;

/// What differs between the members of the family.
pub struct Variant {
    pub name: &'static str,
    /// The settings file in the storage root.
    pub config_file: &'static str,
    /// The settings file may move the storage root (`[Storage]
    /// storage_root`); upstream Xenia reads it only from the command line.
    pub config_moves_storage_root: bool,
}

/// The family, upstream first.
pub const VARIANTS: [Variant; 2] = [
    Variant {
        name: "Xenia",
        config_file: "xenia.config.toml",
        config_moves_storage_root: false,
    },
    Variant {
        name: "Xenia Canary",
        config_file: "xenia-canary.config.toml",
        config_moves_storage_root: true,
    },
];

/// The file that makes a Xenia build portable.
const PORTABLE_MARKER: &str = "portable.txt";
/// The folder name of the standard storage root.
const FOLDER: &str = "Xenia";
/// The content folder in a storage root.
const CONTENT: &str = "content";
/// The table of the storage settings.
const STORAGE_TABLE: &str = "Storage";
/// The content of no Xbox profile (downloads, title updates).
const NO_PROFILE: &str = "0000000000000000";
/// The content type of saved games (`XContentType::kSavedGame`).
const SAVED_GAME: &str = "00000001";
/// The folder of the header files of a title (Canary).
const HEADERS: &str = "Headers";
/// Where Xenia Canary writes the title name in a header file (an Xbox 360
/// content package header: `XContentMetadata::title_name_raw`, 64 UTF-16
/// big-endian characters).
const HEADER_TITLE_NAME: usize = 0x1691;
const HEADER_TITLE_LEN: usize = 0x80;
/// The package kinds a header may have (`CON `, `LIVE`, `PIRS`).
const HEADER_MAGICS: [&[u8; 4]; 3] = [b"CON ", b"LIVE", b"PIRS"];

/// The storage roots, Xenia's own first, then the places 3.x used (each
/// real folder once, only those that exist).
fn storage_roots(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe_dir {
        let portable = dir.join(PORTABLE_MARKER).is_file()
            || VARIANTS.iter().any(|v| dir.join(v.config_file).is_file())
            || dir.join(CONTENT).is_dir();
        if portable {
            out.push(dir.to_path_buf());
        }
    }
    match ctx.os {
        Os::Windows => {
            if let Some(documents) = win_registry::get(ctx, win_registry::DOCUMENTS)
                .and_then(|v| places::path_from_config(ctx, &v))
            {
                out.push(documents.join(FOLDER));
            }
            out.extend(places::home(ctx).map(|h| h.join("Documents").join(FOLDER)));
            // 3.x.
            out.extend(
                ctx.environ
                    .get_non_empty("APPDATA")
                    .map(|a| Path::new(a).join(FOLDER)),
            );
        }
        Os::Linux => {
            out.extend(places::xdg_data_home(ctx).map(|d| d.join(FOLDER)));
            // 3.x.
            out.extend(places::xdg_config_home(ctx).map(|c| c.join("xenia")));
        }
        // 3.x (Xenia has no macOS build).
        Os::MacOs => out.extend(places::xdg_config_home(ctx).map(|c| c.join("xenia"))),
    }
    places::existing(out)
}

/// A path from a Xenia settings file (written with `/`): a full path as it
/// is, else relative to `base`. `None` when empty.
fn setting_path(ctx: &EmuContext, base: &Path, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let path = places::path_from_config(ctx, value)
        .unwrap_or_else(|| places::join_rel(base, &value.replace('\\', "/")));
    notes::named_in_settings(&path);
    Some(path)
}

/// The content folders of one storage root: the ones its settings files
/// name, then `content`.
fn content_dirs(root: &Path, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for variant in &VARIANTS {
        let file = root.join(variant.config_file);
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        notes::settings(&file);
        let setting = |key: &str| toml::string(&text, STORAGE_TABLE, key);
        let base = if variant.config_moves_storage_root {
            setting("storage_root")
                .and_then(|v| places::path_from_config(ctx, &v))
                .unwrap_or_else(|| root.to_path_buf())
        } else {
            root.to_path_buf()
        };
        out.push(
            setting("content_root")
                .and_then(|v| setting_path(ctx, &base, &v))
                .unwrap_or_else(|| base.join(CONTENT)),
        );
    }
    out.push(root.join(CONTENT));
    out
}

/// The title name in a Canary header file, when it has one.
pub fn header_title(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    if !HEADER_MAGICS.iter().any(|m| data.starts_with(*m)) {
        return None;
    }
    let raw = data.get(HEADER_TITLE_NAME..HEADER_TITLE_NAME + HEADER_TITLE_LEN)?;
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_be_bytes(pair))
        .take_while(|&u| u != 0)
        .collect();
    let name = names::clean_title(&String::from_utf16_lossy(&units));
    (!name.is_empty()).then_some(name)
}

/// A header file as Xenia Canary writes it (`CON ` package, saved game),
/// with `title` as the game's name. For tests and fixtures.
pub fn header_bytes(title: &str) -> Vec<u8> {
    let mut data = vec![0u8; 0xA000];
    data[..4].copy_from_slice(b"CON ");
    // Content type 1 (saved game) and metadata version 2.
    data[0x344..0x348].copy_from_slice(&1u32.to_be_bytes());
    data[0x348..0x34C].copy_from_slice(&2u32.to_be_bytes());
    for (i, unit) in title
        .encode_utf16()
        .take(HEADER_TITLE_LEN / 2 - 1)
        .enumerate()
    {
        let at = HEADER_TITLE_NAME + i * 2;
        data[at..at + 2].copy_from_slice(&unit.to_be_bytes());
    }
    data
}

/// The name of a title: the database, then a header file, then the id.
fn game_name(title_id: &str, headers: Option<&Path>) -> String {
    if let Some(name) = titles::xbox360()
        .get(title_id)
        .map(names::clean_title)
        .filter(|n| !n.is_empty())
    {
        return name;
    }
    headers
        .into_iter()
        .flat_map(|h| saves::subdirs(h).into_iter().map(|(_, dir)| dir))
        .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("header"))
        })
        .find_map(|p| header_title(&p))
        .unwrap_or_else(|| title_id.to_owned())
}

/// One title folder found: which profile (`None`: Xenia without profiles)
/// and the folders of its save.
struct Found {
    title_id: String,
    xuid: Option<String>,
    folders: Vec<PathBuf>,
    headers: Option<PathBuf>,
}

/// The save of one title folder, when it has one.
fn title_save(title_dir: &Path, title_id: &str, xuid: Option<&str>) -> Option<Found> {
    let saves = title_dir.join(SAVED_GAME);
    if !has_files(&saves) {
        notes::left_out(title_dir, notes::NOTHING_INSIDE);
        return None;
    }
    let headers = title_dir.join(HEADERS);
    let headers = headers.is_dir().then_some(headers);
    let mut folders = vec![saves];
    folders.extend(headers.clone());
    Some(Found {
        title_id: title_id.to_ascii_uppercase(),
        xuid: xuid.map(str::to_owned),
        folders,
        headers,
    })
}

/// True when `dir` holds a file, at any depth: a save folder with only
/// empty folders in it is not a save to choose.
fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.file_type().is_ok_and(|kind| {
                if kind.is_dir() {
                    has_files(&entry.path())
                } else {
                    kind.is_file()
                }
            })
        })
    })
}

/// The Xbox profile whose folder holds the save, in Canary's layout
/// (`<XUID>/<title id>/00000001`).
fn profile_of(game: &EmulatorGame) -> Option<String> {
    let folder = game.save_folder.ancestors().nth(2)?;
    let name = folder.file_name()?.to_str()?;
    saves::is_hex_id(name, 16).then(|| name.to_ascii_uppercase())
}

/// Every title folder with a save in a content folder, both layouts.
fn content_saves(content: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for (name, dir) in saves::subdirs(content) {
        if saves::is_hex_id(&name, 16) {
            if name == NO_PROFILE {
                continue;
            }
            for (title_id, title_dir) in saves::subdirs(&dir) {
                if saves::is_hex_id(&title_id, 8) {
                    out.extend(title_save(&title_dir, &title_id, Some(&name)));
                }
            }
        } else if saves::is_hex_id(&name, 8) {
            out.extend(title_save(&dir, &name, None));
        }
    }
    out
}

impl Xenia {
    /// The games found for Xenia and Xenia Canary.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let mut seen = HashSet::new();
        let mut found: Vec<Found> = Vec::new();
        for root in storage_roots(exe_dir, ctx) {
            for content in places::existing(content_dirs(&root, ctx)) {
                for save in content_saves(&content) {
                    if seen.insert(places::same_folder_key(&save.folders[0])) {
                        found.push(save);
                    }
                }
            }
        }
        let mut labels: Vec<(String, String)> = Vec::new();
        let mut games = Vec::new();
        for save in &found {
            let shared = found.iter().filter(|f| f.title_id == save.title_id).count() > 1;
            let folder_label = if shared {
                let base = save.xuid.clone().unwrap_or_else(|| FOLDER.to_owned());
                let mut label = base.clone();
                let mut n = 1;
                while labels.contains(&(save.title_id.clone(), label.clone())) {
                    n += 1;
                    label = format!("{base} ({n})");
                }
                labels.push((save.title_id.clone(), label.clone()));
                label
            } else {
                String::new()
            };
            let mut folders = save.folders.iter().cloned();
            games.push(EmulatorGame {
                emulator: XENIA.key(),
                title_id: save.title_id.clone(),
                game_name: game_name(&save.title_id, save.headers.as_deref()),
                folder_label,
                label_in_name: false,
                save_folder: folders.next().unwrap_or_default(),
                extra_folders: folders.collect(),
            });
        }
        games
    }
}

impl EmulatorAdapter for Xenia {
    fn key(&self) -> &'static str {
        "xenia"
    }

    fn display_name(&self) -> &'static str {
        "Xenia"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(Self::find_games(exe_dir, ctx))
    }

    /// Only Canary has profiles. They are numbered in the order of their
    /// folders, the same for every game of the list.
    fn place(&self, game: &EmulatorGame, games: &[EmulatorGame]) -> Place {
        let [xenia, canary] = &VARIANTS;
        let Some(profile) = profile_of(game) else {
            return Place::emulator(xenia.name);
        };
        let profiles: BTreeSet<String> = games.iter().filter_map(profile_of).collect();
        let number = profiles.iter().position(|one| *one == profile);
        Place {
            profile: number
                .filter(|_| profiles.len() > 1)
                .and_then(|at| u32::try_from(at + 1).ok()),
            ..Place::emulator(canary.name)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    fn summary(games: &[EmulatorGame]) -> Vec<(String, String, Vec<PathBuf>)> {
        games
            .iter()
            .map(|g| {
                (
                    g.display_name(),
                    g.folder_label.clone(),
                    g.folders().cloned().collect(),
                )
            })
            .collect()
    }

    #[test]
    fn canary_portable_saves_and_headers() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("canary");
        write(&exe.join("xenia_canary.exe"), b"");
        write(&exe.join("xenia-canary.config.toml"), b"[Storage]\n");
        let user = exe.join("content/B13EBABEBABEBABE");
        write(&user.join("4D5307E6/00000001/SaveGame/data.bin"), b"halo");
        write(
            &user.join("4D5307E6/Headers/00000001/SaveGame.header"),
            &header_bytes("Halo 3"),
        );
        write(
            &user.join("FFFE07D1/00010000/B13EBABEBABEBABE/Account"),
            b"acct",
        );
        // Downloads and title updates: no profile, not saves.
        write(
            &exe.join("content/0000000000000000/4D5307E6/00000002/dlc/x"),
            b"dlc",
        );
        // A title folder with only a title update: no save.
        write(&user.join("545407F2/000B0000/tu/x"), b"tu");
        let games = Xenia::find_games(Some(&exe), &windows(tmp.path()));
        assert_eq!(
            summary(&games),
            [(
                "Halo 3".to_owned(),
                String::new(),
                vec![
                    user.join("4D5307E6/00000001"),
                    user.join("4D5307E6/Headers")
                ]
            ),]
        );
        assert_eq!(games[0].title_id, "4D5307E6");
        assert_eq!(games[0].id(), "4D5307E6");
    }

    #[test]
    fn documents_without_profiles_and_name_from_the_header() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let content = tmp.path().join("home/Documents/Xenia/content");
        write(&content.join("4D530919/00000001/save/x"), b"halo 4");
        // Not in the database: the header gives the name, else the id.
        write(&content.join("ABCD1234/00000001/s/x"), b"x");
        write(
            &content.join("ABCD1234/Headers/00000001/s.header"),
            &header_bytes("Homebrew  Game"),
        );
        write(&content.join("ABCD9999/00000001/s/x"), b"x");
        // No `portable.txt`, settings or `content`: the folder is not used.
        let exe = tmp.path().join("xenia");
        write(&exe.join("xenia.exe"), b"");
        write(&exe.join("saves/ABCD0000/00000001/s/x"), b"x");
        let games = Xenia::find_games(Some(&exe), &windows(tmp.path()));
        let names: Vec<String> = games.iter().map(EmulatorGame::display_name).collect();
        assert_eq!(names, ["Halo 4", "Homebrew Game", "ABCD9999"]);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn content_root_from_the_settings_and_canary_storage_root() {
        content_and_storage_root(windows);
    }

    #[test]
    fn linux_content_root_from_the_settings_and_canary_storage_root() {
        content_and_storage_root(|root| EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", root.join("home").to_str().expect("utf-8"))]),
        });
    }

    /// Both settings next to the executable, under the rules of `system`
    /// (an executable's folder with `portable.txt` or a settings file is a
    /// storage root on Windows and Linux).
    fn content_and_storage_root(system: fn(&Path) -> EmuContext) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("xenia");
        write(&exe.join("portable.txt"), b"");
        write(
            &exe.join("xenia.config.toml"),
            b"[Storage]\ncache_root = ''\ncontent_root = 'my saves'  # Root path\n",
        );
        write(&exe.join("my saves/4D5307E6/00000001/a/x"), b"x");
        let canary = tmp.path().join("canary");
        let moved = tmp.path().join("moved root");
        write(
            &canary.join("xenia-canary.config.toml"),
            format!(
                "[Storage]\nstorage_root = '{}'\n",
                moved.to_str().expect("utf-8").replace('\\', "/")
            )
            .as_bytes(),
        );
        write(
            &moved.join("content/B13EBABEBABEBABE/4D530919/00000001/a/x"),
            b"x",
        );
        let ctx = system(tmp.path());
        let names = |exe: &Path| -> Vec<String> {
            Xenia::find_games(Some(exe), &ctx)
                .iter()
                .map(EmulatorGame::display_name)
                .collect()
        };
        assert_eq!(names(&exe), ["Halo 3"]);
        assert_eq!(names(&canary), ["Halo 4"]);
    }

    #[test]
    fn two_profiles_are_two_labelled_entries() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("canary");
        for user in ["B13EBABEBABEBABE", "E03000000000ABCD"] {
            write(
                &exe.join(format!("content/{user}/4D5307E6/00000001/s/x")),
                b"x",
            );
        }
        let games = Xenia::find_games(Some(&exe), &windows(tmp.path()));
        let labels: Vec<(String, String)> =
            games.iter().map(|g| (g.display_name(), g.id())).collect();
        assert_eq!(
            labels,
            [
                ("Halo 3".to_owned(), "4D5307E6_B13EBABEBABEBABE".to_owned()),
                ("Halo 3".to_owned(), "4D5307E6_E03000000000ABCD".to_owned()),
            ]
        );
    }

    #[test]
    fn linux_xdg_data_home() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", tmp.path().to_str().expect("utf-8"))]),
        };
        let save = tmp
            .path()
            .join(".local/share/Xenia/content/4D5307E6/00000001");
        write(&save.join("s/x"), b"x");
        let games = Xenia::find_games(None, &ctx);
        assert_eq!(
            summary(&games),
            [("Halo 3".to_owned(), String::new(), vec![save])]
        );
    }

    #[test]
    fn header_title_needs_a_package_header() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let good = tmp.path().join("a.header");
        let bad = tmp.path().join("b.header");
        fs::write(&good, header_bytes("Ünïcode ゲーム")).expect("write");
        let mut data = header_bytes("x");
        data[..4].copy_from_slice(b"NOPE");
        fs::write(&bad, data).expect("write");
        assert_eq!(header_title(&good).as_deref(), Some("Ünïcode ゲーム"));
        assert_eq!(header_title(&bad), None);
    }
}
