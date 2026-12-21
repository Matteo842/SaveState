//! `update check` and `update install`: SaveState updates itself from its
//! GitHub releases (`ss-updater` through `ss-service`). Both ask GitHub
//! only because the user typed the command; the automatic check of the
//! window program follows the `check_updates_on_startup` setting.

use std::path::{Path, PathBuf};

use ss_service::{
    AppService, CancelToken, Restart, ServiceConfig, ServiceError, UpdateView, Updater,
    UpdaterConfig,
};

use crate::args::UpdateCommand;

fn message(error: &ServiceError) -> String {
    format!("{error} [{}]", error.code())
}

/// # Errors
/// A message for the user.
pub fn run(
    config_dir: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    command: UpdateCommand,
) -> Result<bool, String> {
    let service = AppService::open(ServiceConfig {
        config_dir,
        sandbox_root: sandbox,
    })
    .map_err(|e| message(&e))?;
    let updater = Updater::new(UpdaterConfig::release());
    match command {
        UpdateCommand::Check { json, exe } => {
            let view = service
                .check_for_update(&updater, exe.as_deref())
                .map_err(|e| message(&e))?;
            if json {
                let text = serde_json::to_string_pretty(&view).map_err(|e| e.to_string())?;
                println!("{text}");
            } else {
                print_check(&view);
            }
            Ok(true)
        }
        UpdateCommand::Install { yes: false, exe } => {
            let view = service
                .check_for_update(&updater, exe.as_deref())
                .map_err(|e| message(&e))?;
            print_check(&view);
            if view.newer && view.install.can_install {
                println!("Nothing was changed. Run again with --yes to install it.");
            }
            Ok(true)
        }
        UpdateCommand::Install { yes: true, exe } => install(&service, &updater, exe.as_deref()),
    }
}

fn print_check(view: &UpdateView) {
    println!("This SaveState: {}", view.current);
    let state = if !view.newer {
        "up to date"
    } else if view.skipped {
        "newer (you chose to skip this version)"
    } else {
        "newer"
    };
    match &view.published_at {
        Some(date) => println!("Newest release: {} ({date}), {state}", view.latest),
        None => println!("Newest release: {}, {state}", view.latest),
    }
    if let Some(url) = &view.release_url {
        println!("Release page: {url}");
    }
    if !view.newer {
        return;
    }
    let install = &view.install;
    if install.can_install {
        if let Some(program) = &install.program {
            println!("Can be installed: replaces {program}");
        }
    } else {
        if let Some(problem) = &install.problem {
            println!("Cannot install it here: {problem}");
        }
        if let Some(command) = install.manager_command {
            println!("Update with: {command}");
        } else {
            println!("Download it from the release page.");
        }
    }
}

fn install(service: &AppService, updater: &Updater, exe: Option<&Path>) -> Result<bool, String> {
    let cancel = CancelToken::new();
    {
        let cancel = cancel.clone();
        // A failure only means Ctrl+C cannot cancel; the download still works.
        let _ = ctrlc::set_handler(move || cancel.cancel());
    }
    let mut last_tenth = None;
    let mut progress = |p: ss_service::Progress| {
        if p.total == 0 {
            return;
        }
        let tenth = p.done.saturating_mul(10) / p.total;
        if last_tenth != Some(tenth) {
            last_tenth = Some(tenth);
            eprintln!("downloading: {}%", tenth * 10);
        }
    };
    let view = service
        .install_update(updater, exe, &mut progress, &cancel, &Restart::No)
        .map_err(|e| message(&e))?;
    if !view.updated {
        println!(
            "SaveState is up to date ({}). Nothing was changed.",
            view.tag
        );
        return Ok(true);
    }
    println!("Updated {} to {}.", view.program, view.tag);
    if let Some(previous) = &view.previous {
        println!("The previous program is kept as {previous} until the new one has started once.");
    }
    println!("Start SaveState again to use the new version.");
    Ok(true)
}
