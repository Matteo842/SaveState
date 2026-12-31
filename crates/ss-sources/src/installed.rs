//! All the installed games of this computer, launcher by launcher, each
//! game once. New in 4.1 ("Find Games", issue 71).
//!
//! A game can be known to more than one launcher: Ubisoft and EA games
//! bought on Steam, and Playnite, which lists the games of the others. It
//! belongs to the first of [`Store::ALL`] that has it: the stores first,
//! then the programs that only collect games. It is the same game when the
//! folder is the same, or the name is (two copies of a game share their
//! saves). Two games of the *same* launcher always stay two: Steam has
//! games in one folder (Half-Life and its expansions) and games with one
//! name (Prey).
//!
//! Reads only. Every game that is left out is in the log, with the reason.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use ss_log::count;

use crate::left_out::{self, LeftOut};
use crate::playnite::{self, PlayniteError};
use crate::py::{Environ, Os, host};
use crate::save_list::name_key;
use crate::steam::{self, InstalledSteamGames};
use crate::stores::{self, LauncherPlaces, StoreGame};
use crate::{fsx, heroic};

/// Where a game was installed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Store {
    Steam,
    Gog,
    Epic,
    Ubisoft,
    Ea,
    Xbox,
    Heroic,
    Playnite,
}

impl Store {
    /// In the order they are read and shown.
    pub const ALL: [Self; 8] = [
        Self::Steam,
        Self::Gog,
        Self::Epic,
        Self::Ubisoft,
        Self::Ea,
        Self::Xbox,
        Self::Heroic,
        Self::Playnite,
    ];

    /// The name the user knows it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Gog => "GOG",
            Self::Epic => "Epic Games",
            Self::Ubisoft => "Ubisoft Connect",
            Self::Ea => "EA",
            Self::Xbox => "Xbox",
            Self::Heroic => "Heroic",
            Self::Playnite => "Playnite",
        }
    }
}

/// One installed game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledGame {
    pub store: Store,
    /// The store's own id (for Steam the `AppID`).
    pub id: String,
    /// Without ™ and ®.
    pub name: String,
    /// The install folder; it exists.
    pub path: String,
}

/// What [`find`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledGames {
    /// In the order of [`Store::ALL`].
    pub games: Vec<InstalledGame>,
    /// Playnite is open and holds its database (this file): its games are
    /// missing from the list.
    pub playnite_locked: Option<String>,
}

/// The installed games of every launcher. `steam` are the ones of
/// [`crate::steam::installed_games_for`].
pub fn find(
    steam: &InstalledSteamGames,
    places: &LauncherPlaces,
    os: Os,
    environ: &Environ,
) -> InstalledGames {
    let mut out = LeftOut::default();
    let mut found = InstalledGames::default();
    // The programs of Steam, that Playnite lists again as games.
    let programs: Vec<(PathBuf, String)> = steam
        .games
        .iter()
        .filter(|game| steam::is_program(&game.app_id))
        .map(|game| (folder_key(&game.install_dir), name_key(&game.name)))
        .collect();
    for store in Store::ALL {
        let games = match store {
            Store::Steam => steam
                .games
                .iter()
                .map(|game| StoreGame {
                    id: game.app_id.clone(),
                    name: game.name.clone(),
                    path: game.install_dir.clone(),
                })
                .collect(),
            Store::Gog => stores::gog(places, &mut out),
            Store::Epic => stores::epic(places, &mut out),
            Store::Ubisoft => stores::ubisoft(places),
            Store::Ea => stores::ea(places),
            Store::Xbox => stores::xbox(places, &mut out),
            Store::Heroic => listed(heroic::find_profiles(os, environ)),
            Store::Playnite => {
                match playnite::find_profiles(places.playnite.as_deref(), os, environ) {
                    Ok(games) => own_folder_only(listed(games), &mut out),
                    Err(PlayniteError::Locked { db_path }) => {
                        tracing::warn!("Playnite is open and holds its games: {db_path}");
                        found.playnite_locked = Some(db_path);
                        Vec::new()
                    }
                }
            }
        };
        let listed = games.len();
        let games = without_programs(games, &programs, &mut out);
        let added = add(&mut found.games, store, games, &mut out);
        if listed > 0 {
            tracing::info!("{}: {}, {added} new", store.name(), count(listed, "game"));
        }
    }
    out.log();
    found
}

