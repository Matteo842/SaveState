//! `cloud`: the cloud storage commands, through the same service as the
//! GUI. Passwords go to the system keychain (with `--sandbox`: to memory
//! for this run only) and are read from the terminal without showing them,
//! or from stdin; never from the command line.

use std::fmt::Write as _;
use std::io::{BufRead, IsTerminal};
use std::path::PathBuf;
use std::time::Duration;

use ss_cloud::{CloudSettings, ProviderKind, Secret, read_cloud_settings, write_cloud_settings};
use ss_service::{
    AppService, CloudDirection, CloudLinkTarget, CloudSyncView, NoEvents, ServiceConfig,
    ServiceError,
};

use crate::args::{CloudCommand, PasswordSource};
use crate::text::size;

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: CloudCommand,
) -> Result<bool, String> {
    let service = AppService::open(ServiceConfig {
        config_dir,
        sandbox_root: sandbox,
    })
    .map_err(|e| message(&e))?;
    match command {
        CloudCommand::Status => status(&service),
        CloudCommand::Configure {
            provider,
            set,
            password,
        } => configure(&service, &provider, &set, password),
        CloudCommand::GoogleLogin { set, no_browser } => google_login(&service, &set, no_browser),
        CloudCommand::GoogleLogout => {
            if service.cloud_google_logout().map_err(|e| message(&e))? {
                println!("The Google Drive sign-in was removed from the keychain.");
            } else {
                println!("No Google Drive sign-in was stored.");
            }
            Ok(true)
        }
        CloudCommand::List => list(&service),
        CloudCommand::Upload { folders, latest } => {
            let direction = if latest {
                CloudDirection::UploadLatest
            } else {
                CloudDirection::Upload
            };
            sync(&service, direction, Some(folders))
        }
        CloudCommand::Download { folders } => {
            sync(&service, CloudDirection::Download, Some(folders))
        }
        CloudCommand::Sync => sync(&service, CloudDirection::Upload, None),
        CloudCommand::Delete { folder, yes } => {
            if !yes {
                println!("Would delete the cloud folder {folder:?} with all its backups.");
                println!("Nothing was changed: add --yes to delete it.");
                return Ok(true);
            }
            service
                .cloud_delete_folder(&folder)
                .map_err(|e| message(&e))?;
            println!("Deleted {folder:?} from the cloud.");
            Ok(true)
        }
        CloudCommand::Link {
            folder,
            profile,
            new,
            save_paths,
        } => link(&service, &folder, profile, new, save_paths),
        CloudCommand::RommGames { text } => romm_games(&service, &text),
        CloudCommand::RommLink { folder, game } => romm_link(&service, &folder, game),
    }
}

fn message(error: &ServiceError) -> String {
    format!("{error} [{}]", error.code())
}

fn status(service: &AppService) -> Result<bool, String> {
    let s = service.cloud_status().map_err(|e| message(&e))?;
    println!(
        "Provider: {}{}",
        s.active_provider,
        if s.configured {
            ""
        } else {
            " (not configured)"
        }
    );
    match s.active_provider.as_str() {
        "smb" => println!("Folder: {}", s.smb_path),
        "ftp" => {
            println!(
                "Server: {}:{} as {}",
                s.ftp_host, s.ftp_port, s.ftp_username
            );
            println!("Base path: {}", s.ftp_base_path);
            let check = match (s.ftp_use_tls, s.ftp_verify_ssl) {
                (false, _) => "no TLS",
                (true, Some(true)) => "TLS, certificate checked",
                (true, _) => "TLS, certificate not checked",
            };
            println!("Security: {check}");
        }
        "webdav" => println!("URL: {} as {}", s.webdav_url, s.webdav_username),
        "google_drive" => println!(
            "Google Drive: {}",
            match (s.google_drive_available, s.google_drive_signed_in) {
                (false, _) => "not available in this build (no Google client ID)",
                (true, true) => "signed in (token in the keychain)",
                (true, false) => "sign-in needed: savestate-cli cloud configure google-drive",
            }
        ),
        "git" => println!(
            "Repository: {} (remote {:?}, branch {})",
            s.git_repo_path, s.git_remote_url, s.git_branch
        ),
        "romm" => println!(
            "URL: {} (backup folders linked to a game: {})",
            s.romm_url, s.romm_links
        ),
        _ => {}
    }
    for (provider, stored) in &s.passwords {
        if *stored {
            println!("Password for {provider}: stored in the keychain");
        }
    }
    if let Some(count) = s.max_cloud_backups {
        println!("Backups kept per profile in the cloud: {count}");
    }
    if let Some(bytes) = s.max_cloud_storage_bytes {
        println!("Cloud storage limit: {}", size(bytes));
    }
    if let Some(speed) = s.bandwidth_bytes_per_second {
        println!("Bandwidth limit: {}/s", size(speed));
    }
    println!(
        "Sync all profiles: {}",
        if s.sync_all_profiles {
            "yes"
        } else {
            "only those already in the cloud"
        }
    );
    for key in &s.invalid_keys {
        println!("Not usable, default used: {key}");
    }
    if let Some(copy) = &s.corrupt_copy {
        println!("cloud_settings.json was broken: copied to {copy}, defaults used");
    }
    for key in &s.migrated_passwords {
        println!("Moved {key} from cloud_settings.json to the keychain");
    }
    for key in &s.lost_passwords {
        println!(
            "Removed {key} from cloud_settings.json but the keychain refused it: type it again"
        );
    }
    Ok(s.lost_passwords.is_empty())
}

