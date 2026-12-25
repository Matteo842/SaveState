//! Where a Linux program's icon is: its `.desktop` file, the icon themes
//! (freedesktop Icon Theme Specification), beside the program, or inside
//! an `AppImage`.
//!
//! Compiled on Windows only for the tests.

#![cfg_attr(not(unix), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};

use ss_sources::desktop::{exec_arguments, parse_desktop_entry};

/// The size looked for in the themes; [`super::IconSource`] makes it
/// smaller.
const WANTED: u32 = 128;
const EXTENSIONS: [&str; 2] = ["png", "svg"];

/// The folders to look in.
pub struct Places {
    /// Folders with `applications/` and `icons/` below, most important
    /// first.
    pub data: Vec<PathBuf>,
    /// `~/.icons`, the old place.
    pub home_icons: Option<PathBuf>,
    pub pixmaps: PathBuf,
}

impl Places {
    #[cfg(unix)]
    pub fn system() -> Self {
        let var = |name: &str| std::env::var_os(name);
        let home = var("HOME").map(PathBuf::from);
        let mut data: Vec<PathBuf> = crate::icon::data_home(&var).into_iter().collect();
        let dirs = var("XDG_DATA_DIRS").unwrap_or_default();
        data.extend(std::env::split_paths(&dirs).filter(|dir| dir.is_absolute()));
        data.extend([
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]);
        if let Some(home) = &home {
            data.push(home.join(".local/share/flatpak/exports/share"));
        }
        data.extend([
            PathBuf::from("/var/lib/flatpak/exports/share"),
            PathBuf::from("/var/lib/snapd/desktop"),
        ]);
        let mut seen = std::collections::HashSet::new();
        data.retain(|dir| seen.insert(dir.clone()));
        Self {
            data,
            home_icons: home.map(|home| home.join(".icons")),
            pixmaps: PathBuf::from("/usr/share/pixmaps"),
        }
    }
}

/// `Icon=` of a `.desktop` file: a file, or a name from the themes.
pub fn desktop_file_icon(path: &Path, places: &Places) -> Option<PathBuf> {
    let entry = parse_desktop_entry(path);
    if let Some(icon) = entry
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|i| !i.is_empty())
    {
        let file = Path::new(icon);
        if file.is_absolute() {
            if file.is_file() {
                return Some(file.to_path_buf());
            }
        } else {
            if let Some(found) = named_icon(icon, places) {
                return Some(found);
            }
            let beside = path.parent().map(|dir| dir.join(icon));
            if let Some(beside) = beside.filter(|p| p.is_file()) {
                return Some(beside);
            }
        }
    }
    // No icon of its own: a Windows program started with Wine may have one.
    exec_arguments(entry.exec.as_deref()?)?
        .into_iter()
        .map(PathBuf::from)
        .find(|arg| {
            arg.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                && arg.is_file()
        })
}

/// The icon file called `name` in the themes: `hicolor` first (where
/// programs put their own), then the other themes, then `pixmaps`.
pub fn named_icon(name: &str, places: &Places) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return None;
    }
    // Some files write the name with its ending.
    let name = ["png", "svg", "xpm"]
        .iter()
        .find_map(|e| name.strip_suffix(&format!(".{e}")))
        .unwrap_or(name);
    let roots: Vec<PathBuf> = places
        .home_icons
        .iter()
        .cloned()
        .chain(places.data.iter().map(|dir| dir.join("icons")))
        .collect();
    let hicolor = roots.iter().map(|root| root.join("hicolor"));
    let others = roots.iter().flat_map(|root| {
        let mut themes: Vec<PathBuf> = subfolders(root)
            .into_iter()
            .filter(|dir| dir.file_name().is_some_and(|n| n != "hicolor"))
            .collect();
        themes.sort();
        themes
    });
    hicolor
        .chain(others)
        .find_map(|theme| in_theme(&theme, name))
        .or_else(|| with_extension(&places.pixmaps, name))
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        },
    )
}

