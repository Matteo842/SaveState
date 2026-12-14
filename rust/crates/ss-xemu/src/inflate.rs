//! Decompression of a compressed QCOW2 cluster: raw deflate (what QEMU
//! writes), with the zlib wrapper as fallback. Same order as 3.x
//! `_decompress_qcow2_cluster`, which tries raw deflate with a 4 KiB and a
//! 32 KiB window, then zlib. A valid raw stream decodes to the same bytes
//! with either window, so one raw attempt with the 32 KiB window gives the
//! same result.

use flate2::{Decompress, FlushDecompress, Status};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Inflated {
    Data(Vec<u8>),
    /// The stream is valid so far but gives more than `limit` bytes.
    TooLarge,
    /// Neither raw deflate nor zlib.
    Invalid(String),
}

/// Decompresses `payload`, stopping after `limit` bytes of output. Bytes
/// after the end of the stream are ignored, as Python's `zlib.decompress`
/// does (the payload is read in whole 512-byte sectors).
pub(crate) fn inflate_cluster(payload: &[u8], limit: usize) -> Inflated {
    match inflate(payload, false, limit) {
        Inflated::Invalid(_) => {}
        other => return other,
    }
    inflate(payload, true, limit)
}

fn inflate(payload: &[u8], zlib_header: bool, limit: usize) -> Inflated {
    let mut decoder = Decompress::new(zlib_header);
    let mut output: Vec<u8> = Vec::with_capacity(limit.saturating_add(1));
    loop {
        let consumed = usize::try_from(decoder.total_in()).unwrap_or(usize::MAX);
        let input = payload.get(consumed..).unwrap_or_default();
        let produced_before = decoder.total_out();
        match decoder.decompress_vec(input, &mut output, FlushDecompress::Finish) {
            Ok(Status::StreamEnd) => {
                return if output.len() > limit {
                    Inflated::TooLarge
                } else {
                    Inflated::Data(output)
                };
            }
            Ok(Status::Ok | Status::BufError) => {
                if output.len() > limit {
                    return Inflated::TooLarge;
                }
                if output.len() == output.capacity() {
                    output.reserve(1);
                    continue;
                }
                let consumed_now = usize::try_from(decoder.total_in()).unwrap_or(usize::MAX);
                if consumed_now == consumed && decoder.total_out() == produced_before {
                    return Inflated::Invalid("incomplete or truncated stream".to_owned());
                }
            }
            Err(error) => return Inflated::Invalid(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, ZlibEncoder};
    use std::io::Write;

    fn raw(data: &[u8]) -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn raw_deflate_with_trailing_bytes() {
        let data = vec![b'C'; 4096];
        let mut payload = raw(&data);
        payload.extend_from_slice(b"sector padding");
        assert_eq!(inflate_cluster(&payload, 4096), Inflated::Data(data));
    }

    #[test]
    fn zlib_wrapper_is_the_fallback() {
        let data = vec![7u8; 4096];
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&data).unwrap();
        let payload = encoder.finish().unwrap();
        assert_eq!(inflate_cluster(&payload, 4096), Inflated::Data(data));
    }

    #[test]
    fn truncated_and_garbage_streams_are_invalid() {
        let payload = raw(&[1u8; 4096]);
        assert!(matches!(
            inflate_cluster(&payload[..payload.len() / 2], 4096),
            Inflated::Invalid(_)
        ));
        assert!(matches!(
            inflate_cluster(&[0xFF; 64], 4096),
            Inflated::Invalid(_)
        ));
        assert!(matches!(inflate_cluster(&[], 4096), Inflated::Invalid(_)));
    }

    #[test]
    fn output_is_bounded() {
        let payload = raw(&vec![0u8; 1 << 20]);
        assert_eq!(inflate_cluster(&payload, 4096), Inflated::TooLarge);
    }
}
