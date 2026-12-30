//! Profiles and groups (`detect`, `new-profile`, `delete-profile`, `group`),
//! the configuration as a whole (`import-config`, `portable`), Steam
//! (`games`, `steam-games`, `steam-cloud`) and Minecraft (`minecraft`): through
//! `ss-service`, the same code as the window program.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use ss_service::{
    AnalysisStep, AppService, BatchProfile, BatchProfiles, Detection, DropView, EmulatorProfiles,
    GameItem, GameRequest, GameSource, GameToAnalyze, GroupEdit, GroupSettingsEdit, NewProfile,
    SteamStore, steam_folder,
};
use ss_sources::drop::{DropPayload, DroppedItem};
use ss_store::{BACKUP_CONFIG_DIR_NAME, Env, portable_pointer_path};

use crate::args::ProfileCommand;
use crate::platform::{message, open, profile_id};

/// The command line stops with Ctrl+C, not with a cancel flag.
static NEVER: AtomicBool = AtomicBool::new(false);

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: ProfileCommand,
) -> Result<bool, String> {
    let service = open(config_dir, sandbox).map_err(|e| message(&e))?;
    match command {
        ProfileCommand::Detect {
            target,
            steam_dir,
            add,
        } => detect(&service, &target, steam_dir.as_deref(), add),
        ProfileCommand::NewProfile { name, path } => {
            let name = service
                .check_new_profile_name(&name)
                .map_err(|e| message(&e))?;
            new_profile(&service, &name, &path.display().to_string(), None, None)?;
            Ok(true)
        }
        ProfileCommand::DeleteProfile { profile, yes } => delete(&service, &profile, yes),
        ProfileCommand::GroupCreate {
            name,
            members,
            settings,
        } => {
            let settings = if settings.is_empty() {
                None
            } else {
                Some(group_settings(&settings)?)
            };
            service
                .create_group(&name, &members, settings.as_ref())
                .map_err(|e| message(&e))?;
            println!(
                "Group created: {} ({} profile(s))",
                name.trim(),
                members.len()
            );
            Ok(true)
        }
        ProfileCommand::GroupRename { group, name } => edit_group(
            &service,
            &GroupEdit {
                group: group_id(&service, &group)?,
                name: Some(name),
                ..GroupEdit::default()
            },
        ),
        ProfileCommand::GroupMembers { group, members } => edit_group(
            &service,
            &GroupEdit {
                group: group_id(&service, &group)?,
                members: Some(members),
                ..GroupEdit::default()
            },
        ),
        ProfileCommand::GroupSettings {
            group,
            settings,
            off,
        } => edit_group(
            &service,
            &GroupEdit {
                group: group_id(&service, &group)?,
                settings: Some(if off {
                    GroupSettingsEdit::default()
                } else {
                    group_settings(&settings)?
                }),
                ..GroupEdit::default()
            },
        ),
        ProfileCommand::ImportConfig { yes } => import_config(&service, yes),
        ProfileCommand::Portable { on, yes, exe } => portable(&service, on, yes, exe.as_deref()),
        ProfileCommand::Games { saves, steam_dir } => {
            installed_games(&service, steam_dir.as_deref(), saves)
        }
        ProfileCommand::SteamGames {
            cloud,
            refresh,
            steam_dir,
        } => steam_games(&service, steam_dir.as_deref(), cloud, refresh),
        ProfileCommand::SteamCloud { app_ids, refresh } => {
            let rows = service
                .steam_cloud(
                    &app_ids,
                    Some(&SteamStore::steam()),
                    refresh,
                    &NEVER,
                    &mut |_| {},
                )
                .map_err(|e| message(&e))?;
            for row in &rows {
                println!("{}  {}", row.app_id, cloud_text(row.cloud));
            }
            Ok(rows.iter().all(|row| row.cloud.is_some()))
        }
        ProfileCommand::Minecraft => {
            minecraft(&service);
            Ok(true)
        }
    }
}

/// The Steam folder: `--steam-dir`, or the one Steam itself names.
fn steam_path(steam_dir: Option<&Path>) -> Option<String> {
    steam_dir.map_or_else(steam_folder, |dir| Some(dir.display().to_string()))
}

