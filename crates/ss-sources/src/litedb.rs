//! The documents of a `LiteDB` 4 database file, read by its pages. Playnite
//! keeps its library in this format (`library/games.db`).
//!
//! The file is a row of 4 KiB pages. Each page starts with a 25-byte header:
//! page number (u32), page type (u8), previous and next page (u32 each),
//! item count (u16), free bytes (u16), 8 unused bytes. Page 0 is the file
//! header, with the text `** This is a LiteDB file **` and the format
//! version 7 right after the page header.
//!
//! A data page (type 4) holds `item count` blocks, one per document: block
//! number (u16), first extend page (u32, `u32::MAX` for none), size (u16)
//! and that many bytes of the document. A document too long for one page
//! has size 0 here and lives in a chain of extend pages (type 5), each
//! holding `item count` bytes of it, linked by their next page.
//!
//! Only the blocks a page lists are read: what a deleted document leaves in
//! the free part of a page is not a document.

/// Page size of a `LiteDB` 4 file.
const PAGE: usize = 4096;
/// Size of the header at the start of every page.
const PAGE_HEADER: usize = 25;
/// The text that marks the file header, right after the page header.
const MAGIC: &[u8] = b"** This is a LiteDB file **";
/// The format version that follows the text (`LiteDB` 3 and 4).
const VERSION: u8 = 7;
/// "No page" in a page link.
const NO_PAGE: u32 = u32::MAX;
const DATA_PAGE: u8 = 4;
const EXTEND_PAGE: u8 = 5;

struct PageHeader {
    kind: u8,
    next: u32,
    items: usize,
}

fn u16_at(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(pos..pos + 2)?.first_chunk()?))
}

fn u32_at(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(pos..pos + 4)?.first_chunk()?))
}

fn page(bytes: &[u8], number: u32) -> Option<&[u8]> {
    let start = usize::try_from(number).ok()?.checked_mul(PAGE)?;
    bytes.get(start..start.checked_add(PAGE)?)
}

fn header(page: &[u8]) -> Option<PageHeader> {
    Some(PageHeader {
        kind: *page.get(4)?,
        next: u32_at(page, 9)?,
        items: usize::from(u16_at(page, 13)?),
    })
}

/// Whether the bytes are a `LiteDB` 4 file.
pub fn is_litedb(bytes: &[u8]) -> bool {
    let version_at = PAGE_HEADER + MAGIC.len();
    bytes.len() >= PAGE
        && bytes.get(4) == Some(&1)
        && bytes.get(PAGE_HEADER..version_at) == Some(MAGIC)
        && bytes.get(version_at) == Some(&VERSION)
}

/// The bytes of every document in the file, in page order, or `None` when
/// the bytes are not a `LiteDB` 4 file. A damaged block ends the reading of
/// its page; a damaged extend chain drops only its document.
pub fn documents(bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    if !is_litedb(bytes) {
        return None;
    }
    let pages = u32::try_from(bytes.len() / PAGE).ok()?;
    let mut out = Vec::new();
    for number in 1..pages {
        let Some(data_page) = page(bytes, number) else {
            break;
        };
        let Some(head) = header(data_page).filter(|h| h.kind == DATA_PAGE) else {
            continue;
        };
        let mut pos = PAGE_HEADER;
        for _ in 0..head.items {
            let (Some(extend), Some(size)) =
                (u32_at(data_page, pos + 2), u16_at(data_page, pos + 6))
            else {
                break;
            };
            pos += 8;
            if extend == NO_PAGE {
                let Some(document) = data_page.get(pos..pos + usize::from(size)) else {
                    break;
                };
                out.push(document.to_vec());
                pos += usize::from(size);
            } else if let Some(document) = extend_chain(bytes, extend, pages) {
                out.push(document);
            }
        }
    }
    Some(out)
}

/// The bytes held by a chain of extend pages, or `None` when a link points
/// outside the file or at another kind of page, or the chain loops.
fn extend_chain(bytes: &[u8], first: u32, pages: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut number = first;
    // A chain cannot be longer than the file: anything more is a loop.
    for _ in 0..pages {
        if number == NO_PAGE {
            return Some(out);
        }
        let extend_page = page(bytes, number)?;
        let head = header(extend_page).filter(|h| h.kind == EXTEND_PAGE)?;
        out.extend_from_slice(extend_page.get(PAGE_HEADER..PAGE_HEADER + head.items)?);
        number = head.next;
    }
    None
}

/// Builds `LiteDB` 4 files for tests and parity fixtures.
#[doc(hidden)]
pub mod build {
    use super::{DATA_PAGE, EXTEND_PAGE, MAGIC, NO_PAGE, PAGE, PAGE_HEADER, VERSION};

    fn to_u16(value: usize) -> [u8; 2] {
        u16::try_from(value).expect("fits a page").to_le_bytes()
    }

    fn to_u32(value: usize) -> [u8; 4] {
        u32::try_from(value).expect("page number").to_le_bytes()
    }

