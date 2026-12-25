//! The icons inside a Windows program or library (`.exe`, `.dll`): the
//! `RT_GROUP_ICON` and `RT_ICON` resources of the PE file, as Microsoft's
//! "PE Format" describes them. Only the parts needed are read, so a game
//! of several gigabytes costs the same as a small one, and it works on
//! Linux too (Proton games).

use std::io::{self, Read, Seek, SeekFrom};

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
/// Limits that no real program reaches: a broken file must not make the
/// reader loop or fill the memory.
const MAX_SECTIONS: usize = 200;
const MAX_ENTRIES: usize = 8192;
const MAX_FRAME_BYTES: u32 = 16 * 1024 * 1024;

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn u16_at(bytes: &[u8], at: usize) -> io::Result<u16> {
    bytes
        .get(at..at + 2)
        .and_then(|b| b.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| invalid("the program file is cut"))
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    bytes
        .get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| invalid("the program file is cut"))
}

struct Section {
    address: u32,
    size: u32,
    file_offset: u32,
}

struct Image<'a, R> {
    file: &'a mut R,
    sections: Vec<Section>,
    /// Address of the resource directory; 0 = none.
    resources: u32,
}

/// One line of a resource directory.
struct Entry {
    /// `None` for an entry with a name.
    id: Option<u32>,
    /// Offset from the start of the resources.
    offset: u32,
    is_dir: bool,
}

impl<R: Read + Seek> Image<'_, R> {
    fn read(&mut self, address: u32, length: u32) -> io::Result<Vec<u8>> {
        let section = self
            .sections
            .iter()
            .find(|s| address >= s.address && address - s.address < s.size)
            .ok_or_else(|| invalid("an address outside the program file"))?;
        let at = u64::from(section.file_offset) + u64::from(address - section.address);
        read_at(self.file, at, length)
    }

    fn directory(&mut self, offset: u32) -> io::Result<Vec<Entry>> {
        let at = self
            .resources
            .checked_add(offset)
            .ok_or_else(|| invalid("a bad resource offset"))?;
        let head = self.read(at, 16)?;
        let count = usize::from(u16_at(&head, 12)?) + usize::from(u16_at(&head, 14)?);
        if count > MAX_ENTRIES {
            return Err(invalid("too many resources"));
        }
        let table = self.read(at + 16, u32::try_from(count * 8).unwrap_or(0))?;
        table
            .as_chunks::<8>()
            .0
            .iter()
            .map(|entry| {
                let name = u32_at(entry, 0)?;
                let target = u32_at(entry, 4)?;
                Ok(Entry {
                    id: (name >> 31 == 0).then_some(name),
                    offset: target & 0x7fff_ffff,
                    is_dir: target >> 31 == 1,
                })
            })
            .collect()
    }

    /// The resources of one type, in file order (names first, then
    /// numbers going up: the order Windows counts icons in).
    fn of_type(&mut self, kind: u32) -> io::Result<Vec<Entry>> {
        let root = self.directory(0)?;
        match root.iter().find(|e| e.id == Some(kind) && e.is_dir) {
            Some(entry) => self.directory(entry.offset),
            None => Ok(Vec::new()),
        }
    }

    /// The bytes of a resource, in its first language.
    fn data(&mut self, entry: &Entry) -> io::Result<Vec<u8>> {
        let mut offset = entry.offset;
        if entry.is_dir {
            let languages = self.directory(offset)?;
            let first = languages
                .first()
                .filter(|e| !e.is_dir)
                .ok_or_else(|| invalid("an empty resource"))?;
            offset = first.offset;
        }
        let at = self
            .resources
            .checked_add(offset)
            .ok_or_else(|| invalid("a bad resource offset"))?;
        let head = self.read(at, 8)?;
        let (address, size) = (u32_at(&head, 0)?, u32_at(&head, 4)?);
        if size > MAX_FRAME_BYTES {
            return Err(invalid("a resource is too large"));
        }
        self.read(address, size)
    }
}

/// Reads exactly `length` bytes at `at`.
fn read_at<R: Read + Seek>(file: &mut R, at: u64, length: u32) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(u64::from(length)).read_to_end(&mut bytes)?;
    if bytes.len() == length as usize {
        Ok(bytes)
    } else {
        Err(invalid("the program file is cut"))
    }
}

