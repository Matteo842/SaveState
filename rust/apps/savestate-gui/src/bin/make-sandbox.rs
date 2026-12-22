//! `make-sandbox`: creates the folder the GUI runs on during development
//! (`rust/target/gui-sandbox/` by default), so the 4.0 never touches the
//! real configuration, saves or backups. The folder holds:
//!
//! - `SAVESTATE-SANDBOX.txt`, the marker the GUI and `ss-service` look for:
//!   every write outside this folder is refused;
//! - `config/`: `settings.json`, `game_save_profiles.json` and the 3.x
//!   library files (favorites, notes, locks);
//! - with `--demo`, `games/` (fake programs that hold only an icon) and
//!   `pictures/` (files for "Change Icon..."), and the pretended computer
//!   `pc/` (Steam, Minecraft, launchers, emulators, games to drop);
//! - `saves/`: the save folders the profiles point to;
//! - `backups/`: the backup folder of the settings.
//!
//! Three ways to fill it:
//!
//! - `--demo`: the profiles of the 3.4 screenshot, with small fake saves and
//!   real backups made by `ss-service`. Reads nothing outside the sandbox.
//! - `--from-real`: a copy of the real 3.x configuration (found as 3.x finds
//!   it, or `--source <dir>`). Only files are READ there; the save paths of
//!   every profile are rewritten to copies inside `saves/`, the backup folder
//!   to `backups/` (with the newest backups of each profile). Without
//!   `--write` it only prints what it would copy. `cloud_settings.json` is
//!   never copied.
//! - `--computer`: only adds `pc/` to an existing sandbox. Without `pc/` the
//!   window searches games on the real computer (it only reads there).

#[path = "make-sandbox/computer.rs"]
mod computer;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Map, Value, json};
use ss_platform::game_icon::{IconSource, build};
use ss_service::{
    AppService, BACKUP_NOTES_FILE_NAME, BackupChoices, FAVORITES_FILE_NAME, NoEvents,
    PROFILE_NOTES_FILE_NAME, SANDBOX_MARKER_FILE_NAME, ServiceConfig,
};
use ss_store::{ConfigLocation, Env, LOCKED_BACKUPS_FILE_NAME};

const SETTINGS: &str = "settings.json";
const PROFILES: &str = "game_save_profiles.json";

const USAGE: &str = "\
make-sandbox --demo [--out <dir>] [--replace]
make-sandbox --from-real [--source <config dir>] [--out <dir>] [--backups <n>]
             [--max-mb <n>] [--item-mb <n>] [--replace] [--write]
make-sandbox --computer [--out <dir>]

  --demo        fake profiles (the 3.4 screenshot), nothing real is read
  --from-real   copy of the real 3.x configuration (read only)
  --computer    adds a pretended computer (pc/: Steam, Minecraft, launchers)
                to a sandbox that is already there; delete pc/ to undo it
  --write       really create it (without: only print what would be copied)
  --out         sandbox folder (default rust/target/gui-sandbox)
  --replace     delete an existing sandbox folder first (only one with the marker)
  --backups     newest backups copied per profile (default 3; locked ones too)
  --max-mb      size limit of everything copied, in MB (default 2048)
  --item-mb     size limit of one save folder or backup, in MB (default 200)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Demo,
    FromReal,
    Computer,
}

