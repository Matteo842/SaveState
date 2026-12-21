//! Minecraft Java Edition worlds (3.x `common/minecraft_utils.py`): where
//! the `saves` folders are (the official launcher and the Prism Launcher
//! instances), and the worlds in one of them, with the name the game shows.
//!
//! Formats are read as their programs write them:
//! - `level.dat`: gzip-compressed NBT (big-endian, names and strings in
//!   Java's modified UTF-8); the name is `Data` → `LevelName`. 3.x needed
//!   the optional `nbtlib` library and showed the folder name without it.
//! - Prism: the data folder's `prismlauncher.cfg` may move the instances
//!   (`InstanceDir`, absolute or relative to the data folder), and each
//!   instance's `instance.cfg` has the name Prism shows (`name`). 3.x
//!   always looked in `<data>/instances` and showed the folder name (test
//!   `differs_from_3x_prism_instances_use_their_name_and_folder_setting`).
//! - Linux: Prism follows `XDG_DATA_HOME`; 3.x looked only in
//!   `~/.local/share`.
//!
//! Kept from 3.x: the official launcher first, then the Prism instances
//! that have a `saves` folder (`minecraft/saves`, else `.minecraft/saves`);
//! every folder inside `saves` is a world; worlds sorted by name without
//! case.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::py::Environ;

/// The largest `level.dat` read once unpacked (a real one is a few KB).
const MAX_LEVEL_DAT_BYTES: u64 = 16 * 1024 * 1024;
/// NBT nesting deeper than this is not a real `level.dat`.
const MAX_NBT_DEPTH: usize = 512;

/// Which launcher a `saves` folder belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launcher {
    /// The official launcher (`.minecraft`).
    Vanilla,
    /// One Prism Launcher instance.
    Prism { instance: String },
}

/// One `saves` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavesSource {
    /// `Minecraft` or `Prism: <instance name>` (the 3.x labels).
    pub label: String,
    pub launcher: Launcher,
    pub saves: PathBuf,
}

/// One world: its folder (what a profile backs up) and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    pub folder_name: String,
    /// `LevelName` from `level.dat`, else the folder name.
    pub world_name: String,
    pub path: PathBuf,
}

/// Every `saves` folder found: the official launcher's, then one per
/// Prism instance (3.x `get_all_minecraft_saves_sources`).
pub fn saves_sources(environ: &Environ) -> Vec<SavesSource> {
    let mut sources = Vec::new();
    if let Some(saves) = vanilla_saves(environ) {
        sources.push(SavesSource {
            label: "Minecraft".to_owned(),
            launcher: Launcher::Vanilla,
            saves,
        });
    }
    if let Some(data) = prism_data_dir(environ) {
        for (instance, saves) in prism_instances(&data) {
            sources.push(SavesSource {
                label: format!("Prism: {instance}"),
                launcher: Launcher::Prism { instance },
                saves,
            });
        }
    }
    sources
}

/// `%APPDATA%\.minecraft\saves`, `~/.minecraft/saves`, or on macOS
/// `~/Library/Application Support/minecraft/saves`, when it exists.
pub fn vanilla_saves(environ: &Environ) -> Option<PathBuf> {
    let folder = if cfg!(windows) {
        PathBuf::from(environ.get_non_empty("APPDATA")?).join(".minecraft")
    } else if cfg!(target_os = "macos") {
        home(environ)?.join("Library/Application Support/minecraft")
    } else {
        home(environ)?.join(".minecraft")
    };
    Some(folder.join("saves")).filter(|saves| saves.is_dir())
}

/// The Prism Launcher data folder, when it exists: `%APPDATA%\PrismLauncher`;
/// on Linux `$XDG_DATA_HOME/PrismLauncher` (default
/// `~/.local/share/PrismLauncher`), then the Flatpak one.
pub fn prism_data_dir(environ: &Environ) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        environ
            .get_non_empty("APPDATA")
            .map(|appdata| PathBuf::from(appdata).join("PrismLauncher"))
            .into_iter()
            .collect()
    } else if cfg!(target_os = "macos") {
        home(environ)
            .map(|home| home.join("Library/Application Support/PrismLauncher"))
            .into_iter()
            .collect()
    } else {
        let home = home(environ);
        let data_home = environ
            .get_non_empty("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
        data_home
            .map(|data| data.join("PrismLauncher"))
            .into_iter()
            .chain(home.map(|home| {
                home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher")
            }))
            .collect()
    };
    candidates.into_iter().find(|dir| dir.is_dir())
}

