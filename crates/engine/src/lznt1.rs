//! Bounded LZNT1 decompression for NTFS compressed data.
//!
//! Format (MS-XCA / NTFS on-disk): a stream of sub-blocks, each with a
//! little-endian u16 header. Low 12 bits are the sub-block size in bytes
//! (including header) minus 3; bit 15 (`0x8000`) marks a compressed
//! sub-block, anything else is stored raw (4096 bytes after the header).
//! A zero header ends the stream. Compressed sub-blocks are tag bytes
//! (8 tokens each, LSB first: 0 = literal byte, 1 = phrase pair) followed
//! by token data; a phrase copies from earlier in the same sub-block.
//!
//! Untrusted input: every read is bounds-checked, output is written only
//! into the caller's buffer, and total input/output are hard-capped, so a
//! hostile stream cannot force unbounded allocation or expansion work.

use std::fmt;

pub const SUB_BLOCK_SIZE: usize = 4096;
/// One compression block (unit) is at most 64 KiB on disk and on output.
pub const MAX_BLOCK_INPUT: usize = 64 * 1024;
pub const MAX_BLOCK_OUTPUT: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Lznt1Error {
    Truncated,
    BadSubBlockSize,
    OutputOverflow,
    BackReferenceOutOfRange,
    InputTooLarge,
    OutputTooLarge,
}

impl fmt::Display for Lznt1Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Lznt1Error::Truncated => "truncated lznt1 stream",
            Lznt1Error::BadSubBlockSize => "bad lznt1 sub-block size",
            Lznt1Error::OutputOverflow => "lznt1 output exceeds destination",
            Lznt1Error::BackReferenceOutOfRange => "lznt1 back-reference out of range",
            Lznt1Error::InputTooLarge => "lznt1 input exceeds block cap",
            Lznt1Error::OutputTooLarge => "lznt1 output buffer exceeds block cap",
        };
        f.write_str(s)
    }
}

impl std::error::Error for Lznt1Error {}