#[derive(Debug, Default)]
struct Args {
    mode: Option<Mode>,
    write: bool,
    replace: bool,
    out: Option<PathBuf>,
    source: Option<PathBuf>,
    backups: usize,
    max_bytes: u64,
    max_item_bytes: u64,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        backups: 3,
        max_bytes: 2048 * 1024 * 1024,
        max_item_bytes: 200 * 1024 * 1024,
        ..Args::default()
    };
    let mut items = std::env::args().skip(1);
    while let Some(item) = items.next() {
        let mut value = |name: &str| items.next().ok_or(format!("{name} needs a value"));
        match item.as_str() {
            "--demo" if args.mode.is_none() => args.mode = Some(Mode::Demo),
            "--from-real" if args.mode.is_none() => args.mode = Some(Mode::FromReal),
            "--computer" if args.mode.is_none() => args.mode = Some(Mode::Computer),
            "--write" => args.write = true,
            "--replace" => args.replace = true,
            "--out" => args.out = Some(PathBuf::from(value("--out")?)),
            "--source" => args.source = Some(PathBuf::from(value("--source")?)),
            "--backups" => {
                args.backups = value("--backups")?
                    .parse()
                    .map_err(|_| "--backups needs a number")?;
            }
            "--max-mb" => {
                let mb: u64 = value("--max-mb")?
                    .parse()
                    .map_err(|_| "--max-mb needs a number")?;
                args.max_bytes = mb * 1024 * 1024;
            }
            "--item-mb" => {
                let mb: u64 = value("--item-mb")?
                    .parse()
                    .map_err(|_| "--item-mb needs a number")?;
                args.max_item_bytes = mb * 1024 * 1024;
            }
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    if args.mode.is_none() {
        return Err(format!("give --demo, --from-real or --computer\n\n{USAGE}"));
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let out = args.out.clone().unwrap_or_else(default_out);
    let out = std::path::absolute(&out).unwrap_or(out);
    let result = match args.mode {
        Some(Mode::Demo) => make_demo(&out, args.replace),
        Some(Mode::Computer) => add_computer(&out),
        _ => make_from_real(&args, &out),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn default_out() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/gui-sandbox")
}

fn io<T>(result: std::io::Result<T>, what: &Path) -> Result<T, String> {
    result.map_err(|error| format!("{}: {error}", what.display()))
}

/// Makes `out` an empty sandbox folder with its marker. An existing folder
/// is deleted only with `--replace` and only if it has the marker.
fn prepare(out: &Path, replace: bool, how: &str) -> Result<(), String> {
    if out.exists() {
        if !out.join(SANDBOX_MARKER_FILE_NAME).is_file() {
            return Err(format!(
                "{} exists and is not a sandbox (no {SANDBOX_MARKER_FILE_NAME}): not touched",
                out.display()
            ));
        }
        if !replace {
            return Err(format!(
                "{} already exists: add --replace to make it again",
                out.display()
            ));
        }
        make_writable(out);
        io(fs::remove_dir_all(out), out)?;
    }
    for dir in ["config", "saves", "backups"] {
        io(fs::create_dir_all(out.join(dir)), out)?;
    }
    let marker = format!(
        "SaveState 4.0 development sandbox ({how}).\n\
         The 4.0 GUI refuses to write outside this folder.\n\
         It can be deleted at any time.\n"
    );
    io(fs::write(out.join(SANDBOX_MARKER_FILE_NAME), marker), out)
}

/// `--computer`: only in a folder with the marker.
fn add_computer(out: &Path) -> Result<(), String> {
    if !out.join(SANDBOX_MARKER_FILE_NAME).is_file() {
        return Err(format!("{} is not a sandbox", out.display()));
    }
    computer::make(out)
}

/// Locked backups are read-only (3.x behaviour): clear the flag before a delete.
fn make_writable(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            make_writable(&path);
        } else if let Ok(metadata) = fs::metadata(&path) {
            let mut permissions = metadata.permissions();
            if permissions.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                let _ = fs::set_permissions(&path, permissions);
            }
        }
    }
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    io(fs::write(path, text), path)
}

fn open_service(out: &Path) -> Result<AppService, String> {
    AppService::open(ServiceConfig {
        config_dir: Some(out.join("config")),
        sandbox_root: Some(out.to_path_buf()),
    })
    .map_err(|error| error.to_string())
}

// ---------------------------------------------------------------------------
// --demo
// ---------------------------------------------------------------------------

/// Name, favorite, number of backups: the rows of docs/rust-rewrite/ui-3.4/home.png.
const DEMO: [(&str, bool, usize); 11] = [
    ("Hollow Lantern", true, 5),
    ("Pixel Knights", true, 2),
    ("Starfall Odyssey", true, 3),
    ("Clockwork Garden", false, 2),
    ("Ember Tactics", false, 2),
    ("Frostbite Harbor", false, 0),
    ("Lunar Farm", false, 1),
    ("Neon Drift", false, 3),
    ("Quiet Meadow", false, 0),
    ("Rune Forge", false, 1),
    ("Tidal Echo", false, 2),
];