/// `detect`: what a drop on the window does, as text; `add` also creates
/// what the window offers first.
fn detect(
    service: &AppService,
    target: &Path,
    steam_dir: Option<&Path>,
    add: bool,
) -> Result<bool, String> {
    let steam = steam_path(steam_dir);
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(target.display().to_string())],
    };
    match service.identify_drop(&payload, steam.as_deref()) {
        DropView::Ignored => Err(format!("nothing to do with {}", target.display())),
        DropView::Message { code, values } => Err(drop_message(code, &values)),
        DropView::Game { request, existing } => {
            detect_game(service, &request, existing, steam.as_deref(), add)
        }
        DropView::Games { launcher, items } => {
            detect_games(service, launcher.as_deref(), &items, steam.as_deref(), add)
        }
        DropView::Emulator {
            key,
            name,
            executable,
            games,
            rom_folder,
            ..
        } => {
            println!("Emulator: {name}");
            if let Some(folder) = &rom_folder {
                println!("ROM folder: {folder}");
            }
            if games.is_empty() {
                println!("No games with saves found.");
                return Ok(false);
            }
            // The window ticks the first folder of each game.
            let picked: Vec<_> = games
                .iter()
                .filter_map(|group| group.options.first().cloned())
                .collect();
            for group in &games {
                for (index, game) in group.options.iter().enumerate() {
                    let place = game.place.as_ref().map(|place| place.text.as_str());
                    match (index, place) {
                        (0, None) => println!("  {}  {}", game.name, game.save_path),
                        (0, Some(place)) => {
                            println!("  {}  {} ({place})", game.name, game.save_path);
                        }
                        (_, place) => println!(
                            "    or {} ({})",
                            game.save_path,
                            place.unwrap_or("another folder")
                        ),
                    }
                }
            }
            if !add {
                println!("Nothing was changed. Run again with --add to create these profiles.");
                return Ok(true);
            }
            let added = service
                .create_emulator_profiles(&EmulatorProfiles {
                    key,
                    executable,
                    games: picked,
                })
                .map_err(|e| message(&e))?;
            println!(
                "Profiles created: {}; already there: {}",
                added.added.len(),
                added.skipped
            );
            for profile in &added.joined {
                println!(
                    "Saves added to the profile '{}': make a backup to have them in it",
                    profile.name
                );
            }
            Ok(true)
        }
        DropView::RomFolder { name, searched, .. } => {
            let searched = searched.map_or_else(String::new, |folder| format!(" in {folder}"));
            Err(format!(
                "{name} keeps its saves next to the games, and none were found{searched}: choose the ROM folder in SaveState"
            ))
        }
    }
}

/// The games of a launcher's library, each with its best save folder.
fn detect_games(
    service: &AppService,
    launcher: Option<&str>,
    items: &[GameItem],
    steam: Option<&str>,
    add: bool,
) -> Result<bool, String> {
    if let Some(launcher) = launcher {
        println!("Launcher: {launcher}");
    }
    let games: Vec<GameToAnalyze> = (0..)
        .zip(items)
        .map(|(id, item)| GameToAnalyze {
            id,
            name: item.name.clone(),
            path: item.path.clone(),
            app_id: None,
        })
        .collect();
    let mut profiles = Vec::new();
    service
        .analyze_games(&GameSource::Items, &games, steam, &NEVER, &mut |step| {
            let AnalysisStep::Finished { game } = step else {
                return;
            };
            let name = &games[game.id as usize].name;
            let Some(found) = game.found else {
                println!("  {name}  (no save folder found)");
                return;
            };
            println!("  {name}  {}", found.path);
            profiles.push(BatchProfile {
                name: name.clone(),
                path: found.path,
                executable: game.executable,
                install_dir: game.install_dir,
                replaces: None,
            });
        })
        .map_err(|e| message(&e))?;
    if !add {
        println!("Nothing was changed. Run again with --add to create these profiles.");
        return Ok(true);
    }
    let saved = service
        .create_profiles(&BatchProfiles {
            profiles,
            clean_names: true,
        })
        .map_err(|e| message(&e))?;
    println!("Profiles created: {}", saved.added.len());
    for game in &saved.failed {
        println!("Not created: {}  {}", game.name, game.error.message);
    }
    Ok(saved.failed.is_empty())
}

