//! Which games of the list have saves on this computer, and in which
//! folder. Reads only.
//!
//! A path of the list names files or a folder with wildcards; a profile
//! needs one folder. It is the last one before the first wildcard or the
//! number of the user (`<winAppData>/Game/<storeUserId>/*.sav` gives
//! `...\Game`), never a folder that many games share (`My Games`).
//!
//! A game bought outside Steam often runs with a replacement of the Steam
//! library, which writes the saves in a folder named like the game's Steam
//! number ([`numbered_places`]): the list tells which game it is.
//!
//! When a game has saves in more than one place, the place written last is
//! the one in use.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ss_log::{Work, count};

use super::disk::{Disk, compared, is_pattern, newest_file};
use super::{ListedGame, name_key};
use crate::installed::{InstalledGame, Store};
use crate::left_out::{self, LeftOut};
use crate::py::Environ;

/// A folder that this many games of the list go through is of none of them.
const SHARED_BY: usize = 4;

/// The places a path with more than one match may add.
const MOST_PLACES: usize = 8;

/// A game and the folder of its saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSaves {
    /// The name in the list.
    pub name: String,
    pub steam_id: Option<String>,
    /// The folder (or the only file) with the saves; it exists.
    pub path: String,
}

/// What [`find`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// For each installed game, what the list says about it: its name
    /// there, and the folder when it has saves.
    pub installed: Vec<Option<ListedInstalled>>,
    /// The games no launcher has, by name.
    pub others: Vec<GameSaves>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedInstalled {
    pub name: String,
    pub path: Option<String>,
}

/// Looks for the saves of the `installed` games, then for the ones of every
/// other game of the list. `not_games` are names that the list has and that
/// are left out (the emulators, which SaveState knows better).
pub fn find(
    list: &[ListedGame],
    installed: &[InstalledGame],
    not_games: &[&str],
    steam_path: Option<&str>,
    environ: &Environ,
) -> Found {
    let work = Work::start("looking for the save folders of the list");
    let mut finder = Finder {
        places: Places::of(environ, steam_path),
        disk: Disk::default(),
    };
    let mut out = LeftOut::default();
    let names = Names::of(list);
    let of_installed: Vec<Option<usize>> = installed.iter().map(|game| names.find(game)).collect();

    // Every place of every game first: only then it is known which folders
    // are shared.
    let mut places: Vec<(usize, Option<usize>, Vec<PathBuf>)> = Vec::new();
    let mut taken = HashSet::new();
    for (at, (game, listed)) in installed.iter().zip(&of_installed).enumerate() {
        if let Some(listed) = *listed {
            taken.insert(listed);
            let found = finder.places_of(&list[listed], Some(&game.path));
            places.push((listed, Some(at), found));
        }
    }
    let not_games: HashSet<String> = not_games.iter().map(|name| name_key(name)).collect();
    for (at, game) in list.iter().enumerate() {
        if taken.contains(&at) {
            continue;
        }
        let found = finder.places_of(game, None);
        if found.is_empty() {
            continue;
        }
        if not_games.contains(&name_key(&game.name)) {
            out.add(&game.name, left_out::EMULATOR_SAVES);
            continue;
        }
        places.push((at, None, found));
    }
    let shared = finder.shared(list, &places);

    let mut found = Found {
        installed: of_installed
            .iter()
            .map(|listed| {
                listed.map(|at| ListedInstalled {
                    name: list[at].name.clone(),
                    path: None,
                })
            })
            .collect(),
        others: Vec::new(),
    };
    let mut others = Vec::new();
    let mut named_by: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (listed, at, candidates) in places {
        let game = &list[listed];
        for path in &candidates {
            named_by.entry(key(path)).or_default().push(listed);
        }
        let Some(path) = in_use(game, candidates, &shared, &mut out) else {
            continue;
        };
        match at {
            Some(at) => {
                if let Some(known) = &mut found.installed[at] {
                    known.path = Some(crate::fsx::to_string(&path));
                }
            }
            None => others.push((listed, path)),
        }
    }
    let of_launchers: HashSet<PathBuf> = found
        .installed
        .iter()
        .flatten()
        .filter_map(|known| known.path.as_deref())
        .map(|path| key(Path::new(path)))
        .collect();
    found.others = one_for_each_folder(list, others, &of_launchers, &named_by, &mut out);
    out.log();
    tracing::info!(
        "The list has {}; saves found for {} of the launchers and {} more (in {})",
        count(list.len(), "game"),
        count(
            found
                .installed
                .iter()
                .flatten()
                .filter(|known| known.path.is_some())
                .count(),
            "game"
        ),
        count(found.others.len(), "game"),
        work.took()
    );
    found
}