fn listed(games: Vec<crate::launchers::LauncherGame>) -> Vec<StoreGame> {
    games
        .into_iter()
        .map(|game| StoreGame {
            id: game
                .id
                .as_str()
                .map_or_else(|| game.id.to_string(), str::to_owned),
            name: game.name,
            path: game.path,
        })
        .collect()
}

/// Without the programs that are not games, by folder or by name.
fn without_programs(
    mut games: Vec<StoreGame>,
    programs: &[(PathBuf, String)],
    out: &mut LeftOut,
) -> Vec<StoreGame> {
    games.retain(|game| {
        let (folder, key) = (folder_key(&game.path), name_key(&game.name));
        let program = programs
            .iter()
            .any(|(known_folder, known)| *known_folder == folder || *known == key);
        if program {
            out.add(&game.name, left_out::PROGRAM);
        }
        !program
    });
    games
}

/// Playnite also lists the ROMs of the emulators, all with the folder of the
/// ROMs: a folder of several games is of none of them. It is one game added
/// more than once when all the names have the shortest one inside
/// (`Blasphemous`, `Launch Blasphemous`): the shortest is kept.
fn own_folder_only(games: Vec<StoreGame>, out: &mut LeftOut) -> Vec<StoreGame> {
    let mut in_folder: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for game in &games {
        in_folder
            .entry(folder_key(&game.path))
            .or_default()
            .push(name_key(&game.name));
    }
    let mut taken = HashSet::new();
    games
        .into_iter()
        .filter(|game| {
            let folder = folder_key(&game.path);
            let names = &in_folder[&folder];
            let shortest = names.iter().min_by_key(|name| name.len());
            let Some(shortest) = shortest.filter(|name| names.iter().all(|n| n.contains(*name)))
            else {
                out.add(&game.name, left_out::SHARED_FOLDER);
                return false;
            };
            let kept = name_key(&game.name) == *shortest && taken.insert(folder);
            if !kept {
                out.add(&game.name, left_out::TWICE);
            }
            kept
        })
        .collect()
}

/// Adds the games of `store` that are installed and that no launcher before
/// it has; returns how many.
fn add(
    found: &mut Vec<InstalledGame>,
    store: Store,
    games: Vec<StoreGame>,
    out: &mut LeftOut,
) -> usize {
    let earlier: Vec<(PathBuf, String)> = found
        .iter()
        .map(|game| (folder_key(&game.path), name_key(&game.name)))
        .collect();
    let before = found.len();
    for game in games {
        let name = game.name.replace(['™', '®'], "").trim().to_owned();
        if name.is_empty() {
            continue;
        }
        if !fsx::isdir(&game.path) {
            out.add(&name, left_out::FOLDER_GONE);
            continue;
        }
        let path = host::normpath(&game.path);
        let (folder, key) = (folder_key(&path), name_key(&name));
        if earlier
            .iter()
            .any(|(known_folder, known)| *known_folder == folder || *known == key)
        {
            out.add(&name, left_out::OTHER_LAUNCHER);
            continue;
        }
        found.push(InstalledGame {
            store,
            id: game.id,
            name,
            path,
        });
    }
    found.len() - before
}

