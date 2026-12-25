//! Dolphin (`GameCube` and Wii). 3.x routes only `dolphin` here (forks
//! such as Slippi or `PrimeHack` reach it when their path contains the
//! keyword, as in 3.x).
//!
//! Where the data lives, as Dolphin decides it (`UICommon.cpp`
//! `SetUserDirectory`). Dolphin uses one `User` folder; 3.x searched every
//! candidate and merged what it found, and so does 4.0 (an old folder left
//! in `Documents` still has saves). In 3.x order, every one that exists:
//! - Windows: `User` next to the executable (`portable.txt`, the registry
//!   value `LocalUserConfig`, or old builds), the folder in the registry
//!   value `UserConfigPath` (set by the user, or by Dolphin itself for the
//!   `AppData` folder), `%APPDATA%\Dolphin Emulator` (today's default),
//!   `Documents\Dolphin Emulator` (the default before 2022: the real
//!   `Documents`, which may be moved, then `~\Documents`);
//! - Linux: `User`/`user` next to the executable (`portable.txt`),
//!   `$DOLPHIN_EMU_USERPATH`, `$XDG_DATA_HOME/dolphin-emu` (settings in
//!   `$XDG_CONFIG_HOME/dolphin-emu`), Flatpak, `~/.dolphin-emu`;
//! - macOS: `User` next to the executable, `$DOLPHIN_EMU_USERPATH`,
//!   `~/Library/Application Support/Dolphin`.
//!
//! In each `User` folder, as 3.x:
//! - `GC/<USA|EUR|JAP>/Card A|Card B/*.gci`: memory card saves, one file
//!   per save as Dolphin's "GCI folder" card writes them
//!   (`<maker>-<game code>-<file name>.gci`); the files of one game are one
//!   profile, id the 4-letter game code;
//! - `GC/<region>/<6-letter game id>` folders (3.x), named from their
//!   `banner.bin`;
//! - `Wii/title/00010000/<8 hex digits>`: the save folder of a Wii disc
//!   game, named from the save banner (`data/banner.bin`);
//! - `StateSaves/<game id>.s01`...: savestates, backed up with their game
//!   (3.x).
//!
//! New in 4.0: the folders moved in Dolphin's settings (`Dolphin.ini`:
//! `[General] NANDRootPath` for the Wii, `[Core] GCIFolderAPath` and
//! `GCIFolderBPath` for the memory cards), the game code read from the
//! `.gci` file itself, any maker code in the file name.
//!
//! Not backed up, as in 3.x: raw memory card images (`GC/MemoryCardA.USA.raw`,
//! every game in one file) and the saves of downloaded Wii titles
//! (`Wii/title/00010001`, `WiiWare` and Virtual Console).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::{ini::Ini, notes, places, saves, win_registry};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan};

/// The Dolphin adapter.
#[derive(Debug)]
pub struct Dolphin;

pub static DOLPHIN: Dolphin = Dolphin;

const FLATPAK_ID: &str = "org.DolphinEmu.dolphin-emu";
/// Region folders of `GC` (`GetDirectoryForRegion`, legacy style) that
/// 3.x reads.
const GC_REGIONS: [&str; 3] = ["USA", "EUR", "JAP"];
/// Region folders of a memory card folder moved in the settings (modern
/// style: `JPN`; the legacy `JAP` is read too).
const CUSTOM_GCI_REGIONS: [&str; 5] = ["USA", "EUR", "JPN", "JAP", "DEV"];

/// A `User` folder and where its `Dolphin.ini` may be.
struct UserDir {
    path: PathBuf,
    configs: Vec<PathBuf>,
}

/// GC or Wii: profiles merge only within the same kind (3.x `type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gc,
    Wii,
}

/// One game found, before the merge (3.x profile dict).
#[derive(Debug)]
struct Found {
    kind: Kind,
    id: String,
    name: String,
    paths: Vec<PathBuf>,
}