/// What a launcher calls a game and what the list does.
const OTHER_NAMES: [(&str, &str); 1] = [("Minecraft for Windows", "Minecraft: Bedrock Edition")];

/// The games of the list by Steam number and by name.
struct Names<'a> {
    list: &'a [ListedGame],
    steam: HashMap<&'a str, usize>,
    by_name: HashMap<String, usize>,
    /// By install folder; `None` when more games use the same name.
    folders: HashMap<String, Option<usize>>,
}

impl<'a> Names<'a> {
    fn of(list: &'a [ListedGame]) -> Self {
        let mut found = Self {
            list,
            steam: HashMap::new(),
            by_name: HashMap::new(),
            folders: HashMap::new(),
        };
        for (at, game) in list.iter().enumerate() {
            if let Some(id) = &game.steam_id {
                found.steam.entry(id).or_insert(at);
            }
            // Of two games with one name, the one with the saves.
            let known = found.by_name.entry(name_key(&game.name)).or_insert(at);
            if list[*known].saves.is_empty() && !game.saves.is_empty() {
                *known = at;
            }
            for folder in &game.folders {
                found
                    .folders
                    .entry(name_key(folder))
                    .and_modify(|known| {
                        if *known != Some(at) {
                            *known = None;
                        }
                    })
                    .or_insert(Some(at));
            }
        }
        found
    }

    fn find(&self, game: &InstalledGame) -> Option<usize> {
        if game.store == Store::Steam
            && let Some(at) = self.steam.get(game.id.as_str())
        {
            return Some(*at);
        }
        let by_name = |name: &str| {
            let other = OTHER_NAMES.iter().find(|(launcher, _)| *launcher == name);
            let name = other.map_or(name, |(_, listed)| listed);
            self.by_name.get(&name_key(name)).copied()
        };
        if let Some(at) = by_name(&game.name) {
            return Some(at);
        }
        // Playnite calls a game added by hand like its program ("Game"):
        // the folder says more.
        let folder = Path::new(&game.path).file_name()?.to_string_lossy();
        if name_key(&folder).chars().count() < 4 {
            return None;
        }
        let at = match self.folders.get(&name_key(&folder)) {
            Some(known) => *known,
            None => by_name(&folder),
        }?;
        tracing::debug!("'{}' is '{}' of the list", game.name, self.list[at].name);
        Some(at)
    }
}

/// Where the placeholders of the list are on this computer.
struct Places {
    roots: HashMap<&'static str, Vec<PathBuf>>,
    user_name: String,
    /// The folders with one folder for each Steam number.
    numbered: Vec<PathBuf>,
}

impl Places {
    fn of(environ: &Environ, steam_path: Option<&str>) -> Self {
        let folder = |name: &str| environ.get_non_empty(name).map(PathBuf::from);
        let home = folder(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let below = |parts: &[&str]| -> Option<PathBuf> {
            home.as_ref().map(|home| {
                parts
                    .iter()
                    .fold(home.clone(), |path, part| path.join(part))
            })
        };
        let roots: Vec<(&str, Vec<Option<PathBuf>>)> = if cfg!(windows) {
            vec![
                ("<winAppData>", vec![folder("APPDATA")]),
                ("<winLocalAppData>", vec![folder("LOCALAPPDATA")]),
                (
                    "<winLocalAppDataLow>",
                    vec![below(&["AppData", "LocalLow"])],
                ),
                (
                    "<winDocuments>",
                    vec![below(&["Documents"]), below(&["OneDrive", "Documents"])],
                ),
                ("<winPublic>", vec![folder("PUBLIC")]),
                ("<winProgramData>", vec![folder("ProgramData")]),
            ]
        } else {
            vec![
                (
                    "<xdgData>",
                    vec![folder("XDG_DATA_HOME").or_else(|| below(&[".local", "share"]))],
                ),
                (
                    "<xdgConfig>",
                    vec![folder("XDG_CONFIG_HOME").or_else(|| below(&[".config"]))],
                ),
            ]
        };
        let mut roots: HashMap<&'static str, Vec<PathBuf>> = roots
            .into_iter()
            .map(|(name, folders)| (name, folders.into_iter().flatten().collect()))
            .collect();
        roots.insert("<home>", home.iter().cloned().collect());
        roots.insert(
            "<root>",
            steam_path.map(PathBuf::from).into_iter().collect(),
        );
        Self {
            roots,
            user_name: home
                .as_deref()
                .and_then(Path::file_name)
                .map_or_default(|name| name.to_string_lossy().into_owned()),
            numbered: numbered_places(environ),
        }
    }
}

/// The folders where the replacements of the Steam library keep the saves,
/// one folder for each Steam number.
fn numbered_places(environ: &Environ) -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let below = |root: &str, folders: &[&str]| -> Vec<PathBuf> {
        environ.get_non_empty(root).map_or_default(|root| {
            let folder = |path: &&str| path.split('/').fold(PathBuf::from(root), |p, f| p.join(f));
            folders.iter().map(folder).collect()
        })
    };
    let mut places = below(
        "APPDATA",
        &[
            "Goldberg SteamEmu Saves",
            "GSE Saves",
            "SmartSteamEmu",
            "EMPRESS",
        ],
    );
    places.extend(below(
        "PUBLIC",
        &[
            "Documents/Steam/CODEX",
            "Documents/Steam/RUNE",
            "Documents/OnlineFix",
            "Documents/EMPRESS",
        ],
    ));
    places
}