fn open<R: Read + Seek>(file: &mut R) -> io::Result<Image<'_, R>> {
    let dos = read_at(file, 0, 64)?;
    let pe = u64::from(u32_at(&dos, 0x3c)?);
    let head = read_at(file, pe, 24)?;
    if !head.starts_with(b"PE\0\0") {
        return Err(invalid("not a Windows program"));
    }
    let section_count = usize::from(u16_at(&head, 6)?).min(MAX_SECTIONS);
    let optional_size = u16_at(&head, 20)?;
    let optional = read_at(file, pe + 24, u32::from(optional_size))?;
    // The data directories: after 96 bytes in a 32-bit program, 112 in a
    // 64-bit one. The third is the resources.
    let directories = match u16_at(&optional, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return Err(invalid("an unknown kind of program")),
    };
    let resources = if u32_at(&optional, directories - 4)? > 2 {
        u32_at(&optional, directories + 16)?
    } else {
        0
    };
    let table = read_at(
        file,
        pe + 24 + u64::from(optional_size),
        u32::try_from(section_count * 40).unwrap_or(0),
    )?;
    let sections = table
        .as_chunks::<40>()
        .0
        .iter()
        .map(|s| {
            Ok(Section {
                address: u32_at(s, 12)?,
                size: u32_at(s, 16)?,
                file_offset: u32_at(s, 20)?,
            })
        })
        .collect::<io::Result<_>>()?;
    Ok(Image {
        file,
        sections,
        resources,
    })
}

/// The sizes of one icon of the program, each a PNG or a BMP without its
/// file header. `index` as in a shortcut: 0 = the first icon, -7 = the
/// icon with the number 7. An index that does not exist gives the first.
/// Empty = the program has no icon.
pub fn icon_frames<R: Read + Seek>(file: &mut R, index: i32) -> io::Result<Vec<Vec<u8>>> {
    let mut image = open(file)?;
    if image.resources == 0 {
        return Ok(Vec::new());
    }
    let groups = image.of_type(RT_GROUP_ICON)?;
    let wanted = if index < 0 {
        groups.iter().find(|g| g.id == Some(index.unsigned_abs()))
    } else {
        usize::try_from(index).ok().and_then(|i| groups.get(i))
    };
    let Some(group) = wanted.or_else(|| groups.first()) else {
        return Ok(Vec::new());
    };
    let group = image.data(group)?;
    let icons = image.of_type(RT_ICON)?;
    let count = usize::from(u16_at(&group, 4)?);
    // One broken size does not spoil the others.
    Ok(group
        .get(6..)
        .unwrap_or_default()
        .as_chunks::<14>()
        .0
        .iter()
        .take(count)
        .filter_map(|entry| {
            let id = u32::from(u16_at(entry, 12).ok()?);
            let icon = icons.iter().find(|icon| icon.id == Some(id))?;
            image.data(icon).ok()
        })
        .collect())
}

