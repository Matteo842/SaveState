//! Game icons (3.x `gui_components/icon_extractor.py`): where the icon of
//! a profile comes from, the custom icons the user picks, and the cache.
//! Reading the icon itself is `ss_platform::game_icon`.
//!
//! The order is the one of 3.x: the custom icon, the Minecraft picture,
//! the game's program, the program in the install folder, the emulator.
//! Then what 3.x had only on Linux: Steam's own icon and the icon themes.
//! A group has only a custom icon.
//!
//! Differences, each with a `differs_from_3x_` test:
//! - a program without an icon does not end the search;
//! - a picked icon is copied only when the user saves. 3.x copied it at
//!   once and had to clean up after Cancel;
//! - a cached icon is used only while the program it came from is the same
//!   (time and size). 3.x kept the first icon forever, also after an
//!   update of the game;
//! - the cache is in the configuration folder, `icon_cache`. 3.x put it
//!   among the backups, so it went to the cloud disk or the USB stick.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Deserialize;
use serde_json::{Map, Value};
use ss_model::{Profile, ProfileId, ProfileSet};
use ss_platform::game_icon::{
    IconSource, main_program, read_icon, steam_app_id, steam_icon, theme_icon,
};
use ss_platform::icon::APP_ICON_PNG;
use ss_store::{Retry, write_atomic};

use crate::drop::{GAME_EXECUTABLE, GAME_INSTALL_DIR};
use crate::emulators::EMULATOR_EXECUTABLE;
use crate::error::ServiceError;
use crate::guard::check;
use crate::service::{AppService, profile_id};

/// Where the picked icons are (the 3.x folder and names).
const CUSTOM_ICONS_DIR: &str = "custom_icons";
const ICON_CACHE_DIR: &str = "icon_cache";
/// The icons of desktop shortcuts. Not in the cache: deleting the cache
/// must not leave shortcuts without a picture.
const SHORTCUT_ICONS_DIR: &str = "shortcut_icons";
/// Profile keys of a custom icon (3.x `custom_icon_path`, older `icon`).
const CUSTOM_ICON_KEYS: [&str; 2] = ["custom_icon_path", "icon"];
/// The sizes kept in the cache; a request gets the next larger one.
const SIZES: [u32; 9] = [16, 20, 24, 32, 48, 64, 96, 128, 256];
/// A picked icon is stored at this size (3.x: 128, blurred in the large
/// icons of a desktop).
const CUSTOM_ICON_SIZE: u32 = 256;
const MINECRAFT_ICON: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../icons/minecraft.png"
));

/// A change of the icon in the profile editor or the group dialog.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum IconChange {
    /// "Change Icon...": the picture, program or shortcut the user picked.
    Set { path: PathBuf },
    /// "Reset": back to the automatic icon.
    Reset,
}

/// Where the icon of one profile may be.
#[derive(Debug)]
pub(crate) struct IconPlaces {
    custom: Option<PathBuf>,
    minecraft: bool,
    program: Option<PathBuf>,
    install_dir: Option<PathBuf>,
    emulator: Option<PathBuf>,
    /// For the icon themes (Linux).
    name: Option<String>,
}