/// The folders of a numbered place that hold the saves; the others are
/// achievements and settings.
const NUMBERED_SAVES: [&str; 2] = ["remote", "Saves"];

struct Finder {
    places: Places,
    disk: Disk,
}

/// A path of the list, ready to be looked for.
struct Pattern {
    root: PathBuf,
    parts: Vec<String>,
}

impl Finder {
    /// The paths of `game` that are on the disk, one folder for each.
    /// `base` is its install folder, when it is known.
    fn places_of(&mut self, game: &ListedGame, base: Option<&str>) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = Vec::new();
        let mut add = |path: PathBuf| {
            if !found.iter().any(|known| key(known) == key(&path)) {
                found.push(path);
            }
        };
        for save in &game.saves {
            for pattern in patterns(&self.places, game, save, base) {
                let matches = self.disk.matches(&pattern.root, &pattern.parts);
                folders(&pattern, &matches).into_iter().for_each(&mut add);
            }
        }
        if let Some(id) = &game.steam_id {
            for place in &self.places.numbered {
                for saves in NUMBERED_SAVES {
                    let parts = [id.clone(), saves.to_owned()];
                    let matches = self.disk.matches(place, &parts);
                    for (path, _) in matches {
                        add(path);
                    }
                }
            }
        }
        found
    }

    /// The folders, among the ones found, that belong to no game: the user
    /// folders, what is above them, and the ones many games go through.
    fn shared(
        &self,
        list: &[ListedGame],
        places: &[(usize, Option<usize>, Vec<PathBuf>)],
    ) -> HashSet<PathBuf> {
        let found: HashSet<PathBuf> = places
            .iter()
            .flat_map(|(_, _, paths)| paths)
            .map(|path| key(path))
            .collect();
        let mut shared: HashSet<PathBuf> = self
            .places
            .roots
            .values()
            .flatten()
            .flat_map(|root| root.ancestors())
            .map(key)
            .collect();
        let mut games: HashMap<&PathBuf, HashSet<usize>> = HashMap::new();
        for (at, game) in list.iter().enumerate() {
            for save in &game.saves {
                for pattern in patterns(&self.places, game, save, None) {
                    let mut path = pattern.root;
                    for part in pattern.parts.iter().take_while(|part| !is_pattern(part)) {
                        path.push(part);
                        if let Some(folder) = found.get(&key(&path)) {
                            games.entry(folder).or_default().insert(at);
                        }
                    }
                }
            }
        }
        shared.extend(
            games
                .into_iter()
                .filter(|(_, games)| games.len() >= SHARED_BY)
                .map(|(folder, _)| folder.clone()),
        );
        shared
    }
}

