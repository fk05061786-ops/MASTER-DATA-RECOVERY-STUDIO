//! Deep scan / carving: signature-based extraction from raw device bytes.
//!
//! Input is untrusted: every offset and size is bounds-checked with checked
//! arithmetic, scanning is chunked (hits are never retained in memory), and
//! corrupt/hostile bytes never panic. A carved hit is only *shaped* like a
//! file (header + footer within caps) — it is always unverified.

use crate::control::{CancelToken, Control, NoopSink, Progress};
use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;
use std::io::Write;

#[derive(Debug, PartialEq, Eq)]
pub enum CarveError {
    Cancelled,
    Device(DeviceError),
    Invalid(&'static str),
    Output(String),
}

impl fmt::Display for CarveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarveError::Cancelled => write!(f, "cancelled"),
            CarveError::Device(e) => write!(f, "device: {e}"),
            CarveError::Invalid(w) => write!(f, "invalid carved hit: {w}"),
            CarveError::Output(m) => write!(f, "output: {m}"),
        }
    }
}

impl std::error::Error for CarveError {}

impl From<DeviceError> for CarveError {
    fn from(e: DeviceError) -> Self {
        CarveError::Device(e)
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum CarveKind {
    Png,
    Jpeg,
    Pdf,
}

impl CarveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CarveKind::Png => "png",
            CarveKind::Jpeg => "jpeg",
            CarveKind::Pdf => "pdf",
        }
    }
}

/// One validated signature hit: bytes `[offset, offset + size)` on the device.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct CarveResult {
    pub offset: u64,
    pub size: u64,
    pub kind: CarveKind,
}

const MAX_HIT_BYTES: u64 = 64 << 20;
const MAX_HITS: usize = 10_000;
const CHUNK_BYTES: usize = 1 << 20;

const PNG_HEADER: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const JPEG_HEADER: &[u8] = &[0xFF, 0xD8, 0xFF];
const PDF_HEADER: &[u8] = b"%PDF-";
const PNG_FOOTER: &[u8] = b"IEND";
const JPEG_FOOTER: &[u8] = &[0xFF, 0xD9];
const PDF_FOOTER: &[u8] = b"%%EOF";
/// Longest pattern we ever straddle across chunks (PNG header).
const MAX_PATTERN: usize = 8;

/// Find the first occurrence of `pat` at or after `from`, not starting at or
/// after `limit`, streaming chunk-wise with overlap. Returns absolute offset.
fn find_pattern(
    dev: &dyn ReadOnlyDevice,
    total: u64,
    from: u64,
    limit: u64,
    pat: &[u8],
    token: &CancelToken,
) -> Result<Option<u64>, CarveError> {
    if pat.is_empty() || from >= limit.min(total) {
        return Ok(None);
    }
    let limit = limit.min(total);
    let keep = pat.len().saturating_sub(1).min(MAX_PATTERN);
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut tail: Vec<u8> = Vec::new();
    let mut pos = from;
    let mut searched_from = from;
    while pos < limit {
        if token.is_cancelled() {
            return Err(CarveError::Cancelled);
        }
        let n = usize::try_from((limit - pos).min(CHUNK_BYTES as u64))
            .map_err(|_| CarveError::Invalid("chunk size overflow"))?;
        dev.read_at(pos, &mut buf[..n])?;
        // Search tail+chunk for a match starting at or after searched_from.
        let tail_start = pos - tail.len() as u64;
        let combined_len = tail.len() + n;
        let byte_at = |i: usize| -> u8 {
            if i < tail.len() {
                tail[i]
            } else {
                buf[i - tail.len()]
            }
        };
        let mut i = 0usize;
        while i + pat.len() <= combined_len {
            let abs = tail_start + i as u64;
            if abs >= searched_from && (0..pat.len()).all(|k| byte_at(i + k) == pat[k]) {
                return Ok(Some(abs));
            }
            i += 1;
        }
        // Keep the last `keep` bytes as carry for straddling patterns.
        let new_tail_len = keep.min(combined_len);
        let mut new_tail: Vec<u8> = Vec::with_capacity(new_tail_len);
        for j in combined_len - new_tail_len..combined_len {
            new_tail.push(byte_at(j));
        }
        tail = new_tail;
        pos += n as u64;
        searched_from = pos - tail.len() as u64;
        if searched_from < from {
            searched_from = from;
        }
    }
    Ok(None)
}