/// A 64-bit program with only a header and icon resources: for each
/// (resource number, `.ico` file).
///
/// # Panics
/// More than 4 GB of icons.
pub fn build(icons: &[(u32, &[u8])]) -> Vec<u8> {
    use crate::game_icon::raster::ico_frames;

    const ADDRESS: u32 = 0x1000;
    const OFFSET: u32 = 0x200;
    let word = |n: usize| u16::try_from(n).expect("u16").to_le_bytes();
    let long = |n: usize| u32::try_from(n).expect("u32").to_le_bytes();

    // (type, number, bytes)
    let mut resources: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut next = 1;
    for (number, ico) in icons {
        let frames = ico_frames(ico);
        let mut group = vec![0, 0, 1, 0];
        group.extend(word(frames.len()));
        for frame in frames {
            // Size, colors: not used by the reader.
            group.extend([0; 8]);
            group.extend(long(frame.len()));
            group.extend(word(next as usize));
            resources.push((RT_ICON, next, frame.to_vec()));
            next += 1;
        }
        resources.push((RT_GROUP_ICON, *number, group));
    }
    resources.sort_by_key(|(kind, number, _)| (*kind, *number));

    let kinds: Vec<u32> = [RT_ICON, RT_GROUP_ICON]
        .into_iter()
        .filter(|kind| resources.iter().any(|r| r.0 == *kind))
        .collect();
    let dir_size = |n: usize| 16 + n * 8;
    let dir_head = |n: usize| {
        let mut head = vec![0; 14];
        head.extend(word(n));
        head
    };
    // Root, one directory per type, one language directory per resource,
    // the data entries, the data.
    let per_kind = |kind: u32| resources.iter().filter(|r| r.0 == kind).count();
    let kinds_at = dir_size(kinds.len());
    let languages_at = kinds_at + kinds.iter().map(|k| dir_size(per_kind(*k))).sum::<usize>();
    let entries_at = languages_at + resources.len() * dir_size(1);
    let data_at = entries_at + resources.len() * 16;

    let mut out = dir_head(kinds.len());
    let mut at = kinds_at;
    for kind in &kinds {
        out.extend(kind.to_le_bytes());
        out.extend(long(at | 0x8000_0000));
        at += dir_size(per_kind(*kind));
    }
    for kind in &kinds {
        out.extend(dir_head(per_kind(*kind)));
        for (i, resource) in resources.iter().enumerate().filter(|(_, r)| r.0 == *kind) {
            out.extend(resource.1.to_le_bytes());
            out.extend(long((languages_at + i * dir_size(1)) | 0x8000_0000));
        }
    }
    for i in 0..resources.len() {
        out.extend(dir_head(1));
        out.extend(long(1033));
        out.extend(long(entries_at + i * 16));
    }
    let mut at = data_at;
    for (_, _, bytes) in &resources {
        out.extend(long(ADDRESS as usize + at));
        out.extend(long(bytes.len()));
        out.extend([0; 8]);
        at += bytes.len();
    }
    for (_, _, bytes) in &resources {
        out.extend(bytes);
    }

    let mut file = vec![0; 64];
    file[..2].copy_from_slice(b"MZ");
    file[0x3c] = 64;
    file.extend(b"PE\0\0");
    file.extend(0x8664_u16.to_le_bytes());
    file.extend(word(1));
    file.extend([0; 12]);
    file.extend(word(112 + 16 * 8));
    file.extend([0; 2]);
    let mut optional = vec![0; 112 + 16 * 8];
    optional[..2].copy_from_slice(&0x20b_u16.to_le_bytes());
    optional[108] = 16;
    if !resources.is_empty() {
        optional[128..132].copy_from_slice(&ADDRESS.to_le_bytes());
        optional[132..136].copy_from_slice(&long(out.len()));
    }
    file.extend(optional);
    file.extend(b".rsrc\0\0\0");
    file.extend(long(out.len()));
    file.extend(ADDRESS.to_le_bytes());
    file.extend(long(out.len()));
    file.extend(OFFSET.to_le_bytes());
    file.extend([0; 16]);
    file.resize(OFFSET as usize, 0);
    file.extend(out);
    file
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn a_cut_or_strange_file_is_an_error_and_never_a_panic() {
        let ico = crate::game_icon::raster::ico(&[image::RgbaImage::new(16, 16)]);
        let whole = build(&[(1, &ico)]);
        assert_eq!(
            icon_frames(&mut Cursor::new(&whole), 0)
                .expect("whole")
                .len(),
            1
        );
        for length in 0..whole.len() {
            let _ = icon_frames(&mut Cursor::new(&whole[..length]), 0);
        }
        for at in 0..0x260.min(whole.len()) {
            let mut broken = whole.clone();
            broken[at] = 0xff;
            let _ = icon_frames(&mut Cursor::new(&broken), 0);
        }
    }

    /// Notepad is on every Windows; read only.
    #[cfg(windows)]
    #[test]
    fn a_real_program_has_icons_of_many_sizes() {
        let notepad = std::path::Path::new(r"C:\Windows\regedit.exe");
        let mut file = std::fs::File::open(notepad).expect("open");
        let frames = icon_frames(&mut file, 0).expect("icons");
        let sizes: Vec<u32> = frames
            .iter()
            .filter_map(|f| crate::game_icon::raster::decode_frame(f))
            .map(|f| f.width())
            .collect();
        assert!(sizes.contains(&16) && sizes.contains(&32), "{sizes:?}");
        assert_eq!(sizes.len(), frames.len(), "every size can be read");
    }
}
