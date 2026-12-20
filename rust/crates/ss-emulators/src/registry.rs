//! Every emulator 3.x knows, and how a dropped path is recognized.
//!
//! The lists, their order and the matching rules are Matteo's choices in
//! 3.x (`emulator_utils/emulator_manager.py`), kept identical:
//! - Lichii and Eglantine come before Eden (their install folders often
//!   contain `eden`, e.g. `eden-windows-msvc\Lichii\lichii.exe`), Lichii
//!   before Eglantine (its repository folder may still be `Eglantine`);
//! - Azahar is checked before everything else when a dropped file is
//!   opened;
//! - `KytyPS5` starts from a generic `launcher.exe`, recognized only with
//!   `kyty_emulator.exe` next to it.
//!
//! Two rules exist, as in 3.x: [`known_status`] (is this an emulator at
//! all, used to filter dropped files) and [`detect_key`] (which emulator
//! takes over a dropped file).

use std::path::Path;

use crate::EmulatorAdapter;
use crate::{citra, yuzu};

/// One emulator of the registry.
pub struct EmulatorInfo {
    /// The key: also the keyword looked for in the path.
    pub key: &'static str,
    /// The name shown to the user.
    pub display_name: &'static str,
    /// The 4.0 code that lists its games; `None` until it is ported.
    pub adapter: Option<&'static dyn EmulatorAdapter>,
}

const fn entry(key: &'static str, display_name: &'static str) -> EmulatorInfo {
    EmulatorInfo {
        key,
        display_name,
        adapter: None,
    }
}

const fn ported(member: &'static yuzu::Member) -> EmulatorInfo {
    EmulatorInfo {
        key: member.key,
        display_name: member.display_name,
        adapter: Some(member),
    }
}

const fn ported_citra(member: &'static citra::Member) -> EmulatorInfo {
    EmulatorInfo {
        key: member.key,
        display_name: member.display_name,
        adapter: Some(member),
    }
}

/// 3.x `EMULATORS`, in its order (the order of [`detect_key`]).
pub static EMULATORS: [EmulatorInfo; 32] = [
    EmulatorInfo {
        key: "rpcs3",
        display_name: "RPCS3",
        adapter: Some(&crate::rpcs3::RPCS3),
    },
    ported(&yuzu::MEMBERS[0]),
    ported(&yuzu::MEMBERS[1]),
    ported(&yuzu::MEMBERS[2]),
    ported(&yuzu::MEMBERS[3]),
    ported(&yuzu::MEMBERS[4]),
    EmulatorInfo {
        key: "ppsspp",
        display_name: "PPSSPP",
        adapter: Some(&crate::ppsspp::PPSSPP),
    },
    ported_citra(&citra::MEMBERS[0]),
    ported_citra(&citra::MEMBERS[1]),
    EmulatorInfo {
        key: "ryujinx",
        display_name: "Ryujinx",
        adapter: Some(&crate::ryujinx::RYUJINX),
    },
    EmulatorInfo {
        key: "dolphin",
        display_name: "Dolphin",
        adapter: Some(&crate::dolphin::DOLPHIN),
    },
    EmulatorInfo {
        key: "duckstation",
        display_name: "DuckStation",
        adapter: Some(&crate::duckstation::DUCKSTATION),
    },
    EmulatorInfo {
        key: "mgba",
        display_name: "mGBA",
        adapter: Some(&crate::mgba::MGBA),
    },
    EmulatorInfo {
        key: "snes9x",
        display_name: "Snes9x",
        adapter: Some(&crate::snes9x::SNES9X),
    },
    EmulatorInfo {
        key: "desmume",
        display_name: "DeSmuME",
        adapter: Some(&crate::desmume::DESMUME),
    },
    entry("melonds", "melonDS"),
    EmulatorInfo {
        key: "cemu",
        display_name: "Cemu",
        adapter: Some(&crate::cemu::CEMU),
    },
    EmulatorInfo {
        key: "flycast",
        display_name: "Flycast",
        adapter: Some(&crate::flycast::FLYCAST),
    },
    EmulatorInfo {
        key: "shadps4",
        display_name: "ShadPS4",
        adapter: Some(&crate::shadps4::SHADPS4),
    },
    EmulatorInfo {
        key: "sameboy",
        display_name: "SameBoy",
        adapter: Some(&crate::sameboy::SAMEBOY),
    },
    EmulatorInfo {
        key: "xenia",
        display_name: "Xenia",
        adapter: Some(&crate::xenia::XENIA),
    },
    EmulatorInfo {
        key: "pcsx2",
        display_name: "PCSX2",
        adapter: Some(&crate::pcsx2::PCSX2),
    },
    EmulatorInfo {
        key: "gopher64",
        display_name: "Gopher64",
        adapter: Some(&crate::gopher64::GOPHER64),
    },
    EmulatorInfo {
        key: "vita3k",
        display_name: "Vita3K",
        adapter: Some(&crate::vita3k::VITA3K),
    },
    EmulatorInfo {
        key: "mednafen",
        display_name: "Mednafen",
        adapter: Some(&crate::mednafen::MEDNAFEN),
    },
    EmulatorInfo {
        key: "mednaffe",
        display_name: "Mednaffe",
        adapter: Some(&crate::mednafen::MEDNAFFE),
    },
    EmulatorInfo {
        key: "ymir",
        display_name: "Ymir",
        adapter: Some(&crate::ymir::YMIR),
    },
    EmulatorInfo {
        key: "ares",
        display_name: "ares",
        adapter: Some(&crate::ares::ARES),
    },
    EmulatorInfo {
        key: "retroarch",
        display_name: "RetroArch",
        adapter: Some(&crate::retroarch::RETROARCH),
    },
    EmulatorInfo {
        key: "xemu",
        display_name: "xemu",
        adapter: Some(&crate::xemu::XEMU),
    },
    EmulatorInfo {
        key: "xbased",
        display_name: "xbased",
        adapter: Some(&crate::xbased::XBASED),
    },
    EmulatorInfo {
        key: "kyty",
        display_name: "KytyPS5",
        adapter: Some(&crate::kyty::KYTY),
    },
];

