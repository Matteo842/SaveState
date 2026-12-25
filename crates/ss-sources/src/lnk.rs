//! Windows shortcuts (`.lnk`), read without the Windows shell.
//!
//! 3.x asked the shell (`winshell`, `IShellLink`) for the target, the
//! working folder, the arguments and the icon. Measured on Windows 10:
//!
//! - the target (`GetPath`) comes only from the item list (the
//!   `LinkTargetIDList`). A shortcut with only the older `LinkInfo` part, or
//!   only an environment-variable target, gives an empty target;
//! - the working folder, the arguments and the icon come back exactly as
//!   stored, `%VARIABLES%` not expanded;
//! - an empty file reads as a shortcut with nothing in it; a file that is not
//!   a shortcut is an error.
//!
//! [`ShellLink::target_3x`] gives the 3.x target. [`ShellLink::target`] is
//! the 4.0 target, which also falls back to `LinkInfo` and to the variable
//! target (test `differs_from_3x_link_info_only_shortcut_is_resolved`).
//!
//! The format is Microsoft's "[MS-SHLLINK]" specification.

use std::path::Path;

use crate::py::Environ;
use crate::url_file::cp1252;

/// The class id every shortcut file starts with
/// (`00021401-0000-0000-C000-000000000046`).
const SHELL_LINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

/// "This PC" (`20D04FE0-3AEA-1069-A2D8-08002B30309D`), the root of drive paths.
const MY_COMPUTER_CLSID: [u8; 16] = [
    0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D,
];

const HEADER_SIZE: usize = 0x4C;

const HAS_LINK_TARGET_ID_LIST: u32 = 0x1;
const HAS_LINK_INFO: u32 = 0x2;
const HAS_NAME: u32 = 0x4;
const HAS_RELATIVE_PATH: u32 = 0x8;
const HAS_WORKING_DIR: u32 = 0x10;
const HAS_ARGUMENTS: u32 = 0x20;
const HAS_ICON_LOCATION: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;

const ENVIRONMENT_BLOCK: u32 = 0xA000_0001;
const FILE_ENTRY_EXTENSION: u32 = 0xBEEF_0004;

/// Why a shortcut could not be read. 3.x showed "Unable to read the .lnk
/// file" for all of these.
#[derive(Debug, thiserror::Error)]
pub enum LnkError {
    #[error("cannot read the shortcut file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the file is not a Windows shortcut")]
    NotAShortcut,
    #[error("the shortcut file is cut short or damaged")]
    Truncated,
}

/// What a shortcut contains.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellLink {
    /// Target built from the item list; empty when there is none or when it
    /// does not name a file or folder on a drive.
    pub id_list_path: String,
    /// Target written in the `LinkInfo` part (local or network path).
    pub link_info_path: String,
    /// Target with `%VARIABLES%`, from the environment-variable block.
    pub env_target: String,
    pub description: String,
    pub relative_path: String,
    pub working_dir: String,
    pub arguments: String,
    pub icon_location: String,
    pub icon_index: i32,
}

impl ShellLink {
    /// Reads a shortcut file.
    ///
    /// # Errors
    /// The file cannot be read, is not a shortcut, or is damaged.
    pub fn read(path: &Path) -> Result<Self, LnkError> {
        Self::parse(&std::fs::read(path)?)
    }

    /// Reads a shortcut from its bytes. No bytes at all is an empty shortcut,
    /// as for the Windows shell.
    ///
    /// # Errors
    /// The bytes are not a shortcut, or are damaged.
    pub fn parse(bytes: &[u8]) -> Result<Self, LnkError> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let mut reader = Reader { bytes, pos: 0 };
        if reader.u32()? as usize != HEADER_SIZE || reader.take(16)? != SHELL_LINK_CLSID {
            return Err(LnkError::NotAShortcut);
        }
        let flags = reader.u32()?;
        // File attributes, three times, file size.
        reader.take(4 + 24 + 4)?;
        let icon_index = i32::from_le_bytes(reader.array()?);
        reader.pos = HEADER_SIZE;
        let mut link = Self {
            icon_index,
            ..Self::default()
        };