/// Checks `key=value` pairs on the defaults, so a wrong one changes
/// nothing.
fn apply(settings: &mut CloudSettings, set: &[(String, String)]) -> Result<(), String> {
    let known = write_cloud_settings(&CloudSettings::default());
    let mut map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&write_cloud_settings(settings)).map_err(|e| e.to_string())?;
    for (key, value) in set {
        if !known.contains(&format!("\"{key}\":")) && key != "ftp_verify_ssl" {
            return Err(format!("unknown cloud setting: {key}"));
        }
        let parsed = match value.as_str() {
            "true" => serde_json::Value::Bool(true),
            "false" => serde_json::Value::Bool(false),
            text => serde_json::from_str::<serde_json::Number>(text).map_or_else(
                |_| serde_json::Value::String(text.to_owned()),
                serde_json::Value::Number,
            ),
        };
        map.insert(key.clone(), parsed);
    }
    let text = serde_json::Value::Object(map).to_string();
    let loaded = read_cloud_settings(&text).map_err(|e| e.to_string())?;
    if let Some(bad) = loaded
        .invalid
        .iter()
        .find(|k| set.iter().any(|(key, _)| key == *k))
    {
        return Err(format!("invalid value for {bad}"));
    }
    *settings = loaded.settings;
    Ok(())
}

/// What to do with the stored password.
enum PasswordChange {
    Keep,
    Set(Secret),
    Remove,
}

fn read_password(source: PasswordSource) -> Result<PasswordChange, String> {
    match source {
        PasswordSource::Keep => Ok(PasswordChange::Keep),
        PasswordSource::Remove => Ok(PasswordChange::Remove),
        PasswordSource::Prompt => {
            if !std::io::stdin().is_terminal() {
                return Err(
                    "--password needs a terminal: use --password-stdin in scripts".to_owned(),
                );
            }
            let typed = rpassword::prompt_password("Password: ").map_err(|e| e.to_string())?;
            Ok(PasswordChange::Set(Secret::new(typed)))
        }
        PasswordSource::Stdin => {
            let mut line = String::new();
            std::io::stdin()
                .lock()
                .read_line(&mut line)
                .map_err(|e| e.to_string())?;
            let password = line.trim_end_matches(['\r', '\n']).to_owned();
            Ok(PasswordChange::Set(Secret::new(password)))
        }
    }
}

fn configure(
    service: &AppService,
    provider: &str,
    set: &[(String, String)],
    password: PasswordSource,
) -> Result<bool, String> {
    let kind = ProviderKind::parse(provider)
        .filter(|k| *k != ProviderKind::GoogleDrive)
        .ok_or_else(|| {
            format!("unknown provider {provider:?}: smb, ftp, webdav, git, romm or google-drive")
        })?;
    // Wrong keys or values are refused before anything is written.
    apply(&mut CloudSettings::default(), set)?;
    let password = read_password(password)?;
    let mut problem = None;
    service
        .update_cloud_settings(|settings| {
            kind.as_str().clone_into(&mut settings.active_provider);
            if let Err(error) = apply(settings, set) {
                problem = Some(error);
            }
        })
        .map_err(|e| message(&e))?;
    if let Some(problem) = problem {
        return Err(problem);
    }
    let change = match &password {
        PasswordChange::Keep => None,
        PasswordChange::Set(secret) => Some(Some(secret)),
        PasswordChange::Remove => Some(None),
    };
    if let Some(secret) = change {
        service
            .set_cloud_password(kind, secret)
            .map_err(|e| message(&e))?;
    }
    println!("Cloud settings saved: active provider {}.", kind.as_str());
    status(service)
}

