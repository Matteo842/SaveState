//! The icon of a game (3.x `gui_components/icon_extractor.py`): read from
//! the game's program, a shortcut, a picture, Steam or, on Linux, the icon
//! themes.
//!
//! 3.x asked the Windows shell for an icon and then repaired it (a small
//! icon drawn in the corner of a large one, colors multiplied twice by the
//! transparency), with three other methods behind it. Here every format is
//! read directly, the same way on both systems, so there is nothing to
//! repair:
//!
//! - all the sizes inside the file are read, and the smallest one that is
//!   large enough is used ([`IconSource::render`]);
//! - pictures are resized with the colors weighted by their transparency,
//!   so no dark or white border appears around the shape;
//! - an SVG is drawn at the size that is needed.
//!
//! Nothing here writes a file; `ss-service` keeps the cache.

mod framed;
#[cfg(any(unix, test))]
mod linux;
mod pe;
mod raster;
mod steam;

/// Builds a program with icons for tests and for the demo sandbox. Not part
/// of the reading API.
#[doc(hidden)]
pub mod build {
    pub use super::pe::build as program;
}

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use image::RgbaImage;

pub use steam::{steam_app_id, steam_icon};

/// A picture file larger than this is not an icon.
const MAX_PICTURE_BYTES: u64 = 64 * 1024 * 1024;
/// A shortcut to a shortcut to a shortcut...: enough.
const MAX_LINKS: u8 = 4;

#[derive(Debug, thiserror::Error)]
pub enum IconError {
    #[error("{0} does not exist")]
    Missing(PathBuf),
    /// A valid file without an icon (a program that has none).
    #[error("{0} has no icon")]
    NoIcon(PathBuf),
    #[error("{path} is not a valid picture: {reason}")]
    Unreadable { path: PathBuf, reason: String },
}

/// An icon as its file has it: one or more sizes, or a drawing.
pub struct IconSource(Kind);

enum Kind {
    /// The sizes in the file, any order, at least one.
    Frames(Vec<RgbaImage>),
    Svg(Box<resvg::usvg::Tree>),
}

impl IconSource {
    /// An icon from the bytes of a picture (PNG, JPG, BMP, WEBP, ICO, SVG).
    ///
    /// # Errors
    /// Not a picture.
    pub fn from_picture(bytes: &[u8]) -> Result<Self, IconError> {
        picture(Path::new("the picture"), bytes)
    }

    /// The icon as a square of at most `size` pixels. A file with only
    /// smaller frames gives its largest one as it is: enlarging it here
    /// would only make it blurred earlier.
    pub fn render(&self, size: u32) -> RgbaImage {
        let size = size.max(1);
        match &self.0 {
            Kind::Frames(frames) => raster::fit(raster::best_frame(frames, size), size),
            Kind::Svg(tree) => raster::draw_svg(tree, size),
        }
    }

    /// [`IconSource::render`] as a PNG file.
    pub fn png(&self, size: u32) -> Vec<u8> {
        raster::png(&self.render(size))
    }

    /// A Windows `.ico` file with the sizes the desktop uses. A `.lnk` can
    /// show an `.ico` or a program, not a PNG.
    pub fn ico(&self) -> Vec<u8> {
        let largest = match &self.0 {
            Kind::Frames(frames) => frames.iter().map(raster::edge).max().unwrap_or(1),
            Kind::Svg(_) => 256,
        };
        let mut images: Vec<RgbaImage> = [16, 24, 32, 48, 64, 128]
            .into_iter()
            .filter(|size| *size < largest)
            .map(|size| self.render(size))
            .collect();
        images.push(self.render(largest.min(256)));
        raster::ico(&images)
    }
}

/// Reads the icon of `path`: a picture (PNG, JPG, BMP, WEBP, ICO, SVG), a
/// Windows program or library, a shortcut (`.lnk`, `.desktop`), and on
/// Linux an `AppImage` or any other program. What the file is comes from
/// its content, so a picture with the wrong ending works too.
///
/// # Errors
/// The file does not exist, has no icon, or cannot be read.
pub fn read_icon(path: &Path) -> Result<IconSource, IconError> {
    read_linked(path, 0, 0)
}