        if flags & HAS_LINK_TARGET_ID_LIST != 0 {
            let size = usize::from(reader.u16()?);
            let list = reader.take(size)?;
            link.id_list_path = id_list_to_path(list).unwrap_or_default();
        }
        if flags & HAS_LINK_INFO != 0 {
            let start = reader.pos;
            let size = reader.u32()? as usize;
            reader.pos = start;
            let info = reader.take(size)?;
            link.link_info_path = link_info_path(info).unwrap_or_default();
        }
        let unicode = flags & IS_UNICODE != 0;
        for (flag, field) in [
            (HAS_NAME, &mut link.description),
            (HAS_RELATIVE_PATH, &mut link.relative_path),
            (HAS_WORKING_DIR, &mut link.working_dir),
            (HAS_ARGUMENTS, &mut link.arguments),
            (HAS_ICON_LOCATION, &mut link.icon_location),
        ] {
            if flags & flag != 0 {
                *field = reader.string_data(unicode)?;
            }
        }
        link.env_target = reader.environment_target();
        Ok(link)
    }

    /// The target as 3.x read it (`winshell.shortcut(p).path`): only from the
    /// item list, else empty.
    pub fn target_3x(&self) -> &str {
        &self.id_list_path
    }

    /// The 4.0 target: the item list, else the `LinkInfo` path, else the
    /// environment-variable target with its variables expanded. Empty when the
    /// shortcut names no file at all.
    pub fn target(&self, environ: &Environ) -> String {
        if !self.id_list_path.is_empty() {
            self.id_list_path.clone()
        } else if !self.link_info_path.is_empty() {
            self.link_info_path.clone()
        } else {
            expand_windows_vars(&self.env_target, environ)
        }
    }
}

