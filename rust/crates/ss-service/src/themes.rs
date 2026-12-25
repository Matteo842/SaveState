//! The themes of the user: files `themes/<id>.json` in the configuration
//! folder, so portable mode takes them along. They come from strangers.
//! Here only the file is judged (its name, its size, that it is a plain
//! file with text in it); what a theme may say is decided in one place, the
//! page (`ui/src/common/themeFile.ts`).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde::Serialize;
use serde_json::Value;
use ss_store::{Retry, write_atomic};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::{AppService, THEME_DARK, THEME_LIGHT};

pub(crate) const THEMES_DIR_NAME: &str = "themes";
/// `LONGEST_FILE` of the page: a longer file is not read.
pub const MAX_THEME_BYTES: u64 = 32 * 1024;
/// Themes in the folder; the ones after are not looked at.
pub const MAX_THEMES: usize = 100;

/// Names Windows keeps for its devices, also with `.json` after them.
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The id of a theme is also the name of its file: a-z, 0-9 and `-`, 40 at
/// most, as `readTheme` of the page. Nothing that could be a path.
pub(crate) fn is_theme_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && !id.starts_with('-')
        && !DEVICES.contains(&id)
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// A file of the folder of the themes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThemeFile {
    pub id: String,
    /// `None`: it cannot be read (the log says why), but its name is taken.
    pub text: Option<String>,
}

/// A file chosen in "Import...".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PickedTheme {
    /// The name of the file, to talk about it.
    pub name: String,
    pub text: Option<String>,
    /// Why there is no text: a code, as those of the errors.
    pub problem: Option<&'static str>,
}

/// The side in use and the theme of each, after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemesInUse {
    pub theme: String,
    pub theme_dark: String,
    pub theme_light: String,
}

impl AppService {
    /// The themes of the user, by name. A file that cannot be used never
    /// stops the others.
    pub fn user_themes(&self) -> Vec<ThemeFile> {
        let folder = self.config_dir().join(THEMES_DIR_NAME);
        json_files(&folder)
            .into_iter()
            .map(|path| {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let text = read_from_folder(&path)
                    .map_err(|error| {
                        tracing::warn!("Theme not used, {}: {error}", path.display());
                    })
                    .ok();
                ThemeFile {
                    // On Windows `Night.json` is also `night.json`.
                    id: stem.to_lowercase(),
                    text,
                }
            })
            .collect()
    }

    /// One theme of the user, for the color of the window before the page
    /// is there.
    pub fn user_theme(&self, id: &str) -> Option<String> {
        read_from_folder(&self.theme_path(id).ok()?).ok()
    }

    /// Writes a theme of the user, new or in place of the one with this id.
    /// `side` is the one it is for: when it was chosen for the other side,
    /// the choice follows it, and that side goes back to the plain theme.
    ///
    /// # Errors
    /// An `id` or a `side` that is not one, a text too long, too many
    /// themes, outside the sandbox, or a file cannot be written.
    pub fn save_user_theme(
        &self,
        id: &str,
        side: &str,
        text: &str,
    ) -> Result<ThemesInUse, ServiceError> {
        let other = match side {
            "dark" => THEME_LIGHT,
            "light" => THEME_DARK,
            _ => return Err(ServiceError::InvalidValue("theme")),
        };
        let path = self.theme_path(id)?;
        if text.len() as u64 > MAX_THEME_BYTES {
            return Err(ServiceError::ThemeTooBig(path));
        }
        self.before_change(&self.store())?;
        check(self.sandbox(), &path)?;
        let folder = self.config_dir().join(THEMES_DIR_NAME);
        if !path.exists() && json_files(&folder).len() >= MAX_THEMES {
            return Err(ServiceError::TooManyThemes(MAX_THEMES));
        }
        write_theme(&path, text)?;
        tracing::info!("Theme saved: {} ({} bytes)", path.display(), text.len());
        self.leave_side(id, other, Some(side))?;
        Ok(self.themes_in_use())
    }