/// The color of the icon in each fake program; the other games have none.
const DEMO_ICONS: [(&str, &str); 7] = [
    ("Hollow Lantern", "#5b6ee1"),
    ("Pixel Knights", "#3fa66a"),
    ("Starfall Odyssey", "#8e5bd0"),
    ("Clockwork Garden", "#c98a1b"),
    ("Lunar Farm", "#d0a92c"),
    ("Neon Drift", "#d1468f"),
    ("Rune Forge", "#a8472f"),
];

/// A square with a star or an H, as an SVG picture.
fn demo_picture(star: bool, color: &str) -> String {
    let shape = if star {
        "M16 5l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z"
    } else {
        "M9 7h5v7h4V7h5v18h-5v-7h-4v7H9z"
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="1" y="1" width="30" height="30" rx="6" fill="{color}"/><path d="{shape}" fill="#fff"/></svg>"##
    )
}

/// `games/<name>/<name>.exe` for each game with an icon, and `pictures/`.
fn make_demo_icons(out: &Path) -> Result<BTreeMap<&'static str, PathBuf>, String> {
    let icon = |svg: &str| IconSource::from_picture(svg.as_bytes()).map_err(|e| e.to_string());
    let mut programs = BTreeMap::new();
    for (name, color) in DEMO_ICONS {
        let dir = out.join("games").join(name);
        io(fs::create_dir_all(&dir), &dir)?;
        let program = dir.join(format!("{name}.exe"));
        let ico = icon(&demo_picture(false, color))?.ico();
        io(fs::write(&program, build::program(&[(1, &ico)])), &program)?;
        programs.insert(name, program);
    }
    let pictures = out.join("pictures");
    io(fs::create_dir_all(&pictures), &pictures)?;
    let star = demo_picture(true, "#a10808");
    for (file, bytes) in [
        ("star.svg", star.clone().into_bytes()),
        ("star.png", icon(&star)?.png(256)),
        ("not-a-picture.png", b"this is text".to_vec()),
    ] {
        let path = pictures.join(file);
        io(fs::write(&path, bytes), &path)?;
    }
    Ok(programs)
}

fn make_demo(out: &Path, replace: bool) -> Result<(), String> {
    prepare(out, replace, "demo data")?;
    let config = out.join("config");
    write_json(
        &config.join(SETTINGS),
        &json!({
            "backup_base_dir": out.join("backups"),
            "max_backups": 5,
            "check_free_space_enabled": false,
            "theme": "dark",
            "language": "auto",
        }),
    )?;
    let programs = make_demo_icons(out)?;
    let mut profiles = Map::new();
    let mut favorites = Map::new();
    for (name, favorite, _) in DEMO {
        let folder = out.join("saves").join(name);
        io(fs::create_dir_all(&folder), &folder)?;
        io(
            fs::write(folder.join("slot1.sav"), format!("{name} slot 1\n")),
            &folder,
        )?;
        io(
            fs::write(folder.join("settings.ini"), "volume=80\n"),
            &folder,
        )?;
        let mut entry = json!({ "paths": [folder] });
        if let Some(program) = programs.get(name) {
            entry["game_executable"] = json!(program);
        }
        if matches!(name, "Rune Forge" | "Tidal Echo") {
            entry["member_of_group"] = json!("Weekend Pack");
        }
        profiles.insert(name.to_owned(), entry);
        if favorite {
            favorites.insert(name.to_owned(), json!(true));
        }
    }
    profiles.insert(
        "Weekend Pack".into(),
        json!({ "type": "group", "profiles": ["Rune Forge", "Tidal Echo"] }),
    );
    write_json(
        &config.join(PROFILES),
        &json!({ "__metadata__": { "version": 1 }, "profiles": profiles }),
    )?;
    write_json(&config.join(FAVORITES_FILE_NAME), &Value::Object(favorites))?;
    write_json(
        &config.join(PROFILE_NOTES_FILE_NAME),
        &json!({ "Hollow Lantern": "Chapter 3, before the boss." }),
    )?;

    // Real backups, one round per second so every zip gets its own name.
    let service = open_service(out)?;
    let ids: BTreeMap<String, String> = service
        .profiles()
        .into_iter()
        .flat_map(|row| {
            let members: Vec<(String, String)> = row
                .members
                .iter()
                .map(|member| (member.name.clone(), member.id.clone()))
                .collect();
            std::iter::once((row.name, row.id)).chain(members)
        })
        .collect();
    let rounds = DEMO.iter().map(|(_, _, count)| *count).max().unwrap_or(0);
    for round in 0..rounds {
        let due: Vec<String> = DEMO
            .iter()
            .filter(|(_, _, count)| *count > round)
            .filter_map(|(name, _, _)| ids.get(*name).cloned())
            .collect();
        let report = service
            .backup(&due, false, BackupChoices::default(), &NoEvents)
            .map_err(|error| error.to_string())?;
        println!(
            "backup round {}: {} zip(s)",
            round + 1,
            report.results.len()
        );
        sleep(Duration::from_millis(1100));
    }
    if let Some(id) = ids.get("Hollow Lantern") {
        let backups = service.backups(id).map_err(|error| error.to_string())?;
        if let Some(third) = backups.get(2) {
            service
                .set_lock(id, Some(Path::new(&third.path)))
                .map_err(|error| error.to_string())?;
        }
    }
    computer::make(out)?;
    println!("demo sandbox ready: {}", out.display());
    Ok(())
}