fn user_dir_candidates(
    exe_dir: Option<&Path>,
    ctx: &EmuContext,
) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut out: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    if let Some(exe_dir) = exe_dir {
        out.push((exe_dir.join("User"), None));
        if ctx.os == Os::Linux {
            // `PORTABLE_USER_DIR` is lower case on Linux.
            out.push((exe_dir.join("user"), None));
        }
    }
    let home = places::home(ctx);
    let env_user_path = || {
        ctx.environ
            .get_non_empty("DOLPHIN_EMU_USERPATH")
            .and_then(|v| places::path_from_config(ctx, v))
    };
    match ctx.os {
        Os::Windows => {
            if let Some(path) = win_registry::get(ctx, win_registry::DOLPHIN_USER_CONFIG_PATH)
                .and_then(|v| places::path_from_config(ctx, v.trim_matches('"')))
            {
                out.push((path, None));
            }
            let appdata = ctx
                .environ
                .get_non_empty("APPDATA")
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join("AppData").join("Roaming")));
            out.extend(appdata.map(|a| (a.join("Dolphin Emulator"), None)));
            if let Some(documents) = win_registry::get(ctx, win_registry::DOCUMENTS)
                .and_then(|v| places::path_from_config(ctx, &v))
            {
                out.push((documents.join("Dolphin Emulator"), None));
            }
            out.extend(
                home.as_ref()
                    .map(|h| (h.join("Documents").join("Dolphin Emulator"), None)),
            );
        }
        Os::Linux => {
            out.extend(env_user_path().map(|p| (p, None)));
            if let Some(data) = places::xdg_data_home(ctx) {
                let config =
                    places::xdg_config_home(ctx).map(|c| c.join("dolphin-emu").join("Dolphin.ini"));
                out.push((data.join("dolphin-emu"), config));
            }
            if let Some(home) = &home {
                let app = home.join(".var").join("app").join(FLATPAK_ID);
                out.push((
                    app.join("data").join("dolphin-emu"),
                    Some(app.join("config").join("dolphin-emu").join("Dolphin.ini")),
                ));
                out.push((home.join(".dolphin-emu"), None));
            }
        }
        Os::MacOs => {
            out.extend(env_user_path().map(|p| (p, None)));
            out.extend(home.map(|h| {
                (
                    h.join("Library")
                        .join("Application Support")
                        .join("Dolphin"),
                    None,
                )
            }));
        }
    }
    out
}

/// The `User` folders that exist, each real folder once, in 3.x order.
fn user_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<UserDir> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (path, xdg_config) in user_dir_candidates(exe_dir, ctx) {
        if !notes::is_dir(&path) || !seen.insert(places::same_folder_key(&path)) {
            continue;
        }
        let mut configs = vec![path.join("Config").join("Dolphin.ini")];
        configs.extend(xdg_config);
        out.push(UserDir { path, configs });
    }
    out
}

/// The folders moved in `Dolphin.ini`: the Wii NAND root and the custom
/// memory card folders (region folder removed, as Dolphin does in
/// `GetGCIFolderPath`).
#[derive(Default)]
struct Moved {
    wii_root: Option<PathBuf>,
    gci_bases: Vec<PathBuf>,
}

fn moved_folders(user: &UserDir, ctx: &EmuContext) -> Moved {
    let Some(ini) = user.configs.iter().find_map(|file| Ini::read(file)) else {
        return Moved::default();
    };
    let path = |section: &str, key: &str| {
        ini.get(section, key)
            .and_then(|value| places::path_from_config(ctx, value))
    };
    let gci_bases = ["GCIFolderAPath", "GCIFolderBPath"]
        .iter()
        .filter_map(|key| path("Core", key))
        .map(|base| {
            let is_region = base
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| ["USA", "JPN", "EUR", "DEV"].contains(&n));
            match base.parent() {
                Some(parent) if is_region => parent.to_path_buf(),
                _ => base,
            }
        })
        .collect();
    Moved {
        wii_root: path("General", "NANDRootPath"),
        gci_bases,
    }
}