/// How long the sign-in waits for the browser.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// `cloud configure google-drive`: the browser sign-in. The address is
/// printed (and opened unless `--no-browser`); a line typed on stdin is
/// taken as the address the browser ended on, for when the browser cannot
/// reach this computer (3.x had the same fallback in its dialog).
fn google_login(
    service: &AppService,
    set: &[(String, String)],
    no_browser: bool,
) -> Result<bool, String> {
    // Wrong keys or values are refused before the sign-in starts.
    apply(&mut CloudSettings::default(), set)?;
    service
        .cloud_google_login(
            &mut |url, paste| {
                println!("Sign in to Google in the browser:");
                println!();
                println!("  {url}");
                println!();
                if !no_browser && open::that_detached(url).is_err() {
                    println!("(the browser did not open: copy the address above into it)");
                }
                println!(
                    "If the browser ends on a page that does not load (127.0.0.1), paste its \
                     full address here and press Enter."
                );
                std::thread::spawn(move || {
                    for line in std::io::stdin().lock().lines() {
                        let Ok(line) = line else { return };
                        if line.trim().is_empty() {
                            continue;
                        }
                        match paste.submit(&line) {
                            Ok(()) => return,
                            Err(error) => println!("Not used: {error}"),
                        }
                    }
                });
            },
            LOGIN_TIMEOUT,
        )
        .map_err(|e| message(&e))?;
    if !set.is_empty() {
        let mut problem = None;
        service
            .update_cloud_settings(|settings| {
                if let Err(error) = apply(settings, set) {
                    problem = Some(error);
                }
            })
            .map_err(|e| message(&e))?;
        if let Some(problem) = problem {
            return Err(problem);
        }
    }
    println!("Signed in. Cloud settings saved: active provider google_drive.");
    status(service)
}

fn list(service: &AppService) -> Result<bool, String> {
    let folders = service.cloud_folders().map_err(|e| message(&e))?;
    if folders.is_empty() {
        println!("No profile folders in the cloud.");
    }
    for folder in folders {
        let mut line = format!(
            "{}  {} backup(s), {}",
            folder.name,
            folder.backups,
            size(folder.size)
        );
        if let Some(profile) = &folder.profile {
            let _ = write!(line, "  (profile {profile})");
        }
        if !folder.usable {
            line.push_str("  (name not usable on this computer)");
        }
        println!("{line}");
    }
    Ok(true)
}

fn sync(
    service: &AppService,
    direction: CloudDirection,
    folders: Option<Vec<String>>,
) -> Result<bool, String> {
    let folders = folders.filter(|f| !f.is_empty());
    let report = service
        .cloud_sync(direction, folders.as_deref(), &NoEvents)
        .map_err(|e| message(&e))?;
    print_report(&report);
    Ok(report.failed.is_empty() && !report.cancelled)
}

fn print_report(report: &CloudSyncView) {
    for file in &report.uploaded {
        println!("uploaded   {file}");
    }
    for file in &report.downloaded {
        println!("downloaded {file}");
    }
    for file in &report.deleted {
        println!("removed    {file} (older than the backups kept in the cloud)");
    }
    for (place, reason) in &report.skipped {
        println!("skipped    {place} ({reason})");
    }
    for failure in &report.failed {
        let place = match &failure.file {
            Some(file) => format!("{}/{file}", failure.folder),
            None => failure.folder.clone(),
        };
        println!("FAILED     {place}: {} [{}]", failure.message, failure.code);
    }
    println!(
        "{} up, {} down, {} removed, {} already the same, {} failed{}",
        report.uploaded.len(),
        report.downloaded.len(),
        report.deleted.len(),
        report.unchanged,
        report.failed.len(),
        if report.cancelled { ", cancelled" } else { "" }
    );
}

fn romm_games(service: &AppService, text: &str) -> Result<bool, String> {
    let found = service.romm_games(text).map_err(|e| message(&e))?;
    for game in &found.games {
        let mut line = format!(
            "{}  {}  [{}]  {}",
            game.id, game.name, game.platform, game.file
        );
        if let Some(folder) = &game.linked_to {
            let _ = write!(line, "  (linked to {folder})");
        }
        println!("{line}");
    }
    println!("{} of {} game(s)", found.games.len(), found.total);
    Ok(true)
}

fn romm_link(service: &AppService, folder: &str, game: Option<u64>) -> Result<bool, String> {
    let before = service.romm_link(folder, game).map_err(|e| message(&e))?;
    match game {
        Some(game) => println!("{folder:?} is linked to the RomM game {game}."),
        None => println!("{folder:?} is not linked to a RomM game."),
    }
    if let Some(other) = before {
        println!("That game was linked to {other:?}, which has no game now.");
    }
    Ok(true)
}

fn link(
    service: &AppService,
    folder: &str,
    profile: Option<String>,
    new: Option<String>,
    save_paths: Vec<PathBuf>,
) -> Result<bool, String> {
    let target = match (profile, new) {
        (Some(name), _) => {
            let id = service
                .profiles()
                .into_iter()
                .find(|row| row.name == name)
                .map(|row| row.id)
                .ok_or_else(|| {
                    format!("no profile named {name:?} (savestate-cli list shows them)")
                })?;
            CloudLinkTarget::Existing(id)
        }
        (None, Some(name)) => CloudLinkTarget::New(name),
        (None, None) => return Err("cloud link needs --profile or --new".to_owned()),
    };
    let paths = (!save_paths.is_empty()).then_some(save_paths);
    service
        .cloud_link(folder, &target, paths)
        .map_err(|e| message(&e))?;
    println!("{folder:?} is linked.");
    Ok(true)
}
