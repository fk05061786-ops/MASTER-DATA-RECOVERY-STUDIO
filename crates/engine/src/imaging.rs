//! Disk imaging: read-only source copy with bad-sector map and resume.
//!
//! The source is only ever read through `ReadOnlyDevice`. Unreadable
//! sectors are zero-filled in the image and recorded in a plain-text map
//! (one `offset length good|bad` line per merged range) so an interrupted
//! run can resume from the first unfinished range. Success is only
//! reported after the output size matches the source size and a SHA-256
//! of the good ranges in the image matches the bytes read from the source.

use crate::control::{CancelToken, Progress, ProgressSink};
use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    Cancelled,
    Device(DeviceError),
    Io(String),
    Invalid(&'static str),
    IntegrityMismatch,
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Cancelled => write!(f, "cancelled"),
            ImageError::Device(e) => write!(f, "device: {e}"),
            ImageError::Io(m) => write!(f, "io: {m}"),
            ImageError::Invalid(w) => write!(f, "invalid imaging state: {w}"),
            ImageError::IntegrityMismatch => write!(f, "integrity check failed"),
        }
    }
}

impl std::error::Error for ImageError {}

impl From<DeviceError> for ImageError {
    fn from(e: DeviceError) -> Self {
        ImageError::Device(e)
    }
}

