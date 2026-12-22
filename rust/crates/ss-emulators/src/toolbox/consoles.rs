//! Which console a folder of ROMs is for, from its name and from the ROMs
//! in it. Used to leave out the saves of other consoles in a ROM folder
//! ([`super::rom_folder`]): a `.sav` without its ROM does not say whose it
//! is, but a `.sav` between `GameCube` disc images is not a Game Boy save.
//!
//! Only what is certain counts: a name or an extension that several
//! consoles use says all of them, and one that is not here says nothing.

use std::fmt;

/// A console, or a family that keeps its ROMs together (Game Boy and Game
/// Boy Color).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Console {
    Arcade,
    Atari,
    ColecoVision,
    Dreamcast,
    GameBoy,
    GameBoyAdvance,
    /// `GameCube` and Wii (Dolphin runs both).
    GameCube,
    MasterSystem,
    MegaDrive,
    Msx,
    NeoGeo,
    NeoGeoPocket,
    Nes,
    Nintendo3ds,
    Nintendo64,
    NintendoDs,
    PcEngine,
    PlayStation,
    PlayStation2,
    PlayStation3,
    PlayStation4,
    PlayStation5,
    Psp,
    Saturn,
    Snes,
    Switch,
    Vita,
    WiiU,
    WonderSwan,
    Xbox,
    Xbox360,
    ZxSpectrum,
}

use Console::{
    Arcade, Atari, ColecoVision, Dreamcast, GameBoy, GameBoyAdvance, GameCube, MasterSystem,
    MegaDrive, Msx, NeoGeo, NeoGeoPocket, Nes, Nintendo3ds, Nintendo64, NintendoDs, PcEngine,
    PlayStation, PlayStation2, PlayStation3, PlayStation4, PlayStation5, Psp, Saturn, Snes, Switch,
    Vita, WiiU, WonderSwan, Xbox, Xbox360, ZxSpectrum,
};