fn find_header(
    dev: &dyn ReadOnlyDevice,
    total: u64,
    from: u64,
    token: &CancelToken,
) -> Result<Option<(u64, CarveKind)>, CarveError> {
    // Single pass over all three patterns (earliest absolute offset wins).
    let patterns: [(&[u8], CarveKind); 3] = [
        (PNG_HEADER, CarveKind::Png),
        (JPEG_HEADER, CarveKind::Jpeg),
        (PDF_HEADER, CarveKind::Pdf),
    ];
    if from >= total {
        return Ok(None);
    }
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut tail: Vec<u8> = Vec::new();
    let mut pos = from;
    while pos < total {
        if token.is_cancelled() {
            return Err(CarveError::Cancelled);
        }
        let n = usize::try_from((total - pos).min(CHUNK_BYTES as u64))
            .map_err(|_| CarveError::Invalid("chunk size overflow"))?;
        dev.read_at(pos, &mut buf[..n])?;
        let tail_start = pos - tail.len() as u64;
        let combined_len = tail.len() + n;
        let byte_at = |i: usize| -> u8 {
            if i < tail.len() {
                tail[i]
            } else {
                buf[i - tail.len()]
            }
        };
        let mut i = 0usize;
        while i < combined_len {
            for (pat, kind) in patterns {
                if i + pat.len() <= combined_len && (0..pat.len()).all(|k| byte_at(i + k) == pat[k])
                {
                    return Ok(Some((tail_start + i as u64, kind)));
                }
            }
            i += 1;
        }
        let new_tail_len = (MAX_PATTERN - 1).min(combined_len);
        let mut new_tail: Vec<u8> = Vec::with_capacity(new_tail_len);
        for j in combined_len - new_tail_len..combined_len {
            new_tail.push(byte_at(j));
        }
        tail = new_tail;
        pos += n as u64;
    }
    Ok(None)
}

/// PNG hits must carry a 13-byte IHDR chunk right after the signature.
fn png_ihdr_ok(dev: &dyn ReadOnlyDevice, total: u64, off: u64) -> Result<bool, CarveError> {
    let Some(end) = off.checked_add(16) else {
        return Ok(false);
    };
    if end > total {
        return Ok(false);
    }
    let mut h = [0u8; 16];
    dev.read_at(off, &mut h)?;
    Ok(h[8..12] == [0, 0, 0, 13] && h[12..16] == *b"IHDR")
}

/// Validate a header candidate: find its footer within the hit cap.
/// Returns the hit size, or None for a truncated candidate.
fn validate_candidate(
    dev: &dyn ReadOnlyDevice,
    total: u64,
    off: u64,
    kind: CarveKind,
    token: &CancelToken,
) -> Result<Option<u64>, CarveError> {
    let limit = off
        .checked_add(MAX_HIT_BYTES)
        .map(|e| e.min(total))
        .unwrap_or(total);
    let (pat, extra): (&[u8], u64) = match kind {
        // IEND chunk: "IEND" + 4-byte CRC after the pattern start.
        CarveKind::Png => (PNG_FOOTER, 8),
        CarveKind::Jpeg => (JPEG_FOOTER, 2),
        CarveKind::Pdf => (PDF_FOOTER, 5),
    };
    let Some(foot) = find_pattern(dev, total, off, limit, pat, token)? else {
        return Ok(None);
    };
    let size = foot
        .checked_add(extra)
        .and_then(|e| e.checked_sub(off))
        .ok_or(CarveError::Invalid("hit size overflow"))?;
    if size == 0 || size > MAX_HIT_BYTES {
        return Ok(None);
    }
    Ok(Some(size))
}

/// Scan the whole device for validated signature hits (FS-agnostic).
/// Stops at `MAX_HITS`; scanning resumes after each hit's end, and after a
/// truncated candidate at the next byte (no nested hits are emitted).
pub fn scan_carves(dev: &dyn ReadOnlyDevice) -> Result<Vec<CarveResult>, CarveError> {
    scan_carves_with_control(dev, &mut Control::new(&CancelToken::new(), &mut NoopSink))
}

