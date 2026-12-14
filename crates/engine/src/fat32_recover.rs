//! FAT32 cluster chain following and content extraction. Input is untrusted.

use crate::control::{CancelToken, Control, NoopSink, Progress};
use crate::fat32::Fat32BootSector;
use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;
use std::io::Write;

#[derive(Debug, PartialEq, Eq)]
pub enum RecoverError {
    Device(DeviceError),
    Geometry,
    InvalidCluster(u64),
    BadClusterInChain(u32),
    ChainLoop,
    ChainTooShort,
    SizeTooLarge,
    Output(String),
    Cancelled,
}

impl fmt::Display for RecoverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecoverError::Device(e) => write!(f, "device: {e}"),
            RecoverError::Geometry => write!(f, "invalid volume geometry"),
            RecoverError::InvalidCluster(c) => write!(f, "invalid cluster {c}"),
            RecoverError::BadClusterInChain(c) => write!(f, "bad cluster marker after {c}"),
            RecoverError::ChainLoop => write!(f, "cluster chain loops or is too long"),
            RecoverError::ChainTooShort => write!(f, "chain shorter than file size"),
            RecoverError::SizeTooLarge => write!(f, "file size exceeds volume"),
            RecoverError::Cancelled => write!(f, "cancelled"),
            RecoverError::Output(m) => write!(f, "output: {m}"),
        }
    }
}

impl std::error::Error for RecoverError {}

impl From<DeviceError> for RecoverError {
    fn from(e: DeviceError) -> Self {
        RecoverError::Device(e)
    }
}

struct Geometry {
    fat_start: u64,
    fat_bytes: u64,
    data_start: u64,
    cluster_bytes: u64,
    cluster_count: u32,
}

fn geometry(bs: &Fat32BootSector) -> Result<Geometry, RecoverError> {
    let bps = bs.bytes_per_sector as u64;
    let spc = bs.sectors_per_cluster as u64;
    if bps == 0 || spc == 0 {
        return Err(RecoverError::Geometry);
    }
    let fat_sectors = (bs.num_fats as u64)
        .checked_mul(bs.fat_size_sectors as u64)
        .ok_or(RecoverError::Geometry)?;
    let meta = (bs.reserved_sectors as u64)
        .checked_add(fat_sectors)
        .ok_or(RecoverError::Geometry)?;
    let data_sectors = (bs.total_sectors as u64)
        .checked_sub(meta)
        .ok_or(RecoverError::Geometry)?;
    Ok(Geometry {
        fat_start: bs.reserved_sectors as u64 * bps,
        fat_bytes: bs.fat_size_sectors as u64 * bps,
        data_start: meta * bps,
        cluster_bytes: bps * spc,
        cluster_count: (data_sectors / spc) as u32,
    })
}

fn cluster_offset(g: &Geometry, c: u32) -> Result<u64, RecoverError> {
    if c < 2 || c as u64 > g.cluster_count as u64 + 1 {
        return Err(RecoverError::InvalidCluster(u64::from(c)));
    }
    Ok(g.data_start + (c as u64 - 2) * g.cluster_bytes)
}

fn read_fat_entry(dev: &dyn ReadOnlyDevice, g: &Geometry, c: u32) -> Result<u32, RecoverError> {
    let rel = c as u64 * 4;
    if rel + 4 > g.fat_bytes {
        return Err(RecoverError::InvalidCluster(u64::from(c)));
    }
    let mut b = [0u8; 4];
    dev.read_at(g.fat_start + rel, &mut b)?;
    Ok(u32::from_le_bytes(b) & 0x0FFF_FFFF)
}

/// Read one whole cluster. Used for directory walking.
pub fn read_cluster(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    c: u32,
) -> Result<Vec<u8>, RecoverError> {
    let g = geometry(bs)?;
    let off = cluster_offset(&g, c)?;
    let mut buf = vec![0u8; g.cluster_bytes as usize];
    dev.read_at(off, &mut buf)?;
    Ok(buf)
}

/// Follow the FAT chain from `first`. Bounded by the number of clusters in the volume.
pub fn follow_chain(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    first: u32,
) -> Result<Vec<u32>, RecoverError> {
    let g = geometry(bs)?;
    let mut chain = Vec::new();
    let mut c = first;
    loop {
        cluster_offset(&g, c)?;
        if chain.len() as u64 >= g.cluster_count as u64 {
            return Err(RecoverError::ChainLoop);
        }
        chain.push(c);
        match read_fat_entry(dev, &g, c)? {
            0x0FFF_FFF8..=0x0FFF_FFFF => break,
            0x0FFF_FFF7 => return Err(RecoverError::BadClusterInChain(c)),
            next => c = next,
        }
    }
    Ok(chain)
}

