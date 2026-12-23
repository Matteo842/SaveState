//! Builds the synthetic emulator folders of the parity fixtures
//! (`rust/tests/fixtures/emulators/<family>/cases.json`) and runs the 4.0
//! rules on them. Used by `cargo xtask parity-emulators` (which then runs
//! 3.x on the same trees) and by `tests/parity.rs`. Not part of the API.
//!
//! A world:
//! ```json
//! { "name": "yuzu-appdata", "os": "windows",
//!   "env": { "XDG_DATA_HOME": "xdg-data" },
//!   "tree": [
//!     { "save": "appdata/yuzu/nand", "title": "0100000000010000" },
//!     { "file": "emus/yuzu/yuzu.exe" },
//!     { "file": "appdata/yuzu/config/qt-config.ini", "text": "...{ROOT_FWD}..." },
//!     { "file": "x/control.nacp", "nacp": ["Fixture Quest"] },
//!     { "file": "x/sce_sys/param.bin", "param_bin": "Kyty save title" },
//!     { "file": "x/PARAM.SFO", "sfo": { "TITLE": "PSP game" } },
//!     { "file": "Desktop/yuzu.lnk", "lnk": "emus/yuzu/yuzu.exe" },
//!     { "file": "x/imkvdb.arc", "imkvdb": [["0000000000000001", "0100000000010000"]] },
//!     { "file": "x/01-GMSE-a.gci", "gci": ["GMSE", "01", "a"] },
//!     { "file": "x/data/banner.bin", "wii_banner": ["Title", "Subtitle"] },
//!     { "file": "x/banner.bin", "gc_banner": "Long name" },
//!     { "file": "x/prefs.bin", "sameboy_prefs": "{ROOT}\\GB\\boot" },
//!     { "file": "x/desmume.ini", "text_utf16": "[PathSettings]\r\n..." },
//!     { "file": "x/Mcd001.ps2", "ps2_card": "basic" },
//!     { "file": "x/xbox_hdd.qcow2", "xemu_disk": "basic" },
//!     { "file": "x/Headers/00000001/s.header", "xenia_header": "Title" },
//!     { "file": "x/vmu_save_A1.bin", "vmu": [["SONICADV_SYS", "SONIC ADVENTURE"]] },
//!     { "file": "x/bup-int.bin", "bup": { "size": "int", "saves": [["SEGARALLY_0", "RECORDS", 300]] } },
//!     { "dir": "appdata/citron" } ],
//!   "registry": { "HKCU\\Software\\Dolphin Emulator\\UserConfigPath": "G/User" },
//!   "drives": ["D"],
//!   "scans": ["emus/yuzu/yuzu.exe"],
//!   "recognize": ["emus/yuzu/yuzu.exe"] }
//! ```
//! Paths are relative to the world's root. Windows worlds get `APPDATA`
//! = `appdata`, `USERPROFILE` and `HOME` = `home`; Linux worlds get `HOME`
//! = `home` and no XDG variable unless `env` sets one. `registry` gives
//! Windows registry values (see `toolbox::win_registry`): text is a path
//! relative to the root, a number a `DWORD`. `drives` gives the Windows
//! drive roots (folders of the world; 3.x cannot be pointed at them, so
//! only 4.0 tests use it). `{ROOT}` and
//! `{ROOT_FWD}` (with `/`) in texts are the root folder. `ps2_card` and
//! `xemu_disk` copy a synthetic card of `rust/tests/fixtures/ps2mc/cards`
//! or disk of `rust/tests/fixtures/xemu` (never real data); `vmu` builds
//! a synthetic Dreamcast VMU image; `bup` a synthetic Saturn backup RAM
//! image (`size` `int`, `4M` ... `32M`; `interleaved`; saves `[name,
//! comment, data bytes]`).
//!
//! `"windows_host_only": true` marks a Windows world whose settings (or
//! registry values) hold a path of the world that Windows rules must read
//! as absolute. On Linux and macOS the temporary folder has no drive
//! letter, so those rules rightly ignore the path and the world cannot
//! give its Windows result there: the tests skip it
//! ([`skipped_on_this_host`]) and the Windows CI job checks it. The same
//! settings on Linux are covered by the Linux worlds and the Linux unit
//! tests of each family.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ss_model::EmulatorSave;
use ss_sources::drop::{EmulatorProbe, EmulatorStatus};
use ss_sources::lnk::build::{LnkSpec, lnk_bytes};
use ss_sources::py::{Environ, Os};