/// Scan the whole device, cooperatively cancellable.
pub fn scan_carves_with_control(
    dev: &dyn ReadOnlyDevice,
    control: &mut Control<'_>,
) -> Result<Vec<CarveResult>, CarveError> {
    let total = dev.size();
    let mut hits = Vec::new();
    let mut pos: u64 = 0;
    while pos < total && hits.len() < MAX_HITS {
        if control.token.is_cancelled() {
            return Err(CarveError::Cancelled);
        }
        let Some((off, kind)) = find_header(dev, total, pos, control.token)? else {
            break;
        };
        if kind == CarveKind::Png && !png_ihdr_ok(dev, total, off)? {
            pos = off + 1;
            continue;
        }
        match validate_candidate(dev, total, off, kind, control.token)? {
            Some(size) => {
                hits.push(CarveResult {
                    offset: off,
                    size,
                    kind,
                });
                control.progress(Progress {
                    stage: "carve",
                    done: hits.len() as u64,
                    total: 0,
                    bad_bytes: 0,
                });
                pos = off + size;
            }
            None => {
                pos = off + 1;
            }
        }
    }
    Ok(hits)
}

/// Stream one hit's bytes to `out`. The hit is re-validated against device
/// size and caps before the first byte is read or written.
pub fn extract_carve(
    dev: &dyn ReadOnlyDevice,
    hit: &CarveResult,
    out: &mut dyn Write,
) -> Result<u64, CarveError> {
    extract_carve_with_control(
        dev,
        hit,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

/// Extract one hit, cooperatively cancellable between chunks.
pub fn extract_carve_with_control(
    dev: &dyn ReadOnlyDevice,
    hit: &CarveResult,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, CarveError> {
    if hit.size == 0 || hit.size > MAX_HIT_BYTES {
        return Err(CarveError::Invalid("hit size exceeds cap"));
    }
    let end = hit
        .offset
        .checked_add(hit.size)
        .ok_or(CarveError::Invalid("hit end overflow"))?;
    if end > dev.size() {
        return Err(CarveError::Invalid("hit outside device"));
    }
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut done: u64 = 0;
    while done < hit.size {
        if control.token.is_cancelled() {
            return Err(CarveError::Cancelled);
        }
        let n = usize::try_from((hit.size - done).min(CHUNK_BYTES as u64))
            .map_err(|_| CarveError::Invalid("chunk size overflow"))?;
        let at = hit
            .offset
            .checked_add(done)
            .ok_or(CarveError::Invalid("hit offset overflow"))?;
        dev.read_at(at, &mut buf[..n])?;
        out.write_all(&buf[..n])
            .map_err(|e| CarveError::Output(e.to_string()))?;
        done += n as u64;
    }
    Ok(hit.size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;
    use std::io;

    fn image(total: usize, stamps: &[(u64, &[u8])]) -> MemoryDevice {
        let mut img = vec![0u8; total];
        for &(off, bytes) in stamps {
            img[off as usize..off as usize + bytes.len()].copy_from_slice(bytes);
        }
        MemoryDevice::new(img)
    }

    fn png_bytes(payload: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(PNG_HEADER);
        v.extend_from_slice(&[0, 0, 0, 13]);
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&[0u8; 13]);
        v.extend_from_slice(&[0, 0, 0, 0]);
        v.extend_from_slice(payload);
        v.extend_from_slice(&[0, 0, 0, 0]);
        v.extend_from_slice(b"IEND");
        v.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
        v
    }

    #[test]
    fn finds_png_jpeg_pdf_hits() {
        let png = png_bytes(b"hello");
        let jpeg: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 0xFF, 0xD9];
        let pdf: &[u8] = b"%PDF-1.7\nbody\n%%EOF";
        let dev = image(
            4096,
            &[
                (100, &png),
                (1000, jpeg),
                (2000, pdf),
                // Truncated PDF (no %%EOF) must not produce a hit.
                (3000, b"%PDF-9.9 dangling"),
            ],
        );
        let hits = scan_carves(&dev).unwrap();
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert_eq!(
            hits[0],
            CarveResult {
                offset: 100,
                size: png.len() as u64,
                kind: CarveKind::Png
            }
        );
        assert_eq!(hits[1].offset, 1000);
        assert_eq!(hits[1].size, jpeg.len() as u64);
        assert_eq!(hits[1].kind, CarveKind::Jpeg);
        assert_eq!(hits[2].offset, 2000);
        assert_eq!(hits[2].size, pdf.len() as u64);
        assert_eq!(hits[2].kind, CarveKind::Pdf);
    }

    #[test]
    fn truncated_candidate_does_not_hide_later_hit() {
        let jpeg: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 9, 0xFF, 0xD9];
        let dev = image(1024, &[(10, b"%PDF-"), (500, jpeg)]);
        let hits = scan_carves(&dev).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].offset, 500);
        assert_eq!(hits[0].kind, CarveKind::Jpeg);
    }

    #[test]
    fn png_without_ihdr_is_not_a_hit() {
        let mut fake = Vec::new();
        fake.extend_from_slice(PNG_HEADER);
        fake.extend_from_slice(b"NOPE..............");
        fake.extend_from_slice(&[0, 0, 0, 0]);
        fake.extend_from_slice(b"IEND");
        fake.extend_from_slice(&[0u8; 4]);
        let dev = image(1024, &[(0, &fake)]);
        assert!(scan_carves(&dev).unwrap().is_empty());
    }

    #[test]
    fn extract_copies_exact_hit_bytes() {
        let png = png_bytes(b"payload-bytes");
        let dev = image(4096, &[(64, &png)]);
        let hits = scan_carves(&dev).unwrap();
        assert_eq!(hits.len(), 1);
        let mut out = Vec::new();
        assert_eq!(
            extract_carve(&dev, &hits[0], &mut out).unwrap(),
            png.len() as u64
        );
        assert_eq!(out, png);
    }

    #[test]
    fn extract_rejects_out_of_bounds_hits() {
        let dev = image(1024, &[]);
        for hit in [
            CarveResult {
                offset: u64::MAX,
                size: 10,
                kind: CarveKind::Png,
            },
            CarveResult {
                offset: 1000,
                size: 100,
                kind: CarveKind::Png,
            },
            CarveResult {
                offset: 0,
                size: 0,
                kind: CarveKind::Png,
            },
            CarveResult {
                offset: 0,
                size: MAX_HIT_BYTES + 1,
                kind: CarveKind::Png,
            },
        ] {
            let mut out = Vec::new();
            assert!(extract_carve(&dev, &hit, &mut out).is_err(), "{hit:?}");
            assert!(out.is_empty());
        }
    }

    struct FailWriter;
    impl io::Write for FailWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("boom"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn failing_writer_surfaces_output_error() {
        let png = png_bytes(b"x");
        let dev = image(1024, &[(0, &png)]);
        let hit = CarveResult {
            offset: 0,
            size: png.len() as u64,
            kind: CarveKind::Png,
        };
        let mut w = FailWriter;
        assert!(matches!(
            extract_carve(&dev, &hit, &mut w),
            Err(CarveError::Output(_))
        ));
    }

    #[test]
    fn hit_cap_stops_at_max_hits() {
        // Minimal JPEGs of 4 bytes each: FF D8 FF D9 (footer overlaps header tail).
        let mut img = vec![0u8; 4 * (MAX_HITS + 1)];
        for i in 0..(MAX_HITS + 1) {
            img[i * 4..i * 4 + 4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xD9]);
        }
        let dev = MemoryDevice::new(img);
        let hits = scan_carves(&dev).unwrap();
        assert_eq!(hits.len(), MAX_HITS);
        assert!(hits
            .iter()
            .all(|h| h.kind == CarveKind::Jpeg && h.size == 4));
    }

    #[test]
    fn garbage_device_never_panics() {
        let mut state: u32 = 0x9E37_79B9;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..50 {
            let len = (next() % 8192) as usize;
            let img: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            let dev = MemoryDevice::new(img);
            let hits = scan_carves(&dev).unwrap();
            for hit in &hits {
                let mut out = Vec::new();
                let _ = extract_carve(&dev, hit, &mut out);
            }
        }
    }

    #[test]
    fn scan_cancelled_token_returns_cancelled() {
        let jpeg: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 0xFF, 0xD9];
        let dev = image(4096, &[(100, jpeg)]);
        let token = crate::control::CancelToken::new();
        token.cancel();
        assert_eq!(
            scan_carves_with_control(
                &dev,
                &mut Control::new(&token, &mut crate::control::NoopSink)
            ),
            Err(CarveError::Cancelled)
        );
        // Sink cancels after the first hit: scan aborts with Cancelled,
        // never presenting the partial hit list as success.
        let token2 = crate::control::CancelToken::new();
        let token3 = token2.clone();
        let dev2 = image(4096, &[(100, jpeg), (1000, jpeg)]);
        let err = scan_carves_with_control(
            &dev2,
            &mut Control::new(&token2, &mut |_p: Progress| {
                token3.cancel();
            }),
        )
        .unwrap_err();
        assert_eq!(err, CarveError::Cancelled);
    }
}