impl Dolphin {
    /// The games found, sorted by name (3.x).
    pub fn find_games(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<EmulatorGame> {
        let users = user_dirs(exe_dir, ctx);
        let mut found = Vec::new();
        let mut seen_roots = HashSet::new();
        let mut first_time =
            |path: &Path| notes::is_dir(path) && seen_roots.insert(places::same_folder_key(path));
        for user in &users {
            let moved = moved_folders(user, ctx);
            let gc = user.path.join("GC");
            if first_time(&gc) {
                scan_gc(&gc, &mut found);
            }
            for base in &moved.gci_bases {
                for region in CUSTOM_GCI_REGIONS {
                    let folder = base.join(region);
                    if first_time(&folder) {
                        found.extend(gci_groups(&folder));
                    }
                }
            }
            let wii_roots = std::iter::once(user.path.join("Wii")).chain(moved.wii_root);
            for root in wii_roots {
                let title = root.join("title");
                if first_time(&title) {
                    scan_wii(&title, &mut found);
                }
            }
        }
        let mut games = merge(found);
        attach_state_saves(&mut games, &users);
        games.sort_by(|a, b| a.name.cmp(&b.name));
        games
            .into_iter()
            .map(|g| {
                let mut paths = g.paths.into_iter();
                EmulatorGame {
                    emulator: "dolphin",
                    title_id: g.id,
                    game_name: g.name,
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder: paths.next().unwrap_or_default(),
                    extra_folders: paths.collect(),
                }
            })
            .collect()
    }
}

/// `GC/<region>`: the 6-letter game folders, then the memory card folders.
fn scan_gc(gc: &Path, found: &mut Vec<Found>) {
    for (region, region_path) in saves::subdirs(gc) {
        if !GC_REGIONS.contains(&region.to_uppercase().as_str()) {
            notes::left_out(&region_path, "the name is not the one of a region");
            continue;
        }
        for (id, dir) in saves::subdirs(&region_path) {
            if id.len() != 6 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                continue;
            }
            let name = gc_banner_name(&dir.join("banner.bin")).unwrap_or_else(|| id.clone());
            found.push(Found {
                kind: Kind::Gc,
                id,
                name,
                paths: vec![dir],
            });
        }
        for card in ["Card A", "Card B"] {
            found.extend(gci_groups(&region_path.join(card)));
        }
    }
}

/// The `.gci` files of a memory card folder, one entry per game code (in
/// the order the codes first appear; files sorted by name).
fn gci_groups(folder: &Path) -> Vec<Found> {
    ss_log::looking_in(folder);
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gci")))
        .collect();
    files.sort();
    let mut groups: Vec<Found> = Vec::new();
    for file in files {
        let stem = file
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let (name_code, name_part) = gci_file_name(&stem);
        let code = gci_game_code(&file)
            .or(name_code)
            .unwrap_or_else(|| stem.chars().take(6).collect());
        if let Some(group) = groups.iter_mut().find(|g| g.id == code) {
            group.paths.push(file);
        } else {
            let name = name_part.replace('_', " ").trim().to_owned();
            groups.push(Found {
                kind: Kind::Gc,
                name: if name.is_empty() { code.clone() } else { name },
                id: code,
                paths: vec![file],
            });
        }
    }
    groups
}

/// `Wii/title/00010000/<low title id>`: Wii disc games (3.x reads only
/// this group).
fn scan_wii(title: &Path, found: &mut Vec<Found>) {
    for (high, high_path) in saves::subdirs(title) {
        if !high.starts_with("00010000") {
            continue;
        }
        for (low, dir) in saves::subdirs(&high_path) {
            if low.len() != 8 {
                notes::left_out(&dir, notes::NOT_A_GAME_ID);
                continue;
            }
            let name = [dir.join("banner.bin"), dir.join("data").join("banner.bin")]
                .into_iter()
                .find(|b| b.is_file())
                .and_then(|b| wii_banner_name(&b))
                .unwrap_or_else(|| low.clone());
            found.push(Found {
                kind: Kind::Wii,
                id: low,
                name,
                paths: vec![dir],
            });
        }
    }
}

/// One entry per kind and id: paths joined, a real name preferred to the
/// bare id (3.x `_merge_duplicate_profiles`).
fn merge(found: Vec<Found>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for game in found {
        let Some(known) = out
            .iter_mut()
            .find(|g| g.kind == game.kind && g.id == game.id)
        else {
            out.push(game);
            continue;
        };
        for path in game.paths {
            let key = places::same_folder_key(&path);
            if !known
                .paths
                .iter()
                .any(|p| places::same_folder_key(p) == key)
            {
                known.paths.push(path);
            }
        }
        if known.name == known.id && game.name != game.id {
            known.name = game.name;
        }
    }
    out
}

/// The savestate file names of a game start with these (lower case):
/// the game id for GC entries; for Wii entries the 4 letters the low title
/// id spells (`524d4750` is `RMGP`, savestates `RMGP01.s01`), as 3.x.
fn state_prefix(game: &Found) -> Option<String> {
    match game.kind {
        Kind::Gc => Some(game.id.to_lowercase()),
        Kind::Wii => {
            let code: Option<String> = (0..4)
                .map(|i| {
                    let byte = u8::from_str_radix(game.id.get(i * 2..i * 2 + 2)?, 16).ok()?;
                    (0x20..0x7f).contains(&byte).then_some(char::from(byte))
                })
                .collect();
            code.map(|c| c.to_lowercase())
        }
    }
}