use crate::toolbox::{nacp, sfo};
use crate::{EmuContext, EmulatorScan, Emulators};

/// `rust/tests/fixtures`.
fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// True when world `name` of `rust/tests/fixtures/emulators/<family>` is
/// marked `"windows_host_only"` and this is not Windows: the caller skips
/// it (see the module comment). Says so on the test output.
///
/// # Panics
/// The family has no readable `cases.json` or no world `name`.
pub fn skipped_on_this_host(family: &str, name: &str) -> bool {
    if cfg!(windows) {
        return false;
    }
    let path = fixtures_dir().join(format!("emulators/{family}/cases.json"));
    let spec: Value = serde_json::from_str(
        &fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let world = spec["worlds"]
        .as_array()
        .and_then(|worlds| worlds.iter().find(|w| w["name"] == name))
        .unwrap_or_else(|| panic!("{family}: no world {name}"));
    let skipped = world["windows_host_only"].as_bool().unwrap_or(false);
    if skipped {
        eprintln!("{family}/{name}: Windows paths in the settings, checked only on Windows");
    }
    skipped
}

/// The synthetic PS2 memory card `name` (`basic`, `nested`, `empty`, ...)
/// of `rust/tests/fixtures/ps2mc/cards/<name>.ps2.zip`.
///
/// # Errors
/// No such card, or the zip cannot be read.
pub fn ps2_card_bytes(name: &str) -> Result<Vec<u8>, String> {
    let path = fixtures_dir().join(format!("ps2mc/cards/{name}.ps2.zip"));
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut zip =
        zip::ZipArchive::new(File::open(&path).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
    let mut card = Vec::new();
    zip.by_index(0)
        .map_err(|e| err(&e))?
        .read_to_end(&mut card)
        .map_err(|e| err(&e))?;
    Ok(card)
}

/// The synthetic xemu disk image `name` (`basic`, `basic-newer`, ...) of
/// `rust/tests/fixtures/xemu/<name>.qcow2.gz`.
///
/// # Errors
/// No such disk, or it cannot be unpacked.
pub fn xemu_disk_bytes(name: &str) -> Result<Vec<u8>, String> {
    let path = fixtures_dir().join(format!("xemu/{name}.qcow2.gz"));
    let mut disk = Vec::new();
    flate2::read::GzDecoder::new(
        File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?,
    )
    .read_to_end(&mut disk)
    .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(disk)
}

/// The disk image `image` with the file `TitleMeta.xbx` (`meta`) added to
/// the folder of the title `title_id`, as the game itself does.
///
/// # Errors
/// The title is not there, or the image cannot be written.
pub fn with_xemu_title_meta(
    image: Vec<u8>,
    title_id: &str,
    meta: &[u8],
) -> Result<Vec<u8>, String> {
    let write = || -> ss_xemu::Result<Option<Vec<u8>>> {
        let mut disk = ss_xemu::Qcow2::open_writable(image)?;
        let volume = ss_xemu::fatx::Volume::open_partition(&mut disk, "E")?;
        let games = volume.list_games(&mut disk, &["UDATA"])?;
        let Some(game) = games.into_iter().find(|game| game.title_id == title_id) else {
            return Ok(None);
        };
        let cluster = volume.find_free_clusters(&mut disk, 1)?[0];
        let (slot, _) = volume.find_directory_slot(&mut disk, game.entry.first_cluster)?;
        let mut entry = [0u8; 0x40];
        let name = ss_xemu::TITLE_META.as_bytes();
        entry[0] = u8::try_from(name.len()).unwrap_or_default();
        entry[1] = 0x20;
        entry[2..2 + name.len()].copy_from_slice(name);
        entry[44..48].copy_from_slice(&u32::try_from(cluster).unwrap_or_default().to_le_bytes());
        entry[48..52].copy_from_slice(&u32::try_from(meta.len()).unwrap_or_default().to_le_bytes());
        let end = volume.encode_fat_entry(volume.header.last_cluster_marker())?;
        disk.write_at(volume.fat_entry_offset(cluster)?, &end, true)?;
        disk.write_at(volume.cluster_offset(cluster)?, meta, true)?;
        disk.write_at(slot, &entry, true)?;
        Ok(Some(disk.into_inner()))
    };
    write()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no title {title_id} on the disk"))
}

/// The Switch user folder used when a save names none.
pub const DEFAULT_USER: &str = "97A1DAE861CD445AB9645267B3AB99BE";

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn native(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(rel.split('/').filter(|p| !p.is_empty()));
    path
}

fn substitute(text: &str, root: &Path) -> String {
    let root_text = root.to_string_lossy();
    text.replace("{ROOT_FWD}", &root_text.replace('\\', "/"))
        .replace("{ROOT}", &root_text)
}

/// A synthetic Saturn backup RAM image from a `bup` tree item.
fn bup_bytes(bup: &Value) -> Result<Vec<u8>, String> {
    let saves: Vec<(&str, &str, usize)> = bup["saves"].as_array().map_or_default(|saves| {
        saves
            .iter()
            .filter_map(|s| {
                let size = usize::try_from(s.get(2)?.as_u64()?).ok()?;
                Some((s.get(0)?.as_str()?, s.get(1)?.as_str()?, size))
            })
            .collect()
    });
    let size = text_of(bup, "size").unwrap_or("int");
    let interleaved = bup["interleaved"].as_bool().unwrap_or(false);
    crate::ymir::ram_bytes(size, interleaved, &saves)
        .ok_or_else(|| format!("bad backup RAM: {bup}"))
}

/// Builds the tree of `world` under `root` (which must not exist yet or be
/// empty).
pub fn build_world(world: &Value, root: &Path) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    fs::create_dir_all(root.join("home")).map_err(err)?;
    fs::create_dir_all(root.join("appdata")).map_err(err)?;
    for item in world["tree"].as_array().ok_or("world without tree")? {
        if let Some(nand) = text_of(item, "save") {
            let title = text_of(item, "title").ok_or("save without title")?;
            let user = text_of(item, "user").unwrap_or(DEFAULT_USER);
            let dir = native(root, nand)
                .join("user")
                .join("save")
                .join("0000000000000000")
                .join(user)
                .join(title);
            fs::create_dir_all(&dir).map_err(err)?;
            fs::write(dir.join("save.bin"), title.as_bytes()).map_err(err)?;
        } else if let Some(dir) = text_of(item, "dir") {
            fs::create_dir_all(native(root, dir)).map_err(err)?;
        } else if let Some(file) = text_of(item, "file") {
            let path = native(root, file);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(err)?;
            }
            let bytes = if let Some(text) = text_of(item, "text") {
                substitute(text, root).into_bytes()
            } else if let Some(text) = text_of(item, "text_utf16") {
                // As `WritePrivateProfileStringW` writes (DeSmuME): BOM, UTF-16 LE.
                let mut bytes = vec![0xFF, 0xFE];
                bytes.extend(
                    substitute(text, root)
                        .encode_utf16()
                        .flat_map(u16::to_le_bytes),
                );
                bytes
            } else if let Some(names) = item.get("nacp").and_then(Value::as_array) {
                let names: Vec<&str> = names.iter().filter_map(Value::as_str).collect();
                nacp::build(&names, "SaveState fixtures")
            } else if let Some(title) = text_of(item, "param_bin") {
                crate::kyty::param_bin(title)
            } else if let Some(values) = item.get("sfo").and_then(Value::as_object) {
                let values: Vec<(&str, &str)> = values
                    .iter()
                    .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
                    .collect();
                sfo::build(&values)
            } else if let Some(pairs) = item.get("imkvdb").and_then(Value::as_array) {
                // Ryujinx save index: [save data id, program id] in hex.
                let hex = |v: &Value| v.as_str().and_then(|t| u64::from_str_radix(t, 16).ok());
                let entries = pairs
                    .iter()
                    .map(|pair| {
                        Some(crate::ryujinx::IndexEntry {
                            save_id: hex(pair.get(0)?)?,
                            program_id: hex(pair.get(1)?)?,
                        })
                    })
                    .collect::<Option<Vec<_>>>()
                    .ok_or("imkvdb entries are [save id, program id] in hex")?;
                crate::ryujinx::index_bytes(&entries)
            } else if let Some(gci) = item.get("gci").and_then(Value::as_array) {
                let part = |i: usize| gci.get(i).and_then(Value::as_str).unwrap_or_default();
                crate::dolphin::gci_bytes(part(0), part(1), part(2))
            } else if let Some(banner) = item.get("wii_banner").and_then(Value::as_array) {
                let part = |i: usize| banner.get(i).and_then(Value::as_str).unwrap_or_default();
                crate::dolphin::wii_banner_bytes(part(0), part(1))
            } else if let Some(name) = text_of(item, "gc_banner") {
                crate::dolphin::gc_banner_bytes(name)
            } else if let Some(boot_roms) = text_of(item, "sameboy_prefs") {
                crate::sameboy::prefs_bytes(&substitute(boot_roms, root))
            } else if let Some(card) = text_of(item, "ps2_card") {
                ps2_card_bytes(card)?
            } else if let Some(disk) = text_of(item, "xemu_disk") {
                xemu_disk_bytes(disk)?
            } else if let Some(title) = text_of(item, "xenia_header") {
                crate::xenia::header_bytes(title)
            } else if let Some(saves) = item.get("vmu").and_then(Value::as_array) {
                // A formatted Dreamcast VMU with `[file name, description]`
                // saves (empty: a VMU Flycast just created).
                let saves: Vec<(&str, &str)> = saves
                    .iter()
                    .filter_map(|s| Some((s.get(0)?.as_str()?, s.get(1)?.as_str()?)))
                    .collect();
                crate::toolbox::vmu::build(&saves)
            } else if let Some(bup) = item.get("bup") {
                bup_bytes(bup)?
            } else if let Some(target) = text_of(item, "lnk") {
                let target = native(root, target).to_string_lossy().into_owned();
                lnk_bytes(&LnkSpec {
                    id_list_target: Some(target),
                    ..LnkSpec::default()
                })
            } else {
                Vec::new()
            };
            fs::write(&path, bytes).map_err(err)?;
        } else {
            return Err(format!("unknown tree item: {item}"));
        }
    }
    Ok(())
}