fn home(environ: &Environ) -> Option<PathBuf> {
    environ.get_non_empty("HOME").map(PathBuf::from)
}

/// `(instance name, saves folder)` of each Prism instance with a `saves`
/// folder, sorted by name without case.
pub fn prism_instances(data_dir: &Path) -> Vec<(String, PathBuf)> {
    let instances = instance_dir(data_dir);
    let Ok(entries) = fs::read_dir(&instances) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|instance| {
            let saves = ["minecraft", ".minecraft"]
                .iter()
                .map(|game| instance.join(game).join("saves"))
                .find(|saves| saves.is_dir())?;
            let folder = instance.file_name()?.to_string_lossy().into_owned();
            let name = fs::read(instance.join("instance.cfg"))
                .ok()
                .and_then(|bytes| ini_value(&String::from_utf8_lossy(&bytes), "name"))
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(folder);
            Some((name, saves))
        })
        .collect();
    found.sort_by_cached_key(|(name, _)| name.to_lowercase());
    found
}

/// `InstanceDir` of `prismlauncher.cfg` (default `instances`), relative to
/// the data folder unless absolute.
fn instance_dir(data_dir: &Path) -> PathBuf {
    let setting = fs::read(data_dir.join("prismlauncher.cfg"))
        .ok()
        .and_then(|bytes| ini_value(&String::from_utf8_lossy(&bytes), "InstanceDir"))
        .filter(|value| !value.trim().is_empty());
    match setting {
        Some(value) => data_dir.join(value.trim()),
        None => data_dir.join("instances"),
    }
}

/// A top-level (or `[General]`) key of a Prism `.cfg` file. Prism writes
/// them with Qt's INI rules: a value may be in quotes, with `\"`, `\\`,
/// `\n`, `\t` and `\xHHHH` escapes.
fn ini_value(text: &str, key: &str) -> Option<String> {
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            name.clone_into(&mut section);
            continue;
        }
        if !(section.is_empty() || section.eq_ignore_ascii_case("General")) {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim() == key {
            return Some(ini_unescape(value.trim()));
        }
    }
    None
}

fn ini_unescape(value: &str) -> String {
    let inner = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('x') => {
                let hex: String = chars.clone().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(decoded) if hex.len() == 4 => {
                        out.push(decoded);
                        chars.nth(3);
                    }
                    _ => out.push('x'),
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// The worlds in a `saves` folder (3.x `list_minecraft_worlds`), sorted by
/// name without case.
pub fn list_worlds(saves: &Path) -> Vec<World> {
    let Ok(entries) = fs::read_dir(saves) else {
        return Vec::new();
    };
    let mut worlds: Vec<World> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| {
            let folder_name = path.file_name()?.to_string_lossy().into_owned();
            let world_name = level_name(&path.join("level.dat"))
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| folder_name.clone());
            Some(World {
                folder_name,
                world_name,
                path,
            })
        })
        .collect();
    worlds.sort_by_cached_key(|world| world.world_name.to_lowercase());
    worlds
}

