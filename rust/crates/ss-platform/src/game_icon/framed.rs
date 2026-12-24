//! The icon of a backup shortcut: the game's icon inside the floppy of
//! SaveState (`icons/backup_shortcut_frame.svg`). With the plain icon of
//! the game the shortcut looked the same as the one that starts the game.

use image::{Rgba, RgbaImage, imageops};

use super::{IconSource, raster};

const FRAME: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../icons/backup_shortcut_frame.svg"
));
/// The drawing is 64 x 64; the hole for the game's icon, in half units:
/// left, top, right, bottom.
const EDGE: u32 = 128;
const HOLE: [u32; 4] = [21, 31, 107, 117];
/// Behind an icon with transparent parts: the color of the outlines.
const BEHIND: Rgba<u8> = Rgba([0x1B, 0x1F, 0x27, 255]);

impl IconSource {
    /// The icon for a backup shortcut, `size` x `size` pixels. Unlike
    /// [`IconSource::render`] a small icon is enlarged: the floppy has one
    /// shape, whatever the game brings.
    pub fn backup(&self, size: u32) -> RgbaImage {
        let size = size.clamp(16, 256);
        // Whole pixels, and never a gap: the border of the hole is drawn
        // over what is too much.
        let [left, top] = [HOLE[0], HOLE[1]].map(|at| at * size / EDGE);
        let [right, bottom] = [HOLE[2], HOLE[3]].map(|at| (at * size).div_ceil(EDGE));
        let (width, height) = (right - left, bottom - top);
        let mut canvas = RgbaImage::new(size, size);
        imageops::replace(
            &mut canvas,
            &RgbaImage::from_pixel(width, height, BEHIND),
            left.into(),
            top.into(),
        );
        let game = raster::fill(&self.render(width.max(height)), width.max(height));
        imageops::overlay(&mut canvas, &game, left.into(), top.into());
        if let Ok(frame) = raster::read_svg(FRAME) {
            imageops::overlay(&mut canvas, &raster::draw_svg(&frame, size), 0, 0);
        }
        canvas
    }

    /// [`IconSource::backup`] as a PNG file (Linux).
    pub fn backup_png(&self, size: u32) -> Vec<u8> {
        raster::png(&self.backup(size))
    }

    /// [`IconSource::backup`] as a Windows `.ico` file, with the sizes the
    /// desktop uses.
    pub fn backup_ico(&self) -> Vec<u8> {
        raster::ico(&[16, 20, 24, 32, 40, 48, 64, 96, 128, 256].map(|size| self.backup(size)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);

    fn icon(image: &RgbaImage) -> IconSource {
        IconSource::from_picture(&raster::png(image)).expect("picture")
    }

    #[test]
    fn differs_from_3x_the_icon_is_the_game_inside_the_floppy() {
        // 3.x had the icon of SaveState, 4.0 before this the plain one of
        // the game. A small picture fills the hole too.
        for from in [16, 48, 300] {
            let icon = icon(&RgbaImage::from_pixel(from, from, RED));
            for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
                let made = icon.backup(size);
                assert_eq!(made.dimensions(), (size, size));
                let at = |x: u32, y: u32| *made.get_pixel(x * size / 64, y * size / 64);
                for (x, y) in [(32, 37), (16, 21), (47, 21), (16, 52), (47, 52)] {
                    assert_eq!(at(x, y), RED, "{from} {size} {x},{y}");
                }
                // The body on the left, the shutter, nothing in the cut corner.
                let blue = at(5, 40);
                assert!(blue.0[2] > blue.0[0] && blue.0[3] > 200, "{size} {blue:?}");
                assert_eq!(made.get_pixel(size - 1, 0).0[3], 0, "{size}");
            }
        }
    }

    #[test]
    fn a_transparent_icon_has_the_dark_color_behind() {
        let mut image = RgbaImage::new(64, 64);
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            if (24..40).contains(&x) {
                *pixel = RED;
            }
        }
        let made = icon(&image).backup(256);
        assert_eq!(*made.get_pixel(128, 148), RED);
        assert_eq!(*made.get_pixel(60, 148), BEHIND);
    }

    #[test]
    fn the_ico_has_every_size() {
        let ico = icon(&RgbaImage::from_pixel(32, 32, RED)).backup_ico();
        let read = IconSource::from_picture(&ico).expect("ico");
        for size in [16, 32, 48, 256] {
            assert_eq!(read.render(size).width(), size);
        }
    }
}