/// Decompress one compression block into `out`, returning bytes produced.
///
/// `out` is the hard cap on output: a stream producing more is refused
/// with `OutputOverflow`, never silently truncated at a sub-block
/// boundary. Clean termination (input exhausted, zero header, or `out`
/// exactly full) returns the produced count, which may be less than
/// `out.len()` when the stream ends early.
pub fn decompress_block(input: &[u8], out: &mut [u8]) -> Result<usize, Lznt1Error> {
    if input.len() > MAX_BLOCK_INPUT {
        return Err(Lznt1Error::InputTooLarge);
    }
    if out.len() > MAX_BLOCK_OUTPUT {
        return Err(Lznt1Error::OutputTooLarge);
    }
    let mut ip = 0usize;
    let mut produced = 0usize;
    while produced < out.len() {
        if ip >= input.len() {
            break;
        }
        if input.len() - ip < 2 {
            return Err(Lznt1Error::Truncated);
        }
        let hdr = u16::from_le_bytes([input[ip], input[ip + 1]]);
        if hdr == 0 {
            break;
        }
        let sb_total = usize::from(hdr & 0x0FFF) + 3;
        if sb_total > input.len() - ip {
            return Err(Lznt1Error::Truncated);
        }
        let sb_end = ip + sb_total;
        let sb_out_cap = (out.len() - produced).min(SUB_BLOCK_SIZE);
        if hdr & 0x8000 == 0 {
            if sb_total != SUB_BLOCK_SIZE + 2 {
                return Err(Lznt1Error::BadSubBlockSize);
            }
            if sb_out_cap < SUB_BLOCK_SIZE {
                return Err(Lznt1Error::OutputOverflow);
            }
            let src = &input[ip + 2..ip + 2 + SUB_BLOCK_SIZE];
            out[produced..produced + SUB_BLOCK_SIZE].copy_from_slice(src);
            produced += SUB_BLOCK_SIZE;
            ip = sb_end;
            continue;
        }
        // Compressed sub-block: token stream in input[ip + 2..sb_end].
        let sb_start = produced;
        let mut sp = ip + 2;
        let mut tag: u8 = 0;
        let mut tag_left: u32 = 0;
        loop {
            if sp >= sb_end {
                break;
            }
            if tag_left == 0 {
                tag = input[sp];
                sp += 1;
                tag_left = 8;
            }
            let is_phrase = tag & 1 == 1;
            tag >>= 1;
            tag_left -= 1;
            let spos = produced - sb_start;
            if spos >= SUB_BLOCK_SIZE {
                break;
            }
            if spos >= sb_out_cap {
                return Err(Lznt1Error::OutputOverflow);
            }
            if !is_phrase {
                if sp >= sb_end {
                    break;
                }
                out[produced] = input[sp];
                sp += 1;
                produced += 1;
                continue;
            }
            if spos == 0 {
                return Err(Lznt1Error::BackReferenceOutOfRange);
            }
            if sb_end - sp < 2 {
                break;
            }
            let pt = u16::from_le_bytes([input[sp], input[sp + 1]]);
            sp += 2;
            // lg = floor(log2(spos - 1)) - 3, clamped at 0 (range 0..=8).
            let mut lg: u32 = 0;
            let mut v = (spos - 1) as u32;
            while v >= 0x10 {
                v >>= 1;
                lg += 1;
            }
            let back = (usize::from(pt) >> (12 - lg)) + 1;
            if back > spos {
                return Err(Lznt1Error::BackReferenceOutOfRange);
            }
            let length = (usize::from(pt) & (0xFFF_usize >> lg)) + 3;
            if length > sb_out_cap - spos {
                return Err(Lznt1Error::OutputOverflow);
            }
            let src0 = sb_start + spos - back;
            for i in 0..length {
                out[produced + i] = out[src0 + i];
            }
            produced += length;
        }
        ip = sb_end;
    }
    Ok(produced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sb_compressed(payload: &[u8]) -> Vec<u8> {
        let total = payload.len() + 2;
        let hdr = ((total - 3) as u16 & 0x0FFF) | 0x8000;
        let mut v = hdr.to_le_bytes().to_vec();
        v.extend_from_slice(payload);
        v
    }

    fn expanding_sb() -> Vec<u8> {
        // tag: literal 'A' then phrase (back=1, len=4095) -> 4096 bytes out.
        sb_compressed(&[0x02, b'A', 0xFC, 0x0F])
    }

    #[test]
    fn literals_only() {
        let mut input = sb_compressed(&[0x00, b'A', b'B', b'C', b'D']);
        input.extend_from_slice(&[0, 0]);
        let mut out = [0u8; 64];
        let n = decompress_block(&input, &mut out).unwrap();
        assert_eq!(n, 4);
        assert_eq!(&out[..4], b"ABCD");
    }

    #[test]
    fn phrase_overlap_copy() {
        // "abc" then phrase back=3 len=6 -> "abcabcabc" (9 bytes).
        let mut input = sb_compressed(&[0x08, b'a', b'b', b'c', 0x03, 0x20]);
        input.extend_from_slice(&[0, 0]);
        let mut out = [0u8; 64];
        let n = decompress_block(&input, &mut out).unwrap();
        assert_eq!(n, 9);
        assert_eq!(&out[..9], b"abcabcabc");
    }

    #[test]
    fn uncompressed_sub_block_copied() {
        let mut input = vec![0xFFu8, 0x0F];
        let payload: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        input.extend_from_slice(&payload);
        let mut out = vec![0u8; 4096];
        let n = decompress_block(&input, &mut out).unwrap();
        assert_eq!(n, 4096);
        assert_eq!(out, payload);
    }

    #[test]
    fn zero_header_and_empty_input_end_cleanly() {
        let mut out = [0u8; 16];
        assert_eq!(decompress_block(&[], &mut out).unwrap(), 0);
        assert_eq!(decompress_block(&[0, 0], &mut out).unwrap(), 0);
    }

    #[test]
    fn phrase_at_sub_block_start_rejected() {
        // First token is a phrase: back-reference has nothing to copy from.
        let input = sb_compressed(&[0x01, 0x00, 0x00]);
        let mut out = [0u8; 64];
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::BackReferenceOutOfRange)
        );
    }

    #[test]
    fn back_reference_too_far_rejected() {
        // Literals "ab", then phrase with back=3 at spos=2.
        let input = sb_compressed(&[0x04, b'a', b'b', 0x03, 0x20]);
        let mut out = [0u8; 64];
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::BackReferenceOutOfRange)
        );
    }

    #[test]
    fn truncated_stream_rejected() {
        let mut out = [0u8; 64];
        // One dangling byte: no full header.
        assert_eq!(
            decompress_block(&[0x05], &mut out),
            Err(Lznt1Error::Truncated)
        );
        // Header promises 100 bytes, only a few present.
        let mut input = vec![0x61u8, 0x80];
        input.extend_from_slice(&[0u8; 8]);
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::Truncated)
        );
    }

    #[test]
    fn bad_uncompressed_size_rejected() {
        // Raw sub-block header claiming 100 total bytes instead of 4098.
        let mut input = vec![97u8, 0x00];
        input.extend_from_slice(&[7u8; 98]);
        let mut out = vec![0u8; 4096];
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::BadSubBlockSize)
        );
    }

    #[test]
    fn expanding_stream_fills_exactly() {
        let mut input = expanding_sb();
        let mut out = vec![0u8; 8192];
        input.extend_from_slice(&expanding_sb());
        let n = decompress_block(&input, &mut out).unwrap();
        assert_eq!(n, 8192);
        assert!(out.iter().all(|&b| b == b'A'));
    }

    #[test]
    fn bomb_beyond_output_cap_rejected() {
        // Same expanding sub-blocks, but the destination only holds 4097
        // bytes: the second sub-block must be refused, not truncated.
        let mut input = expanding_sb();
        input.extend_from_slice(&expanding_sb());
        let mut out = vec![0u8; 4097];
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::OutputOverflow)
        );
    }

    #[test]
    fn oversized_input_and_output_rejected() {
        let big_input = vec![0u8; MAX_BLOCK_INPUT + 1];
        let mut out = [0u8; 16];
        assert_eq!(
            decompress_block(&big_input, &mut out),
            Err(Lznt1Error::InputTooLarge)
        );
        let mut big_out = vec![0u8; MAX_BLOCK_OUTPUT + 1];
        assert_eq!(
            decompress_block(&[0, 0], &mut big_out),
            Err(Lznt1Error::OutputTooLarge)
        );
    }

    #[test]
    fn phrase_longer_than_sub_block_rejected() {
        // Literal 'A', then phrase len=4096 at spos=1 would exceed 4096.
        let input = sb_compressed(&[0x02, b'A', 0xFD, 0x0F]);
        let mut out = vec![0u8; 4096];
        assert_eq!(
            decompress_block(&input, &mut out),
            Err(Lznt1Error::OutputOverflow)
        );
    }
}