fn with_extension(dir: &Path, name: &str) -> Option<PathBuf> {
    EXTENSIONS
        .iter()
        .map(|e| dir.join(format!("{name}.{e}")))
        .find(|p| p.is_file())
}

/// `<theme>/<size>/apps/<name>` and, as some themes do,
/// `<theme>/apps/<size>/<name>`. The best size: the smallest that is large
/// enough, then a drawing, then the largest.
fn in_theme(theme: &Path, name: &str) -> Option<PathBuf> {
    let sizes = subfolders(theme)
        .into_iter()
        .map(|dir| (dir.join("apps"), dir))
        .chain(
            subfolders(&theme.join("apps"))
                .into_iter()
                .map(|dir| (dir.clone(), dir)),
        );
    let mut found: Vec<(u32, PathBuf)> = sizes
        .filter_map(|(apps, size)| {
            let size = size.file_name()?.to_str().map(folder_size)?;
            Some((size?, with_extension(&apps, name)?))
        })
        .collect();
    // 0 = drawing.
    found.sort_by_key(|(size, path)| {
        let rank = match *size {
            0 => 1,
            size if size >= WANTED => 0,
            _ => 2,
        };
        let within = if rank == 2 { u32::MAX - size } else { *size };
        (rank, within, path.clone())
    });
    found.into_iter().next().map(|(_, path)| path)
}

/// `48x48`, `48`, `48x48@2` = 48 (96 with `@2`), `scalable` = 0.
fn folder_size(name: &str) -> Option<u32> {
    if name == "scalable" {
        return Some(0);
    }
    let (size, scale) = name.split_once('@').unwrap_or((name, "1"));
    let size: u32 = size.split('x').next()?.parse().ok()?;
    let scale: u32 = scale.trim_end_matches('x').parse().ok()?;
    size.checked_mul(scale)
}

/// The icon of a Linux program: the one of the `.desktop` file that starts
/// it, a picture beside it, or a theme icon with its name.
///
/// 3.x took a `.desktop` file whose *name* contained the program's name:
/// `game` found `gamemode.desktop` (test
/// `differs_from_3x_a_desktop_file_must_start_the_program`).
pub fn program_icon(program: &Path, places: &Places) -> Option<PathBuf> {
    starting_desktop_file(program, places)
        .and_then(|file| desktop_file_icon(&file, places))
        .filter(|icon| icon != program)
        .or_else(|| icon_beside(program))
        .or_else(|| named_icon(&program.file_stem()?.to_string_lossy(), places))
}