// ---------------------------------------------------------------------------
// --from-real
// ---------------------------------------------------------------------------

/// One thing to copy into the sandbox.
struct Copy {
    from: PathBuf,
    to: PathBuf,
    bytes: u64,
}

fn size_of(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::read_dir(path).map_or(0, |entries| {
            entries.flatten().map(|entry| size_of(&entry.path())).sum()
        }),
        Ok(metadata) if metadata.is_file() => metadata.len(),
        _ => 0,
    }
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let metadata = io(fs::symlink_metadata(from), from)?;
    if metadata.is_dir() {
        io(fs::create_dir_all(to), to)?;
        for entry in io(fs::read_dir(from), from)?.flatten() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        if let Some(parent) = to.parent() {
            io(fs::create_dir_all(parent), parent)?;
        }
        io(fs::copy(from, to), from)?;
    }
    Ok(())
}

/// A file or folder name usable on every system ("Hollow: Lantern" → "Hollow_ Lantern").
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_owned();
    if cleaned.is_empty() {
        "profile".into()
    } else {
        cleaned
    }
}

/// Comparable form of a path, as 3.x `normcase(normpath())` on Windows.
fn norm(path: &str) -> String {
    let path = path.replace('/', "\\");
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    }
}

/// `path` moved from under `old_root` to under `new_root`, if it was there.
fn rebase(path: &str, old_root: &Path, new_root: &Path) -> Option<PathBuf> {
    let old = norm(&old_root.display().to_string());
    let old = old.trim_end_matches('\\');
    let lowered = norm(path);
    let rest = lowered.strip_prefix(old)?;
    if !(rest.is_empty() || rest.starts_with('\\')) {
        return None;
    }
    // Keep the original case of the part after the root.
    let tail = &path[path.len() - rest.len()..];
    Some(new_root.join(tail.trim_start_matches(['\\', '/'])))
}

struct Plan {
    copies: Vec<Copy>,
    skipped: Vec<String>,
    notes: Vec<String>,
    files: BTreeMap<&'static str, Value>,
}