fn detect_game(
    service: &AppService,
    request: &GameRequest,
    existing: Option<&str>,
    steam: Option<&str>,
    add: bool,
) -> Result<bool, String> {
    println!("Game: {}", request.profile_name);
    if let Some(dir) = &request.install_dir {
        println!("Install folder: {dir}");
    }
    if let Some(app_id) = &request.steam_app_id {
        println!("Steam app id: {app_id}");
    }
    if let Some(kind) = existing {
        println!("Note: a {kind} with this name exists.");
    }
    let detection = service
        .detect_save_paths(request, steam)
        .map_err(|e| message(&e))?;
    let paths = match detection {
        Detection::Found { paths } => paths,
        Detection::NotFound => {
            println!(
                "No save folder found. Give it yourself: savestate-cli new-profile \"{}\" <save folder>",
                request.profile_name
            );
            return Ok(false);
        }
        Detection::Interrupted => return Err("Search interrupted.".to_owned()),
        Detection::Error { message } => {
            return Err(format!(
                "the search failed: {}",
                message.as_deref().unwrap_or("internal error")
            ));
        }
    };
    println!("Save folders found, best first:");
    for path in &paths {
        let saves = match path.has_saves {
            Some(true) => "saves inside",
            Some(false) => "no saves detected",
            None => "unknown",
        };
        println!("  {}  (score {}, {saves})", path.path, path.score);
    }
    let Some(best) = paths.first() else {
        return Ok(false);
    };
    if !add {
        // Plain quotes, so the line can be pasted into a shell as it is.
        println!(
            "Nothing was changed. To create the profile: savestate-cli new-profile \"{}\" \"{}\"",
            request.profile_name, best.path
        );
        return Ok(true);
    }
    if existing.is_some() {
        return Err(format!(
            "{:?} exists: delete it first or use new-profile with another name",
            request.profile_name
        ));
    }
    new_profile(
        service,
        &request.profile_name,
        &best.path,
        request.executable.clone(),
        request.install_dir.clone(),
    )?;
    Ok(true)
}

fn new_profile(
    service: &AppService,
    name: &str,
    path: &str,
    executable: Option<String>,
    install_dir: Option<String>,
) -> Result<(), String> {
    service
        .create_profile(&NewProfile {
            name: name.to_owned(),
            path: path.to_owned(),
            executable,
            install_dir,
            overwrite: false,
        })
        .map_err(|e| message(&e))?;
    println!("Profile created: {name} ({path})");
    Ok(())
}

/// The English text of a drop message (the window shows it translated).
fn drop_message(code: &str, values: &[String]) -> String {
    let value = |index: usize| values.get(index).map_or("", String::as_str);
    match code {
        "steamInvalidUrl" => "not a valid Steam link".to_owned(),
        "steamGameNotInstalled" => format!("Steam game {} is not installed", value(0)),
        "unsupportedEmulator" => format!("{} is not supported yet", value(0)),
        "unsupportedLauncher" => format!("the {} launcher is not supported", value(0)),
        "launcherLocked" => format!(
            "{} keeps its game list locked ({}): close it and try again",
            value(0),
            value(1)
        ),
        "folderShortcutNotSupported" => "a shortcut to a folder cannot be used".to_owned(),
        "noExecutableInFolder" => format!("no program found in {}", value(0)),
        "noValidFiles" => "nothing usable was given".to_owned(),
        "shortcutUnresolved" => format!("the shortcut points to {}, which is missing", value(0)),
        "shortcutUnreadable" => format!("the shortcut cannot be read: {}", value(0)),
        "desktopExecMissing" => format!("the .desktop file runs {}, which is missing", value(0)),
        "fileTypeNotSupported" => format!("{}: this kind of file is not supported", value(0)),
        "notALauncherLink" => format!("{} is not a game launcher link", value(0)),
        "pathNotFound" => format!("{} does not exist", value(0)),
        "profileNameEmpty" => "no profile name could be made from it".to_owned(),
        "libraryEmpty" => format!("no games were found in the {} library", value(0)),
        other => format!("{other} {}", values.join(" ")),
    }
}

/// The id of the group named `name`.
fn group_id(service: &AppService, name: &str) -> Result<String, String> {
    service
        .profiles()
        .into_iter()
        .find(|row| row.name == name && row.is_group)
        .map(|row| row.id)
        .ok_or_else(|| format!("no group named {name:?} (savestate-cli list shows them)"))
}