/// 3.x `KNOWN_EMULATORS`: the order of [`known_status`] (Azahar after
/// Citra here, unlike [`EMULATORS`]).
pub const KNOWN_EMULATORS: [&str; 32] = [
    "rpcs3",
    "yuzu",
    "lichii",
    "eglantine",
    "eden",
    "citron",
    "ppsspp",
    "citra",
    "azahar",
    "ryujinx",
    "dolphin",
    "duckstation",
    "mgba",
    "snes9x",
    "desmume",
    "melonds",
    "cemu",
    "flycast",
    "shadps4",
    "sameboy",
    "xenia",
    "pcsx2",
    "gopher64",
    "vita3k",
    "mednafen",
    "mednaffe",
    "ymir",
    "ares",
    "retroarch",
    "xemu",
    "xbased",
    "kyty",
];

/// 3.x `UNKNOWN_EMULATORS`: recognized but not supported (the user is
/// told). The yuzu/Ryujinx forks SaveState does not support are here.
pub const UNSUPPORTED_EMULATORS: [&str; 56] = [
    "suyu",
    "sudachi",
    "ryubing",
    "lime3ds",
    "folium",
    "strato",
    "ryujinx-ldn",
    "power-emu",
    "aethersx2",
    "blastem",
    "bsnes",
    "beetle-psx",
    "bizhawk",
    "cxbx",
    "cxbx-reloaded",
    "decaf",
    "demul",
    "dosbox",
    "dosbox-staging",
    "dosbox-x",
    "epsxe",
    "fceux",
    "fusion",
    "genesisplusgx",
    "higan",
    "ideas",
    "kega",
    "kronos",
    "mame",
    "mesen",
    "mikage",
    "mupen64plus",
    "nestopia",
    "nether_sx2",
    "no$gba",
    "nulldc",
    "panda3ds",
    "pcsp",
    "pcsx-rearmed",
    "pcsx-reloaded",
    "play",
    "project64",
    "puNES",
    "raine",
    "redream",
    "retroarch",
    "rmg",
    "scummvm",
    "simple64",
    "ssantanshiro",
    "supermodel",
    "swanstation",
    "vba-m",
    "xqemu",
    "yabause",
    "zsnes",
];

/// The registry entry of `key`.
pub fn info(key: &str) -> Option<&'static EmulatorInfo> {
    EMULATORS.iter().find(|e| e.key == key)
}

/// What [`known_status`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    Supported(&'static str),
    Unsupported(&'static str),
    NotFound,
}

/// 3.x `_is_kyty_launcher`: a file named exactly `launcher(.exe)` with
/// `kyty_emulator(.exe)` in the same folder.
pub fn is_kyty_launcher(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().to_lowercase());
    if name != "launcher.exe" && name != "launcher" {
        return false;
    }
    let Some(folder) = path.parent() else {
        return false;
    };
    ["kyty_emulator.exe", "kyty_emulator"]
        .iter()
        .any(|exe| folder.join(exe).is_file())
}

/// 3.x `_path_starts_with_keyword`: a folder name, the file name, or a
/// dot-separated part of them starts with the keyword (`path_lower` is
/// already lower case).
pub fn path_starts_with_keyword(path_lower: &str, keyword: &str) -> bool {
    path_lower
        .split(['\\', '/', '.'])
        .any(|part| part.starts_with(keyword))
}