fn make_from_real(args: &Args, out: &Path) -> Result<(), String> {
    let source = match &args.source {
        Some(dir) => dir.clone(),
        None => {
            ConfigLocation::resolve(&Env::from_system(None))
                .map_err(|error| error.to_string())?
                .dir
        }
    };
    println!("real configuration (read only): {}", source.display());
    let settings_text = io(fs::read_to_string(source.join(SETTINGS)), &source)?;
    let mut settings: Value = serde_json::from_str(settings_text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("settings.json: {error}"))?;
    let real_backups = settings
        .get("backup_base_dir")
        .and_then(Value::as_str)
        .map_or_else(ss_store::default_backup_dir, PathBuf::from);
    println!("real backup folder (read only): {}", real_backups.display());
    for real in [&source, &real_backups] {
        if out.starts_with(real) {
            return Err(format!(
                "the sandbox {} is inside {}",
                out.display(),
                real.display()
            ));
        }
    }

    let plan = plan_copy(args, out, &source, &real_backups, &mut settings)?;
    let total: u64 = plan.copies.iter().map(|copy| copy.bytes).sum();
    println!();
    for copy in &plan.copies {
        println!("copy {:>10} KB  {}", copy.bytes / 1024, copy.from.display());
    }
    for line in &plan.skipped {
        println!("skip  {line}");
    }
    for line in &plan.notes {
        println!("note  {line}");
    }
    println!(
        "\n{} item(s), {} MB in total",
        plan.copies.len(),
        total / (1024 * 1024)
    );
    if !args.write {
        println!(
            "dry run: nothing written. Add --write to create {}",
            out.display()
        );
        return Ok(());
    }

    prepare(out, args.replace, "copy of the real configuration")?;
    for (name, value) in &plan.files {
        write_json(&out.join("config").join(name), value)?;
    }
    for copy in &plan.copies {
        copy_tree(&copy.from, &copy.to)?;
    }
    println!("sandbox ready: {}", out.display());
    Ok(())
}