/// `save` with the folders of this computer; none when it cannot be looked
/// for (a placeholder with no value, a path that goes up).
fn patterns(places: &Places, game: &ListedGame, save: &str, base: Option<&str>) -> Vec<Pattern> {
    // A few pages have the user folder written out.
    let written_out = save.strip_prefix("C:/Users/<osUserName>/");
    let save = written_out.map_or_else(|| save.to_owned(), |rest| format!("<home>/{rest}"));
    let mut parts = save.split('/').filter(|part| !part.is_empty());
    let roots = match parts.next() {
        Some("<base>") => base.map(PathBuf::from).into_iter().collect(),
        Some(root) => places.roots.get(root).cloned().unwrap_or_default(),
        None => return Vec::new(),
    };
    if roots.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in parts {
        // `**` is "in any folder below": the ones before it are enough.
        if part == "**" {
            break;
        }
        if part == "." || part == ".." || part.contains(['\\', ':']) {
            return Vec::new();
        }
        let mut part = part
            .replace("<storeUserId>", "*")
            .replace("<osUserName>", &places.user_name);
        if part.contains("<storeGameId>") {
            let Some(id) = &game.steam_id else {
                return Vec::new();
            };
            part = part.replace("<storeGameId>", id);
        }
        if part.contains('<') {
            return Vec::new();
        }
        out.push(part);
    }
    if out.is_empty() {
        return Vec::new();
    }
    roots
        .into_iter()
        .map(|root| Pattern {
            root,
            parts: out.clone(),
        })
        .collect()
}

/// The folders a profile would save for what a path of the list matched.
fn folders(pattern: &Pattern, matches: &[(PathBuf, bool)]) -> Vec<PathBuf> {
    let Some((first, is_dir)) = matches.first() else {
        return Vec::new();
    };
    let folder_of = |path: &Path, is_dir: bool, depth: usize| -> PathBuf {
        // A file alone in a user folder is saved by itself.
        if is_dir || depth <= 1 {
            path.to_owned()
        } else {
            path.parent().unwrap_or(path).to_owned()
        }
    };
    let depth = pattern.parts.len();
    let Some(fixed) = pattern.parts.iter().position(|part| is_pattern(part)) else {
        return vec![folder_of(first, *is_dir, depth)];
    };
    let above = first.ancestors().nth(depth - fixed);
    let mut found: Vec<PathBuf> = Vec::new();
    // The folder before the wildcards; if it turns out to be shared, the
    // matches themselves.
    if fixed > 0 {
        found.extend(above.map(Path::to_owned));
    }
    for (path, is_dir) in matches.iter().take(MOST_PLACES) {
        let folder = folder_of(path, *is_dir, depth);
        if !found.contains(&folder) {
            found.push(folder);
        }
    }
    found
}

/// The place of the game that is in use: not shared, with files in it, and
/// written last; the outer one when a place is inside another.
fn in_use(
    game: &ListedGame,
    places: Vec<PathBuf>,
    shared: &HashSet<PathBuf>,
    out: &mut LeftOut,
) -> Option<PathBuf> {
    let own: Vec<PathBuf> = places
        .into_iter()
        .filter(|path| !shared.contains(&key(path)))
        .collect();
    if own.is_empty() {
        out.add(&game.name, left_out::ONLY_SHARED);
        return None;
    }
    let mut best: Option<(SystemTime, &PathBuf)> = None;
    let mut with_files = 0;
    for path in &own {
        let inside = own
            .iter()
            .any(|other| other != path && key(path).starts_with(key(other)));
        if inside {
            continue;
        }
        if let Some(time) = newest_file(path) {
            with_files += 1;
            if best.is_none_or(|(known, _)| time > known) {
                best = Some((time, path));
            }
        }
    }
    let Some((_, path)) = best else {
        out.add(&game.name, left_out::NO_SAVES);
        return None;
    };
    if with_files > 1 {
        tracing::debug!(
            "'{}' has saves in {}, the last written is {}",
            game.name,
            count(with_files, "place"),
            path.display()
        );
    }
    Some(path.clone())
}

