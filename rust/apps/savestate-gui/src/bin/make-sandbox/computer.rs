//! The pretended computer of a sandbox, `pc/` (what the folders mean:
//! `ss-service/src/computer.rs`): Steam, Minecraft, Playnite, Heroic,
//! `RetroArch`, ares and a few games, all small fake files with the Windows
//! folders. While `pc/` exists, the window searches only there.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::json;
use ss_service::SANDBOX_COMPUTER_DIR;
use ss_sources::playnite::build::{Field, database, document};

use super::io;

/// `SteamID64` = this + the account number of `userdata`.
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;
/// Number, name, hours since the last use.
const ACCOUNTS: [(u64, &str, u64); 2] = [(10_001, "Player One", 2), (10_002, "Little Sister", 90)];

/// Where the saves of a pretended game are.
enum Saves {
    /// In a folder of the user, `Users/Player/<this>`.
    User(&'static str),
    /// In the `userdata` of both accounts.
    Steam,
    /// Next to the program.
    Game,
    None,
}

/// "Hollow Lantern" is also a profile of the demo, with another folder.
const STEAM_GAMES: [(u32, &str, Saves); 10] = [
    (
        4_010,
        "Ashen Workshop",
        Saves::User("Saved Games/Ashen Workshop"),
    ),
    (
        4_020,
        "Brightwater Inn",
        Saves::User("AppData/LocalLow/Brightwater Inn"),
    ),
    (
        4_030,
        "Copper Comet",
        Saves::User("Documents/My Games/Copper Comet"),
    ),
    (
        4_040,
        "Deepwood Saga",
        Saves::User("AppData/Roaming/Deepwood Saga"),
    ),
    (
        1_104_050,
        "Hollow Lantern",
        Saves::User("Saved Games/Hollow Lantern"),
    ),
    (1_104_060, "Paper Planets", Saves::Steam),
    (1_104_070, "Quartz Rally", Saves::None),
    (
        2_104_080,
        "Sir Bartholomew and the Extraordinarily Long Journey to the Edge of the World",
        Saves::Game,
    ),
    (
        2_104_090,
        "Tiny Harbor",
        Saves::User("AppData/Local/Tiny Harbor"),
    ),
    (2_104_100, "Windmill Wars", Saves::Steam),
];

/// Programs to drop on the window, one by one or together.
const LOOSE_GAMES: [(&str, Saves); 4] = [
    ("Amber Coast", Saves::Game),
    ("Cobalt Rider", Saves::User("Saved Games/Cobalt Rider")),
    ("Moss Kingdom", Saves::User("AppData/Local/Moss Kingdom")),
    ("Vermilion Zone", Saves::None),
];

/// The library names: every first word with every second word, 256 games.
const FIRST: [&str; 16] = [
    "Amber", "Boreal", "Cinder", "Dusty", "Emerald", "Frozen", "Golden", "Hidden", "Iron", "Jade",
    "Lonely", "Marble", "Northern", "Opal", "Quiet", "Rusty",
];
const SECOND: [&str; 16] = [
    "Atlas",
    "Bastion",
    "Canyon",
    "Dynasty",
    "Express",
    "Frontier",
    "Garrison",
    "Horizon",
    "Island",
    "Junction",
    "Kingdom",
    "Labyrinth",
    "Meridian",
    "Observatory",
    "Outpost",
    "Voyage",
];

struct Computer {
    root: PathBuf,
}

impl Computer {
    fn at(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part))
    }

    fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) -> Result<PathBuf, String> {
        let path = self.at(relative);
        if let Some(parent) = path.parent() {
            io(fs::create_dir_all(parent), parent)?;
        }
        io(fs::write(&path, bytes), &path)?;
        Ok(path)
    }

    /// A game in `folder` with its saves. `app_id` for Steam's `userdata`.
    fn game(&self, folder: &str, name: &str, saves: &Saves, app_id: u32) -> Result<(), String> {
        self.write(&format!("{folder}/{name}.exe"), "fake program")?;
        let text = format!("{name}, slot 1\n");
        match saves {
            Saves::User(place) => {
                self.write(&format!("Users/Player/{place}/slot1.sav"), text)?;
            }
            Saves::Steam => {
                for (id3, account, _) in ACCOUNTS {
                    self.write(
                        &format!("Steam/userdata/{id3}/{app_id}/remote/slot1.sav"),
                        format!("{account}: {text}"),
                    )?;
                }
            }
            Saves::Game => {
                self.write(&format!("{folder}/Saves/slot1.sav"), text)?;
            }
            Saves::None => {}
        }
        Ok(())
    }

    fn steam(&self) -> Result<(), String> {
        for (app_id, name, saves) in STEAM_GAMES {
            self.write(
                &format!("Steam/steamapps/appmanifest_{app_id}.acf"),
                format!(
                    "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"{name}\"\n\
                     \t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n"
                ),
            )?;
            self.game(
                &format!("Steam/steamapps/common/{name}"),
                name,
                &saves,
                app_id,
            )?;
        }
        let mut users = String::new();
        for (id3, name, hours) in ACCOUNTS {
            let id64 = STEAM_ID64_BASE + id3;
            // Writing to a text never fails.
            let _ = writeln!(
                users,
                "\t\"{id64}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"{name}\"\n\t}}"
            );
            // Its date says when the account was used.
            let path = self.write(
                &format!("Steam/userdata/{id3}/config/localconfig.vdf"),
                "\"UserLocalConfigStore\"\n{\n}\n",
            )?;
            let time = SystemTime::now() - Duration::from_secs(hours * 3600);
            let user = path.parent().and_then(Path::parent).unwrap_or(&path);
            for changed in [path.as_path(), user] {
                io(set_modified(changed, time), changed)?;
            }
        }
        self.write(
            "Steam/config/loginusers.vdf",
            format!("\"users\"\n{{\n{users}}}\n"),
        )?;
        Ok(())
    }

    fn minecraft(&self) -> Result<(), String> {
        let data = "Users/Player/AppData/Roaming";
        for world in [
            ".minecraft/saves/Cozy Valley",
            ".minecraft/saves/Sky Island",
            "PrismLauncher/instances/Skyblock/.minecraft/saves/One Block",
        ] {
            // Not a real level.dat: the world has the name of its folder.
            self.write(&format!("{data}/{world}/level.dat"), "fake world")?;
        }
        self.write(
            &format!("{data}/PrismLauncher/instances/Skyblock/instance.cfg"),
            "[General]\nname=Skyblock\n",
        )?;
        Ok(())
    }

    fn libraries(&self) -> Result<(), String> {
        let data = "Users/Player/AppData/Roaming";
        let mut documents = Vec::new();
        for (index, name) in FIRST
            .iter()
            .flat_map(|first| SECOND.iter().map(move |second| format!("{first} {second}")))
            .enumerate()
        {
            let saves = if index % 3 == 0 {
                Saves::None
            } else {
                Saves::Game
            };
            // The search stops at a folder with this name: it does not go up
            // to the `saves` of the sandbox.
            let folder = format!("Game Library/{name}");
            self.game(&folder, &name, &saves, 0)?;
            documents.push(document(&[
                Field::Str("Name", &name),
                Field::Str("InstallDirectory", &self.at(&folder).display().to_string()),
                Field::Bool("IsInstalled", true),
            ]));
        }
        self.write("Playnite/Playnite.DesktopApp.exe", "fake program")?;
        self.write(
            &format!("{data}/Playnite/library/games.db"),
            database(&documents, 0),
        )?;

        self.write("Heroic/Heroic.exe", "fake program")?;
        self.write(
            &format!("{data}/heroic/sideload_apps/library.json"),
            json!({"games": []}).to_string(),
        )?;
        Ok(())
    }

    fn emulators(&self) -> Result<(), String> {
        self.write("RetroArch/retroarch.exe", "fake program")?;
        self.write(
            "RetroArch/retroarch.cfg",
            "savefiles_in_content_dir = \"false\"\nsort_savefiles_enable = \"true\"\n",
        )?;
        for save in [
            "Snes9x/Super Garden (Europe).srm",
            "Snes9x/Star Courier (USA).srm",
            "mGBA/Pocket Knights (USA).srm",
            "Loose Save (USA).srm",
        ] {
            self.write(&format!("RetroArch/saves/{save}"), "fake save")?;
        }

        self.write("ares/ares.exe", "fake program")?;
        let saves = self.at("ares/Saves").display().to_string();
        self.write(
            "ares/settings.bml",
            format!("Paths\n  Saves: {}/\n", saves.replace('\\', "/")),
        )?;
        for save in [
            "Super Famicom/Super Garden (Europe).ram",
            "Nintendo 64/Cube Racer (USA).eeprom",
            "Nintendo 64/Moon Base (USA).ram",
        ] {
            self.write(&format!("ares/Saves/{save}"), "fake save")?;
        }
        Ok(())
    }
}

/// Makes `<sandbox>/pc`. The folder must not be there yet.
pub fn make(sandbox: &Path) -> Result<(), String> {
    let root = sandbox.join(SANDBOX_COMPUTER_DIR);
    if root.exists() {
        return Err(format!("{} already exists", root.display()));
    }
    let computer = Computer { root };
    computer.steam()?;
    computer.minecraft()?;
    computer.libraries()?;
    computer.emulators()?;
    for (name, saves) in LOOSE_GAMES {
        computer.game(&format!("Games/{name}"), name, &saves, 0)?;
    }
    println!("pretended computer: {}", computer.root.display());
    Ok(())
}

/// The date of a file or a folder.
fn set_modified(path: &Path, time: SystemTime) -> std::io::Result<()> {
    let mut options = fs::File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES; FILE_FLAG_BACKUP_SEMANTICS opens folders.
        options.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path)?.set_modified(time)
}
