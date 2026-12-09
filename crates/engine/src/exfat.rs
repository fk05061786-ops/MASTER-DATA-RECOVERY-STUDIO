//! exFAT boot sector parser. Treats all input as untrusted.

use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum ExFatError {
    Device(DeviceError),
    BadSignature,
    Invalid(&'static str),
}

impl fmt::Display for ExFatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExFatError::Device(e) => write!(f, "device: {e}"),
            ExFatError::BadSignature => write!(f, "missing EXFAT signature or 0x55AA"),
            ExFatError::Invalid(w) => write!(f, "invalid boot sector field: {w}"),
        }
    }
}

impl std::error::Error for ExFatError {}

impl From<DeviceError> for ExFatError {
    fn from(e: DeviceError) -> Self {
        ExFatError::Device(e)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExFatBootSector {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u32,
    pub fat_offset: u32,
    pub fat_length: u32,
    pub cluster_heap_offset: u32,
    pub cluster_count: u32,
    pub root_cluster: u32,
    pub total_sectors: u64,
    pub partition_offset: u64,
}

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn le64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

pub fn parse_boot_sector(dev: &dyn ReadOnlyDevice) -> Result<ExFatBootSector, ExFatError> {
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b)?;

    if &b[3..11] != b"EXFAT   " {
        return Err(ExFatError::BadSignature);
    }
    if b[510] != 0x55 || b[511] != 0xAA {
        return Err(ExFatError::BadSignature);
    }
    // Bytes 11..64 must be zero per exFAT layout.
    if b[11..64].iter().any(|&x| x != 0) {
        return Err(ExFatError::Invalid("reserved region must be zero"));
    }

    let bps_shift = b[108];
    if !(9..=12).contains(&bps_shift) {
        return Err(ExFatError::Invalid("bytes_per_sector_shift"));
    }
    let spc_shift = b[109];
    // Cluster size cap: 32 MiB (2^25) — keeps shifts small enough for u32 math.
    if u16::from(bps_shift) + u16::from(spc_shift) > 25 {
        return Err(ExFatError::Invalid("cluster size exceeds 32MiB"));
    }
    let bytes_per_sector = 1u16 << bps_shift;
    let sectors_per_cluster = 1u32 << spc_shift;

    if b[110] != 1 {
        return Err(ExFatError::Invalid("number_of_fats must be 1"));
    }

    let total_sectors = le64(&b, 72);
    if total_sectors == 0 {
        return Err(ExFatError::Invalid("volume_length"));
    }
    let fat_offset = le32(&b, 80);
    let fat_length = le32(&b, 84);
    if fat_offset == 0 || fat_length == 0 {
        return Err(ExFatError::Invalid("fat_offset/fat_length"));
    }
    let cluster_heap_offset = le32(&b, 88);
    let cluster_count = le32(&b, 92);
    if cluster_count == 0 {
        return Err(ExFatError::Invalid("cluster_count"));
    }
    let root_cluster = le32(&b, 96);
    // Clusters are numbered from 2 through cluster_count+1.
    if root_cluster < 2 || root_cluster > cluster_count.saturating_add(1) {
        return Err(ExFatError::Invalid("first_cluster_of_root_directory"));
    }

    let fat_end = (fat_offset as u64).checked_add(fat_length as u64);
    let fat_end = match fat_end {
        Some(v) => v,
        None => return Err(ExFatError::Invalid("fat region overflow")),
    };
    if (cluster_heap_offset as u64) < fat_end {
        return Err(ExFatError::Invalid("cluster heap before end of FAT"));
    }
    if total_sectors <= cluster_heap_offset as u64 {
        return Err(ExFatError::Invalid("volume shorter than cluster heap"));
    }

    // Heap must fit cluster_count sectors (each at least one sector).
    let heap_sectors = (cluster_count as u64)
        .checked_mul(sectors_per_cluster as u64)
        .ok_or(ExFatError::Invalid("cluster heap size overflow"))?;
    let heap_end = (cluster_heap_offset as u64)
        .checked_add(heap_sectors)
        .ok_or(ExFatError::Invalid("cluster heap end overflow"))?;
    if heap_end > total_sectors {
        return Err(ExFatError::Invalid("cluster heap larger than volume"));
    }

    Ok(ExFatBootSector {
        bytes_per_sector,
        sectors_per_cluster,
        fat_offset,
        fat_length,
        cluster_heap_offset,
        cluster_count,
        root_cluster,
        total_sectors,
        partition_offset: le64(&b, 64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;

    fn valid() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[3..11].copy_from_slice(b"EXFAT   ");
        // partition_offset @64 = 0
        b[72..80].copy_from_slice(&100_000u64.to_le_bytes()); // volume_length
        b[80..84].copy_from_slice(&24u32.to_le_bytes()); // fat_offset
        b[84..88].copy_from_slice(&1u32.to_le_bytes()); // fat_length
        b[88..92].copy_from_slice(&32u32.to_le_bytes()); // cluster_heap_offset
        b[92..96].copy_from_slice(&1000u32.to_le_bytes()); // cluster_count
        b[96..100].copy_from_slice(&2u32.to_le_bytes()); // root_cluster
        b[104..106].copy_from_slice(&0x0100u16.to_le_bytes()); // revision 1.00
        b[108] = 9; // 512-byte sectors
        b[109] = 0; // 1 sector/cluster
        b[110] = 1; // one FAT
        b[510] = 0x55;
        b[511] = 0xAA;
        b
    }

    fn parse(v: Vec<u8>) -> Result<ExFatBootSector, ExFatError> {
        parse_boot_sector(&MemoryDevice::new(v))
    }

    #[test]
    fn parses_valid() {
        let s = parse(valid()).unwrap();
        assert_eq!(s.bytes_per_sector, 512);
        assert_eq!(s.sectors_per_cluster, 1);
        assert_eq!(s.root_cluster, 2);
        assert_eq!(s.cluster_count, 1000);
        assert_eq!(s.total_sectors, 100_000);
    }

    #[test]
    fn rejects_missing_exfat_magic() {
        let mut v = valid();
        v[3] = b'X';
        assert_eq!(parse(v), Err(ExFatError::BadSignature));
    }

    #[test]
    fn rejects_bad_55aa() {
        let mut v = valid();
        v[510] = 0;
        assert_eq!(parse(v), Err(ExFatError::BadSignature));
    }

    #[test]
    fn rejects_nonzero_reserved() {
        let mut v = valid();
        v[20] = 1;
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_bad_bps_shift() {
        let mut v = valid();
        v[108] = 8;
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_cluster_too_large() {
        let mut v = valid();
        v[108] = 12;
        v[109] = 20; // 12+20 > 25
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_two_fats() {
        let mut v = valid();
        v[110] = 2;
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_root_cluster_out_of_range() {
        let mut v = valid();
        v[96..100].copy_from_slice(&2000u32.to_le_bytes()); // > cluster_count+1
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_heap_before_fat_end() {
        let mut v = valid();
        v[88..92].copy_from_slice(&20u32.to_le_bytes()); // < fat_offset+fat_length
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_heap_larger_than_volume() {
        let mut v = valid();
        v[72..80].copy_from_slice(&40u64.to_le_bytes()); // shorter than heap
        assert!(matches!(parse(v), Err(ExFatError::Invalid(_))));
    }

    #[test]
    fn rejects_too_small_device() {
        assert!(matches!(parse(vec![0; 100]), Err(ExFatError::Device(_))));
    }

    #[test]
    fn garbage_never_panics() {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..2000 {
            let mut v = vec![0u8; 512];
            for byte in v.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *byte = x as u8;
            }
            v[3..11].copy_from_slice(b"EXFAT   ");
            v[510] = 0x55;
            v[511] = 0xAA;
            let _ = parse(v);
        }
    }
}
