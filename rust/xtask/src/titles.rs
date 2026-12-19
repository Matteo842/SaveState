//! `convert-title-maps`: turns the 3.x title maps (pickled Python dicts
//! with XOR-hidden names, `emulator_utils/*.pkl`) into the sorted text
//! files built into `ss-emulators` (`crates/ss-emulators/data/titles/`).
//!
//! Python decodes each map exactly as 3.x does
//! (`rust/xtask/python/convert_title_maps.py`, reads only repository
//! files); this task sorts the ids, writes one `ID<TAB>name` per line with
//! `\\`, `\t`, `\n`, `\r` escaped, and checks that reading the file back
//! gives every 3.x id the same name. Run it again when a `.pkl` changes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use ss_emulators::toolbox::titles::{TitleDb, escape};

/// `(3.x map, 4.0 file, what it is)`. Add the other maps here when their
/// emulators are ported.
const MAPS: [(&str, &str, &str); 4] = [
    (
        "switch_game_map.pkl",
        "switch.tsv",
        "Switch titles (yuzu family, Ryujinx)",
    ),
    ("ps4_game_map.pkl", "ps4.tsv", "PS4 titles (shadPS4)"),
    (
        "citra_titles_map.pkl",
        "3ds.tsv",
        "3DS titles (Citra, Azahar)",
    ),
    (
        "xenia_title_map.pkl",
        "xbox360.tsv",
        "Xbox 360 titles (Xenia)",
    ),
];

pub struct Options {
    python: String,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            python: "python".to_owned(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--python" => {
                    options
                        .python
                        .clone_from(args.next().ok_or("--python needs a value")?);
                }
                other => return Err(format!("unknown option for convert-title-maps: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let script = xtask.join("python").join("convert_title_maps.py");
    let out_dir = workspace
        .join("crates")
        .join("ss-emulators")
        .join("data")
        .join("titles");
    fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    for (pkl, file, what) in MAPS {
        let output = Command::new(&options.python)
            .args(["-I", "-B"])
            .arg(&script)
            .arg(repo)
            .arg(pkl)
            .output()
            .map_err(|e| format!("cannot start {}: {e}", options.python))?;
        if !output.status.success() {
            return Err(format!(
                "convert_title_maps.py {pkl} failed\n{}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let decoded: BTreeMap<String, String> = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("{pkl}: bad JSON from Python: {e}"))?;
        let mut text = format!(
            "# {what}: id<TAB>name, sorted by id. Generated from emulator_utils/{pkl}\n\
             # by `cargo xtask convert-title-maps`; do not edit by hand.\n"
        );
        for (id, name) in &decoded {
            if id.contains(['\t', '\n', '\r']) || id.starts_with('#') {
                return Err(format!("{pkl}: id {id:?} cannot be written"));
            }
            writeln!(text, "{id}\t{}", escape(name)).map_err(|e| e.to_string())?;
        }
        // Read it back as the app will and compare every 3.x id.
        let leaked: &'static str = Box::leak(text.clone().into_boxed_str());
        let db = TitleDb::parse(leaked);
        if db.len() != decoded.len() {
            return Err(format!(
                "{file}: {} entries read back, {} written",
                db.len(),
                decoded.len()
            ));
        }
        for (id, name) in &decoded {
            if db.get(id) != Some(name.as_str()) {
                return Err(format!("{file}: {id} does not read back as {name:?}"));
            }
        }
        let path = out_dir.join(file);
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{pkl}: {} titles -> {}", decoded.len(), path.display());
    }
    Ok(())
}