/// The system of `world` with its folders under `root`.
pub fn context(world: &Value, root: &Path) -> EmuContext {
    let os = match text_of(world, "os") {
        Some("linux") => Os::Linux,
        _ => Os::Windows,
    };
    let home = root.join("home").to_string_lossy().into_owned();
    let mut environ = Environ::from_pairs([("HOME", home.as_str())]);
    if os == Os::Windows {
        environ.set("USERPROFILE", &home);
        environ.set("APPDATA", &root.join("appdata").to_string_lossy());
    }
    if let Some(env) = world.get("env").and_then(Value::as_object) {
        for (name, value) in env {
            if let Some(value) = value.as_str() {
                environ.set(name, &native(root, value).to_string_lossy());
            }
        }
    }
    if let Some(values) = world.get("registry").and_then(Value::as_object) {
        for (name, value) in values {
            let text = match value {
                Value::String(rel) => native(root, rel).to_string_lossy().into_owned(),
                other => other.to_string(),
            };
            environ.set(&crate::toolbox::win_registry::env_name(name), &text);
        }
    }
    if let Some(drives) = world.get("drives").and_then(Value::as_array) {
        let roots: Vec<String> = drives
            .iter()
            .filter_map(Value::as_str)
            .map(|rel| native(root, rel).to_string_lossy().into_owned())
            .collect();
        environ.set(crate::toolbox::places::DRIVES_VAR, &roots.join(";"));
    }
    EmuContext { os, environ }
}