fn starting_desktop_file(program: &Path, places: &Places) -> Option<PathBuf> {
    let same = |argument: &str| {
        let argument = Path::new(argument);
        argument == program
            || (argument.is_absolute()
                && fs::canonicalize(argument)
                    .ok()
                    .zip(fs::canonicalize(program).ok())
                    .is_some_and(|(a, b)| a == b))
    };
    // A bare command (`Exec=celeste`) is the program when it is on the
    // system's search path.
    let on_path = program
        .parent()
        .is_some_and(|dir| dir.ends_with("bin") || dir.ends_with("games"));
    let command = program.file_name()?.to_str()?;
    for dir in &places.data {
        let Ok(entries) = fs::read_dir(dir.join("applications")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for file in files {
            let entry = parse_desktop_entry(&file);
            let arguments = entry.exec.as_deref().and_then(exec_arguments);
            if arguments.is_some_and(|args| {
                args.iter().any(|arg| same(arg))
                    || (on_path && args.first().is_some_and(|first| first == command))
            }) {
                return Some(file);
            }
        }
    }
    None
}

/// A picture beside the program: its own name, `icon`, `game` or `app`, in
/// its folder or in `icons`, `resources`, `assets`, `data`, `share` below
/// (the 3.x list). Unity games keep theirs in `<name>_Data/Resources/`.
fn icon_beside(program: &Path) -> Option<PathBuf> {
    let dir = program.parent()?;
    let stem = program.file_stem()?.to_string_lossy().to_lowercase();
    let mut names = vec![stem.clone()];
    names.extend(["icon", "game", "app"].map(str::to_owned));
    let unity = dir.join(format!("{}_Data", program.file_stem()?.to_string_lossy()));
    let unity = unity.join("Resources").join("UnityPlayer.png");
    let folders = std::iter::once(dir.to_path_buf()).chain(
        ["icons", "resources", "assets", "data", "share"]
            .iter()
            .map(|sub| dir.join(sub)),
    );
    for folder in folders {
        let mut pictures: Vec<(usize, usize, PathBuf)> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let own = path.file_stem()?.to_string_lossy().to_lowercase();
                let kind = path.extension()?.to_string_lossy().to_lowercase();
                let rank = names.iter().position(|name| *name == own)?;
                let kind = ["png", "ico", "svg"].iter().position(|k| *k == kind)?;
                Some((rank, kind, path))
            })
            .collect();
        pictures.sort();
        if let Some((_, _, path)) = pictures.into_iter().next() {
            return Some(path);
        }
    }
    unity.is_file().then_some(unity)
}

/// The theme icon of a game known only by its name: `Hollow Knight` is
/// `hollow-knight`, `hollowknight` or `hollow_knight` (the 3.x guesses).
pub fn game_name_icon(name: &str, places: &Places) -> Option<PathBuf> {
    let clean: String = name
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_'))
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    ["-", "", "_"]
        .iter()
        .find_map(|between| named_icon(&words.join(between), places))
}

#[cfg(unix)]
pub fn is_executable(path: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    if !fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
        return false;
    }
    // On an NTFS or exFAT disk every file is "executable".
    let mut head = [0; 4];
    fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && (head == *b"\x7fELF" || head.starts_with(b"#!"))
        && !path.to_string_lossy().contains(".so")
}

/// The icon inside an `AppImage`, `None` for any other program.
///
/// An `AppImage` is asked to unpack one file (`--appimage-extract
/// .DirIcon`, as 3.x did): its own start code does that, the application
/// inside does not run.
#[cfg(unix)]
pub fn appimage_icon(path: &Path, head: &[u8]) -> Option<Vec<u8>> {
    // Bytes 8-10 of an AppImage of type 2.
    if head.get(8..11) != Some(b"AI\x02") || !is_executable(path) {
        return None;
    }
    let work = WorkFolder::new()?;
    let program = fs::canonicalize(path).ok()?;
    let mut wanted = PathBuf::from(".DirIcon");
    // `.DirIcon` is often a link to the real picture.
    for _ in 0..4 {
        unpack(&program, &wanted, &work.0)?;
        let file = work.0.join("squashfs-root").join(&wanted);
        let Ok(target) = fs::read_link(&file) else {
            return fs::read(&file).ok();
        };
        let target = wanted
            .parent()
            .map_or(target.clone(), |dir| dir.join(&target));
        // Never outside the unpacked folder.
        if target.components().any(|c| {
            !matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        }) {
            return None;
        }
        wanted = target;
    }
    None
}

/// Runs `<AppImage> --appimage-extract <file>` in `dir`, at most 10 seconds.
#[cfg(unix)]
fn unpack(program: &Path, file: &Path, dir: &Path) -> Option<()> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let mut child = Command::new(program)
        .arg("--appimage-extract")
        .arg(file)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then_some(()),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// A new folder in the temporary folder, only for this user, deleted at
/// the end.
#[cfg(unix)]
struct WorkFolder(PathBuf);