impl fmt::Display for Console {
    /// For the log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// The names people and other programs give to the folders of a console
/// (small letters and digits, one space between words), also the emulators
/// that run only it.
const FOLDER_NAMES: [(&str, &[Console]); 114] = [
    ("3ds", &[Nintendo3ds]),
    ("arcade", &[Arcade]),
    ("atari", &[Atari]),
    ("azahar", &[Nintendo3ds]),
    ("cemu", &[WiiU]),
    ("cia", &[Nintendo3ds]),
    ("citra", &[Nintendo3ds]),
    ("citron", &[Switch]),
    ("coleco", &[ColecoVision]),
    ("colecovision", &[ColecoVision]),
    ("desmume", &[NintendoDs]),
    ("dolphin", &[GameCube]),
    ("dreamcast", &[Dreamcast]),
    ("ds", &[NintendoDs]),
    ("duckstation", &[PlayStation]),
    ("famicom", &[Nes]),
    ("flycast", &[Dreamcast]),
    ("game boy", &[GameBoy]),
    ("game boy advance", &[GameBoyAdvance]),
    ("game boy color", &[GameBoy]),
    ("game cube", &[GameCube]),
    ("game gear", &[MasterSystem]),
    ("gameboy", &[GameBoy]),
    ("gameboy advance", &[GameBoyAdvance]),
    ("gameboy color", &[GameBoy]),
    ("gameboyadvance", &[GameBoyAdvance]),
    ("gameboycolor", &[GameBoy]),
    ("gamecube", &[GameCube]),
    ("gamegear", &[MasterSystem]),
    ("gb", &[GameBoy]),
    ("gba", &[GameBoyAdvance]),
    ("gbc", &[GameBoy]),
    ("gc", &[GameCube]),
    ("genesis", &[MegaDrive]),
    ("gg", &[MasterSystem]),
    ("gopher64", &[Nintendo64]),
    ("mame", &[Arcade]),
    ("master system", &[MasterSystem]),
    ("mastersystem", &[MasterSystem]),
    ("mega cd", &[MegaDrive]),
    ("mega drive", &[MegaDrive]),
    ("megacd", &[MegaDrive]),
    ("megadrive", &[MegaDrive]),
    ("melonds", &[NintendoDs]),
    ("msx", &[Msx]),
    ("msx2", &[Msx]),
    ("n64", &[Nintendo64]),
    ("nds", &[NintendoDs]),
    ("neo geo", &[NeoGeo]),
    ("neo geo pocket", &[NeoGeoPocket]),
    ("neogeo", &[NeoGeo]),
    ("neogeo pocket", &[NeoGeoPocket]),
    ("nes", &[Nes]),
    ("ngc", &[GameCube, NeoGeoPocket]),
    ("ngp", &[NeoGeoPocket]),
    ("ngpc", &[NeoGeoPocket]),
    ("nintendo 3ds", &[Nintendo3ds]),
    ("nintendo 64", &[Nintendo64]),
    ("nintendo ds", &[NintendoDs]),
    ("nintendo entertainment system", &[Nes]),
    ("nintendo switch", &[Switch]),
    ("nintendo64", &[Nintendo64]),
    ("nintendods", &[NintendoDs]),
    ("nsw", &[Switch]),
    ("pc engine", &[PcEngine]),
    ("pce", &[PcEngine]),
    ("pcengine", &[PcEngine]),
    ("pcsx2", &[PlayStation2]),
    ("playstation", &[PlayStation]),
    ("playstation 1", &[PlayStation]),
    ("playstation 2", &[PlayStation2]),
    ("playstation 3", &[PlayStation3]),
    ("playstation 4", &[PlayStation4]),
    ("playstation 5", &[PlayStation5]),
    ("playstation portable", &[Psp]),
    ("playstation vita", &[Vita]),
    ("ppsspp", &[Psp]),
    ("ps vita", &[Vita]),
    ("ps1", &[PlayStation]),
    ("ps2", &[PlayStation2]),
    ("ps3", &[PlayStation3]),
    ("ps4", &[PlayStation4]),
    ("ps5", &[PlayStation5]),
    ("psp", &[Psp]),
    ("psvita", &[Vita]),
    ("psx", &[PlayStation]),
    ("rpcs3", &[PlayStation3]),
    ("ryujinx", &[Switch]),
    ("saturn", &[Saturn]),
    ("sfc", &[Snes]),
    ("shadps4", &[PlayStation4]),
    ("sms", &[MasterSystem]),
    ("snes", &[Snes]),
    ("super famicom", &[Snes]),
    ("super nintendo", &[Snes]),
    ("super nintendo entertainment system", &[Snes]),
    ("superfamicom", &[Snes]),
    ("supernintendo", &[Snes]),
    ("switch", &[Switch]),
    ("turbografx", &[PcEngine]),
    ("vita", &[Vita]),
    ("vita3k", &[Vita]),
    ("wii", &[GameCube]),
    ("wii u", &[WiiU]),
    ("wiiu", &[WiiU]),
    ("wonderswan", &[WonderSwan]),
    ("xbox", &[Xbox]),
    ("xbox 360", &[Xbox360]),
    ("xbox360", &[Xbox360]),
    ("xemu", &[Xbox]),
    ("xenia", &[Xbox360]),
    ("ymir", &[Saturn]),
    ("yuzu", &[Switch]),
    ("zx spectrum", &[ZxSpectrum]),
];

/// Consoles that read discs: an image alone does not say which.
const DISC: &[Console] = &[
    Dreamcast,
    GameCube,
    MegaDrive,
    NeoGeo,
    PcEngine,
    PlayStation,
    PlayStation2,
    PlayStation3,
    Psp,
    Saturn,
    Xbox,
    Xbox360,
];

/// The ROM extensions that are of one console, or of a few. Left out:
/// archives, and extensions with other common uses (`.md`, `.bin`, `.app`).
const ROM_EXTENSIONS: [(&str, &[Console]); 73] = [
    ("32x", &[MegaDrive]),
    ("3ds", &[Nintendo3ds]),
    ("3dsx", &[Nintendo3ds]),
    ("a26", &[Atari]),
    ("a52", &[Atari]),
    ("a78", &[Atari]),
    ("agb", &[GameBoyAdvance]),
    ("ccd", DISC),
    ("cci", &[Nintendo3ds]),
    ("cdi", &[Dreamcast]),
    ("cgb", &[GameBoy]),
    ("chd", DISC),
    ("cia", &[Nintendo3ds]),
    ("ciso", &[GameCube, Psp]),
    ("col", &[ColecoVision]),
    ("cso", &[PlayStation2, Psp]),
    ("cue", DISC),
    ("cxi", &[Nintendo3ds]),
    ("dsi", &[NintendoDs]),
    ("fds", &[Nes]),
    ("fig", &[Snes]),
    ("gb", &[GameBoy]),
    ("gba", &[GameBoyAdvance]),
    ("gbc", &[GameBoy]),
    ("gcm", &[GameCube]),
    ("gcz", &[GameCube]),
    ("gdi", &[Dreamcast]),
    ("gen", &[MegaDrive]),
    ("gg", &[MasterSystem]),
    ("ids", &[NintendoDs]),
    ("iso", DISC),
    ("isx", &[GameBoy]),
    ("jma", &[Snes]),
    ("lnx", &[Atari]),
    ("mds", DISC),
    ("n64", &[Nintendo64]),
    ("ndd", &[Nintendo64]),
    ("nds", &[NintendoDs]),
    ("nds.zst", &[NintendoDs]),
    ("nes", &[Nes]),
    ("neo", &[NeoGeo]),
    ("ngc", &[NeoGeoPocket]),
    ("ngp", &[NeoGeoPocket]),
    ("nrg", DISC),
    ("nro", &[Switch]),
    ("nsp", &[Switch]),
    ("nsz", &[Switch]),
    ("pbp", &[PlayStation, Psp]),
    ("pce", &[PcEngine]),
    (
        "pkg",
        &[PlayStation3, PlayStation4, PlayStation5, Psp, Vita],
    ),
    ("rpx", &[WiiU]),
    ("rvz", &[GameCube]),
    ("sfc", &[Snes]),
    ("sg", &[MasterSystem]),
    ("sgb", &[GameBoy]),
    ("sgx", &[PcEngine]),
    ("smc", &[Snes]),
    ("smd", &[MegaDrive]),
    ("sms", &[MasterSystem]),
    ("srl", &[NintendoDs]),
    ("swc", &[Snes]),
    ("unf", &[Nes]),
    ("unif", &[Nes]),
    ("v64", &[Nintendo64]),
    ("vpk", &[Vita]),
    ("wbfs", &[GameCube]),
    ("ws", &[WonderSwan]),
    ("wsc", &[WonderSwan]),
    ("wua", &[WiiU]),
    ("wud", &[WiiU]),
    ("wux", &[WiiU]),
    ("xci", &[Switch]),
    ("z64", &[Nintendo64]),
];

/// The consoles a folder name says it is for; empty when it says none.
/// The longest name counts (`Game Boy Advance` is not `Game Boy`), and the
/// words may be written together with `rom` (`PS2rom`).
pub fn of_folder_name(name: &str) -> Vec<Console> {
    let lower = name.to_lowercase();
    let words: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let short = ["roms", "rom", "isos", "iso", "games"]
                .iter()
                .find_map(|end| word.strip_suffix(end))
                .filter(|rest| FOLDER_NAMES.iter().any(|(known, _)| known == rest));
            short.unwrap_or(word).to_owned()
        })
        .collect();
    // (first word, one after the last, consoles) of every known name.
    let mut found: Vec<(usize, usize, &[Console])> = Vec::new();
    for from in 0..words.len() {
        for to in from + 1..=words.len() {
            let text = words[from..to].join(" ");
            if let Some((_, consoles)) = FOLDER_NAMES.iter().find(|(known, _)| *known == text) {
                found.push((from, to, consoles));
            }
        }
    }
    let inside = |a: &(usize, usize, &[Console])| {
        found
            .iter()
            .any(|b| b.0 <= a.0 && a.1 <= b.1 && b.1 - b.0 > a.1 - a.0)
    };
    let mut out: Vec<Console> = found
        .iter()
        .filter(|one| !inside(one))
        .flat_map(|(_, _, consoles)| consoles.iter().copied())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The consoles a file is a ROM of, from its name; empty when it does not
