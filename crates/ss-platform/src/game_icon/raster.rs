//! Pictures: reading, choosing a size, resizing, writing PNG and ICO.

use std::io::Cursor;

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageEncoder, ImageReader, Limits, Rgba, Rgba32FImage, RgbaImage};
use resvg::{tiny_skia, usvg};

/// The longest side of a picture that is read at all.
const MAX_EDGE: u32 = 8192;

/// The longer side.
pub fn edge(image: &RgbaImage) -> u32 {
    image.width().max(image.height())
}

/// The smallest frame that is at least `size`, else the largest one.
/// Of two frames of one size the later wins when it has more colors: old
/// files list the 16-color version first.
pub fn best_frame(frames: &[RgbaImage], size: u32) -> &RgbaImage {
    let mut best = &frames[0];
    for frame in &frames[1..] {
        let (new, old) = (edge(frame), edge(best));
        let better = if new == old {
            colors(frame) > colors(best)
        } else if old < size {
            new > old
        } else {
            new >= size && new < old
        };
        if better {
            best = frame;
        }
    }
    best
}

/// How many different colors, counted up to a few hundred.
fn colors(image: &RgbaImage) -> usize {
    let mut seen = std::collections::HashSet::new();
    for pixel in image.pixels() {
        seen.insert(pixel.0);
        if seen.len() > 512 {
            break;
        }
    }
    seen.len()
}

/// `image` in the middle of a transparent square of at most `size` pixels;
/// made smaller when needed, never larger.
pub fn fit(image: &RgbaImage, size: u32) -> RgbaImage {
    let longest = edge(image);
    let scaled = if longest > size {
        let scaled = |length: u32| {
            let length = u64::from(length) * u64::from(size) / u64::from(longest);
            u32::try_from(length).unwrap_or(size).max(1)
        };
        resize(image, scaled(image.width()), scaled(image.height()))
    } else {
        image.clone()
    };
    let square = longest.min(size);
    if scaled.dimensions() == (square, square) {
        return scaled;
    }
    let mut canvas = RgbaImage::new(square, square);
    let (x, y) = (
        (square - scaled.width()) / 2,
        (square - scaled.height()) / 2,
    );
    imageops::replace(&mut canvas, &scaled, i64::from(x), i64::from(y));
    canvas
}

/// `image` (a square) at exactly `size` pixels, enlarged when it is smaller.
pub fn fill(image: &RgbaImage, size: u32) -> RgbaImage {
    if image.dimensions() == (size, size) {
        return image.clone();
    }
    resize(image, size, size)
}

/// Resizes with the colors multiplied by their alpha first: a transparent
/// pixel has a color too (often black or white), which would otherwise mix
/// into the border of the shape.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0-255 first"
)]
fn resize(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    // The resizer keeps values between 0 and 1.
    let weighted = Rgba32FImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image
            .get_pixel(x, y)
            .0
            .map(|value| f32::from(value) / 255.0);
        Rgba([r * a, g * a, b * a, a])
    });
    let small = imageops::resize(&weighted, width, height, FilterType::CatmullRom);
    RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = small.get_pixel(x, y).0;
        let byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
        if byte(a) == 0 {
            return Rgba([0; 4]);
        }
        Rgba([byte(r / a), byte(g / a), byte(b / a), byte(a)])
    })
}

pub fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, PngFilter::Adaptive);
    // Writing to memory an image whose buffer has the right length.
    encoder
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_or_else(|_| Vec::new(), |()| bytes)
}

/// An `.ico` file with `images` (each at most 256 pixels), stored as PNG:
/// every Windows since Vista reads them.
pub fn ico(images: &[RgbaImage]) -> Vec<u8> {
    let frames: Vec<IcoFrame<'_>> = images
        .iter()
        .filter_map(|image| {
            IcoFrame::as_png(
                image.as_raw(),
                image.width(),
                image.height(),
                ExtendedColorType::Rgba8,
            )
            .ok()
        })
        .collect();
    let mut bytes = Vec::new();
    IcoEncoder::new(&mut bytes)
        .encode_images(&frames)
        .map_or_else(|_| Vec::new(), |()| bytes)
}