fn edit_group(service: &AppService, edit: &GroupEdit) -> Result<bool, String> {
    let name = service.update_group(edit).map_err(|e| message(&e))?;
    println!("Group saved: {name}");
    Ok(true)
}

/// `--set` pairs of a group: `max_backups`, `compression`,
/// `max_source_size_mb`. Given values turn the group settings on.
fn group_settings(pairs: &[(String, String)]) -> Result<GroupSettingsEdit, String> {
    let mut edit = GroupSettingsEdit {
        enabled: true,
        ..GroupSettingsEdit::default()
    };
    for (key, value) in pairs {
        let number = || format!("{key} needs a whole number, not {value:?}");
        match key.as_str() {
            "max_backups" => edit.max_backups = Some(value.trim().parse().map_err(|_| number())?),
            "compression" | "compression_mode" => edit.compression = Some(value.trim().to_owned()),
            "max_source_size_mb" => {
                edit.max_source_size_mb = Some(value.trim().parse().map_err(|_| number())?);
            }
            other => {
                return Err(format!(
                    "unknown group setting {other:?}: max_backups, compression, max_source_size_mb"
                ));
            }
        }
    }
    Ok(edit)
}

fn delete(service: &AppService, name: &str, yes: bool) -> Result<bool, String> {
    let id = profile_id(service, name)?;
    if !yes {
        let row = service.profiles().into_iter().find(|row| row.id == id);
        match row {
            Some(row) if row.is_group => println!(
                "Would delete the group {name:?}; its {} profile(s) stay.",
                row.members.len()
            ),
            _ => println!("Would delete the profile {name:?}; its backups stay."),
        }
        println!("Nothing was changed. Run again with --yes to delete.");
        return Ok(true);
    }
    let deleted = service.delete_profile(&id).map_err(|e| message(&e))?;
    if deleted.was_group {
        println!("Group deleted: {}", deleted.name);
        for member in &deleted.ungrouped {
            println!("    {member} is a profile on its own again");
        }
    } else {
        println!("Profile deleted: {}", deleted.name);
    }
    if let Some(group) = &deleted.group_deleted {
        println!("    the group {group:?} had no other profile and was deleted too");
    }
    if let Some(folder) = &deleted.backup_folder {
        if deleted.backup_folder_removed {
            println!("    empty backup folder removed: {folder}");
        } else if deleted.backups_kept > 0 {
            println!(
                "    {} backup(s) kept in {folder} (delete them by hand if not needed)",
                deleted.backups_kept
            );
        }
    }
    Ok(true)
}

fn import_config(service: &AppService, yes: bool) -> Result<bool, String> {
    if !yes {
        let info = service.info();
        let mirror = Path::new(&info.backup_dir).join(BACKUP_CONFIG_DIR_NAME);
        println!(
            "Would import the configuration from {} into {} (the files replaced are kept as .bak copies).",
            mirror.display(),
            info.config_dir
        );
        println!("Nothing was changed. Run again with --yes to import.");
        return Ok(true);
    }
    let report = service
        .import_config_from_mirror()
        .map_err(|e| message(&e))?;
    println!("Imported into {}: {}", report.to, report.copied.join(", "));
    for kept in &report.kept {
        println!("    old file kept: {kept}");
    }
    if report.restart_needed {
        println!("Restart SaveState if it is open.");
    }
    Ok(true)
}

fn portable(service: &AppService, on: bool, yes: bool, exe: Option<&Path>) -> Result<bool, String> {
    let env = Env::from_system(None);
    let pointer = match exe {
        Some(exe) => exe
            .parent()
            .map(|folder| folder.join(ss_store::PORTABLE_POINTER_FILE_NAME)),
        None => portable_pointer_path(&env),
    }
    .ok_or("the folder of the program is unknown: give it with --exe")?;
    let app_data = env
        .app_data_dir
        .ok_or("the per-user data folder is unknown on this system")?;
    if !yes {
        let info = service.info();
        let state = if on { "on" } else { "off" };
        println!(
            "Would turn portable mode {state}: the configuration in {} is copied, the pointer is {}.",
            info.config_dir,
            pointer.display()
        );
        println!("Nothing was changed. Run again with --yes to do it.");
        return Ok(true);
    }
    let report = service
        .set_portable(on, &pointer, &app_data)
        .map_err(|e| message(&e))?;
    println!(
        "Configuration copied from {} to {}: {}",
        report.from,
        report.to,
        report.copied.join(", ")
    );
    for kept in &report.kept {
        println!("    old file kept: {kept}");
    }
    if let Some(pointer) = &report.pointer {
        let done = if on { "written" } else { "deleted" };
        println!("Pointer {done}: {pointer}");
    }
    if report.restart_needed {
        println!("Restart SaveState if it is open.");
    }
    Ok(true)
}