fn read_linked(path: &Path, index: i32, depth: u8) -> Result<IconSource, IconError> {
    let unreadable = |reason: String| IconError::Unreadable {
        path: path.to_path_buf(),
        reason,
    };
    if !path.is_file() {
        return Err(IconError::Missing(path.to_path_buf()));
    }
    let no_icon = || IconError::NoIcon(path.to_path_buf());
    if depth > MAX_LINKS {
        return Err(no_icon());
    }
    let extension = lower(path.extension());
    let mut file = File::open(path).map_err(|e| unreadable(e.to_string()))?;
    let mut head = Vec::new();
    file.by_ref()
        .take(512)
        .read_to_end(&mut head)
        .map_err(|e| unreadable(e.to_string()))?;

    if extension == "lnk" {
        return read_lnk(path, depth);
    }
    #[cfg(unix)]
    if extension == "desktop" {
        let icon = linux::desktop_file_icon(path, &linux::Places::system()).ok_or_else(no_icon)?;
        return read_linked(&icon, 0, depth + 1);
    }
    if head.starts_with(b"MZ") {
        let frames = pe::icon_frames(&mut file, index)
            .map_err(|e| unreadable(e.to_string()))?
            .iter()
            .filter_map(|frame| raster::decode_frame(frame))
            .collect::<Vec<_>>();
        if frames.is_empty() {
            return Err(no_icon());
        }
        return Ok(IconSource(Kind::Frames(frames)));
    }
    #[cfg(unix)]
    if head.starts_with(b"\x7fELF") || head.starts_with(b"#!") {
        if let Some(bytes) = linux::appimage_icon(path, &head) {
            return picture(path, &bytes);
        }
        let icon = linux::program_icon(path, &linux::Places::system()).ok_or_else(no_icon)?;
        return read_linked(&icon, 0, depth + 1);
    }
    if head.starts_with(b"\x7fELF") || head.starts_with(b"#!") {
        return Err(no_icon());
    }

    let length = file.metadata().map_or(0, |meta| meta.len());
    if length > MAX_PICTURE_BYTES {
        return Err(unreadable("the file is too large".to_owned()));
    }
    let bytes = std::fs::read(path).map_err(|e| unreadable(e.to_string()))?;
    picture(path, &bytes)
}

/// A picture from its bytes.
fn picture(path: &Path, bytes: &[u8]) -> Result<IconSource, IconError> {
    let unreadable = |reason: String| IconError::Unreadable {
        path: path.to_path_buf(),
        reason,
    };
    if raster::is_ico(bytes) {
        let frames: Vec<RgbaImage> = raster::ico_frames(bytes)
            .into_iter()
            .filter_map(raster::decode_frame)
            .collect();
        return if frames.is_empty() {
            Err(unreadable("no readable size in the icon file".to_owned()))
        } else {
            Ok(IconSource(Kind::Frames(frames)))
        };
    }
    if raster::looks_like_svg(bytes) {
        return raster::read_svg(bytes)
            .map(|tree| IconSource(Kind::Svg(Box::new(tree))))
            .map_err(unreadable);
    }
    raster::decode_picture(bytes)
        .map(|image| IconSource(Kind::Frames(vec![image])))
        .map_err(unreadable)
}

/// The icon a Windows shortcut names, else the one of its program.
fn read_lnk(path: &Path, depth: u8) -> Result<IconSource, IconError> {
    let link = ss_sources::lnk::ShellLink::read(path).map_err(|error| IconError::Unreadable {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    let environ = ss_sources::py::Environ::from_process();
    let icon = ss_sources::lnk::expand_windows_vars(&link.icon_location, &environ);
    if !icon.is_empty()
        && let Ok(found) = read_linked(Path::new(&icon), link.icon_index, depth + 1)
    {
        return Ok(found);
    }
    let target = link.target(&environ);
    if target.is_empty() {
        return Err(IconError::NoIcon(path.to_path_buf()));
    }
    read_linked(Path::new(&target), 0, depth + 1)
}

/// The icon file a Linux icon theme has for a game called `name`. Always
/// `None` on Windows.
pub fn theme_icon(name: &str) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        linux::game_name_icon(name, &linux::Places::system())
    }
    #[cfg(not(unix))]
    {
        let _ = name;
        None
    }
}