/// `Data` → `LevelName` of a `level.dat`, or `None` when the file is
/// missing, damaged or has no name.
pub fn level_name(level_dat: &Path) -> Option<String> {
    let raw = fs::read(level_dat).ok()?;
    let mut bytes = Vec::new();
    if raw.starts_with(&[0x1f, 0x8b]) {
        GzDecoder::new(raw.as_slice())
            .take(MAX_LEVEL_DAT_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
    } else {
        bytes = raw;
    }
    level_name_from_nbt(&bytes)
}

/// The name inside unpacked `level.dat` bytes.
pub fn level_name_from_nbt(bytes: &[u8]) -> Option<String> {
    let mut nbt = Nbt { bytes, at: 0 };
    // The root: a compound with a (usually empty) name.
    if nbt.u8()? != TAG_COMPOUND {
        return None;
    }
    nbt.string()?;
    nbt.find_in_compound(&["Data", "LevelName"], 0)
}

const TAG_END: u8 = 0;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;

/// A cursor over NBT bytes that never reads past the end.
struct Nbt<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Nbt<'_> {
    fn take(&mut self, count: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn len32(&mut self) -> Option<usize> {
        let b = self.take(4)?;
        // A negative length is a damaged file.
        usize::try_from(i32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()
    }

    fn string(&mut self) -> Option<String> {
        let len = usize::from(self.u16()?);
        self.take(len).map(modified_utf8)
    }

    /// Inside a compound (its tags up to `TAG_END`): follows `path`, the
    /// first name a compound, the last one a string.
    fn find_in_compound(&mut self, path: &[&str], depth: usize) -> Option<String> {
        if depth > MAX_NBT_DEPTH {
            return None;
        }
        let (wanted, rest) = path.split_first()?;
        loop {
            let tag = self.u8()?;
            if tag == TAG_END {
                return None;
            }
            let name = self.string()?;
            if name == *wanted {
                return match (tag, rest.is_empty()) {
                    (TAG_STRING, true) => self.string(),
                    (TAG_COMPOUND, false) => self.find_in_compound(rest, depth + 1),
                    _ => None,
                };
            }
            self.skip(tag, depth + 1)?;
        }
    }

    /// Skips the payload of one tag.
    fn skip(&mut self, tag: u8, depth: usize) -> Option<()> {
        if depth > MAX_NBT_DEPTH {
            return None;
        }
        match tag {
            1 => self.take(1).map(drop),
            2 => self.take(2).map(drop),
            3 | 5 => self.take(4).map(drop),
            4 | 6 => self.take(8).map(drop),
            7 => {
                let len = self.len32()?;
                self.take(len).map(drop)
            }
            TAG_STRING => self.string().map(drop),
            TAG_LIST => {
                let item = self.u8()?;
                let len = self.len32()?;
                for _ in 0..len {
                    self.skip(item, depth + 1)?;
                }
                Some(())
            }
            TAG_COMPOUND => loop {
                let inner = self.u8()?;
                if inner == TAG_END {
                    return Some(());
                }
                self.string()?;
                self.skip(inner, depth + 1)?;
            },
            11 => {
                let len = self.len32()?;
                self.take(len.checked_mul(4)?).map(drop)
            }
            12 => {
                let len = self.len32()?;
                self.take(len.checked_mul(8)?).map(drop)
            }
            _ => None,
        }
    }
}

/// Java's modified UTF-8: like UTF-8, but NUL is two bytes and characters
/// outside the BMP are two 3-byte surrogates (CESU-8). Damaged bytes become
/// U+FFFD.
fn modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        let continuation = |at: usize| {
            bytes
                .get(at)
                .filter(|byte| *byte & 0xC0 == 0x80)
                .map(|byte| u16::from(byte & 0x3F))
        };
        let (unit, used) = if first < 0x80 {
            (Some(u16::from(first)), 1)
        } else if first & 0xE0 == 0xC0 {
            (
                continuation(index + 1).map(|low| (u16::from(first & 0x1F) << 6) | low),
                2,
            )
        } else if first & 0xF0 == 0xE0 {
            (
                continuation(index + 1)
                    .zip(continuation(index + 2))
                    .map(|(mid, low)| (u16::from(first & 0x0F) << 12) | (mid << 6) | low),
                3,
            )
        } else {
            (None, 1)
        };
        if let Some(unit) = unit {
            units.push(unit);
            index += used;
        } else {
            units.push(0xFFFD);
            index += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    /// NBT writer for the tests: what Minecraft writes, big-endian.
    struct Writer(Vec<u8>);

    impl Writer {
        fn name(&mut self, tag: u8, name: &str) -> &mut Self {
            self.0.push(tag);
            self.text(name)
        }
        fn text(&mut self, text: &str) -> &mut Self {
            let bytes = java_utf8(text);
            self.0
                .extend_from_slice(&u16::try_from(bytes.len()).unwrap().to_be_bytes());
            self.0.extend_from_slice(&bytes);
            self
        }
        fn raw(&mut self, bytes: &[u8]) -> &mut Self {
            self.0.extend_from_slice(bytes);
            self
        }
    }

    /// Modified UTF-8 as Java's `DataOutputStream.writeUTF` writes it.
    fn java_utf8(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for unit in text.encode_utf16() {
            match unit {
                0x0001..=0x007F => out.push(u8::try_from(unit).unwrap()),
                0x0000 | 0x0080..=0x07FF => {
                    out.push(0xC0 | u8::try_from(unit >> 6).unwrap());
                    out.push(0x80 | u8::try_from(unit & 0x3F).unwrap());
                }
                _ => {
                    out.push(0xE0 | u8::try_from(unit >> 12).unwrap());
                    out.push(0x80 | u8::try_from((unit >> 6) & 0x3F).unwrap());
                    out.push(0x80 | u8::try_from(unit & 0x3F).unwrap());
                }
            }
        }
        out
    }

    /// A `level.dat` with tags before `Data` and inside it before
    /// `LevelName`, as real files have.
    fn level_dat(name: &str) -> Vec<u8> {
        let mut w = Writer(Vec::new());
        w.name(TAG_COMPOUND, "");
        // A list of compounds and an int array before Data.
        w.name(TAG_LIST, "Players")
            .raw(&[TAG_COMPOUND])
            .raw(&1i32.to_be_bytes());
        w.name(3, "Score").raw(&7i32.to_be_bytes()).raw(&[TAG_END]);
        w.name(11, "Pos").raw(&2i32.to_be_bytes()).raw(&[0; 8]);
        w.name(TAG_COMPOUND, "Data");
        w.name(4, "Time").raw(&[0; 8]);
        w.name(TAG_STRING, "generatorName").text("default");
        w.name(TAG_COMPOUND, "Version")
            .name(TAG_STRING, "Name")
            .text("1.21.4")
            .raw(&[TAG_END]);
        w.name(12, "Seeds").raw(&1i32.to_be_bytes()).raw(&[0; 8]);
        w.name(TAG_STRING, "LevelName").text(name);
        w.raw(&[TAG_END, TAG_END]);
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&w.0).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn the_name_is_read_from_level_dat() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path();
        for (folder, name) in [
            ("New World", "Castello \u{1F3F0} dei Nonni"),
            ("w2", "alpha"),
        ] {
            fs::create_dir(saves.join(folder)).unwrap();
            fs::write(saves.join(folder).join("level.dat"), level_dat(name)).unwrap();
        }
        // No level.dat: the folder name (3.x lists it too).
        fs::create_dir(saves.join("Broken")).unwrap();
        fs::write(saves.join("Broken").join("level.dat"), b"\x1f\x8bnot gzip").unwrap();
        fs::write(saves.join("not a world.txt"), b"x").unwrap();

        let worlds = list_worlds(saves);
        let names: Vec<(&str, &str)> = worlds
            .iter()
            .map(|w| (w.folder_name.as_str(), w.world_name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("w2", "alpha"),
                ("Broken", "Broken"),
                ("New World", "Castello \u{1F3F0} dei Nonni"),
            ]
        );
        assert_eq!(worlds[0].path, saves.join("w2"));
    }

    #[test]
    fn damaged_nbt_gives_no_name() {
        let whole = {
            let packed = level_dat("x");
            let mut gz = GzDecoder::new(packed.as_slice());
            let mut bytes = Vec::new();
            gz.read_to_end(&mut bytes).unwrap();
            bytes
        };
        assert_eq!(level_name_from_nbt(&whole).as_deref(), Some("x"));
        for cut in 0..whole.len() - 3 {
            // Never a panic, never a name from a cut file.
            assert_eq!(level_name_from_nbt(&whole[..cut]), None, "cut at {cut}");
        }
        // A list claiming a huge length ends at the end of the bytes.
        let mut huge = Writer(Vec::new());
        huge.name(TAG_COMPOUND, "")
            .name(TAG_LIST, "x")
            .raw(&[3])
            .raw(&i32::MAX.to_be_bytes());
        assert_eq!(level_name_from_nbt(&huge.0), None);
    }

    #[test]
    fn nul_and_supplementary_characters() {
        assert_eq!(modified_utf8(&java_utf8("a\0b")), "a\0b");
        assert_eq!(modified_utf8(&java_utf8("\u{1F600}é")), "\u{1F600}é");
        assert_eq!(modified_utf8(&[0xC3]), "\u{FFFD}");
    }

    #[test]
    fn differs_from_3x_prism_instances_use_their_name_and_folder_setting() {
        // 3.x showed the instance folder name and looked only in
        // `<data>/instances`; Prism shows `name` from `instance.cfg` and
        // may keep the instances elsewhere (`InstanceDir`).
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("PrismLauncher");
        let moved = dir.path().join("Games").join("Prism");
        fs::create_dir_all(&data).unwrap();
        fs::write(
            data.join("prismlauncher.cfg"),
            format!("[General]\nInstanceDir={}\nLanguage=it\n", moved.display())
                .replace('\\', "\\\\"),
        )
        .unwrap();
        let with_name = moved.join("1.21.4");
        fs::create_dir_all(with_name.join("minecraft").join("saves")).unwrap();
        fs::write(
            with_name.join("instance.cfg"),
            "[General]\nInstanceType=OneSix\nname=\"Survival, con amici\"\n",
        )
        .unwrap();
        let old_layout = moved.join("Old");
        fs::create_dir_all(old_layout.join(".minecraft").join("saves")).unwrap();
        fs::create_dir_all(moved.join("NoSaves").join("minecraft")).unwrap();

        let found = prism_instances(&data);
        assert_eq!(
            found,
            [
                (
                    "Old".to_owned(),
                    old_layout.join(".minecraft").join("saves")
                ),
                (
                    "Survival, con amici".to_owned(),
                    with_name.join("minecraft").join("saves")
                ),
            ]
        );
    }

    #[test]
    fn relative_instance_dir_and_qt_escapes() {
        assert_eq!(
            ini_value("InstanceDir=inst\n", "InstanceDir").as_deref(),
            Some("inst")
        );
        assert_eq!(
            ini_value("[General]\nname=\"a \\\"b\\\" \\x00e8\"\n", "name").as_deref(),
            Some("a \"b\" è")
        );
        assert_eq!(ini_value("[Other]\nname=x\n", "name"), None);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(instance_dir(dir.path()), dir.path().join("instances"));
    }

    #[test]
    fn sources_come_from_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let environ = Environ::from_pairs([
            ("APPDATA", root.as_str()),
            ("HOME", root.as_str()),
            ("XDG_DATA_HOME", root.as_str()),
        ]);
        assert_eq!(saves_sources(&environ), []);
        let vanilla = if cfg!(windows) || cfg!(target_os = "macos") {
            if cfg!(windows) {
                dir.path().join(".minecraft").join("saves")
            } else {
                dir.path()
                    .join("Library/Application Support/minecraft/saves")
            }
        } else {
            dir.path().join(".minecraft").join("saves")
        };
        fs::create_dir_all(&vanilla).unwrap();
        let prism = if cfg!(target_os = "macos") {
            dir.path().join("Library/Application Support/PrismLauncher")
        } else {
            dir.path().join("PrismLauncher")
        };
        let instance_saves = prism
            .join("instances")
            .join("Fabric")
            .join("minecraft")
            .join("saves");
        fs::create_dir_all(&instance_saves).unwrap();
        let sources = saves_sources(&environ);
        assert_eq!(
            sources,
            [
                SavesSource {
                    label: "Minecraft".to_owned(),
                    launcher: Launcher::Vanilla,
                    saves: vanilla,
                },
                SavesSource {
                    label: "Prism: Fabric".to_owned(),
                    launcher: Launcher::Prism {
                        instance: "Fabric".to_owned()
                    },
                    saves: instance_saves,
                },
            ]
        );
    }
}