/// `games`: what "Find Games" lists; `saves` also searches the saves of the
/// games without a profile, as the page does. Nothing is changed.
fn installed_games(
    service: &AppService,
    steam_dir: Option<&Path>,
    saves: bool,
) -> Result<bool, String> {
    let steam = steam_path(steam_dir);
    let found = service.installed_games(steam.as_deref(), &service.launcher_places());
    if found.stores.is_empty() {
        println!("No installed games found.");
    }
    let mut from_steam = Vec::new();
    let mut others = Vec::new();
    for store in &found.stores {
        println!("{} ({})", store.name, store.games.len());
        for game in &store.games {
            let profile = game
                .existing
                .as_ref()
                .map_or_else(String::new, |known| format!("  [profile: {}]", known.name));
            println!("  {}  {}{profile}", game.name, game.path);
            if game.existing.is_some() {
                continue;
            }
            let list = if game.app_id.is_some() {
                &mut from_steam
            } else {
                &mut others
            };
            list.push(GameToAnalyze {
                id: u32::try_from(list.len()).unwrap_or(u32::MAX),
                name: game.name.clone(),
                path: game.path.clone(),
                app_id: game.app_id.clone(),
            });
        }
    }
    if found.playnite_locked {
        println!("Playnite is open and keeps its games locked: close it to see them too.");
    }
    if !saves {
        return Ok(true);
    }
    println!("Save folders of the games without a profile:");
    for (source, games) in [
        (GameSource::Steam { account: None }, from_steam),
        (GameSource::Items, others),
    ] {
        if games.is_empty() {
            continue;
        }
        service
            .analyze_games(&source, &games, steam.as_deref(), &NEVER, &mut |step| {
                let AnalysisStep::Finished { game } = step else {
                    return;
                };
                let name = &games[game.id as usize].name;
                match game.found {
                    Some(found) => println!("  {name}  {}", found.path),
                    None => println!("  {name}  (no save folder found)"),
                }
            })
            .map_err(|e| message(&e))?;
    }
    println!("Nothing was changed.");
    Ok(true)
}

fn steam_games(
    service: &AppService,
    steam_dir: Option<&Path>,
    cloud: bool,
    refresh: bool,
) -> Result<bool, String> {
    let steam =
        steam_path(steam_dir).ok_or("Steam was not found: give its folder with --steam-dir")?;
    let mut games = service.steam_games(Some(&steam));
    if games.is_empty() {
        println!("No installed Steam games in {steam}.");
        return Ok(true);
    }
    if cloud {
        let ids: Vec<String> = games.iter().map(|game| game.app_id.clone()).collect();
        let rows = service
            .steam_cloud(
                &ids,
                Some(&SteamStore::steam()),
                refresh,
                &NEVER,
                &mut |_| {},
            )
            .map_err(|e| message(&e))?;
        for (game, row) in games.iter_mut().zip(rows) {
            game.cloud = row.cloud;
        }
    }
    for game in &games {
        println!(
            "{}  {}  [Steam Cloud: {}]  {}",
            game.app_id,
            game.name,
            cloud_text(game.cloud),
            game.install_dir
        );
    }
    Ok(true)
}

fn cloud_text(cloud: Option<bool>) -> &'static str {
    match cloud {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    }
}

fn minecraft(service: &AppService) {
    let sources = service.minecraft_worlds();
    if sources.is_empty() {
        println!("No Minecraft saves folder found.");
    }
    for source in sources {
        println!("{} ({}): {}", source.label, source.launcher, source.saves);
        if source.worlds.is_empty() {
            println!("  no worlds");
        }
        for world in source.worlds {
            println!("  {}  {}", world.world_name, world.path);
        }
    }
}