/// Adds the files of every `StateSaves` folder to the games they belong
/// to (3.x `_attach_dolphin_state_saves`).
fn attach_state_saves(games: &mut [Found], users: &[UserDir]) {
    let mut states = Vec::new();
    for user in users {
        let Ok(entries) = std::fs::read_dir(user.path.join("StateSaves")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        states.extend(files);
    }
    for game in games {
        let Some(prefix) = state_prefix(game).filter(|p| !p.is_empty()) else {
            continue;
        };
        for state in &states {
            let name = state
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().to_lowercase());
            if name.starts_with(&prefix) && !game.paths.contains(state) {
                game.paths.push(state.clone());
            }
        }
    }
}

/// Dolphin's `UnescapeFileName`: `__3a__` is the byte `0x3a`.
fn unescape_file_name(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"__")
            && i + 6 <= bytes.len()
            && bytes[i + 4] == b'_'
            && bytes[i + 5] == b'_'
            && let Some(byte) = std::str::from_utf8(&bytes[i + 2..i + 4])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 6;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The game code and the save's file name in a `.gci` file name. Dolphin
/// writes `<maker>-<game code>-<file name>` (`GenerateFilename`: 2-char
/// maker code, any letters, `01-GMSE-…`, `8P-GM4E-…`), escaped; 3.x also
/// read `<game code>-<file name>`. Anything else: no code, the whole name.
fn gci_file_name(stem: &str) -> (Option<String>, String) {
    let name = unescape_file_name(stem);
    let part = |from: usize, to: usize| name.get(from..to);
    let is_code = |code: &str| code.bytes().all(|b| b.is_ascii_alphanumeric());
    if part(2, 3) == Some("-")
        && part(7, 8) == Some("-")
        && let Some(code) = part(3, 7).filter(|c| is_code(c))
    {
        return (Some(code.to_owned()), name[8..].to_owned());
    }
    if part(4, 5) == Some("-")
        && let Some(code) = part(0, 4).filter(|c| is_code(c))
    {
        return (Some(code.to_owned()), name[5..].to_owned());
    }
    (None, name)
}

/// The game code of a `.gci` file: the first 4 bytes of its directory
/// entry (`DEntry::m_gamecode`; the file starts with the 64-byte entry).
fn gci_game_code(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut head = [0u8; 0x40];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    let code = &head[..4];
    code.iter()
        .all(u8::is_ascii_alphanumeric)
        .then(|| String::from_utf8_lossy(code).into_owned())
}

/// Builds a `.gci` file (tests and fixtures): directory entry with the
/// game and maker code and file name, then one empty 8 KiB block.
pub fn gci_bytes(game_code: &str, maker: &str, file_name: &str) -> Vec<u8> {
    let mut data = vec![0u8; 0x40 + 0x2000];
    data[..4].copy_from_slice(&game_code.as_bytes()[..4]);
    data[4..6].copy_from_slice(&maker.as_bytes()[..2]);
    data[6] = 0xFF;
    let name = file_name.as_bytes();
    let len = name.len().min(32);
    data[8..8 + len].copy_from_slice(&name[..len]);
    data[0x38..0x3A].copy_from_slice(&1u16.to_be_bytes());
    data
}

/// A text field of a banner: the bytes up to the first NUL.
fn c_string(data: &[u8], offset: usize, len: usize) -> &[u8] {
    let field = data
        .get(offset..data.len().min(offset + len))
        .unwrap_or_default();
    field.split(|&b| b == 0).next().unwrap_or_default()
}