/// Parts of the names of programs that are not the game (the 3.x list).
const UTILITY_NAMES: [&str; 13] = [
    "uninstall",
    "crash",
    "update",
    "setup",
    "redist",
    "vcredist",
    "dxsetup",
    "directx",
    "dotnet",
    "ue4prereq",
    "easyanticheat",
    "battleye",
    "eac_",
];
/// How deep [`main_program`] looks when the install folder itself has no
/// program (`Game/Binaries/Win64/Game.exe`).
const PROGRAM_DEPTH: u8 = 3;
/// Files looked at before giving up on a huge folder.
const MAX_ENTRIES: usize = 4000;

/// The program of the game installed in `dir`: the one named like the
/// folder, else the largest; installers, updaters and crash reporters only
/// when there is nothing else.
///
/// 3.x looked only at the install folder itself, so a game whose program
/// is in a subfolder had no icon (test
/// `differs_from_3x_a_program_in_a_subfolder_is_found`).
pub fn main_program(dir: &Path) -> Option<PathBuf> {
    let folder = dir.file_name()?.to_string_lossy().to_lowercase();
    let mut left = MAX_ENTRIES;
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..=PROGRAM_DEPTH {
        let mut programs: Vec<(PathBuf, String, u64)> = Vec::new();
        let mut below = Vec::new();
        for folder in &level {
            let Ok(entries) = std::fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                if left == 0 {
                    break;
                }
                left -= 1;
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    below.push(path);
                } else if is_program(&path)
                    && let Ok(meta) = std::fs::metadata(&path)
                {
                    let stem = lower(path.file_stem());
                    programs.push((path, stem, meta.len()));
                }
            }
        }
        if let Some(found) = best_program(programs, &folder) {
            return Some(found);
        }
        below.sort();
        level = below;
    }
    None
}

fn best_program(mut programs: Vec<(PathBuf, String, u64)>, folder: &str) -> Option<PathBuf> {
    // The same choice whatever order the folder lists its files in.
    programs.sort();
    let is_utility = |stem: &str| UTILITY_NAMES.iter().any(|part| stem.contains(part));
    if programs.iter().any(|(_, stem, _)| !is_utility(stem)) {
        programs.retain(|(_, stem, _)| !is_utility(stem));
    }
    let plain = |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).collect() };
    let wanted = plain(folder);
    let named = programs
        .iter()
        .position(|(_, stem, _)| !wanted.is_empty() && plain(stem) == wanted)
        .or_else(|| {
            programs.iter().position(|(_, stem, _)| {
                let stem = plain(stem);
                // Two letters are in nearly every name.
                stem.chars().count() > 2
                    && (wanted.contains(&stem) || stem.contains(&wanted))
                    && !wanted.is_empty()
            })
        });
    match named {
        Some(index) => Some(programs.swap_remove(index).0),
        None => programs
            .into_iter()
            .max_by_key(|(_, _, size)| *size)
            .map(|(path, _, _)| path),
    }
}

fn is_program(path: &Path) -> bool {
    let extension = lower(path.extension());
    #[cfg(unix)]
    if extension == "appimage" || linux::is_executable(path) {
        return true;
    }
    extension == "exe"
}