/// say.
pub fn of_rom(file_name: &str) -> &'static [Console] {
    let lower = file_name.to_lowercase();
    ROM_EXTENSIONS
        .iter()
        .filter(|(extension, _)| {
            lower
                .strip_suffix(extension)
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.'))
        })
        .max_by_key(|(extension, _)| extension.len())
        .map_or(&[], |(_, consoles)| consoles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_have_no_name_twice() {
        for (at, (name, _)) in FOLDER_NAMES.iter().enumerate() {
            assert!(
                FOLDER_NAMES[at + 1..]
                    .iter()
                    .all(|(other, _)| other != name),
                "{name}"
            );
        }
        for (at, (name, _)) in ROM_EXTENSIONS.iter().enumerate() {
            assert!(
                ROM_EXTENSIONS[at + 1..]
                    .iter()
                    .all(|(other, _)| other != name),
                "{name}"
            );
        }
    }

    #[test]
    fn folder_names() {
        for (name, consoles) in [
            ("Dolphin-rom", &[GameCube][..]),
            ("GBA", &[GameBoyAdvance]),
            ("GameBoyColor", &[GameBoy]),
            ("PS2rom", &[PlayStation2]),
            ("dreamcastROM", &[Dreamcast]),
            ("xbox360-iso", &[Xbox360]),
            ("Nintendo - Game Boy Advance", &[GameBoyAdvance]),
            ("Nintendo - Game Boy", &[GameBoy]),
            ("Nintendo - Super Nintendo Entertainment System", &[Snes]),
            ("Sony - PlayStation 2", &[PlayStation2]),
            ("GB + GBA", &[GameBoy, GameBoyAdvance]),
            ("Nintendo", &[]),
            ("ROMs", &[]),
            ("USA", &[]),
            ("My saves", &[]),
        ] {
            assert_eq!(of_folder_name(name), consoles, "{name}");
        }
    }

    #[test]
    fn rom_names() {
        assert_eq!(of_rom("Tetris.GB"), [GameBoy]);
        assert_eq!(of_rom("Mario.nds.zst"), [NintendoDs]);
        assert_eq!(of_rom("Galaxy.iso"), DISC);
        for name in ["README.md", "Kirby.zip", "gba", ".gba", "notes.txt"] {
            assert!(of_rom(name).is_empty(), "{name}");
        }
    }
}