    /// Deletes a theme of the user. A side that used it goes back to its
    /// plain theme.
    ///
    /// # Errors
    /// An `id` that is not one, outside the sandbox, or the file cannot be
    /// deleted.
    pub fn delete_user_theme(&self, id: &str) -> Result<ThemesInUse, ServiceError> {
        let path = self.theme_path(id)?;
        self.before_change(&self.store())?;
        check(self.sandbox(), &path)?;
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(ServiceError::Io {
                    path,
                    source: error,
                });
            }
            _ => tracing::info!("Theme deleted: {}", path.display()),
        }
        self.leave_side(id, THEME_DARK, None)?;
        self.leave_side(id, THEME_LIGHT, None)?;
        Ok(self.themes_in_use())
    }

    /// "Export...": the theme in a file chosen by the user.
    ///
    /// # Errors
    /// Outside the sandbox, or the file cannot be written.
    pub fn export_theme(&self, path: &Path, text: &str) -> Result<(), ServiceError> {
        check(self.sandbox(), path)?;
        write_theme(path, text)?;
        tracing::info!("Theme exported to {}", path.display());
        Ok(())
    }

    fn themes_in_use(&self) -> ThemesInUse {
        let info = self.info();
        ThemesInUse {
            theme: info.theme,
            theme_dark: info.theme_dark,
            theme_light: info.theme_light,
        }
    }

    /// The side of `key` does not use the theme `id` any more; the side
    /// `to` takes it, when it was the one on screen.
    fn leave_side(&self, id: &str, key: &str, to: Option<&str>) -> Result<(), ServiceError> {
        let info = self.info();
        let (chosen, side) = if key == THEME_LIGHT {
            (&info.theme_light, "light")
        } else {
            (&info.theme_dark, "dark")
        };
        if chosen != id {
            return Ok(());
        }
        let mut store = self.store();
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| {
            let mut set = |key: &str, value: &str| {
                settings
                    .extra
                    .insert(key.to_owned(), Value::String(value.to_owned()));
            };
            set(key, side);
            if let Some(to) = to.filter(|_| info.theme == side) {
                set("theme", to);
                set(
                    if to == "light" {
                        THEME_LIGHT
                    } else {
                        THEME_DARK
                    },
                    id,
                );
            }
        })?;
        Ok(())
    }

    fn theme_path(&self, id: &str) -> Result<PathBuf, ServiceError> {
        if !is_theme_id(id) {
            return Err(ServiceError::InvalidValue("theme"));
        }
        Ok(self
            .config_dir()
            .join(THEMES_DIR_NAME)
            .join(format!("{id}.json")))
    }
}

/// The files chosen in "Import...", each one read or refused by itself.
pub fn read_picked_themes(paths: &[PathBuf]) -> Vec<PickedTheme> {
    paths
        .iter()
        .take(MAX_THEMES)
        .map(|path| {
            let (text, problem) = match read_theme(path) {
                Ok(text) => (Some(text), None),
                Err(error) => {
                    tracing::warn!("Theme not imported, {}: {error}", path.display());
                    (None, Some(error.code()))
                }
            };
            PickedTheme {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                text,
                problem,
            }
        })
        .collect()
}

/// The `.json` files of the folder of the themes, by name.
pub(crate) fn json_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|end| end.eq_ignore_ascii_case("json"))
        })
        .take(MAX_THEMES + 1)
        .collect();
    if files.len() > MAX_THEMES {
        tracing::warn!("More than {MAX_THEMES} themes: the others are not looked at");
        files.truncate(MAX_THEMES);
    }
    files.sort();
    files
}

/// A file of the folder: also its name must be the one of a theme, and it
/// must be there itself, not a link to another place.
pub(crate) fn read_from_folder(path: &Path) -> Result<String, ServiceError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let plain = fs::symlink_metadata(path).is_ok_and(|about| about.is_file());
    if !plain || !name.strip_suffix(".json").is_some_and(is_theme_id) {
        return Err(ServiceError::NotATheme(path.to_path_buf()));
    }
    read_theme(path)
}

/// The text of a theme file. The size is looked at before reading, and
/// again while reading: the file can grow in the meantime.
fn read_theme(path: &Path) -> Result<String, ServiceError> {
    let io = |source| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    };
    let about = fs::metadata(path).map_err(io)?;
    if !about.is_file() {
        return Err(ServiceError::NotATheme(path.to_path_buf()));
    }
    if about.len() > MAX_THEME_BYTES {
        return Err(ServiceError::ThemeTooBig(path.to_path_buf()));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(io)?
        .take(MAX_THEME_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_THEME_BYTES {
        return Err(ServiceError::ThemeTooBig(path.to_path_buf()));
    }
    let text = String::from_utf8(bytes).map_err(|_| ServiceError::NotATheme(path.to_path_buf()))?;
    // Some editors put it at the beginning.
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn write_theme(path: &Path, text: &str) -> Result<(), ServiceError> {
    let io = |source| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(io)?;
    }
    write_atomic(path, text.as_bytes(), Retry::DEFAULT).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_never_a_path_nor_a_device() {
        for good in ["night", "a", "0", "my-theme-2", &"a".repeat(40)] {
            assert!(is_theme_id(good), "{good}");
        }
        for bad in [
            "",
            "-a",
            "Night",
            "../night",
            "a/b",
            "a\\b",
            "c:",
            "a.json",
            "a b",
            "è",
            "con",
            "nul",
            "com1",
            "a\0",
            &"a".repeat(41),
        ] {
            assert!(!is_theme_id(bad), "{bad}");
        }
    }
}