/// The 3.x name match of `is_known_emulator`: the file name (without
/// extension) is the keyword or starts with it followed by `-`, `_` or
/// `.`, or a folder of the path is exactly the keyword.
fn name_matches(path_lower: &str, stem: &str, keyword: &str) -> bool {
    stem == keyword
        || ["-", "_", "."]
            .iter()
            .any(|sep| stem.starts_with(&format!("{keyword}{sep}")))
        || path_lower.contains(&format!("\\{keyword}\\"))
        || path_lower.contains(&format!("/{keyword}/"))
}

/// 3.x `is_known_emulator` after the shortcut is resolved: `target` is the
/// path (an existing file or folder; the caller checks).
pub fn known_status(target: &str) -> Known {
    if is_kyty_launcher(Path::new(target)) {
        return Known::Supported("kyty");
    }
    let lower = target.to_lowercase();
    let file_name = lower.rsplit(['\\', '/']).next().unwrap_or("");
    // Python `os.path.splitext`: a leading dot is not an extension.
    let stem = match file_name.rfind('.') {
        Some(dot) if file_name[..dot].chars().any(|c| c != '.') => &file_name[..dot],
        _ => file_name,
    };
    if let Some(key) = KNOWN_EMULATORS
        .iter()
        .find(|k| name_matches(&lower, stem, k))
    {
        return Known::Supported(key);
    }
    UNSUPPORTED_EMULATORS
        .iter()
        .find(|k| name_matches(&lower, stem, k))
        .map_or(Known::NotFound, |k| Known::Unsupported(k))
}

/// 3.x `detect_and_find_profiles`, the recognition part: the key of the
/// emulator that takes over `target`, or `None`.
pub fn detect_key(target: &str) -> Option<&'static str> {
    if target.is_empty() {
        return None;
    }
    if is_kyty_launcher(Path::new(target)) {
        return Some("kyty");
    }
    let lower = target.to_lowercase();
    if path_starts_with_keyword(&lower, "azahar") {
        return Some("azahar");
    }
    EMULATORS
        .iter()
        .map(|e| e.key)
        .filter(|k| *k != "azahar")
        .find(|k| path_starts_with_keyword(&lower, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eden_forks_come_before_eden() {
        assert_eq!(
            detect_key(r"E:\eden-windows-msvc\Lichii\lichii.exe"),
            Some("lichii")
        );
        assert_eq!(
            detect_key(r"E:\eden-windows-msvc\Eglantine\eglantine.exe"),
            Some("eglantine")
        );
        assert_eq!(detect_key(r"E:\eden-windows-msvc\eden.exe"), Some("eden"));
        assert_eq!(
            detect_key(r"E:\Lichii\Eglantine\lichii.exe"),
            Some("lichii")
        );
    }

    #[test]
    fn keyword_must_start_a_part() {
        assert_eq!(detect_key(r"D:\Games\garden of eden\game.exe"), None);
        assert_eq!(detect_key(r"D:\Games\Little Nightmares III\LN3.exe"), None);
        assert_eq!(detect_key(r"D:\softwares\tool.exe"), None);
        assert_eq!(
            detect_key("/usr/share/applications/org.ppsspp.ppsspp.desktop"),
            Some("ppsspp")
        );
        assert_eq!(detect_key(r"D:\Emu\Citron\citron-qt.exe"), Some("citron"));
        assert_eq!(detect_key(r"D:\Emu\azahar\yuzu.exe"), Some("azahar"));
        assert_eq!(detect_key(r"D:\rpcs3\yuzu\yuzu.exe"), Some("rpcs3"));
    }

    #[test]
    fn known_status_rules() {
        assert_eq!(
            known_status(r"D:\Emu\yuzu\yuzu.exe"),
            Known::Supported("yuzu")
        );
        assert_eq!(
            known_status(r"D:\Emu\x\citron-qt.exe"),
            Known::Supported("citron")
        );
        assert_eq!(
            known_status(r"D:\Emu\suyu\suyu.exe"),
            Known::Unsupported("suyu")
        );
        assert_eq!(
            known_status(r"D:\Emu\x\sudachi.exe"),
            Known::Unsupported("sudachi")
        );
        assert_eq!(
            known_status(r"D:\Games\garden of eden\eden2.exe"),
            Known::NotFound
        );
        assert_eq!(known_status(r"D:\Games\yuzuland\game.exe"), Known::NotFound);
    }

    #[test]
    fn lists_match_3x() {
        let keys: Vec<_> = EMULATORS.iter().map(|e| e.key).collect();
        let mut sorted_known = KNOWN_EMULATORS.to_vec();
        let mut sorted_keys = keys.clone();
        sorted_known.sort_unstable();
        sorted_keys.sort_unstable();
        assert_eq!(sorted_known, sorted_keys);
        for e in &EMULATORS {
            if let Some(adapter) = e.adapter {
                assert_eq!(adapter.key(), e.key);
                assert_eq!(adapter.display_name(), e.display_name);
            }
        }
    }
}