    fn page_header(number: usize, kind: u8, next: Option<usize>, items: usize) -> Vec<u8> {
        let mut out = to_u32(number).to_vec();
        out.push(kind);
        out.extend_from_slice(&NO_PAGE.to_le_bytes());
        out.extend_from_slice(&next.map_or(NO_PAGE.to_le_bytes(), to_u32));
        out.extend_from_slice(&to_u16(items));
        out.extend_from_slice(&[0; 2 + 8]);
        out
    }

    /// A file with the documents: those that fit share data pages, a
    /// longer one goes to a chain of extend pages. `free_space` is written
    /// in the free part of the last data page, as a deleted document leaves
    /// it.
    pub fn file(documents: &[Vec<u8>], free_space: &[u8]) -> Vec<u8> {
        let fits = PAGE - PAGE_HEADER - 8;
        let mut pages: Vec<Vec<u8>> = vec![{
            let mut header = page_header(0, 1, None, 0);
            header.extend_from_slice(MAGIC);
            header.push(VERSION);
            header
        }];
        // Data pages first, then the extend pages they point to.
        let mut data: Vec<Vec<Vec<u8>>> = vec![Vec::new()];
        let mut chains = Vec::new();
        for doc in documents {
            let block_len = if doc.len() > fits { 8 } else { 8 + doc.len() };
            let used: usize = data.last().expect("page").iter().map(Vec::len).sum();
            if PAGE_HEADER + used + block_len > PAGE {
                data.push(Vec::new());
            }
            let index = data.last().expect("page").len();
            let mut block = to_u16(index).to_vec();
            if doc.len() > fits {
                chains.push((data.len() - 1, index, doc.clone()));
                block.extend_from_slice(&[0; 4 + 2]);
            } else {
                block.extend_from_slice(&NO_PAGE.to_le_bytes());
                block.extend_from_slice(&to_u16(doc.len()));
                block.extend_from_slice(doc);
            }
            data.last_mut().expect("page").push(block);
        }
        let first_extend = 1 + data.len();
        let mut extend_pages = Vec::new();
        for (data_index, block_index, doc) in chains {
            let first = first_extend + extend_pages.len();
            let parts: Vec<&[u8]> = doc.chunks(PAGE - PAGE_HEADER).collect();
            for (i, part) in parts.iter().enumerate() {
                let number = first_extend + extend_pages.len();
                let next = (i + 1 < parts.len()).then_some(number + 1);
                let mut page = page_header(number, EXTEND_PAGE, next, part.len());
                page.extend_from_slice(part);
                extend_pages.push(page);
            }
            data[data_index][block_index][2..6].copy_from_slice(&to_u32(first));
        }
        let last = data.len() - 1;
        for (i, blocks) in data.into_iter().enumerate() {
            let mut page = page_header(1 + i, DATA_PAGE, None, blocks.len());
            page.extend(blocks.into_iter().flatten());
            if i == last {
                page.extend_from_slice(free_space);
            }
            pages.push(page);
        }
        pages.extend(extend_pages);
        pages
            .into_iter()
            .flat_map(|mut page| {
                assert!(page.len() <= PAGE, "page overflow");
                page.resize(PAGE, 0);
                page
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(fill: u8, len: usize) -> Vec<u8> {
        let mut out = vec![fill; len];
        out[..4].copy_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
        out
    }

    #[test]
    fn reads_blocks_and_extend_chains() {
        let docs = vec![doc(1, 100), doc(2, 9000), doc(3, 3000), doc(4, 2000)];
        let file = build::file(&docs, b"left over");
        assert_eq!(documents(&file), Some(docs));
    }

    #[test]
    fn other_files_are_not_litedb() {
        assert_eq!(documents(b""), None);
        assert_eq!(documents(&[0; PAGE * 2]), None);
        let mut file = build::file(&[doc(1, 100)], b"");
        file[PAGE_HEADER + MAGIC.len()] = 8;
        assert_eq!(documents(&file), None);
    }

    #[test]
    fn a_broken_chain_drops_only_its_document() {
        let docs = vec![doc(1, 100), doc(2, 9000), doc(3, 200)];
        let mut file = build::file(&docs, b"");
        // The long document's chain: pages 2, 3, 4. Make page 3 point back
        // at page 2 (a loop).
        file[3 * PAGE + 9..3 * PAGE + 13].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(
            documents(&file),
            Some(vec![docs[0].clone(), docs[2].clone()])
        );
        // And a link outside the file.
        file[3 * PAGE + 9..3 * PAGE + 13].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(
            documents(&file),
            Some(vec![docs[0].clone(), docs[2].clone()])
        );
    }

    #[test]
    fn a_block_past_the_page_ends_the_page() {
        let docs = vec![doc(1, 100), doc(2, 200)];
        let mut file = build::file(&docs, b"");
        // The second block's size (at 25 + 8 + 100 + 6) now runs past the page.
        let at = PAGE + PAGE_HEADER + 8 + 100 + 6;
        file[at..at + 2].copy_from_slice(&5000u16.to_le_bytes());
        assert_eq!(documents(&file), Some(vec![docs[0].clone()]));
    }
}