impl IconPlaces {
    pub(crate) fn of(profile: &Profile) -> Self {
        let text = |key: &str| {
            profile
                .extra
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        let custom = custom_icon(&profile.extra);
        let Some(saves) = profile.as_saves() else {
            return Self {
                custom,
                minecraft: false,
                program: None,
                install_dir: None,
                emulator: None,
                name: None,
            };
        };
        Self {
            custom,
            minecraft: saves
                .source
                .paths()
                .first()
                .is_some_and(|path| is_minecraft(path)),
            program: text(GAME_EXECUTABLE).map(PathBuf::from),
            install_dir: text(GAME_INSTALL_DIR).map(PathBuf::from),
            emulator: text(EMULATOR_EXECUTABLE).map(PathBuf::from),
            name: cfg!(not(windows))
                .then(|| text("game_name").unwrap_or(&profile.name).to_string()),
        }
    }

    /// Changes when the places change; `None` = there is nowhere to look.
    /// Does not touch the disk.
    pub(crate) fn key(&self) -> Option<String> {
        let nowhere = self.custom.is_none()
            && !self.minecraft
            && self.program.is_none()
            && self.install_dir.is_none()
            && self.emulator.is_none()
            && self.name.is_none();
        (!nowhere).then(|| hash(format!("{self:?}")))
    }

    /// [`IconPlaces::key`] plus the time and size of the files, so an
    /// updated game gets its new icon.
    fn stamp(&self) -> String {
        let files = [
            &self.custom,
            &self.program,
            &self.install_dir,
            &self.emulator,
        ]
        .map(|path| {
            let meta = fs::metadata(path.as_ref()?).ok()?;
            let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some((time.as_nanos(), meta.len()))
        });
        hash(format!("{self:?}{files:?}"))
    }

    /// Looks in every place, in order.
    fn find(&self, steam: &dyn Fn() -> Option<String>) -> Option<IconSource> {
        let read = |path: &PathBuf| read_icon(path).ok();
        self.custom
            .as_ref()
            .and_then(read)
            .or_else(|| {
                self.minecraft
                    .then(|| IconSource::from_picture(MINECRAFT_ICON).ok())
                    .flatten()
            })
            .or_else(|| self.program.as_ref().and_then(read))
            .or_else(|| {
                let dir = self.install_dir.as_deref()?;
                main_program(dir)
                    .as_ref()
                    .and_then(read)
                    .or_else(|| from_steam(dir, steam))
            })
            .or_else(|| self.emulator.as_ref().and_then(read))
            .or_else(|| read(&theme_icon(self.name.as_deref()?)?))
    }
}

fn from_steam(install_dir: &Path, steam: &dyn Fn() -> Option<String>) -> Option<IconSource> {
    let app_id = steam_app_id(install_dir)?;
    // On Linux Steam puts a larger one among the theme icons.
    theme_icon(&format!("steam_icon_{app_id}"))
        .or_else(|| steam_icon(Path::new(&steam()?), &app_id))
        .and_then(|path| read_icon(&path).ok())
}

/// The save folders of Minecraft and of the Prism launcher (the 3.x rule).
fn is_minecraft(path: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase().replace('\\', "/");
    path.contains("minecraft/saves") || (path.contains("/saves/") && path.contains("prism"))
}

/// The custom icon of a profile or group.
pub(crate) fn custom_icon(extra: &Map<String, Value>) -> Option<PathBuf> {
    CUSTOM_ICON_KEYS
        .iter()
        .filter_map(|key| extra.get(*key)?.as_str())
        .find(|text| !text.is_empty())
        .map(PathBuf::from)
}

/// Puts `icon` (or nothing) into the profile and returns the old one.
pub(crate) fn set_custom_icon(
    extra: &mut Map<String, Value>,
    icon: Option<&Path>,
) -> Option<PathBuf> {
    let old = custom_icon(extra);
    for key in CUSTOM_ICON_KEYS {
        extra.remove(key);
    }
    if let Some(icon) = icon {
        extra.insert(
            CUSTOM_ICON_KEYS[0].to_string(),
            Value::String(icon.display().to_string()),
        );
    }
    old
}

/// Copies the picked icon into `custom_icons` as a PNG and returns its
/// path; `None` for a reset. The name comes from the content, so the same
/// picture is stored once.
pub(crate) fn store_custom_icon(
    config_dir: &Path,
    name: &str,
    change: &IconChange,
) -> Result<Option<PathBuf>, ServiceError> {
    let IconChange::Set { path } = change else {
        return Ok(None);
    };
    let png = read_icon(path)?.png(CUSTOM_ICON_SIZE);
    let file =
        config_dir
            .join(CUSTOM_ICONS_DIR)
            .join(format!("{}_{}.png", slug(name), &hash(&png)[..10]));
    write(&file, &png)?;
    Ok(Some(file))
}

/// Deletes a custom icon nobody uses any more. Only files in our own
/// folder: an old profile may point at a picture of the user. A failure
/// leaves a small file behind and is not worth an error.
pub(crate) fn remove_custom_icon(config_dir: &Path, profiles: &ProfileSet, icon: &Path) {
    let ours = icon
        .parent()
        .zip(fs::canonicalize(config_dir.join(CUSTOM_ICONS_DIR)).ok())
        .is_some_and(|(dir, ours)| fs::canonicalize(dir).is_ok_and(|dir| dir == ours));
    let used = profiles
        .profiles
        .iter()
        .any(|profile| custom_icon(&profile.extra).is_some_and(|other| other == icon));
    if ours && !used {
        let _ = fs::remove_file(icon);
    }
}

/// Deletes the cached icons of a profile.
pub(crate) fn forget_cached_icon(config_dir: &Path, id: ProfileId) {
    remove_cached(&config_dir.join(ICON_CACHE_DIR), id, None);
}

/// Deletes the cached icons of `id`, except those of `keep`.
fn remove_cached(dir: &Path, id: ProfileId, keep: Option<&str>) {
    let (mine, keep) = (format!("{id}-"), keep.map(|stamp| format!("{id}-{stamp}-")));
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&mine) && !keep.as_ref().is_some_and(|k| name.starts_with(k)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

impl AppService {
    /// The icon of a profile or group as a PNG, `None` when it has none.
    /// `size` in real pixels; the picture may be smaller when the file has
    /// nothing larger. The first time it is read from the game's program,
    /// then from the cache.
    ///
    /// # Errors
    /// Unknown profile.
    pub fn profile_icon(&self, profile: &str, size: u32) -> Result<Option<Vec<u8>>, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let Some(found) = ctx.profiles.get(id) else {
            return Ok(None);
        };
        let places = IconPlaces::of(found);
        if places.key().is_none() {
            return Ok(None);
        }
        let size = SIZES.into_iter().find(|s| *s >= size).unwrap_or(256);
        let dir = self.config_dir().join(ICON_CACHE_DIR);
        let stamp = places.stamp();
        let file = dir.join(format!("{id}-{stamp}-{size}.png"));
        if let Ok(png) = fs::read(&file)
            && png.starts_with(b"\x89PNG")
        {
            return Ok(Some(png));
        }
        let Some(icon) = places.find(&|| self.steam_path()) else {
            return Ok(None);
        };
        let png = icon.png(size);
        // The cache only saves time: a full disk still shows the icon.
        if check(self.sandbox(), &dir).is_ok() && write(&file, &png).is_ok() {
            remove_cached(&dir, id, Some(&stamp));
        }
        Ok(Some(png))
    }

    /// The icon a profile has without its custom one, for the editor after
    /// "Reset". Not cached: it is seen once, before the save.
    ///
    /// # Errors
    /// Unknown profile.
    pub fn automatic_icon(
        &self,
        profile: &str,
        size: u32,
    ) -> Result<Option<Vec<u8>>, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let places = ctx.profiles.get(id).map(|found| IconPlaces {
            custom: None,
            ..IconPlaces::of(found)
        });
        Ok(places
            .and_then(|places| places.find(&|| self.steam_path()))
            .map(|icon| icon.png(size.clamp(16, 256))))
    }