/// `ExpandEnvironmentStrings`: `%NAME%` becomes the value of `NAME` when it
/// is set; anything else stays as written.
pub fn expand_windows_vars(text: &str, environ: &Environ) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                if let Some(value) = environ.get(name) {
                    out.push_str(value);
                    rest = &after[end + 1..];
                } else {
                    // Unknown name: keep the first '%' and go on from the
                    // second, which may open a known name.
                    out.push('%');
                    out.push_str(name);
                    rest = &after[end..];
                }
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], LnkError> {
        let end = self.pos.checked_add(len).ok_or(LnkError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(LnkError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], LnkError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u16(&mut self) -> Result<u16, LnkError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, LnkError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// One `StringData` field: a character count, then the characters.
    fn string_data(&mut self, unicode: bool) -> Result<String, LnkError> {
        let count = usize::from(self.u16()?);
        if unicode {
            let raw = self.take(count * 2)?;
            Ok(utf16_lossy(raw))
        } else {
            Ok(self.take(count)?.iter().map(|b| cp1252(*b)).collect())
        }
    }

    /// The target of the environment-variable block, if the shortcut has one.
    /// A damaged block list is ignored: the shell reads the parts before it.
    fn environment_target(&mut self) -> String {
        while let Ok(size) = self.u32() {
            let size = size as usize;
            if size < 8 {
                break;
            }
            let Ok(signature) = self.u32() else { break };
            let Ok(body) = self.take(size - 8) else { break };
            if signature == ENVIRONMENT_BLOCK && body.len() >= 260 + 520 {
                let unicode = utf16_until_nul(&body[260..780]);
                if !unicode.is_empty() {
                    return unicode;
                }
                return ansi_until_nul(&body[..260]);
            }
        }
        String::new()
    }
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn utf16_lossy(raw: &[u8]) -> String {
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

fn utf16_until_nul(raw: &[u8]) -> String {
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn ansi_until_nul(raw: &[u8]) -> String {
    raw.iter()
        .take_while(|b| **b != 0)
        .map(|b| cp1252(*b))
        .collect()
}

/// Turns an item list into a drive path, like `SHGetPathFromIDList`, for the
/// lists shortcuts to files use: "This PC", a drive, then folders and the
/// file. Anything else (network places, Control Panel, libraries) gives
/// `None`.
fn id_list_to_path(list: &[u8]) -> Option<String> {
    let mut items = Vec::new();
    let mut pos = 0;
    loop {
        let size = usize::from(le_u16(list, pos)?);
        if size == 0 {
            break;
        }
        if size < 3 {
            return None;
        }
        items.push(list.get(pos + 2..pos + size)?);
        pos += size;
    }
    let (root, rest) = items.split_first()?;
    if root.first() != Some(&0x1F) || root.get(2..18)? != MY_COMPUTER_CLSID {
        return None;
    }
    // A drive ("C:\\"). Other items under "This PC" (a known folder such as
    // Desktop or Documents, stored as its GUID) have no path here: the
    // caller falls back to the `LinkInfo` path.
    let (drive, entries) = rest.split_first()?;
    if drive[0] & 0x70 != 0x20 {
        return None;
    }
    let mut path = ansi_until_nul(drive.get(1..)?);
    if !matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()) {
        return None;
    }
    for entry in entries {
        if entry[0] & 0x70 != 0x30 {
            return None;
        }
        let name = file_entry_name(entry)?;
        if !path.ends_with('\\') {
            path.push('\\');
        }
        path.push_str(&name);
    }
    Some(path)
}

/// The name of a file or folder item: the long name of its extension block
/// when present, else the name stored in the item itself (UTF-16 when the
/// item type says so, else the system code page).
fn file_entry_name(item: &[u8]) -> Option<String> {
    // item: type, unknown, file size (4), date and time (4), attributes (2),
    // then the name. Offsets are from the type byte (the size is cut off).
    const NAME_AT: usize = 12;
    let primary = if item[0] & 0x04 != 0 {
        utf16_until_nul(item.get(NAME_AT..)?)
    } else {
        ansi_until_nul(item.get(NAME_AT..)?)
    };
    Some(extension_long_name(item).unwrap_or(primary))
}

/// The long name in the `0xBEEF0004` extension block. The item ends with
/// the offset of that block, counted from the start of the item (size
/// included).
fn extension_long_name(item: &[u8]) -> Option<String> {
    let offset = usize::from(le_u16(item, item.len().checked_sub(2)?)?).checked_sub(2)?;
    let block = item.get(offset..item.len() - 2)?;
    let version = le_u16(block, 2)?;
    if le_u32(block, 4)? != FILE_ENTRY_EXTENSION || version < 3 {
        return None;
    }
    let name_at = match version {
        3..=6 => 20,
        7 => 38,
        8 => 42,
        _ => 46,
    };
    let name = utf16_until_nul(block.get(name_at..)?);
    (!name.is_empty()).then_some(name)
}

/// The target in the `LinkInfo` part: local base path plus suffix, or network
/// share plus suffix. The Unicode copies win when present.
fn link_info_path(info: &[u8]) -> Option<String> {
    let header_size = le_u32(info, 4)? as usize;
    let flags = le_u32(info, 8)?;
    let ansi_at = |offset_at: usize| -> Option<String> {
        let offset = le_u32(info, offset_at)? as usize;
        (offset != 0).then(|| ansi_until_nul(info.get(offset..).unwrap_or_default()))
    };
    let unicode_at = |offset_at: usize| -> Option<String> {
        if header_size < 0x24 {
            return None;
        }
        let offset = le_u32(info, offset_at)? as usize;
        (offset != 0).then(|| utf16_until_nul(info.get(offset..).unwrap_or_default()))
    };
    let suffix = unicode_at(0x20)
        .or_else(|| ansi_at(0x18))
        .unwrap_or_default();
    let base = if flags & 0x1 != 0 {
        unicode_at(0x1C).or_else(|| ansi_at(0x10))?
    } else if flags & 0x2 != 0 {
        let network_at = le_u32(info, 0x14)? as usize;
        let network = info.get(network_at..)?;
        let name_offset = le_u32(network, 8)? as usize;
        ansi_until_nul(network.get(name_offset..)?)
    } else {
        return None;
    };
    if base.is_empty() {
        return None;
    }
    if suffix.is_empty() {
        Some(base)
    } else if base.ends_with('\\') {
        Some(base + &suffix)
    } else {
        Some(base + "\\" + &suffix)
    }
}

/// Builds shortcut files for tests and for the parity fixtures. Not part of
/// the reading API.
#[doc(hidden)]
pub mod build {
    use super::{
        ENVIRONMENT_BLOCK, FILE_ENTRY_EXTENSION, HAS_ARGUMENTS, HAS_ICON_LOCATION, HAS_LINK_INFO,
        HAS_LINK_TARGET_ID_LIST, HAS_WORKING_DIR, IS_UNICODE, MY_COMPUTER_CLSID, SHELL_LINK_CLSID,
    };

    /// What to put in a test shortcut.
    #[derive(Debug, Clone, Default)]
    pub struct LnkSpec {
        /// Absolute drive path (`C:\...`) written as an item list.
        pub id_list_target: Option<String>,
        /// The last item is a folder (a shortcut to a folder).
        pub target_is_dir: bool,
        /// Write the long names in `0xBEEF0004` blocks behind a short
        /// placeholder name, like Explorer does.
        pub long_names: bool,
        /// Absolute path written only in the `LinkInfo` part.
        pub link_info_target: Option<String>,
        /// Target with `%VARIABLES%`, in an environment-variable block.
        pub env_target: Option<String>,
        pub working_dir: Option<String>,
        pub arguments: Option<String>,
        pub icon_location: Option<String>,
        pub icon_index: i32,
        /// Strings stored in the system code page instead of UTF-16.
        pub ansi_strings: bool,
    }

    fn u16_le(value: usize) -> [u8; 2] {
        u16::try_from(value).unwrap_or(u16::MAX).to_le_bytes()
    }

    fn u32_le(value: usize) -> [u8; 4] {
        u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes()
    }

    fn utf16z(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    /// Characters outside Latin-1 become '?' (tests only use ASCII here).
    fn ansi(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect()
    }

    fn item(body: &[u8]) -> Vec<u8> {
        let mut out = u16_le(body.len() + 2).to_vec();
        out.extend_from_slice(body);
        out
    }

    fn file_item(name: &str, is_dir: bool, long_names: bool) -> Vec<u8> {
        let kind: u8 = if is_dir { 0x31 } else { 0x32 };
        let attributes: u16 = if is_dir { 0x10 } else { 0x20 };
        let mut body = Vec::new();
        if long_names {
            body.push(kind);
            body.push(0);
            body.extend_from_slice(&[0; 8]);
            body.extend_from_slice(&attributes.to_le_bytes());
            body.extend_from_slice(b"SHORT~1\0");
            // Extension block, version 3.
            let start = body.len() + 2;
            let mut block = Vec::new();
            block.extend_from_slice(&3u16.to_le_bytes());
            block.extend_from_slice(&FILE_ENTRY_EXTENSION.to_le_bytes());
            block.extend_from_slice(&[0; 8]);
            block.extend_from_slice(&0x14u16.to_le_bytes());
            block.extend_from_slice(&0u16.to_le_bytes());
            block.extend_from_slice(&utf16z(name));
            block.extend_from_slice(&u16_le(start));
            body.extend_from_slice(&u16_le(block.len() + 2));
            body.extend_from_slice(&block);
        } else {
            body.push(kind | 0x04);
            body.push(0);
            body.extend_from_slice(&[0; 8]);
            body.extend_from_slice(&attributes.to_le_bytes());
            body.extend_from_slice(&utf16z(name));
        }
        item(&body)
    }

    fn id_list(path: &str, last_is_dir: bool, long_names: bool) -> Vec<u8> {
        let (drive, rest) = path.split_at(path.find('\\').map_or(path.len(), |i| i + 1));
        let mut root = vec![0x1F, 0x50];
        root.extend_from_slice(&MY_COMPUTER_CLSID);
        let mut items = item(&root);
        let mut drive_body = vec![0x2F];
        drive_body.extend_from_slice(drive.as_bytes());
        drive_body.resize(23, 0);
        items.extend(item(&drive_body));
        let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
        for (index, name) in parts.iter().enumerate() {
            let is_dir = index + 1 < parts.len() || last_is_dir;
            items.extend(file_item(name, is_dir, long_names));
        }
        items.extend_from_slice(&[0, 0]);
        let mut out = u16_le(items.len()).to_vec();
        out.extend(items);
        out
    }

    fn link_info(path: &str) -> Vec<u8> {
        const HEADER: usize = 0x1C;
        let mut volume = Vec::new();
        volume.extend_from_slice(&u32_le(17));
        volume.extend_from_slice(&3u32.to_le_bytes());
        volume.extend_from_slice(&0x1234u32.to_le_bytes());
        volume.extend_from_slice(&16u32.to_le_bytes());
        volume.push(0);
        let mut base = ansi(path);
        base.push(0);
        let base_at = HEADER + volume.len();
        let suffix_at = base_at + base.len();
        let total = suffix_at + 1;
        let mut out = Vec::new();
        for value in [total, HEADER, 1, HEADER, base_at, 0, suffix_at] {
            out.extend_from_slice(&u32_le(value));
        }
        out.extend(volume);
        out.extend(base);
        out.push(0);
        out
    }

    fn string_data(text: &str, ansi_strings: bool) -> Vec<u8> {
        if ansi_strings {
            let bytes = ansi(text);
            let mut out = u16_le(bytes.len()).to_vec();
            out.extend(bytes);
            out
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            let mut out = u16_le(units.len()).to_vec();
            out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            out
        }
    }

    fn environment_block(target: &str) -> Vec<u8> {
        let mut ansi_part = ansi(target);
        ansi_part.resize(260, 0);
        let mut unicode_part = utf16z(target);
        unicode_part.resize(520, 0);
        let mut out = u32_le(0x314).to_vec();
        out.extend_from_slice(&ENVIRONMENT_BLOCK.to_le_bytes());
        out.extend(ansi_part);
        out.extend(unicode_part);
        out
    }

    /// The bytes of a shortcut file.
    pub fn lnk_bytes(spec: &LnkSpec) -> Vec<u8> {
        let mut flags = 0;
        let mut body = Vec::new();
        if let Some(target) = &spec.id_list_target {
            flags |= HAS_LINK_TARGET_ID_LIST;
            body.extend(id_list(target, spec.target_is_dir, spec.long_names));
        }
        if let Some(target) = &spec.link_info_target {
            flags |= HAS_LINK_INFO;
            body.extend(link_info(target));
        }
        if !spec.ansi_strings {
            flags |= IS_UNICODE;
        }
        for (flag, value) in [
            (HAS_WORKING_DIR, &spec.working_dir),
            (HAS_ARGUMENTS, &spec.arguments),
            (HAS_ICON_LOCATION, &spec.icon_location),
        ] {
            if let Some(value) = value {
                flags |= flag;
                body.extend(string_data(value, spec.ansi_strings));
            }
        }
        if let Some(target) = &spec.env_target {
            // HasExpString
            flags |= 0x200;
            body.extend(environment_block(target));
        }
        body.extend_from_slice(&[0; 4]);

        let mut out = Vec::with_capacity(0x4C + body.len());
        out.extend_from_slice(&0x4Cu32.to_le_bytes());
        out.extend_from_slice(&SHELL_LINK_CLSID);
        out.extend_from_slice(&flags.to_le_bytes());
        let attributes: u32 = if spec.target_is_dir { 0x10 } else { 0x20 };
        out.extend_from_slice(&attributes.to_le_bytes());
        out.extend_from_slice(&[0; 24]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&spec.icon_index.to_le_bytes());
        // Show command: normal window.
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend(body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::{LnkSpec, lnk_bytes};
    use super::*;

    fn parse(spec: &LnkSpec) -> ShellLink {
        ShellLink::parse(&lnk_bytes(spec)).expect("valid shortcut")
    }

    #[test]
    fn item_list_target_with_unicode_names() {
        let link = parse(&LnkSpec {
            id_list_target: Some(r"C:\Games\Hollow Knight™ ゲーム\hk.exe".into()),
            working_dir: Some(r"%GAMES%\Hollow".into()),
            arguments: Some("--windowed".into()),
            icon_location: Some(r"C:\Games\icon.ico".into()),
            icon_index: -3,
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), r"C:\Games\Hollow Knight™ ゲーム\hk.exe");
        assert_eq!(link.working_dir, r"%GAMES%\Hollow");
        assert_eq!(link.arguments, "--windowed");
        assert_eq!(link.icon_location, r"C:\Games\icon.ico");
        assert_eq!(link.icon_index, -3);
    }

    #[test]
    fn item_list_long_names_win_over_short_names() {
        let link = parse(&LnkSpec {
            id_list_target: Some(r"D:\My Games\Some Long Name.exe".into()),
            long_names: true,
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), r"D:\My Games\Some Long Name.exe");
    }

    #[test]
    fn drive_root_and_folder_targets() {
        let link = parse(&LnkSpec {
            id_list_target: Some(r"E:\".into()),
            target_is_dir: true,
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), r"E:\");
        let link = parse(&LnkSpec {
            id_list_target: Some(r"E:\Games".into()),
            target_is_dir: true,
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), r"E:\Games");
    }

    #[test]
    fn ansi_strings_are_read_as_windows_1252() {
        let link = parse(&LnkSpec {
            working_dir: Some("C:\\Caf\u{e9}".into()),
            ansi_strings: true,
            ..LnkSpec::default()
        });
        assert_eq!(link.working_dir, "C:\\Caf\u{e9}");
    }

    #[test]
    fn empty_file_is_an_empty_shortcut_and_garbage_is_an_error() {
        assert_eq!(ShellLink::parse(b"").ok(), Some(ShellLink::default()));
        assert!(matches!(
            ShellLink::parse(b"hello world"),
            Err(LnkError::NotAShortcut)
        ));
        let mut cut = lnk_bytes(&LnkSpec {
            id_list_target: Some(r"C:\a.exe".into()),
            ..LnkSpec::default()
        });
        cut.truncate(0x50);
        assert!(matches!(ShellLink::parse(&cut), Err(LnkError::Truncated)));
    }

    #[test]
    fn differs_from_3x_link_info_only_shortcut_is_resolved() {
        // 3.x (IShellLink::GetPath) gives an empty target for these; 4.0
        // uses the path written in the LinkInfo part.
        let link = parse(&LnkSpec {
            link_info_target: Some(r"C:\Games\g.exe".into()),
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), "");
        assert_eq!(link.target(&Environ::default()), r"C:\Games\g.exe");
    }

    #[test]
    fn known_folder_item_falls_back_to_link_info() {
        // Explorer writes a shortcut made on the Desktop as "This PC" >
        // Desktop (a GUID item, type 0x2E) > folders. That item is not a
        // drive: the path comes from the LinkInfo part instead.
        let desktop = r"C:\Users\me\Desktop\Phantom\g.exe";
        let mut bytes = lnk_bytes(&LnkSpec {
            id_list_target: Some(r"C:\Phantom\g.exe".into()),
            link_info_target: Some(desktop.into()),
            ..LnkSpec::default()
        });
        // Header, list size, "This PC" item (2 + 18 bytes), then the drive
        // item: size (2 bytes), type, 22 bytes of data.
        let drive = HEADER_SIZE + 2 + 20 + 2;
        let desktop_guid = [
            0x3A, 0xCC, 0xBF, 0xB4, 0x2C, 0xDB, 0x4C, 0x42, 0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87,
            0xC6, 0x41,
        ];
        bytes[drive] = 0x2E;
        bytes[drive + 1] = 0x80;
        bytes[drive + 2..drive + 18].copy_from_slice(&desktop_guid);
        let link = ShellLink::parse(&bytes).unwrap();
        assert_eq!(link.target(&Environ::default()), desktop);
    }

    #[test]
    fn differs_from_3x_variable_only_shortcut_is_resolved() {
        let link = parse(&LnkSpec {
            env_target: Some(r"%GAMES%\g.exe".into()),
            ..LnkSpec::default()
        });
        assert_eq!(link.target_3x(), "");
        let environ = Environ::from_pairs([("GAMES", r"D:\Games")]);
        assert_eq!(link.target(&environ), r"D:\Games\g.exe");
    }

    #[test]
    fn windows_variables_expand_like_the_shell() {
        let environ = Environ::from_pairs([("A", "x"), ("B", "y")]);
        assert_eq!(expand_windows_vars("%A%\\%B%", &environ), "x\\y");
        assert_eq!(expand_windows_vars("%NOPE%%A%", &environ), "%NOPE%x");
        assert_eq!(expand_windows_vars("50%", &environ), "50%");
        assert_eq!(expand_windows_vars("%%A%", &environ), "%x");
    }
}