#[cfg(unix)]
impl WorkFolder {
    fn new() -> Option<Self> {
        use std::os::unix::fs::DirBuilderExt;
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("savestate-icon-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // Fails when the folder exists: never someone else's.
        fs::DirBuilder::new().mode(0o700).create(&path).ok()?;
        Some(Self(path))
    }
}

#[cfg(unix)]
impl Drop for WorkFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(root: &Path) -> Places {
        Places {
            data: vec![root.join("share")],
            home_icons: Some(root.join("home-icons")),
            pixmaps: root.join("pixmaps"),
        }
    }

    fn write(root: &Path, name: &str, text: &str) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write");
        path
    }

    #[test]
    fn theme_icons_by_size() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let at = |size: &str, end: &str| {
            write(
                root,
                &format!("share/icons/hicolor/{size}/apps/celeste.{end}"),
                "x",
            )
        };
        let small = at("48x48", "png");
        let places = places(root);
        assert_eq!(named_icon("celeste", &places), Some(small));
        let drawing = at("scalable", "svg");
        assert_eq!(named_icon("celeste.png", &places), Some(drawing));
        at("512x512", "png");
        let right = at("128x128", "png");
        assert_eq!(named_icon("celeste", &places), Some(right));
        assert_eq!(named_icon("../celeste", &places), None);

        let other = write(root, "share/icons/breeze/apps/64/hollow-knight.svg", "x");
        assert_eq!(game_name_icon("Hollow Knight!", &places), Some(other));
        let pixmap = write(root, "pixmaps/runeforge.png", "x");
        assert_eq!(game_name_icon("Rune Forge", &places), Some(pixmap));
        assert_eq!(game_name_icon("???", &places), None);
    }

    #[test]
    fn differs_from_3x_a_desktop_file_must_start_the_program() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let places = places(root);
        let program = write(root, "opt/game", "#!");
        let icon = write(root, "art/own.png", "x");
        write(
            root,
            "share/applications/gamemode.desktop",
            "[Desktop Entry]\nExec=gamemoderun\nIcon=/nope.png\n",
        );
        assert_eq!(program_icon(&program, &places), None);
        let text = |path: &Path| path.to_string_lossy().replace('\\', "\\\\");
        write(
            root,
            "share/applications/z-own.desktop",
            &format!(
                "[Desktop Entry]\nExec=\"{}\" --start\nIcon={}\n",
                text(&program).replace("\\\\", "\\\\\\\\"),
                text(&icon)
            ),
        );
        if cfg!(unix) {
            assert_eq!(program_icon(&program, &places), Some(icon));
        }
    }

    #[test]
    fn a_picture_beside_the_program() {
        let dir = tempfile::tempdir().expect("tempdir");
        let program = write(dir.path(), "Celeste", "#!");
        let below = write(dir.path(), "assets/Icon.png", "x");
        assert_eq!(icon_beside(&program), Some(below));
        let own = write(dir.path(), "celeste.png", "x");
        // On a disk that ignores case "Celeste" and "celeste.png" differ.
        write(dir.path(), "icon.png", "x");
        assert_eq!(icon_beside(&program), Some(own));
    }

    /// A shell script with the `AppImage` mark that unpacks like one.
    #[cfg(unix)]
    #[test]
    fn an_appimage_unpacks_its_icon() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let script = "#!/bin/sh\nmkdir -p squashfs-root/art\n[ \"$2\" = .DirIcon ] && ln -s art/game.png squashfs-root/.DirIcon\n[ \"$2\" = art/game.png ] && printf picture > squashfs-root/art/game.png\nexit 0\n";
        let path = write(dir.path(), "Game.AppImage", script);
        assert_eq!(appimage_icon(&path, b"\x7fELF\x02\x01\x01\x00AI\x02"), None);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(
            appimage_icon(&path, b"\x7fELF\x02\x01\x01\x00AI\x02").as_deref(),
            Some(&b"picture"[..])
        );
        assert_eq!(appimage_icon(&path, b"\x7fELF\x02\x01\x01\x00\0\0\0"), None);
    }
}
