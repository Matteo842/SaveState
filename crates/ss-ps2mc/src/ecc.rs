//! Error correcting codes of the spare area of a page.
//!
//! A page is cut into 128-byte chunks; each chunk has a 3-byte Hamming code:
//! column parities (which bit positions have an odd number of ones) and two
//! line parities (which byte indexes hold a byte with an odd number of
//! ones). The bits are stored inverted. After the codes of all chunks, the
//! rest of the spare area is zero.
//!
//! SaveState never corrects a page when reading (3.x reads cards without
//! checking the codes either); it writes the codes of every page it writes,
//! so the card stays valid for PCSX2 and for a real console.

pub(crate) const CHUNK: usize = 128;

/// Bit positions summed by each column parity bit (bit 3 is unused).
const COLUMN_MASKS: [u8; 7] = [0x55, 0x33, 0x0F, 0x00, 0xAA, 0xCC, 0xF0];

fn column_bits(byte: u8) -> u8 {
    COLUMN_MASKS
        .iter()
        .enumerate()
        .fold(0, |bits, (bit, mask)| {
            bits | (u8::from((byte & mask).count_ones() % 2 == 1) << bit)
        })
}

/// The 3-byte code of one chunk of at most 128 bytes.
pub(crate) fn chunk_code(chunk: &[u8]) -> [u8; 3] {
    let mut columns = 0u8;
    let mut lines_inverted = 0u8;
    let mut lines = 0u8;
    for (index, &byte) in chunk.iter().enumerate() {
        columns ^= column_bits(byte);
        if byte.count_ones() % 2 == 1 {
            let index = u8::try_from(index).unwrap_or(0) & 0x7F;
            lines_inverted ^= !index & 0x7F;
            lines ^= index;
        }
    }
    [columns ^ 0x77, lines_inverted ^ 0x7F, lines ^ 0x7F]
}

/// Size of the spare area for a page size: 4 bytes per chunk.
pub(crate) fn spare_size(page_size: usize) -> usize {
    page_size.div_ceil(CHUNK) * 4
}

/// Fills `spare` with the codes of `page`, then zeros.
pub(crate) fn write_spare(page: &[u8], spare: &mut [u8]) {
    spare.fill(0);
    for (index, chunk) in page.chunks(CHUNK).enumerate() {
        let at = index * 3;
        if let Some(target) = spare.get_mut(at..at + 3) {
            target.copy_from_slice(&chunk_code(chunk));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_of_zeros_has_all_parities_set() {
        assert_eq!(chunk_code(&[0; 128]), [0x77, 0x7F, 0x7F]);
    }

    #[test]
    fn one_set_bit_changes_one_column_and_both_lines() {
        let mut chunk = [0u8; 128];
        chunk[5] = 0x01;
        // Bit 0 is in masks 0x55, 0x33 and 0x0F; byte 5 has odd parity.
        assert_eq!(
            chunk_code(&chunk),
            [0x77 ^ 0x07, 0x7F ^ (!5 & 0x7F), 0x7F ^ 5]
        );
    }

    #[test]
    fn a_512_byte_page_has_12_code_bytes_and_4_zeros() {
        let page = [0xA5u8; 512];
        let mut spare = [0xFFu8; 16];
        write_spare(&page, &mut spare);
        assert_eq!(spare_size(512), 16);
        assert_eq!(&spare[12..], &[0, 0, 0, 0]);
        assert_eq!(&spare[0..3], &chunk_code(&page[..128]));
    }
}
