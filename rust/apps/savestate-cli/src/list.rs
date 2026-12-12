//! `list`: the profiles, or the backups of one profile.

use ss_engine::{AppContext, ProfileError, SaveHandler, list_profile_backups};
use ss_model::Profile;
use ss_store::ConfigStore;

use crate::config::find;
use crate::text::{size, time};

/// # Errors
/// Unknown profile, or its backup folder cannot be read.
pub fn run(store: &ConfigStore, profile: Option<&str>) -> Result<bool, String> {
    let ctx = AppContext::from_store(store);
    match profile {
        None => {
            profiles(&ctx);
            Ok(true)
        }
        Some(name) => backups(&ctx, name),
    }
}

fn profiles(ctx: &AppContext) {
    if ctx.profiles.profiles.is_empty() {
        println!("No profiles.");
    }
    for profile in ctx.profiles.visible() {
        if profile.as_group().is_some() {
            println!("{} (group)", profile.name);
            for member in ctx.profiles.members_of(profile) {
                println!("  {}", line(ctx, member));
            }
        } else {
            println!("{}", line(ctx, profile));
        }
    }
    for unreadable in &ctx.profiles.unreadable {
        println!("{} (not usable: {:?})", unreadable.name, unreadable.reason);
    }
}

/// `Name - 3 backups, newest 2026-12-12 17:05:50`.
fn line(ctx: &AppContext, profile: &Profile) -> String {
    let Some(saves) = profile.as_saves() else {
        return format!("{} (group inside a group)", profile.name);
    };
    if let Err(missing) = SaveHandler::for_profile(saves) {
        return format!(
            "{} - {} (comes in a later version)",
            profile.name,
            missing.as_str()
        );
    }
    match list_profile_backups(ctx, profile.id) {
        Ok(backups) => match backups.first() {
            None => format!("{} - no backups", profile.name),
            Some(newest) => format!(
                "{} - {} backup(s), newest {}",
                profile.name,
                backups.len(),
                time(newest.file.time)
            ),
        },
        Err(error) => format!("{} - {error}", profile.name),
    }
}

fn backups(ctx: &AppContext, name: &str) -> Result<bool, String> {
    let profile = find(ctx, name)?;
    let listed = match list_profile_backups(ctx, profile.id) {
        Ok(listed) => listed,
        Err(ProfileError::IsAGroup) => {
            return Err(format!(
                "{name:?} is a group: list one of its members instead"
            ));
        }
        Err(error) => return Err(error.to_string()),
    };
    if listed.is_empty() {
        println!("No backups of {name:?}.");
    }
    for backup in listed {
        let locked = if backup.locked { "  [locked]" } else { "" };
        println!(
            "{}  {}  {}{locked}",
            time(backup.file.time),
            size(backup.file.size),
            backup.file.path.display()
        );
    }
    Ok(true)
}