fn lower(part: Option<&std::ffi::OsStr>) -> String {
    part.map_or_else(String::new, |p| p.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::Rgba;

    use super::*;

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 200, 255]);

    fn square(size: u32, color: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(size, size, color)
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    }

    #[test]
    fn pictures_programs_and_shortcuts_give_an_icon() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ico = raster::ico(&[square(16, RED), square(48, BLUE)]);
        let png = write(dir.path(), "a.png", &raster::png(&square(100, RED)));
        let exe = write(dir.path(), "game.exe", &pe::build(&[(1, &ico)]));
        let svg = write(
            dir.path(),
            "a.svg",
            br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#0000c8"/></svg>"##,
        );
        let ico = write(dir.path(), "a.ico", &ico);
        // The content decides, not the ending.
        let wrong = dir.path().join("really-a-png.jpg");
        fs::copy(&png, &wrong).expect("copy");

        for (path, color) in [
            (&png, RED),
            (&wrong, RED),
            (&exe, BLUE),
            (&ico, BLUE),
            (&svg, BLUE),
        ] {
            let icon = read_icon(path).unwrap_or_else(|e| panic!("{e}")).render(32);
            assert_eq!(icon.dimensions(), (32, 32), "{}", path.display());
            assert_eq!(*icon.get_pixel(16, 16), color, "{}", path.display());
        }
        // The 16 pixel frame is used as it was drawn.
        let small = read_icon(&exe).expect("icon").render(16);
        assert_eq!(*small.get_pixel(8, 8), RED);
    }

    #[test]
    fn a_shortcut_gives_its_own_icon_or_the_one_of_its_program() {
        let dir = tempfile::tempdir().expect("tempdir");
        let red = raster::ico(&[square(32, RED)]);
        let blue = raster::ico(&[square(32, BLUE)]);
        let exe = write(dir.path(), "game.exe", &pe::build(&[(1, &red), (7, &blue)]));
        let link = |name: &str, icon: &str, index: i32| {
            let spec = ss_sources::lnk::build::LnkSpec {
                link_info_target: Some(exe.to_string_lossy().into_owned()),
                icon_location: Some(icon.to_owned()),
                icon_index: index,
                ..Default::default()
            };
            write(dir.path(), name, &ss_sources::lnk::build::lnk_bytes(&spec))
        };
        let center = |path: &Path| *read_icon(path).expect("icon").render(32).get_pixel(16, 16);
        let exe_text = exe.to_string_lossy();
        assert_eq!(center(&link("plain.lnk", "", 0)), RED);
        assert_eq!(center(&link("second.lnk", &exe_text, 1)), BLUE);
        assert_eq!(center(&link("by-id.lnk", &exe_text, -7)), BLUE);
        // The icon file is gone: the program's icon.
        assert_eq!(center(&link("gone.lnk", r"C:\nope\x.ico", 0)), RED);
    }

    #[test]
    fn what_is_not_an_icon_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let text = write(dir.path(), "notes.png", b"hello");
        assert!(matches!(
            read_icon(&text),
            Err(IconError::Unreadable { .. })
        ));
        let plain = write(dir.path(), "tool.exe", &pe::build(&[]));
        assert!(matches!(read_icon(&plain), Err(IconError::NoIcon(_))));
        let cut = write(dir.path(), "cut.exe", b"MZ");
        assert!(read_icon(&cut).is_err());
        assert!(matches!(
            read_icon(&dir.path().join("nope.png")),
            Err(IconError::Missing(_))
        ));
    }

    #[test]
    fn ico_for_the_desktop_has_every_size_up_to_the_largest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let png = write(dir.path(), "a.png", &raster::png(&square(300, RED)));
        let ico = read_icon(&png).expect("icon").ico();
        let sizes: Vec<u32> = raster::ico_frames(&ico)
            .into_iter()
            .filter_map(raster::decode_frame)
            .map(|frame| frame.width())
            .collect();
        assert_eq!(sizes, [16, 24, 32, 48, 64, 128, 256]);
    }

    #[test]
    fn the_main_program_is_named_like_the_folder_or_is_the_largest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path().join("Hollow Lantern");
        write(&game, "UnityCrashHandler64.exe", &[0; 900]);
        write(&game, "launcher.exe", &[0; 500]);
        let named = write(&game, "HollowLantern.exe", &[0; 10]);
        assert_eq!(main_program(&game), Some(named.clone()));
        fs::remove_file(named).expect("remove");
        assert_eq!(main_program(&game), Some(game.join("launcher.exe")));
        fs::remove_file(game.join("launcher.exe")).expect("remove");
        assert_eq!(
            main_program(&game),
            Some(game.join("UnityCrashHandler64.exe"))
        );
        assert_eq!(main_program(&dir.path().join("nope")), None);
    }

    #[test]
    fn differs_from_3x_a_program_in_a_subfolder_is_found() {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path().join("Rune Forge");
        write(&game, "readme.txt", b"x");
        let exe = write(&game, "RuneForge/Binaries/Win64/RuneForge-Win64.exe", b"MZ");
        assert_eq!(main_program(&game), Some(exe));
    }
}