    /// The icon of a file the user picked, as a PNG, before it is saved.
    ///
    /// # Errors
    /// The file is not a picture, or the program has no icon.
    pub fn icon_preview(&self, path: &Path, size: u32) -> Result<Vec<u8>, ServiceError> {
        Ok(read_icon(path)?.png(size))
    }

    /// The icon file for the desktop shortcut of `profile`: an `.ico` on
    /// Windows, a PNG on Linux. It is the game's icon inside a floppy, so
    /// the shortcut does not look like the game's own; without a game icon
    /// SaveState's is inside. `None` when the file cannot be written: the
    /// shortcut then has SaveState's plain icon.
    pub(crate) fn shortcut_icon_file(&self, profile: &str) -> Option<PathBuf> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile).ok()?;
        let icon = IconPlaces::of(ctx.profiles.get(id)?)
            .find(&|| self.steam_path())
            .or_else(|| IconSource::from_picture(APP_ICON_PNG).ok())?;
        let (bytes, ending) = if cfg!(windows) {
            (icon.backup_ico(), "ico")
        } else {
            (icon.backup_png(256), "png")
        };
        let dir = std::path::absolute(self.config_dir().join(SHORTCUT_ICONS_DIR)).ok()?;
        check(self.sandbox(), &dir).ok()?;
        // A new icon is a new name: Windows remembers the picture of a path.
        let file = dir.join(format!("{id}-{}.{ending}", &hash(&bytes)[..10]));
        write(&file, &bytes).ok()?;
        Some(file)
    }
}

fn write(file: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    let failed = |source| ServiceError::Io {
        path: file.to_path_buf(),
        source,
    };
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    write_atomic(file, bytes, Retry::default()).map_err(failed)
}

/// The letters and digits of a profile name for a file name.
fn slug(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(30)
        .collect();
    let slug = slug.trim_matches('_');
    if slug.is_empty() {
        "icon".to_string()
    } else {
        slug.to_string()
    }
}

/// 16 hex digits.
fn hash(data: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(data)
        .iter()
        .take(8)
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}