pub fn is_ico(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0, 0, 1, 0])
}

/// The sizes of an `.ico` file, as they are stored. An entry that points
/// outside the file is left out.
pub fn ico_frames(bytes: &[u8]) -> Vec<&[u8]> {
    let count = bytes
        .get(4..6)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_le_bytes);
    bytes
        .get(6..)
        .unwrap_or_default()
        .as_chunks::<16>()
        .0
        .iter()
        .take(usize::from(count))
        .filter_map(|entry| {
            let long = |at: usize| -> Option<usize> {
                let bytes = entry.get(at..at + 4)?.try_into().ok()?;
                usize::try_from(u32::from_le_bytes(bytes)).ok()
            };
            let (length, offset) = (long(8)?, long(12)?);
            bytes.get(offset..offset.checked_add(length)?)
        })
        .collect()
}

/// One stored size: a PNG, or a BMP without its file header followed by
/// the 1-bit mask.
pub fn decode_frame(frame: &[u8]) -> Option<RgbaImage> {
    if frame.starts_with(b"\x89PNG") {
        return decode_picture(frame).ok();
    }
    let long = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(frame.get(at..at + 4)?.try_into().ok()?))
    };
    // The height counts the picture and the mask.
    let (header, width, height) = (long(0)?, long(4)?, long(8)? / 2);
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }
    // As a one-size .ico file, which the reader understands. 0 = 256.
    let mut file = vec![0, 0, 1, 0, 1, 0];
    let side = |n: u32| u8::try_from(n).unwrap_or(0);
    file.extend([side(width), side(height), 0, 0, 1, 0]);
    file.extend(frame.get(14..16)?);
    file.extend(u32::try_from(frame.len()).ok()?.to_le_bytes());
    file.extend(22_u32.to_le_bytes());
    file.extend(frame);
    let mut image = image::load_from_memory_with_format(&file, image::ImageFormat::Ico)
        .ok()?
        .into_rgba8();
    // Icons older than Windows XP have 32 bits with an empty alpha: the
    // mask alone says what is transparent.
    if frame.get(14..16) == Some(&[32, 0]) && image.pixels().all(|p| p.0[3] == 0) {
        let mask_at = usize::try_from(header).ok()? + (width * height * 4) as usize;
        let row = (width.div_ceil(32) * 4) as usize;
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let line = (height - 1 - y) as usize * row;
            let byte = frame.get(mask_at + line + (x / 8) as usize).copied();
            let hidden = byte.unwrap_or(0) >> (7 - x % 8) & 1 == 1;
            pixel.0[3] = if hidden { 0 } else { 255 };
        }
    }
    Some(image)
}

pub fn decode_picture(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| e.to_string())?;
    Ok(image.into_rgba8())
}

pub fn looks_like_svg(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(4096)];
    let text = String::from_utf8_lossy(start);
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
        && text.contains("<svg")
}

pub fn read_svg(bytes: &[u8]) -> Result<usvg::Tree, String> {
    // A drawing must not open other files.
    let mut resolvers = usvg::Resolvers::default();
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).map_err(|e| e.to_string())
}