/// The same folder gives the same key, also through a link to it.
fn folder_key(path: &str) -> PathBuf {
    let real = fsx::realpath_key(path);
    if cfg!(windows) {
        PathBuf::from(real.to_string_lossy().to_lowercase())
    } else {
        real
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::SteamGame;
    use crate::stores::RegistryKey;

    struct Disk(tempfile::TempDir);

    impl Disk {
        fn new(folders: &[&str]) -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            for folder in folders {
                std::fs::create_dir_all(dir.path().join(folder)).expect("mkdir");
            }
            Self(dir)
        }

        fn path(&self, folder: &str) -> String {
            self.0.path().join(folder).to_string_lossy().into_owned()
        }

        fn steam(&self, games: &[(&str, &str, &str)]) -> InstalledSteamGames {
            InstalledSteamGames {
                games: games
                    .iter()
                    .map(|(id, name, folder)| SteamGame {
                        app_id: (*id).to_owned(),
                        name: (*name).to_owned(),
                        install_dir: self.path(folder),
                    })
                    .collect(),
            }
        }

        fn gog(&self, name: &str, folder: &str) -> RegistryKey {
            RegistryKey {
                name: folder.to_owned(),
                values: vec![
                    ("gameName".to_owned(), name.to_owned()),
                    ("path".to_owned(), self.path(folder)),
                ],
            }
        }
    }

    fn names(found: &InstalledGames) -> Vec<(&'static str, &str)> {
        found
            .games
            .iter()
            .map(|game| (game.store.name(), &*game.name))
            .collect()
    }

    fn nothing_else() -> Environ {
        Environ::from_pairs([])
    }

    #[test]
    fn a_game_of_two_launchers_is_listed_once() {
        let disk = Disk::new(&["unity", "prey", "other-prey", "doom"]);
        let steam = disk.steam(&[
            ("1", "Assassin's Creed Unity", "unity"),
            ("2", "Prey", "prey"),
        ]);
        let places = LauncherPlaces {
            gog: vec![
                disk.gog("PREY™", "other-prey"),
                disk.gog("Doom", "doom"),
                disk.gog("Gone", "gone"),
            ],
            ubisoft: vec![RegistryKey {
                name: "720".to_owned(),
                values: vec![("InstallDir".to_owned(), disk.path("unity") + "/")],
            }],
            ..LauncherPlaces::default()
        };
        let found = find(&steam, &places, Os::HOST, &nothing_else());
        assert_eq!(
            names(&found),
            [
                ("Steam", "Assassin's Creed Unity"),
                ("Steam", "Prey"),
                ("GOG", "Doom")
            ]
        );
        assert_eq!(found.playnite_locked, None);
    }

    #[test]
    fn a_program_of_steam_is_left_out_of_every_launcher() {
        let disk = Disk::new(&["wallpaper", "copy", "prey"]);
        let steam = disk.steam(&[
            ("431960", "Wallpaper Engine", "wallpaper"),
            ("480490", "Prey", "prey"),
        ]);
        let places = LauncherPlaces {
            gog: vec![
                disk.gog("Wallpaper Engine", "copy"),
                disk.gog("Wallpapers", "wallpaper"),
            ],
            ..LauncherPlaces::default()
        };
        let found = find(&steam, &places, Os::HOST, &nothing_else());
        assert_eq!(names(&found), [("Steam", "Prey")]);
    }

    #[test]
    fn games_of_one_launcher_stay_apart() {
        let disk = Disk::new(&["hl", "prey", "prey2"]);
        let steam = disk.steam(&[
            ("70", "Half-Life", "hl"),
            ("50", "Half-Life: Opposing Force", "hl"),
            ("3970", "Prey", "prey"),
            ("480490", "Prey", "prey2"),
        ]);
        let found = find(
            &steam,
            &LauncherPlaces::default(),
            Os::HOST,
            &nothing_else(),
        );
        assert_eq!(found.games.len(), 4);
    }

    #[test]
    fn a_folder_of_roms_is_no_game_and_a_game_added_twice_is_one() {
        let disk = Disk::new(&["roms", "celeste", "blasphemous"]);
        let game = |name: &str, folder: &str| StoreGame {
            id: name.to_owned(),
            name: name.to_owned(),
            path: disk.path(folder),
        };
        let mut out = LeftOut::default();
        let kept = own_folder_only(
            vec![
                game("Mario", "roms"),
                game("Zelda", "roms"),
                game("Celeste", "celeste"),
                game("Launch Blasphemous", "blasphemous"),
                game("Blasphemous", "blasphemous"),
                game("Blasphemous", "blasphemous"),
            ],
            &mut out,
        );
        let names: Vec<&str> = kept.iter().map(|game| &*game.name).collect();
        assert_eq!(names, ["Celeste", "Blasphemous"]);
        assert_eq!(out.lines().len(), 2);
    }

    #[test]
    fn names_are_compared_by_letters_and_digits() {
        assert_eq!(
            name_key("Hotline Miami 2: Wrong Number"),
            name_key("Hotline Miami 2 - Wrong Number")
        );
        assert_ne!(name_key("Portal"), name_key("Portal 2"));
        assert_eq!(name_key("???"), "???");
    }
}
