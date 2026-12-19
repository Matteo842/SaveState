//! gopher64 (Nintendo 64).
//!
//! What gopher64 itself does (github.com/gopher64/gopher64, read on
//! 2026-12-19):
//! - data folder (`src/ui.rs`, `get_dirs`): `portable_data/data` next to
//!   the executable when a `portable.txt` file is there, else
//!   `dirs::data_dir()/gopher64`: `%APPDATA%\gopher64` on Windows,
//!   `$XDG_DATA_HOME/gopher64` (default `~/.local/share/gopher64`; the
//!   Flatpak `io.github.gopher64.gopher64` gets its own `XDG_DATA_HOME`,
//!   `~/.var/app/<id>/data`) on Linux, `~/Library/Application
//!   Support/gopher64` on macOS. No setting moves it;
//! - saves (`src/ui/storage.rs`, `init`): in `<data folder>/saves`, one
//!   file per save type of a game, all with the same name
//!   `<name>-<hash>.<type>`: `eep` (EEPROM), `sra` (SRAM), `fla`
//!   (`FlashRAM`), `mpk` (Controller Pak), `img` (`SummerCart64` SD card),
//!   `romsave` (writes to the cartridge ROM). `<name>` is the game name of
//!   the ROM header (only letters, digits, `_`, ` ` and `-` kept), or the
//!   3-letter game id when the header has none; `<hash>` is the SHA-256 of
//!   the ROM, 64 hex digits (upper case). Builds before 2025-02 wrote the
//!   game id instead of the name, the very first ones (2023-10) only
//!   `<name>.eep`: those names are kept as they are;
//! - save states go to `<data folder>/states` (not backed up, 3.x neither).
//!
//! One game = every save file of one name (EEPROM and Controller Pak of
//! the same ROM are one profile). The folders 3.x looked at are still
//! looked at (Linux `~/.config/gopher64/saves`, where gopher64 keeps only
//! its settings). Two ROMs with the same name (two versions of a game)
//! are two games, told apart by the start of their hash in the name
//! (`SUPER MARIO 64 (1A2B3C4D)`): not a folder label, because the game
//! list groups labelled saves of one game into one row with one choice.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::toolbox::{places, rom_saves, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan};

/// The gopher64 adapter of the registry.
pub struct Gopher64;

pub static GOPHER64: Gopher64 = Gopher64;

/// Flathub id of gopher64.
const FLATPAK_ID: &str = "io.github.gopher64.gopher64";
/// The extensions of the save files gopher64 writes.
pub const SAVE_EXTENSIONS: [&str; 6] = ["eep", "sra", "fla", "mpk", "img", "romsave"];
/// Hex digits of the ROM hash in a save name (SHA-256).
const HASH_LEN: usize = 64;
/// Hex digits of the hash shown in the name of two versions of a game.
const SHORT_HASH_LEN: usize = 8;

/// The name and the ROM hash in a save name (`SUPER MARIO 64-<hash>`):
/// `(name, Some(hash))`, or the whole name and `None` when it does not end
/// with a hash (old builds).
pub fn split_save_name(stem: &str) -> (&str, Option<&str>) {
    if let Some((name, hash)) = stem.rsplit_once('-')
        && saves::is_hex_id(hash, HASH_LEN)
        && !name.trim().is_empty()
    {
        return (name.trim(), Some(hash));
    }
    (stem.trim(), None)
}

impl Gopher64 {
    /// The folders that may hold saves, best first (see the module notes).
    fn save_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut data_dirs = Vec::new();
        if let Some(dir) = exe_dir
            && dir.join("portable.txt").is_file()
        {
            data_dirs.push(dir.join("portable_data").join("data"));
        }
        data_dirs.extend(places::standard_data_dirs(
            ctx,
            "gopher64",
            Some(FLATPAK_ID),
        ));
        data_dirs.into_iter().map(|dir| dir.join("saves")).collect()
    }

    /// The games found for gopher64.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let folders = places::existing(Self::save_dirs(exe_dir, ctx));
        let files = folders
            .iter()
            .flat_map(|folder| saves::files_with_extensions(folder, &SAVE_EXTENSIONS));
        let scan = rom_saves::games(GOPHER64.key(), files, |stem| {
            split_save_name(stem).0.to_owned()
        });
        let EmulatorScan::Games(mut games) = scan else {
            return scan;
        };
        // Two ROMs with the same name: the start of each hash in the name.
        let mut count: HashMap<String, usize> = HashMap::new();
        for game in &games {
            *count.entry(game.game_name.clone()).or_default() += 1;
        }
        for game in &mut games {
            if count[&game.game_name] > 1
                && let (_, Some(hash)) = split_save_name(&game.title_id)
            {
                game.game_name = format!("{} ({})", game.game_name, &hash[..SHORT_HASH_LEN]);
            }
        }
        EmulatorScan::Games(games)
    }
}

impl EmulatorAdapter for Gopher64 {
    fn key(&self) -> &'static str {
        "gopher64"
    }

    fn display_name(&self) -> &'static str {
        "Gopher64"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::{Environ, Os};

    use super::*;

    const HASH: &str = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, b"x").expect("write");
    }

    fn games_of(scan: EmulatorScan) -> Vec<crate::EmulatorGame> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
    }

    #[test]
    fn save_names_like_gopher64_writes_them() {
        assert_eq!(
            split_save_name(&format!("SUPER MARIO 64-{HASH}")),
            ("SUPER MARIO 64", Some(HASH))
        );
        // Names may hold `-` themselves.
        assert_eq!(
            split_save_name(&format!("F-ZERO X-{HASH}")),
            ("F-ZERO X", Some(HASH))
        );
        // Game id instead of the name (old builds, empty header name).
        assert_eq!(split_save_name(&format!("NSM-{HASH}")).0, "NSM");
        // No hash (first builds), or not a SHA-256.
        assert_eq!(split_save_name("SUPER MARIO 64"), ("SUPER MARIO 64", None));
        assert_eq!(split_save_name("BANJO-KAZOOIE"), ("BANJO-KAZOOIE", None));
        assert_eq!(split_save_name(&format!("-{HASH}")).1, None);
    }

    #[test]
    fn macos_application_support() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let saves = home.join("Library/Application Support/gopher64/saves");
        write(&saves.join(format!("STARFOX64-{HASH}.eep")));
        write(&saves.join(format!("STARFOX64-{HASH}.mpk")));
        let ctx = EmuContext {
            os: Os::MacOs,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let games = games_of(Gopher64::find_games(None, &ctx));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].display_name(), "STARFOX64");
        assert_eq!(
            games[0].folders().cloned().collect::<Vec<_>>(),
            [
                saves.join(format!("STARFOX64-{HASH}.eep")),
                saves.join(format!("STARFOX64-{HASH}.mpk")),
            ]
        );
    }

    #[test]
    fn portable_only_with_portable_txt() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = tmp.path().join("gopher64");
        write(
            &exe.join("portable_data/data/saves")
                .join(format!("PAPER MARIO-{HASH}.fla")),
        );
        let ctx = EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([(
                "APPDATA",
                tmp.path().join("appdata").to_str().expect("utf-8"),
            )]),
        };
        assert_eq!(games_of(Gopher64::find_games(Some(&exe), &ctx)).len(), 0);
        write(&exe.join("portable.txt"));
        let games = games_of(Gopher64::find_games(Some(&exe), &ctx));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "PAPER MARIO");
    }
}