fn copy_clusters(
    dev: &dyn ReadOnlyDevice,
    g: &Geometry,
    clusters: impl Iterator<Item = u32>,
    size: u64,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    let mut buf = vec![0u8; g.cluster_bytes as usize];
    let mut remaining = size;
    for c in clusters {
        if control.token.is_cancelled() {
            return Err(RecoverError::Cancelled);
        }
        if remaining == 0 {
            break;
        }
        let n = remaining.min(g.cluster_bytes) as usize;
        let off = cluster_offset(g, c)?;
        dev.read_at(off, &mut buf[..n])?;
        out.write_all(&buf[..n])
            .map_err(|e| RecoverError::Output(e.to_string()))?;
        remaining -= n as u64;
        control.progress(Progress {
            stage: "recover",
            done: size - remaining,
            total: size,
            bad_bytes: 0,
        });
    }
    Ok(size - remaining)
}

/// Live file: follows the real FAT chain. Returns bytes written.
pub fn recover_live(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    first: u64,
    size: u32,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_live_with_control(
        dev,
        bs,
        first,
        size,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

/// Live file extraction, cooperatively cancellable between clusters.
pub fn recover_live_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    first: u64,
    size: u32,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    if size == 0 {
        return Ok(0);
    }
    let g = geometry(bs)?;
    let size = size as u64;
    if size > g.cluster_count as u64 * g.cluster_bytes {
        return Err(RecoverError::SizeTooLarge);
    }
    let first = u32::try_from(first).map_err(|_| RecoverError::InvalidCluster(first))?;
    let chain = follow_chain(dev, bs, first)?;
    let need = size.div_ceil(g.cluster_bytes);
    if (chain.len() as u64) < need {
        return Err(RecoverError::ChainTooShort);
    }
    copy_clusters(dev, &g, chain.into_iter(), size, out, control)
}

/// Deleted file: BEST EFFORT ONLY. The FAT chain is gone after deletion, so this
/// assumes the clusters are contiguous. The result may be wrong if clusters were
/// reused or the file was fragmented. It must never be reported as verified.
pub fn recover_deleted_contiguous_guess(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    first: u64,
    size: u32,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_deleted_with_control(
        dev,
        bs,
        first,
        size,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_deleted_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &Fat32BootSector,
    first: u64,
    size: u32,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    if size == 0 {
        return Ok(0);
    }
    let g = geometry(bs)?;
    let size = size as u64;
    if size > g.cluster_count as u64 * g.cluster_bytes {
        return Err(RecoverError::SizeTooLarge);
    }
    let need = size.div_ceil(g.cluster_bytes);
    let last = first
        .checked_add(need - 1)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(RecoverError::InvalidCluster(first))?;
    let first = u32::try_from(first).map_err(|_| RecoverError::InvalidCluster(first))?;
    cluster_offset(&g, first)?;
    cluster_offset(&g, last)?;
    copy_clusters(dev, &g, first..=last, size, out, control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fat32::parse_boot_sector;
    use mdrs_ports::MemoryDevice;

    const BPS: usize = 512;
    const EOC: u32 = 0x0FFF_FFFF;

    // 100 sectors, 1 sector/cluster, 32 reserved, 2 FATs of 1 sector.
    // Data starts at sector 34; valid clusters are 2..=67.
    fn image() -> Vec<u8> {
        let total = 100usize;
        let mut v = vec![0u8; total * BPS];
        v[11..13].copy_from_slice(&512u16.to_le_bytes());
        v[13] = 1;
        v[14..16].copy_from_slice(&32u16.to_le_bytes());
        v[16] = 2;
        v[32..36].copy_from_slice(&(total as u32).to_le_bytes());
        v[36..40].copy_from_slice(&1u32.to_le_bytes());
        v[44..48].copy_from_slice(&2u32.to_le_bytes());
        v[82..90].copy_from_slice(b"FAT32   ");
        v[510] = 0x55;
        v[511] = 0xAA;
        v
    }

    fn set_fat(v: &mut [u8], c: usize, val: u32) {
        let o = 32 * BPS + c * 4;
        v[o..o + 4].copy_from_slice(&val.to_le_bytes());
    }

    fn coff(c: usize) -> usize {
        34 * BPS + (c - 2) * BPS
    }

    fn open(v: Vec<u8>) -> (MemoryDevice, Fat32BootSector) {
        let dev = MemoryDevice::new(v);
        let bs = parse_boot_sector(&dev).unwrap();
        (dev, bs)
    }

    #[test]
    fn recovers_fragmented_live_file() {
        let mut v = image();
        v[coff(3)..coff(3) + BPS].fill(b'A');
        v[coff(5)..coff(5) + BPS].fill(b'B');
        set_fat(&mut v, 3, 5);
        set_fat(&mut v, 5, EOC);
        let (dev, bs) = open(v);
        let mut out = Vec::new();
        let n = recover_live(&dev, &bs, 3, 600, &mut out).unwrap();
        let mut expected = vec![b'A'; 512];
        expected.extend(vec![b'B'; 88]);
        assert_eq!(n, 600);
        assert_eq!(out, expected);
    }

    #[test]
    fn recovers_deleted_contiguous_guess() {
        let mut v = image();
        for (i, b) in v[coff(10)..coff(10) + 1024].iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        let expected = v[coff(10)..coff(10) + 700].to_vec();
        let (dev, bs) = open(v);
        let mut out = Vec::new();
        let n = recover_deleted_contiguous_guess(&dev, &bs, 10, 700, &mut out).unwrap();
        assert_eq!(n, 700);
        assert_eq!(out, expected);
    }

    #[test]
    fn detects_chain_loop() {
        let mut v = image();
        set_fat(&mut v, 3, 4);
        set_fat(&mut v, 4, 3);
        let (dev, bs) = open(v);
        assert_eq!(follow_chain(&dev, &bs, 3), Err(RecoverError::ChainLoop));
    }

    #[test]
    fn rejects_bad_cluster_marker() {
        let mut v = image();
        set_fat(&mut v, 3, 0x0FFF_FFF7);
        let (dev, bs) = open(v);
        assert_eq!(
            follow_chain(&dev, &bs, 3),
            Err(RecoverError::BadClusterInChain(3))
        );
    }

    #[test]
    fn rejects_out_of_range_and_free_links() {
        let mut v = image();
        set_fat(&mut v, 3, 5000);
        set_fat(&mut v, 4, 0);
        let (dev, bs) = open(v);
        assert_eq!(
            follow_chain(&dev, &bs, 3),
            Err(RecoverError::InvalidCluster(5000))
        );
        assert_eq!(
            follow_chain(&dev, &bs, 4),
            Err(RecoverError::InvalidCluster(0))
        );
    }

    #[test]
    fn rejects_chain_shorter_than_size() {
        let mut v = image();
        set_fat(&mut v, 3, EOC);
        let (dev, bs) = open(v);
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs, 3, 1000, &mut out),
            Err(RecoverError::ChainTooShort)
        );
    }

    #[test]
    fn rejects_hostile_size() {
        let (dev, bs) = open(image());
        let mut out = Vec::new();
        assert_eq!(
            recover_deleted_contiguous_guess(&dev, &bs, 10, 10_000_000, &mut out),
            Err(RecoverError::SizeTooLarge)
        );
        assert!(out.is_empty());
    }

    #[test]
    fn random_fat_never_panics() {
        let mut v = image();
        let mut x: u64 = 0xDEAD_BEEF_CAFE_F00D;
        for b in v[32 * BPS..33 * BPS].iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        let (dev, bs) = open(v);
        for start in 0..200u32 {
            let _ = follow_chain(&dev, &bs, start);
            let mut out = Vec::new();
            let _ = recover_live(&dev, &bs, u64::from(start), 5000, &mut out);
        }
    }

    #[test]
    fn cancelled_token_aborts_live_recovery() {
        let mut v = image();
        v[coff(5)..coff(5) + BPS].fill(b'A');
        set_fat(&mut v, 5, EOC);
        let (dev, bs) = open(v);
        let token = crate::control::CancelToken::new();
        token.cancel();
        let mut out: Vec<u8> = Vec::new();
        let err = recover_live_with_control(
            &dev,
            &bs,
            5,
            512,
            &mut out,
            &mut Control::new(&token, &mut crate::control::NoopSink),
        )
        .unwrap_err();
        assert_eq!(err, RecoverError::Cancelled);
        assert!(out.is_empty());
    }
}
