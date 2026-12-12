//! Opening the configuration the same way the GUI will: `--config-dir`, or
//! the portable pointer, or the per-user folder (`ConfigLocation::resolve`).

use std::path::PathBuf;

use ss_engine::AppContext;
use ss_model::Profile;
use ss_store::{ConfigLocation, ConfigStore, Env};

/// Reads the configuration. Writes nothing, except the `.corrupt-` copy of
/// a broken file, as every SaveState start does.
///
/// # Errors
/// No configuration folder can be found.
pub fn open(config_dir: Option<PathBuf>) -> Result<ConfigStore, String> {
    let env = Env::from_system(config_dir);
    let location = ConfigLocation::resolve(&env).map_err(|error| error.to_string())?;
    Ok(ConfigStore::open(location, &env.default_backup_dir))
}

/// The profile with this exact name.
///
/// # Errors
/// No profile has this name.
pub fn find<'a>(ctx: &'a AppContext, name: &str) -> Result<&'a Profile, String> {
    ctx.profiles
        .find_by_name(name)
        .ok_or_else(|| format!("no profile named {name:?} (savestate-cli list shows them)"))
}