impl From<std::io::Error> for ImageError {
    fn from(e: std::io::Error) -> Self {
        ImageError::Io(e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum RangeStatus {
    Good,
    Bad,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct MapRange {
    pub offset: u64,
    pub length: u64,
    pub status: RangeStatus,
}

/// Coverage map of an imaging run: sorted, contiguous, merged ranges
/// partitioning `[0, processed)` where processed is the resume point.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct ImageMap {
    pub ranges: Vec<MapRange>,
}

impl ImageMap {
    pub fn new() -> Self {
        ImageMap { ranges: Vec::new() }
    }

    /// Bytes already imaged (end of the last range; 0 when empty).
    pub fn processed(&self) -> u64 {
        self.ranges.last().map(|r| r.offset + r.length).unwrap_or(0)
    }

    pub fn bad_bytes(&self) -> u64 {
        self.ranges
            .iter()
            .filter(|r| r.status == RangeStatus::Bad)
            .map(|r| r.length)
            .sum()
    }

    pub fn bad_ranges(&self) -> Vec<MapRange> {
        self.ranges
            .iter()
            .filter(|r| r.status == RangeStatus::Bad)
            .copied()
            .collect()
    }

    /// Record `[offset, offset+length)` with `status`, merging with the
    /// previous range when contiguous and equal. Ranges must be appended
    /// in order (the copier works strictly front-to-back).
    pub fn record(&mut self, offset: u64, length: u64, status: RangeStatus) {
        if length == 0 {
            return;
        }
        if let Some(last) = self.ranges.last_mut() {
            if last.status == status && last.offset + last.length == offset {
                last.length += length;
                return;
            }
        }
        self.ranges.push(MapRange {
            offset,
            length,
            status,
        });
    }

    /// Validate contiguity from 0 and that coverage fits `total`.
    pub fn validate(&self, total: u64) -> Result<(), ImageError> {
        let mut expect: u64 = 0;
        for r in &self.ranges {
            if r.offset != expect || r.length == 0 {
                return Err(ImageError::Invalid("map ranges not contiguous"));
            }
            expect = expect
                .checked_add(r.length)
                .ok_or(ImageError::Invalid("map range overflow"))?;
        }
        if expect > total {
            return Err(ImageError::Invalid("map extends past source"));
        }
        Ok(())
    }

    /// Serialize as `offset length good|bad` lines (decimal, LF-terminated).
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for r in &self.ranges {
            let st = match r.status {
                RangeStatus::Good => "good",
                RangeStatus::Bad => "bad",
            };
            s.push_str(&format!("{} {} {}\n", r.offset, r.length, st));
        }
        s
    }

    pub fn parse(text: &str) -> Result<ImageMap, ImageError> {
        let mut ranges = Vec::new();
        for (lineno, line) in text.lines().enumerate() {
            if line.is_empty() {
                continue;
            }
            let _ = lineno;
            let err = || ImageError::Invalid("invalid map file");
            let mut parts = line.split_whitespace();
            let offset: u64 = parts.next().ok_or_else(err)?.parse().map_err(|_| err())?;
            let length: u64 = parts.next().ok_or_else(err)?.parse().map_err(|_| err())?;
            let status = match parts.next() {
                Some("good") => RangeStatus::Good,
                Some("bad") => RangeStatus::Bad,
                _ => return Err(err()),
            };
            if parts.next().is_some() || length == 0 {
                return Err(err());
            }
            ranges.push(MapRange {
                offset,
                length,
                status,
            });
        }
        Ok(ImageMap { ranges })
    }

    pub fn load(path: &Path) -> Result<ImageMap, ImageError> {
        let mut text = String::new();
        std::fs::File::open(path)?.read_to_string(&mut text)?;
        ImageMap::parse(&text)
    }

    pub fn save(&self, path: &Path) -> Result<(), ImageError> {
        // Map files are rewritten in place (they are not user data output):
        // write temp then rename over, so an interruption mid-save cannot
        // leave a torn map for resume to misread.
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ImageOpts {
    /// Copy block size in bytes (default 1 MiB).
    pub block_size: usize,
    /// Sector size for per-sector retries (default 512).
    pub sector_size: u64,
    /// Extra attempts per sector after the first failure (default 2,
    /// so up to 3 attempts total; always bounded).
    pub sector_retries: u32,
    /// When set, the map is saved to this path after every block.
    pub map_path: Option<std::path::PathBuf>,
}

impl Default for ImageOpts {
    fn default() -> Self {
        ImageOpts {
            block_size: 1 << 20,
            sector_size: 512,
            sector_retries: 2,
            map_path: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ImageReport {
    pub total: u64,
    pub good_bytes: u64,
    pub bad_bytes: u64,
    pub bad_ranges: Vec<MapRange>,
    /// Byte offset copying started at (0 for a fresh run).
    pub resumed_from: u64,
}

// --- SHA-256 (self-contained; no new dependency) --------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) = (
            state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7],
        );
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, h].iter().enumerate() {
            state[i] = state[i].wrapping_add(*v);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0]);
        }
        // Append length without counting it in total_len bookkeeping above:
        // update() already wrapped total_len; write length directly.
        let len_bytes = bit_len.to_be_bytes();
        let mut block = self.buf;
        block[56..64].copy_from_slice(&len_bytes);
        Self::compress(&mut self.state, &block);
        let mut out = [0u8; 32];
        for (i, v) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
        }
        out
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn verify_image(
    dev: &dyn ReadOnlyDevice,
    out: &mut File,
    map: &ImageMap,
    total: u64,
) -> Result<(), ImageError> {
    let out_len = out.metadata()?.len();
    if out_len != total {
        return Err(ImageError::Invalid("output size mismatch"));
    }
    map.validate(total)?;
    let mut dev_hash = Sha256::new();
    let mut out_hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    for range in map.ranges.iter().filter(|r| r.status == RangeStatus::Good) {
        let mut done: u64 = 0;
        while done < range.length {
            let n = usize::try_from((range.length - done).min(buf.len() as u64))
                .map_err(|_| ImageError::Invalid("chunk overflow"))?;
            let at = range.offset + done;
            dev.read_at(at, &mut buf[..n])?;
            dev_hash.update(&buf[..n]);
            out.seek(SeekFrom::Start(at))?;
            out.read_exact(&mut buf[..n])?;
            out_hash.update(&buf[..n]);
            done += n as u64;
        }
    }
    if dev_hash.finalize() != out_hash.finalize() {
        return Err(ImageError::IntegrityMismatch);
    }
    Ok(())
}

/// Copy a whole device to `out` (already created/truncated-sized by the
/// caller or length 0), resuming from `map`'s processed prefix. Reads are
/// block-wise; a failed block falls back to per-sector retries (bounded by
/// `opts.sector_retries` extra attempts), zero-filling sectors that stay
/// unreadable and recording them Bad in the map. The map is saved after
/// every block when `opts.map_path` is set, and progress is reported after
/// each block. Returns only after size + SHA-256 verification of all good
/// ranges passes.
pub fn image_device(
    dev: &dyn ReadOnlyDevice,
    out: &mut File,
    map: &mut ImageMap,
    opts: &ImageOpts,
    token: &CancelToken,
    progress: &mut dyn ProgressSink,
) -> Result<ImageReport, ImageError> {
    let total = dev.size();
    if opts.block_size == 0 {
        return Err(ImageError::Invalid("block size is zero"));
    }
    if opts.sector_size == 0 || opts.sector_size > (1 << 20) {
        return Err(ImageError::Invalid("sector size out of range"));
    }
    map.validate(total)?;
    let resumed_from = map.processed();
    let out_len = out.metadata()?.len();
    if out_len == 0 && resumed_from == 0 {
        out.set_len(total)?;
    } else if out_len != total {
        return Err(ImageError::Invalid("output size mismatch for resume"));
    }

    let sector = opts.sector_size as usize;
    let mut buf = vec![0u8; opts.block_size];
    let mut sector_buf = vec![0u8; sector];
    let zeros = vec![0u8; sector];
    let mut pos = resumed_from;
    while pos < total {
        if token.is_cancelled() {
            if let Some(map_path) = &opts.map_path {
                map.save(map_path)?;
            }
            return Err(ImageError::Cancelled);
        }
        let n = usize::try_from((total - pos).min(opts.block_size as u64))
            .map_err(|_| ImageError::Invalid("chunk overflow"))?;
        match dev.read_at(pos, &mut buf[..n]) {
            Ok(()) => {
                write_at(out, pos, &buf[..n])?;
                map.record(pos, n as u64, RangeStatus::Good);
            }
            Err(_) => {
                let mut s_off = pos;
                let block_end = pos + n as u64;
                while s_off < block_end {
                    let sn = usize::try_from((block_end - s_off).min(opts.sector_size))
                        .map_err(|_| ImageError::Invalid("sector overflow"))?;
                    let mut ok = false;
                    for _ in 0..=opts.sector_retries {
                        // Reset transient garbage between attempts.
                        sector_buf[..sn].copy_from_slice(&zeros[..sn]);
                        if dev.read_at(s_off, &mut sector_buf[..sn]).is_ok() {
                            ok = true;
                            break;
                        }
                    }
                    if ok {
                        write_at(out, s_off, &sector_buf[..sn])?;
                        map.record(s_off, sn as u64, RangeStatus::Good);
                    } else {
                        write_at(out, s_off, &zeros[..sn])?;
                        map.record(s_off, sn as u64, RangeStatus::Bad);
                    }
                    s_off += sn as u64;
                }
            }
        }
        out.flush()?;
        if let Some(map_path) = &opts.map_path {
            map.save(map_path)?;
        }
        progress.on_progress(Progress {
            stage: "imaging",
            done: pos + n as u64,
            total,
            bad_bytes: map.bad_bytes(),
        });
        pos += n as u64;
    }

    if token.is_cancelled() {
        return Err(ImageError::Cancelled);
    }
    if let Some(map_path) = &opts.map_path {
        map.save(map_path)?;
    }
    verify_image(dev, out, map, total)?;
    let bad_bytes = map.bad_bytes();
    Ok(ImageReport {
        total,
        good_bytes: total - bad_bytes,
        bad_bytes,
        bad_ranges: map.bad_ranges(),
        resumed_from,
    })
}

fn write_at(out: &mut File, offset: u64, data: &[u8]) -> Result<(), ImageError> {
    out.seek(SeekFrom::Start(offset))?;
    out.write_all(data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::NoopSink;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // 56-byte FIPS vector (padding boundary) and chunked updates.
        let msg = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(
            sha256_hex(msg),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let mut h = Sha256::new();
        for chunk in msg.chunks(7) {
            h.update(chunk);
        }
        assert_eq!(
            hex(&h.finalize()),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn sha256_million_a_streamed_in_odd_chunks() {
        // NIST vector: SHA-256 of 1,000,000 x 'a'.
        const EXPECTED: &str = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
        let million = vec![b'a'; 1_000_000];
        assert_eq!(sha256_hex(&million), EXPECTED);
        // Streamed in odd-sized chunks (997 does not divide any block
        // boundary), exercising the partial-block buffer paths.
        let mut h = Sha256::new();
        for chunk in million.chunks(997) {
            h.update(chunk);
        }
        assert_eq!(hex(&h.finalize()), EXPECTED);
        // Byte-at-a-time feeding of a prefix must agree with one-shot.
        let mut h = Sha256::new();
        for &b in &million[..1000] {
            h.update(&[b]);
        }
        assert_eq!(hex(&h.finalize()), sha256_hex(&million[..1000]));
    }

    #[test]
    fn sha256_block_boundary_lengths_agree_with_oneshot() {
        // Lengths around padding/block boundaries: streamed (7-byte chunks)
        // must equal one-shot for every length (internal consistency; the
        // external vectors above pin absolute correctness).
        for len in [
            0usize, 1, 55, 56, 57, 63, 64, 65, 119, 120, 127, 128, 129, 1000,
        ] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let mut h = Sha256::new();
            for chunk in data.chunks(7) {
                h.update(chunk);
            }
            assert_eq!(hex(&h.finalize()), sha256_hex(&data), "len={len}");
        }
    }

    #[test]
    fn map_roundtrip_and_merge() {
        let mut m = ImageMap::new();
        m.record(0, 512, RangeStatus::Good);
        m.record(512, 512, RangeStatus::Good);
        m.record(1024, 512, RangeStatus::Bad);
        m.record(1536, 512, RangeStatus::Good);
        assert_eq!(m.processed(), 2048);
        assert_eq!(m.bad_bytes(), 512);
        let text = m.to_text();
        assert_eq!(text, "0 1024 good\n1024 512 bad\n1536 512 good\n");
        let back = ImageMap::parse(&text).unwrap();
        assert_eq!(back, m);
        back.validate(2048).unwrap();
        assert!(back.validate(1024).is_err());
    }

    #[test]
    fn map_parse_rejects_garbage() {
        assert!(ImageMap::parse("0 512 maybe\n").is_err());
        assert!(ImageMap::parse("x 512 good\n").is_err());
        assert!(ImageMap::parse("0 0 good\n").is_err());
        assert!(ImageMap::parse("0 512 good extra\n").is_err());
        assert!(ImageMap::parse("").unwrap().ranges.is_empty());
    }

    // --- fake devices + temp files ---------------------------------------

    struct FakeDevice {
        data: Vec<u8>,
        bad_sectors: std::collections::HashSet<u64>,
        transient: std::cell::RefCell<std::collections::HashMap<u64, u32>>,
    }

    impl FakeDevice {
        fn new(data: Vec<u8>, bad: &[u64]) -> Self {
            FakeDevice {
                data,
                bad_sectors: bad.iter().copied().collect(),
                transient: std::cell::RefCell::new(std::collections::HashMap::new()),
            }
        }
        fn with_transient(data: Vec<u8>, sector: u64, fails: u32) -> Self {
            let d = FakeDevice::new(data, &[]);
            d.transient.borrow_mut().insert(sector, fails);
            d
        }
    }

    impl ReadOnlyDevice for FakeDevice {
        fn size(&self) -> u64 {
            self.data.len() as u64
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError> {
            let end = offset
                .checked_add(buf.len() as u64)
                .ok_or(DeviceError::OutOfRange {
                    offset,
                    len: buf.len(),
                })?;
            if end > self.data.len() as u64 {
                return Err(DeviceError::OutOfRange {
                    offset,
                    len: buf.len(),
                });
            }
            let first_sector_byte = offset - (offset % 512);
            let mut sector_byte = first_sector_byte;
            while sector_byte < end {
                let sector = sector_byte / 512;
                {
                    let mut t = self.transient.borrow_mut();
                    if let Some(left) = t.get_mut(&sector) {
                        if *left > 0 {
                            *left -= 1;
                            return Err(DeviceError::Io("transient".into()));
                        }
                    }
                }
                if self.bad_sectors.contains(&sector) {
                    return Err(DeviceError::Io("unreadable".into()));
                }
                sector_byte += 512;
            }
            buf.copy_from_slice(&self.data[offset as usize..offset as usize + buf.len()]);
            Ok(())
        }
    }

    fn temp_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mdrs-imaging-{tag}-{}.img", std::process::id()))
    }

    fn test_opts(block_size: usize, map_path: Option<std::path::PathBuf>) -> ImageOpts {
        ImageOpts {
            block_size,
            sector_size: 512,
            sector_retries: 2,
            map_path,
        }
    }

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn copies_good_device_byte_exact() {
        let data = pattern(5000);
        let dev = FakeDevice::new(data.clone(), &[]);
        let path = temp_path("good");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::new();
        let mut seen: Vec<u64> = Vec::new();
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(1024, None),
            &CancelToken::new(),
            &mut |p: Progress| seen.push(p.done),
        )
        .unwrap();
        assert_eq!(report.total, 5000);
        assert_eq!(report.bad_bytes, 0);
        assert_eq!(report.resumed_from, 0);
        assert_eq!(
            map.ranges,
            vec![MapRange {
                offset: 0,
                length: 5000,
                status: RangeStatus::Good
            }]
        );
        assert_eq!(*seen.last().unwrap(), 5000);
        drop(out);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn zero_length_device_images_empty() {
        let dev = FakeDevice::new(vec![], &[]);
        let path = temp_path("zero");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::new();
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(1024, None),
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(report.total, 0);
        assert_eq!(report.bad_bytes, 0);
        drop(out);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn bad_sectors_zero_filled_and_mapped() {
        let data = pattern(4096);
        let dev = FakeDevice::new(data.clone(), &[2, 5]);
        let path = temp_path("bad");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::new();
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(4096, None),
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(report.bad_bytes, 1024);
        assert_eq!(
            report.bad_ranges,
            vec![
                MapRange {
                    offset: 1024,
                    length: 512,
                    status: RangeStatus::Bad
                },
                MapRange {
                    offset: 2560,
                    length: 512,
                    status: RangeStatus::Bad
                },
            ]
        );
        drop(out);
        let got = std::fs::read(&path).unwrap();
        let mut expect = data.clone();
        expect[1024..1536].fill(0);
        expect[2560..3072].fill(0);
        assert_eq!(got, expect);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn transient_sector_failures_recover_within_retries() {
        let data = pattern(2048);
        // Sector 1 fails twice (block read + first retry), third attempt works.
        let dev = FakeDevice::with_transient(data.clone(), 1, 2);
        let path = temp_path("transient");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::new();
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(2048, None),
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(report.bad_bytes, 0);
        drop(out);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn resume_after_interruption_continues_from_map() {
        let data = pattern(8192);
        let dev = FakeDevice::new(data.clone(), &[]);
        let path = temp_path("resume");
        let map_path = temp_path("resume-map");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&map_path);
        let opts = test_opts(1024, Some(map_path.clone()));
        {
            let mut out = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let mut map = ImageMap::new();
            let mut calls = 0u32;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                image_device(
                    &dev,
                    &mut out,
                    &mut map,
                    &opts,
                    &CancelToken::new(),
                    &mut |_| {
                        calls += 1;
                        if calls == 2 {
                            panic!("simulated interruption");
                        }
                    },
                )
            }));
            assert!(result.is_err());
        }
        // Map on disk covers the first two blocks; image is full-sized.
        let saved = ImageMap::load(&map_path).unwrap();
        assert_eq!(saved.processed(), 2048);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 8192);
        // Resume: completes, bytes exact, reports resumed_from.
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::load(&map_path).unwrap();
        let mut first_done = 0u64;
        let mut seen_first = false;
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &opts,
            &CancelToken::new(),
            &mut |p: Progress| {
                if !seen_first {
                    seen_first = true;
                    first_done = p.done;
                }
            },
        )
        .unwrap();
        assert_eq!(report.resumed_from, 2048);
        assert_eq!(first_done, 3072);
        assert_eq!(report.bad_bytes, 0);
        drop(out);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&map_path).ok();
    }

    #[test]
    fn resume_rejects_size_mismatch_and_tamper_fails_verify() {
        let data = pattern(2048);
        let dev = FakeDevice::new(data.clone(), &[]);
        let path = temp_path("mismatch");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        out.set_len(2048).unwrap();
        let mut map = ImageMap {
            ranges: vec![MapRange {
                offset: 0,
                length: 1024,
                status: RangeStatus::Good,
            }],
        };
        // Truncate the output: resume state no longer matches the map.
        out.set_len(512).unwrap();
        let err = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(1024, None),
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, ImageError::Invalid(_)), "{err:?}");
        drop(out);

        // Tampered output fails SHA-256 verification of good ranges.
        let path2 = temp_path("tamper");
        let _ = std::fs::remove_file(&path2);
        let mut out2 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path2)
            .unwrap();
        let mut map2 = ImageMap::new();
        image_device(
            &dev,
            &mut out2,
            &mut map2,
            &test_opts(1024, None),
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap();
        out2.seek(SeekFrom::Start(10)).unwrap();
        out2.write_all(&[0xFF]).unwrap();
        out2.flush().unwrap();
        let verdict = verify_image(&dev, &mut out2, &map2, 2048);
        assert_eq!(verdict, Err(ImageError::IntegrityMismatch));
        drop(out2);
        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&path2).ok();
    }

    #[test]
    fn cancel_before_start_writes_nothing() {
        let dev = FakeDevice::new(pattern(4096), &[]);
        let path = temp_path("cancel0");
        let _ = std::fs::remove_file(&path);
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::new();
        let token = CancelToken::new();
        token.cancel();
        let err = image_device(
            &dev,
            &mut out,
            &mut map,
            &test_opts(1024, None),
            &token,
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err, ImageError::Cancelled);
        assert!(map.ranges.is_empty());
        drop(out);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn cancel_mid_imaging_then_resume_completes() {
        let data = pattern(8192);
        let dev = FakeDevice::new(data.clone(), &[]);
        let path = temp_path("cancelmid");
        let map_path = temp_path("cancelmid-map");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&map_path);
        let opts = test_opts(1024, Some(map_path.clone()));
        let token = CancelToken::new();
        let token2 = token.clone();
        let mut progress_seen: Vec<u64> = Vec::new();
        {
            let mut out = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let mut map = ImageMap::new();
            let err = image_device(
                &dev,
                &mut out,
                &mut map,
                &opts,
                &token,
                &mut |p: Progress| {
                    progress_seen.push(p.done);
                    if p.done >= 2048 {
                        token2.cancel();
                    }
                },
            )
            .unwrap_err();
            assert_eq!(err, ImageError::Cancelled);
            // Map saved on disk covers exactly the completed prefix.
            assert_eq!(ImageMap::load(&map_path).unwrap().processed(), 2048);
        }
        assert!(
            progress_seen.windows(2).all(|w| w[0] <= w[1]),
            "{progress_seen:?}"
        );
        // Resume with a fresh token to byte-exact completion.
        let mut out = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut map = ImageMap::load(&map_path).unwrap();
        let mut dones: Vec<u64> = Vec::new();
        let report = image_device(
            &dev,
            &mut out,
            &mut map,
            &opts,
            &CancelToken::new(),
            &mut |p: Progress| dones.push(p.done),
        )
        .unwrap();
        assert_eq!(report.resumed_from, 2048);
        assert_eq!(report.bad_bytes, 0);
        assert!(dones.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*dones.last().unwrap(), 8192);
        drop(out);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&map_path).ok();
    }

    #[test]
    fn imaging_on_512kib_stack_thread() {
        let data = pattern(3000);
        let dev = FakeDevice::new(data.clone(), &[]);
        let path = temp_path("smallstack");
        let _ = std::fs::remove_file(&path);
        let path2 = path.clone();
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || -> Result<Vec<u8>, String> {
                let mut out = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(&path2)
                    .map_err(|e| e.to_string())?;
                let mut map = ImageMap::new();
                let opts = ImageOpts {
                    block_size: 1024,
                    sector_size: 512,
                    sector_retries: 2,
                    map_path: None,
                };
                image_device(
                    &dev,
                    &mut out,
                    &mut map,
                    &opts,
                    &CancelToken::new(),
                    &mut NoopSink,
                )
                .map_err(|e| e.to_string())?;
                std::fs::read(&path2).map_err(|e| e.to_string())
            })
            .expect("spawn");
        let got = handle.join().expect("thread panicked").unwrap();
        assert_eq!(got, data);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn map_validate_rejects_gaps() {
        let m = ImageMap {
            ranges: vec![MapRange {
                offset: 512,
                length: 512,
                status: RangeStatus::Good,
            }],
        };
        assert!(m.validate(2048).is_err());
    }
}