/// The name in a `GameCube` banner (`BNR1`/`BNR2`, the disc's
/// `opening.bnr`): the long name at `0x1860` (64 bytes), else the short one
/// at `0x1820` (32 bytes), after the 96×32 picture. Shift-JIS for
/// Japanese games, Windows-1252 otherwise. A smaller file is read at the
/// offsets 3.x used (`0x60`, then `0x20`).
fn gc_banner_name(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    let real = data.len() >= 0x1960 && (data.starts_with(b"BNR1") || data.starts_with(b"BNR2"));
    let fields = if real {
        [(0x1860, 64), (0x1820, 32)]
    } else {
        [(0x60, 64), (0x20, 32)]
    };
    let raw = fields
        .iter()
        .map(|&(offset, len)| c_string(&data, offset, len))
        .find(|field| !field.is_empty())?;
    let text = if let Ok(text) = std::str::from_utf8(raw) {
        text.to_owned()
    } else {
        let (sjis, had_errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(raw);
        if had_errors {
            raw.iter().copied().map(char::from).collect()
        } else {
            sjis.into_owned()
        }
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Builds a `GameCube` banner (tests and fixtures).
pub fn gc_banner_bytes(long_name: &str) -> Vec<u8> {
    let mut data = vec![0u8; 0x1960];
    data[..4].copy_from_slice(b"BNR1");
    let name = long_name.as_bytes();
    let len = name.len().min(63);
    data[0x1860..0x1860 + len].copy_from_slice(&name[..len]);
    data
}

/// The title in a Wii save banner (`data/banner.bin`, `WIBN`): 32
/// UTF-16BE characters at `0x20`, up to the first NUL. Titles of one
/// character are not taken (3.x).
fn wii_banner_name(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    let field = data.get(0x20..data.len().min(0x60))?;
    let units: Vec<u16> = field
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_be_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    let title = String::from_utf16(&units).ok()?;
    let title = title.trim();
    (title.chars().count() > 1).then(|| title.to_owned())
}

/// Builds a Wii save banner (tests and fixtures): title and subtitle.
pub fn wii_banner_bytes(title: &str, subtitle: &str) -> Vec<u8> {
    let mut data = vec![0u8; 0x60A0];
    data[..4].copy_from_slice(b"WIBN");
    for (offset, text) in [(0x20, title), (0x60, subtitle)] {
        for (i, unit) in text.encode_utf16().take(32).enumerate() {
            data[offset + i * 2..offset + i * 2 + 2].copy_from_slice(&unit.to_be_bytes());
        }
    }
    data
}

impl EmulatorAdapter for Dolphin {
    fn key(&self) -> &'static str {
        "dolphin"
    }

    fn display_name(&self) -> &'static str {
        "Dolphin"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        EmulatorScan::Games(self.find_games(exe_dir, ctx))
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

    fn write(path: &Path, bytes: &[u8]) -> PathBuf {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
        path.to_path_buf()
    }

    fn shown(games: &[EmulatorGame]) -> Vec<(String, String, usize)> {
        games
            .iter()
            .map(|g| (g.game_name.clone(), g.title_id.clone(), g.folders().count()))
            .collect()
    }

    #[test]
    fn gci_files_of_one_game_are_one_entry() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let card = tmp.path().join("appdata/Dolphin Emulator/GC/USA/Card A");
        let a = write(
            &card.join("01-GMSE-super_mario_sunshine.gci"),
            &gci_bytes("GMSE", "01", "super_mario_sunshine"),
        );
        let b = write(
            &card.join("01-GMSE-super_mario_sunshine2.gci"),
            &gci_bytes("GMSE", "01", "super_mario_sunshine2"),
        );
        let c = write(
            &card.join("8P-GM4E-MarioKart Double Dash!!.gci"),
            &gci_bytes("GM4E", "8P", "MarioKart Double Dash!!"),
        );
        let state = write(
            &tmp.path()
                .join("appdata/Dolphin Emulator/StateSaves/GMSE01.s01"),
            b"state",
        );
        let games = DOLPHIN.find_games(None, &ctx);
        assert_eq!(
            shown(&games),
            [
                ("MarioKart Double Dash!!".into(), "GM4E".into(), 1),
                ("super mario sunshine".into(), "GMSE".into(), 3),
            ]
        );
        assert_eq!(games[0].save_folder, c);
        assert_eq!(games[1].save_folder, a);
        assert_eq!(games[1].extra_folders, [b, state]);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn wii_banner_and_moved_nand() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let nand = tmp.path().join("E/Wii NAND");
        let save = nand.join("title/00010000/524d4750");
        write(
            &save.join("data/banner.bin"),
            &wii_banner_bytes("Super Mario Galaxy", "Subtitle"),
        );
        write(
            &tmp.path()
                .join("appdata/Dolphin Emulator/Config/Dolphin.ini"),
            format!(
                "[General]\nNANDRootPath = {}\n",
                nand.to_str().expect("utf-8").replace('\\', "/")
            )
            .as_bytes(),
        );
        let games = DOLPHIN.find_games(None, &ctx);
        assert_eq!(
            shown(&games),
            [("Super Mario Galaxy".into(), "524d4750".into(), 1)]
        );
        assert_eq!(games[0].save_folder, save);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn registry_user_folder_and_documents() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut ctx = windows(tmp.path());
        let moved = tmp.path().join("G/Dolphin User");
        let docs = tmp.path().join("D/My Docs");
        ctx.environ.set(
            &win_registry::env_name(win_registry::DOLPHIN_USER_CONFIG_PATH),
            moved.to_str().expect("utf-8"),
        );
        ctx.environ.set(
            &win_registry::env_name(win_registry::DOCUMENTS),
            docs.to_str().expect("utf-8"),
        );
        let first = write(
            &moved.join("GC/EUR/Card A/01-GMSP-a.gci"),
            &gci_bytes("GMSP", "01", "a"),
        );
        let second = write(
            &docs.join("Dolphin Emulator/GC/EUR/Card B/01-GMSP-a.gci"),
            &gci_bytes("GMSP", "01", "a"),
        );
        let games = DOLPHIN.find_games(None, &ctx);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].save_folder, first);
        assert_eq!(games[0].extra_folders, [second]);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn custom_gci_folder_without_region() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let base = tmp.path().join("F/GC cards");
        let save = write(
            &base.join("JPN/01-GZLJ-gc_zelda.gci"),
            &gci_bytes("GZLJ", "01", "gc_zelda"),
        );
        write(
            &tmp.path()
                .join("appdata/Dolphin Emulator/Config/Dolphin.ini"),
            format!("[Core]\nGCIFolderAPath = {}/USA\n", base.display()).as_bytes(),
        );
        let games = DOLPHIN.find_games(None, &ctx);
        assert_eq!(shown(&games), [("gc zelda".into(), "GZLJ".into(), 1)]);
        assert_eq!(games[0].save_folder, save);
    }

    #[test]
    fn file_names_as_dolphin_writes_them() {
        assert_eq!(
            gci_file_name("01-GMSE-super__5f____5f__mario__3a__x"),
            (Some("GMSE".into()), "super__mario:x".into())
        );
        assert_eq!(
            gci_file_name("GALE-smash"),
            (Some("GALE".into()), "smash".into())
        );
        assert_eq!(gci_file_name("odd"), (None, "odd".into()));
    }

    #[test]
    fn gc_banners() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let real = write(&tmp.path().join("a.bin"), &gc_banner_bytes("Pikmin 2"));
        assert_eq!(gc_banner_name(&real).as_deref(), Some("Pikmin 2"));
        // Shift-JIS long name.
        let mut jp = gc_banner_bytes("");
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("ピクミン");
        jp[0x1860..0x1860 + sjis.len()].copy_from_slice(&sjis);
        let jp = write(&tmp.path().join("b.bin"), &jp);
        assert_eq!(gc_banner_name(&jp).as_deref(), Some("ピクミン"));
        // A small file at the 3.x offsets.
        let mut small = vec![0u8; 0xA0];
        small[0x20..0x24].copy_from_slice(b"Name");
        let small = write(&tmp.path().join("c.bin"), &small);
        assert_eq!(gc_banner_name(&small).as_deref(), Some("Name"));
    }

    /// The Wii banner title is 32 characters at most; 3.x read on into the
    /// subtitle when a title filled the whole field.
    #[test]
    fn differs_from_3x_wii_title_stops_at_the_subtitle() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let title = "ABCDEFGHIJKLMNOPQRSTUVWXYZ012345";
        let path = write(
            &tmp.path().join("banner.bin"),
            &wii_banner_bytes(title, "Sub"),
        );
        assert_eq!(wii_banner_name(&path).as_deref(), Some(title));
    }

    #[test]
    fn linux_xdg_and_flatpak_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let ctx = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home.to_str().expect("utf-8"))]),
        };
        let nand = tmp.path().join("wii");
        write(
            &home.join(".config/dolphin-emu/Dolphin.ini"),
            format!("[General]\nNANDRootPath = {}\n", nand.display()).as_bytes(),
        );
        fs::create_dir_all(home.join(".local/share/dolphin-emu/GC")).expect("mkdir");
        let save = nand.join("title/00010000/52534250");
        fs::create_dir_all(save.join("data")).expect("mkdir");
        let games = DOLPHIN.find_games(None, &ctx);
        assert_eq!(shown(&games), [("52534250".into(), "52534250".into(), 1)]);
        assert_eq!(games[0].save_folder, save);
    }
}