/// Two games of the list can name the same folder (a new edition of the
/// game, or only the same word): the one the folder is called like is kept.
/// `named_by` are the games that name each folder, also when they have their
/// saves in another one: then the folder is still theirs.
fn one_for_each_folder(
    list: &[ListedGame],
    found: Vec<(usize, PathBuf)>,
    of_launchers: &HashSet<PathBuf>,
    named_by: &HashMap<PathBuf, Vec<usize>>,
    out: &mut LeftOut,
) -> Vec<GameSaves> {
    let here: HashSet<usize> = found.iter().map(|(at, _)| *at).collect();
    // The most alike, then the ones sold on Steam, then the shortest name
    // (without "Enhanced Edition").
    let order = |at: usize, path: &Path| {
        let game = &list[at];
        (
            likeness(&game.name, path),
            game.steam_id.is_some(),
            std::cmp::Reverse(game.name.chars().count()),
        )
    };
    let mut by_folder: HashMap<PathBuf, (usize, PathBuf)> = HashMap::new();
    for (at, path) in found {
        let folder = key(&path);
        if of_launchers.contains(&folder) {
            out.add(&list[at].name, left_out::SAME_SAVES);
            continue;
        }
        let best = named_by[&folder]
            .iter()
            .filter(|other| here.contains(other))
            .max_by_key(|other| order(**other, &path));
        if best.is_some_and(|best| *best != at) {
            out.add(&list[at].name, left_out::SAME_SAVES);
            continue;
        }
        by_folder.insert(folder, (at, path));
    }
    let mut games: Vec<GameSaves> = by_folder
        .into_values()
        .map(|(at, path)| GameSaves {
            name: list[at].name.clone(),
            steam_id: list[at].steam_id.clone(),
            path: crate::fsx::to_string(&path),
        })
        .collect();
    games.sort_by_cached_key(|game| (game.name.to_lowercase(), game.path.clone()));
    games
}

/// How much `path` is called like the game: a folder with its name, a folder
/// with a part of it, or nothing.
fn likeness(name: &str, path: &Path) -> u8 {
    // "Doom (2016)": the year is only of the list.
    let name = match name.rsplit_once(" (") {
        Some((before, year)) if year.trim_end_matches(')').parse::<u16>().is_ok() => before,
        _ => name,
    };
    let name = name_key(name);
    path.iter()
        .map(|part| {
            let part = name_key(&part.to_string_lossy());
            if part == name {
                return 2;
            }
            let (short, long) = if part.len() < name.len() {
                (&part, &name)
            } else {
                (&name, &part)
            };
            u8::from(short.chars().count() >= 5 && long.contains(short.as_str()))
        })
        .max()
        .unwrap_or(0)
}

