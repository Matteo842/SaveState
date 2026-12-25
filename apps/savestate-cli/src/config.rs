//! Finding a profile by name in the configuration the service read.

use ss_engine::AppContext;
use ss_model::Profile;

/// The profile with this exact name.
///
/// # Errors
/// No profile has this name.
pub fn find<'a>(ctx: &'a AppContext, name: &str) -> Result<&'a Profile, String> {
    ctx.profiles
        .find_by_name(name)
        .ok_or_else(|| format!("no profile named {name:?} (savestate-cli list shows them)"))
}