/// `path` with `root` replaced by `<ROOT>` and `/` separators: the form
/// both 3.x and 4.0 results are compared in.
pub fn rel(root: &Path, path: &str) -> String {
    let root_text = root.to_string_lossy().replace('\\', "/");
    let path = path.replace('\\', "/");
    match path.strip_prefix(&root_text) {
        Some(rest) => format!("<ROOT>{rest}"),
        None => path,
    }
}

/// What 4.0 does on `world` (built under `root`), in the shape the 3.x
/// oracle writes.
pub fn run_world(world: &Value, root: &Path) -> Value {
    let emulators = Emulators::new(context(world, root));
    let empty = Vec::new();
    let mut scans = Vec::new();
    for target in world["scans"].as_array().unwrap_or(&empty) {
        let target_rel = target.as_str().unwrap_or_default();
        let target_path = native(root, target_rel).to_string_lossy().into_owned();
        let key = emulators.detect(&target_path);
        let scan = key
            .as_deref()
            .map(|k| emulators.find_profiles(k, &target_path));
        let games = match &scan {
            Some(EmulatorScan::Games(games)) => games
                .iter()
                .map(|g| {
                    let mut game = json!({
                        "id": g.id(),
                        "name": g.display_name(),
                        "title_id": g.title_id,
                        "label": g.folder_label,
                        "paths": g
                            .folders()
                            .map(|f| rel(root, &f.to_string_lossy()))
                            .collect::<Vec<_>>(),
                    });
                    // The folder on the card (3.x `save_dir`), only for
                    // PCSX2: the other results stay as they were.
                    match g.to_save() {
                        EmulatorSave::Pcsx2Memcard { save_dir, .. } => {
                            game["save_dir"] = Value::from(save_dir);
                        }
                        // Ymir: the save in the backup RAM (3.x
                        // `saturn_save_id`).
                        EmulatorSave::YmirBup { save_id, .. } => {
                            game["saturn_save_id"] = Value::from(save_id);
                        }
                        _ => {}
                    }
                    // RetroArch: the profile name, which starts with the
                    // core (3.x `<core> - <name>`).
                    if g.emulator == "retroarch" {
                        game["profile"] =
                            Value::from(format!("{} - {}", g.profile_prefix(), g.display_name()));
                    }
                    game
                })
                .collect(),
            Some(EmulatorScan::NotPorted | EmulatorScan::SavesNextToRoms) | None => Vec::new(),
        };
        let mut entry = json!({ "target": target_rel, "key": key, "games": games });
        // ares, RetroArch and melonDS: whether the saves go next to the
        // ROMs (3.x ares and melonDS: the finder returned None).
        if matches!(key.as_deref(), Some("ares" | "retroarch" | "melonds")) {
            entry["saves_path_not_set"] =
                Value::from(matches!(scan, Some(EmulatorScan::SavesNextToRoms)));
        }
        scans.push(entry);
    }
    let mut recognize = Vec::new();
    for path in world["recognize"].as_array().unwrap_or(&empty) {
        let path_rel = path.as_str().unwrap_or_default();
        let full = native(root, path_rel).to_string_lossy().into_owned();
        let known = match emulators.known_emulator(&full) {
            EmulatorStatus::Supported(k) => json!(["supported", k]),
            EmulatorStatus::Unsupported(k) => json!(["unsupported", k]),
            EmulatorStatus::NotFound => json!(["not_found", null]),
        };
        recognize.push(json!({
            "path": path_rel,
            "known": known,
            "detect": emulators.detect(&full),
        }));
    }
    json!({ "scans": scans, "recognize": recognize })
}