/// A path to compare.
fn key(path: &Path) -> PathBuf {
    PathBuf::from(compared(&path.to_string_lossy()))
        .components()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A user folder with these files in it.
    struct Pc(tempfile::TempDir);

    impl Pc {
        fn new(files: &[&str]) -> Self {
            let pc = Self(tempfile::tempdir().expect("temp dir"));
            for file in files {
                pc.write(file, 0);
            }
            pc
        }

        /// Written `hours` after the others.
        fn write(&self, file: &str, hours: u64) {
            let path = self.0.path().join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            let file = std::fs::File::create(path).expect("create");
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(hours * 3600);
            file.set_modified(time).expect("time");
        }

        fn find(&self, list: &[ListedGame], installed: &[InstalledGame]) -> Found {
            let path = |folder: &str| self.0.path().join(folder).display().to_string();
            let (user, public) = (path("user"), path("public"));
            let environ = Environ::from_pairs([
                (if cfg!(windows) { "USERPROFILE" } else { "HOME" }, &*user),
                ("PUBLIC", &*public),
            ]);
            find(list, installed, &["Dolphin"], None, &environ)
        }

        /// What was found, below the user folder.
        fn others(&self, list: &[ListedGame]) -> Vec<(String, String)> {
            self.find(list, &[])
                .others
                .into_iter()
                .map(|game| (game.name, self.short(&game.path)))
                .collect()
        }

        fn short(&self, path: &str) -> String {
            Path::new(path)
                .strip_prefix(self.0.path())
                .expect("below the test folder")
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        }
    }

    fn game(name: &str, saves: &[&str]) -> ListedGame {
        ListedGame {
            name: name.to_owned(),
            steam_id: Some(name.len().to_string()),
            folders: Vec::new(),
            saves: saves.iter().map(|save| (*save).to_owned()).collect(),
        }
    }

    fn found(name: &str, path: &str) -> (String, String) {
        (name.to_owned(), path.to_owned())
    }

    #[test]
    fn the_profile_gets_the_folder_before_the_wildcards() {
        let pc = Pc::new(&[
            "user/A/123/slot.sav",
            "user/B/one.sav",
            "user/C/saves/data.bin",
            "user/D/readme.txt",
        ]);
        let list = [
            game("A", &["<home>/A/<storeUserId>/*.sav"]),
            game("B", &["<home>/B/one.sav"]),
            game(
                "C",
                &[
                    "C:/Users/<osUserName>/C/saves",
                    "<home>/../secret",
                    "<unknown>/x",
                ],
            ),
            game("D", &["<home>/D/*.sav"]),
        ];
        assert_eq!(
            pc.others(&list),
            [
                found("A", "user/A"),
                found("B", "user/B"),
                found("C", "user/C/saves")
            ]
        );
    }

    #[test]
    fn a_folder_of_many_games_is_never_taken() {
        let pc = Pc::new(&["user/Shared/Game 1/a.sav", "user/Shared/loose.sav"]);
        let mut list: Vec<ListedGame> = (1..=5)
            .map(|n| {
                game(
                    &format!("Game {n}"),
                    &[&format!("<home>/Shared/Game {n}/*.sav")],
                )
            })
            .collect();
        list.push(game("Loose", &["<home>/Shared/*.sav"]));
        assert_eq!(pc.others(&list), [found("Game 1", "user/Shared/Game 1")]);
    }

    #[test]
    fn an_empty_folder_is_no_game_and_the_last_written_place_is_the_one_in_use() {
        let pc = Pc::new(&["user/Old/a.sav"]);
        std::fs::create_dir_all(pc.0.path().join("user/Empty")).expect("mkdir");
        pc.write("user/New/a.sav", 5);
        let list = [
            game("Empty", &["<home>/Empty"]),
            game("Moved", &["<home>/New", "<home>/Old"]),
        ];
        assert_eq!(pc.others(&list), [found("Moved", "user/New")]);
    }

    #[test]
    fn one_game_for_each_folder() {
        let pc = Pc::new(&[
            "user/Exodus/a.sav",
            "user/Dungeons/config",
            "user/Mojang/Dungeons/a.sav",
        ]);
        pc.write("user/Mojang/Dungeons/a.sav", 5);
        let list = [
            game("Exodus Enhanced Edition", &["<home>/Exodus"]),
            game("Exodus", &["<home>/Exodus"]),
            game("Aether", &["<home>/Dungeons"]),
            game(
                "Minecraft Dungeons",
                &["<home>/Dungeons", "<home>/Mojang/Dungeons"],
            ),
            game("Dolphin", &["<home>/Exodus"]),
        ];
        assert_eq!(
            pc.others(&list),
            [
                found("Exodus", "user/Exodus"),
                found("Minecraft Dungeons", "user/Mojang/Dungeons")
            ]
        );
    }

    #[test]
    fn the_games_of_the_launchers_get_their_name_and_folder_from_the_list() {
        let pc = Pc::new(&["user/Story/a.sav", "games/Storyteller/saves/b.sav"]);
        let mut storyteller = game("Storyteller", &["<base>/saves"]);
        storyteller.folders = vec!["storyteller".to_owned()];
        let list = [storyteller, game("Tale", &["<home>/Story"])];
        let installed = |id: &str, store, name: &str, folder: &str| InstalledGame {
            store,
            id: id.to_owned(),
            name: name.to_owned(),
            path: pc.0.path().join(folder).display().to_string(),
        };
        let games = [
            // Playnite calls it like its program.
            installed("x", Store::Playnite, "Game", "games/Storyteller"),
            installed("4", Store::Steam, "Tale, renamed", "games/T"),
            installed("9", Store::Gog, "Unknown", "games/U"),
        ];
        let found = pc.find(&list, &games);
        let known: Vec<_> = found
            .installed
            .iter()
            .map(|known| {
                let known = known.as_ref()?;
                Some((
                    known.name.as_str(),
                    known.path.as_deref().map(|path| pc.short(path)),
                ))
            })
            .collect();
        assert_eq!(
            known,
            [
                Some(("Storyteller", Some("games/Storyteller/saves".to_owned()))),
                Some(("Tale", Some("user/Story".to_owned()))),
                None
            ]
        );
        assert_eq!(found.others, []);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_with_the_steam_number_of_a_game() {
        let pc = Pc::new(&[
            "public/Documents/Steam/RUNE/4/remote/save.dat",
            "public/Documents/Steam/RUNE/4/achievements.ini",
            "public/Documents/OnlineFix/6/Stats/achievements.ini",
        ]);
        let list = [game("Four", &[]), game("Sixsix", &[])];
        assert_eq!(
            pc.others(&list),
            [found("Four", "public/Documents/Steam/RUNE/4/remote")]
        );
    }
}