fn read_optional(path: &Path) -> Result<Option<Value>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = io(fs::read_to_string(path), path)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map(Some)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[allow(clippy::too_many_lines)]
fn plan_copy(
    args: &Args,
    out: &Path,
    source: &Path,
    real_backups: &Path,
    settings: &mut Value,
) -> Result<Plan, String> {
    let sandbox_backups = out.join("backups");
    let mut plan = Plan {
        copies: Vec::new(),
        skipped: Vec::new(),
        notes: Vec::new(),
        files: BTreeMap::new(),
    };
    let mut budget = args.max_bytes;
    let mut take = |plan: &mut Plan, from: PathBuf, to: PathBuf| {
        let bytes = size_of(&from);
        if bytes > args.max_item_bytes || bytes > budget {
            let limit = if bytes > args.max_item_bytes {
                "--item-mb"
            } else {
                "--max-mb"
            };
            plan.skipped.push(format!(
                "{} ({} MB, over {limit})",
                from.display(),
                bytes / (1024 * 1024)
            ));
        } else {
            budget -= bytes;
            plan.copies.push(Copy { from, to, bytes });
        }
    };

    // settings.json: backups in the sandbox, never portable.
    if let Some(object) = settings.as_object_mut() {
        object.insert("backup_base_dir".into(), json!(sandbox_backups));
        object.insert("portable_config_only".into(), json!(false));
    }
    plan.files.insert(SETTINGS, settings.clone());

    // game_save_profiles.json: every save path points into saves/.
    let mut profiles = read_optional(&source.join(PROFILES))?.unwrap_or_else(|| json!({}));
    let entries = if profiles.get("__metadata__").is_some() {
        profiles.get_mut("profiles").and_then(Value::as_object_mut)
    } else {
        profiles.as_object_mut()
    };
    let mut used = BTreeSet::new();
    for (name, entry) in entries.into_iter().flatten() {
        let mut folder = safe_name(name);
        while !used.insert(folder.to_lowercase()) {
            folder.push('_');
        }
        let base = out.join("saves").join(&folder);
        let mut index = 0;
        let mut move_path = |plan: &mut Plan, real: &str| -> PathBuf {
            index += 1;
            let file = Path::new(real)
                .file_name()
                .map_or_else(|| "save".into(), ToOwned::to_owned);
            let target = base.join(index.to_string()).join(file);
            if Path::new(real).exists() {
                take(plan, PathBuf::from(real), target.clone());
            } else {
                plan.skipped
                    .push(format!("{real} (profile '{name}': not found)"));
            }
            target
        };
        match entry {
            Value::String(real) => {
                let real = real.clone();
                *entry = json!(move_path(&mut plan, &real));
            }
            Value::Object(object) => {
                let mut moved: BTreeMap<String, PathBuf> = BTreeMap::new();
                for key in ["paths", "path", "hdd_path"] {
                    match object.get_mut(key) {
                        Some(Value::String(real)) => {
                            let target = moved
                                .entry(norm(real))
                                .or_insert_with(|| move_path(&mut plan, real))
                                .clone();
                            *real = target.display().to_string();
                        }
                        Some(Value::Array(list)) => {
                            for item in list.iter_mut() {
                                if let Value::String(real) = item {
                                    let target = moved
                                        .entry(norm(real))
                                        .or_insert_with(|| move_path(&mut plan, real))
                                        .clone();
                                    *real = target.display().to_string();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let other: Vec<&String> = object
                    .iter()
                    .filter(|(key, value)| {
                        !["paths", "path", "hdd_path"].contains(&key.as_str())
                            && value.as_str().is_some_and(|text| {
                                Path::new(text).is_absolute() && Path::new(text).exists()
                            })
                    })
                    .map(|(key, _)| key)
                    .collect();
                if !other.is_empty() {
                    plan.notes.push(format!(
                        "profile '{name}': {other:?} still point to real files (only read; writes are refused)"
                    ));
                }
            }
            _ => {}
        }
    }
    plan.files.insert(PROFILES, profiles);

    // Library files: names stay, backup paths move to the sandbox backups.
    for name in [FAVORITES_FILE_NAME, PROFILE_NOTES_FILE_NAME] {
        if let Some(value) = read_optional(&source.join(name))? {
            plan.files.insert(name, value);
        }
    }
    let mut locked_real: Vec<PathBuf> = Vec::new();
    if let Some(mut value) = read_optional(&source.join(LOCKED_BACKUPS_FILE_NAME))? {
        if let Some(Value::Object(locked)) = value.get_mut("locked") {
            for path in locked.values_mut() {
                if let Value::String(real) = path {
                    locked_real.push(PathBuf::from(real.as_str()));
                    if let Some(moved) = rebase(real, real_backups, &sandbox_backups) {
                        *real = moved.display().to_string();
                    }
                }
            }
        }
        plan.files.insert(LOCKED_BACKUPS_FILE_NAME, value);
    }
    if let Some(Value::Object(notes)) = read_optional(&source.join(BACKUP_NOTES_FILE_NAME))? {
        let moved: Map<String, Value> = notes
            .into_iter()
            .filter_map(|(key, note)| {
                rebase(&key, real_backups, &sandbox_backups)
                    .map(|path| (norm(&path.display().to_string()), note))
            })
            .collect();
        plan.files
            .insert(BACKUP_NOTES_FILE_NAME, Value::Object(moved));
    }

    // Backups: the newest ones of each profile folder, plus the locked ones.
    let locked: BTreeSet<String> = locked_real
        .iter()
        .map(|path| norm(&path.display().to_string()))
        .collect();
    if let Ok(folders) = fs::read_dir(real_backups) {
        for folder in folders.flatten() {
            let path = folder.path();
            let name = folder.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || name.starts_with('.') {
                continue;
            }
            let mut zips: Vec<(String, PathBuf)> = fs::read_dir(&path).map_or_else(
                |_| Vec::new(),
                |entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|zip| {
                            zip.extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                        })
                        .map(|zip| {
                            (
                                zip.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                                zip,
                            )
                        })
                        .collect()
                },
            );
            // Names end with _YYYYMMDD_HHMMSS: newest last when sorted.
            zips.sort();
            let count = zips.len();
            for (position, (file, zip)) in zips.into_iter().enumerate() {
                let newest = position + args.backups >= count;
                if newest || locked.contains(&norm(&zip.display().to_string())) {
                    take(&mut plan, zip, sandbox_backups.join(&name).join(file));
                }
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebase_keeps_the_tail_and_ignores_other_folders() {
        let old = Path::new(r"D:\Backups");
        let new = Path::new(r"C:\sandbox\backups");
        assert_eq!(
            rebase(r"D:\Backups\Game\Backup_Game_20261212_092000.zip", old, new),
            Some(new.join(r"Game\Backup_Game_20261212_092000.zip"))
        );
        assert_eq!(rebase(r"D:\BackupsOld\x.zip", old, new), None);
    }

    #[test]
    fn safe_names_have_no_reserved_characters() {
        assert_eq!(safe_name("Hollow: Lantern?"), "Hollow_ Lantern_");
        assert_eq!(safe_name("..."), "profile");
    }
}