#[allow(
    clippy::cast_precision_loss,
    reason = "icon sizes are far below the limit of f32"
)]
pub fn draw_svg(tree: &usvg::Tree, size: u32) -> RgbaImage {
    let size = size.min(1024);
    let Some(mut canvas) = tiny_skia::Pixmap::new(size, size) else {
        return RgbaImage::new(1, 1);
    };
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = size as f32 / width.max(height);
    let x = (size as f32 - width * scale) / 2.0;
    let y = (size as f32 - height * scale) / 2.0;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(x, y);
    resvg::render(tree, transform, &mut canvas.as_mut());
    RgbaImage::from_fn(size, size, |x, y| {
        canvas.pixel(x, y).map_or(Rgba([0; 4]), |pixel| {
            let color = pixel.demultiply();
            Rgba([color.red(), color.green(), color.blue(), color.alpha()])
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_frame_that_is_large_enough() {
        let frames: Vec<RgbaImage> = [256, 16, 48, 32].map(|s| RgbaImage::new(s, s)).into();
        for (size, expected) in [
            (16, 16),
            (20, 32),
            (32, 32),
            (48, 48),
            (64, 256),
            (512, 256),
        ] {
            assert_eq!(best_frame(&frames, size).width(), expected, "{size}");
        }
        let mut colored = RgbaImage::new(32, 32);
        for (x, y, pixel) in colored.enumerate_pixels_mut() {
            let shade = |at: u32| u8::try_from(at).expect("below 32");
            *pixel = Rgba([shade(x), shade(y), 0, 255]);
        }
        let frames = [RgbaImage::new(32, 32), colored.clone()];
        assert_eq!(*best_frame(&frames, 32), colored);
    }

    #[test]
    fn differs_from_3x_small_icons_are_not_enlarged() {
        // 3.x stretched a 16 pixel frame to the size of its cache.
        assert_eq!(fit(&RgbaImage::new(16, 16), 64).dimensions(), (16, 16));
    }

    #[test]
    fn a_transparent_border_does_not_darken_the_shape() {
        // White shape, transparent pixels that are black underneath.
        let image = RgbaImage::from_fn(64, 64, |x, _| {
            if x < 33 {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let small = fit(&image, 16);
        for pixel in small.pixels().filter(|p| p.0[3] > 0) {
            assert!(pixel.0[0] >= 254, "{pixel:?}");
        }
    }

    #[test]
    fn a_wide_picture_is_centered() {
        let image = RgbaImage::from_pixel(100, 50, Rgba([9, 9, 9, 255]));
        let icon = fit(&image, 32);
        assert_eq!(icon.dimensions(), (32, 32));
        assert_eq!(icon.get_pixel(16, 2).0[3], 0);
        assert_eq!(icon.get_pixel(16, 16).0, [9, 9, 9, 255]);
        assert_eq!(icon.get_pixel(16, 29).0[3], 0);
    }

    /// A BMP frame as icon files store it: header, rows from the bottom,
    /// mask.
    fn bmp_frame(bits: u16, color: [u8; 4]) -> Vec<u8> {
        let (width, height) = (16_u32, 16_u32);
        let mut frame = Vec::new();
        for value in [40, width, height * 2] {
            frame.extend(value.to_le_bytes());
        }
        frame.extend(1_u16.to_le_bytes());
        frame.extend(bits.to_le_bytes());
        frame.extend([0; 24]);
        for _ in 0..width * height {
            frame.extend(&color[..usize::from(bits / 8)]);
        }
        for row in 0..height {
            // Bottom row first; the top half of the picture is hidden.
            let mask = if row < height / 2 { 0 } else { 0xff };
            frame.extend([mask, mask, 0, 0]);
        }
        frame
    }

    #[test]
    fn old_bmp_frames_use_the_mask() {
        for bits in [24, 32] {
            // Blue, green, red, alpha 0.
            let image = decode_frame(&bmp_frame(bits, [30, 20, 10, 0])).expect("frame");
            assert_eq!(image.dimensions(), (16, 16));
            assert_eq!(image.get_pixel(3, 15).0, [10, 20, 30, 255], "{bits} bits");
            assert_eq!(image.get_pixel(3, 0).0[3], 0, "{bits} bits");
        }
        assert!(decode_frame(b"").is_none());
        assert!(decode_frame(&[40, 0, 0, 0, 16]).is_none());
    }

    #[test]
    fn an_svg_is_drawn_and_never_opens_other_files() {
        let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <image href="C:/Windows/x.png" width="5" height="5"/><rect width="20" height="10" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        assert!(looks_like_svg(svg));
        let icon = draw_svg(&read_svg(svg).expect("svg"), 32);
        assert_eq!(icon.get_pixel(16, 1).0[3], 0);
        let middle = icon.get_pixel(16, 16).0;
        assert_eq!(&middle[..3], [255, 0, 0]);
        assert!((127..=128).contains(&middle[3]));
        assert!(read_svg(b"<svg").is_err());
    }
}
