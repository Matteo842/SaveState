//! The configuration of SaveState 2.6.0 from the Microsoft Store.
//!
//! Windows gave the 2.6.0 package a private copy of `AppData`: its
//! `%LOCALAPPDATA%\SaveState` really was
//! `%LOCALAPPDATA%\Packages\<package family>\LocalCache\Local\SaveState`.
//! The 4.0 package asks Windows not to do that (a restored save must land
//! where the game looks for it), so it no longer sees that copy. The first
//! start copies it to the real folder; the private one stays as it is.

use std::path::{Path, PathBuf};
use std::{fs, io};

use ss_model::{PROFILES_FILE_NAME, SETTINGS_FILE_NAME};
use ss_platform::exe::store_package_family;
use ss_store::{APP_DIR_NAME, Env};

/// Copied last: while they are missing, the next start tries again.
const MAIN_FILES: [&str; 2] = [PROFILES_FILE_NAME, SETTINGS_FILE_NAME];

/// Copies the configuration of the Store's 2.6.0, when this program comes
/// from the Store and the real folder has no configuration. Returns the
/// folder it came from.
///
/// # Errors
/// A file cannot be copied.
pub fn import_store_configuration(env: &Env) -> io::Result<Option<PathBuf>> {
    let (Some(app_data), None) = (&env.app_data_dir, &env.config_dir_arg) else {
        return Ok(None);
    };
    match std::env::current_exe().map(|exe| store_package_family(&exe)) {
        Ok(Some(family)) => import(app_data, &family),
        _ => Ok(None),
    }
}

/// `app_data` is `%LOCALAPPDATA%\SaveState`.
fn import(app_data: &Path, family: &str) -> io::Result<Option<PathBuf>> {
    let Some(local) = app_data.parent() else {
        return Ok(None);
    };
    let private = ["Packages", family, "LocalCache", "Local", APP_DIR_NAME]
        .iter()
        .fold(local.to_path_buf(), |path, name| path.join(name));
    let has_configuration = |dir: &Path| MAIN_FILES.iter().any(|name| dir.join(name).is_file());
    if has_configuration(app_data) || !has_configuration(&private) {
        return Ok(None);
    }
    copy_missing(&private, app_data, true)?;
    for name in MAIN_FILES {
        if private.join(name).is_file() {
            fs::copy(private.join(name), app_data.join(name))?;
        }
    }
    Ok(Some(private))
}

/// Copies what `to` does not have; nothing is replaced.
fn copy_missing(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        let later = top && MAIN_FILES.iter().any(|name| entry.file_name() == *name);
        if kind.is_dir() {
            copy_missing(&source, &target, false)?;
        } else if kind.is_file() && !later && !target.exists() {
            fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILY: &str = "Matteo842.SaveState_ys6p6wycj15f8";

    /// A pretended `%LOCALAPPDATA%` with the private copy of 2.6.0.
    fn local() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("dir");
        let private = dir
            .path()
            .join(format!("Packages/{FAMILY}/LocalCache/Local/SaveState"));
        fs::create_dir_all(private.join("icons")).expect("folders");
        for name in [SETTINGS_FILE_NAME, PROFILES_FILE_NAME, "icons/a.png"] {
            fs::write(private.join(name), "2.6.0").expect("write");
        }
        let app_data = dir.path().join(APP_DIR_NAME);
        (dir, private, app_data)
    }

    #[test]
    fn the_first_start_copies_everything_and_keeps_the_old_copy() {
        let (_dir, private, app_data) = local();
        assert_eq!(
            import(&app_data, FAMILY).expect("import"),
            Some(private.clone())
        );
        for name in [SETTINGS_FILE_NAME, PROFILES_FILE_NAME, "icons/a.png"] {
            assert_eq!(
                fs::read_to_string(app_data.join(name)).expect(name),
                "2.6.0"
            );
            assert!(private.join(name).is_file());
        }
        // The second start has a configuration.
        fs::write(app_data.join(SETTINGS_FILE_NAME), "4.0").expect("write");
        assert_eq!(import(&app_data, FAMILY).expect("import"), None);
        assert_eq!(
            fs::read_to_string(app_data.join(SETTINGS_FILE_NAME)).expect("read"),
            "4.0"
        );
    }

    #[test]
    fn a_real_configuration_is_never_touched() {
        let (_dir, _, app_data) = local();
        fs::create_dir_all(&app_data).expect("folder");
        fs::write(app_data.join(PROFILES_FILE_NAME), "mine").expect("write");
        assert_eq!(import(&app_data, FAMILY).expect("import"), None);
        assert!(!app_data.join(SETTINGS_FILE_NAME).exists());
    }

    #[test]
    fn a_new_customer_has_nothing_to_copy() {
        let dir = tempfile::tempdir().expect("dir");
        let app_data = dir.path().join(APP_DIR_NAME);
        assert_eq!(import(&app_data, FAMILY).expect("import"), None);
        assert!(!app_data.exists());
    }
}
