//! FAT32 boot sector parser. Treats all input as untrusted.

use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum Fat32Error {
    Device(DeviceError),
    BadSignature,
    Invalid(&'static str),
}

impl fmt::Display for Fat32Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fat32Error::Device(e) => write!(f, "device: {e}"),
            Fat32Error::BadSignature => write!(f, "missing 0x55AA boot signature"),
            Fat32Error::Invalid(w) => write!(f, "invalid boot sector field: {w}"),
        }
    }
}

impl std::error::Error for Fat32Error {}

impl From<DeviceError> for Fat32Error {
    fn from(e: DeviceError) -> Self {
        Fat32Error::Device(e)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fat32BootSector {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub reserved_sectors: u16,
    pub num_fats: u8,
    pub total_sectors: u32,
    pub fat_size_sectors: u32,
    pub root_cluster: u32,
}

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn parse_boot_sector(dev: &dyn ReadOnlyDevice) -> Result<Fat32BootSector, Fat32Error> {
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b)?;

    if b[510] != 0x55 || b[511] != 0xAA {
        return Err(Fat32Error::BadSignature);
    }

    let bps = le16(&b, 11);
    if !(512..=4096).contains(&bps) || !bps.is_power_of_two() {
        return Err(Fat32Error::Invalid("bytes_per_sector"));
    }
    let spc = b[13];
    if spc == 0 || !spc.is_power_of_two() {
        return Err(Fat32Error::Invalid("sectors_per_cluster"));
    }
    let reserved = le16(&b, 14);
    if reserved == 0 {
        return Err(Fat32Error::Invalid("reserved_sectors"));
    }
    let fats = b[16];
    if fats == 0 {
        return Err(Fat32Error::Invalid("num_fats"));
    }
    if le16(&b, 17) != 0 {
        return Err(Fat32Error::Invalid("root_entries (must be 0 on FAT32)"));
    }
    let total = le32(&b, 32);
    if total == 0 {
        return Err(Fat32Error::Invalid("total_sectors"));
    }
    let fat_size = le32(&b, 36);
    if fat_size == 0 {
        return Err(Fat32Error::Invalid("fat_size"));
    }
    let root = le32(&b, 44);
    if root < 2 {
        return Err(Fat32Error::Invalid("root_cluster"));
    }
    if &b[82..90] != b"FAT32   " {
        return Err(Fat32Error::Invalid("fs_type_label"));
    }
    let meta = reserved as u64 + fats as u64 * fat_size as u64;
    if meta > total as u64 {
        return Err(Fat32Error::Invalid("metadata larger than volume"));
    }

    Ok(Fat32BootSector {
        bytes_per_sector: bps,
        sectors_per_cluster: spc,
        reserved_sectors: reserved,
        num_fats: fats,
        total_sectors: total,
        fat_size_sectors: fat_size,
        root_cluster: root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;

    fn valid() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13] = 8;
        b[14..16].copy_from_slice(&32u16.to_le_bytes());
        b[16] = 2;
        b[32..36].copy_from_slice(&1_000_000u32.to_le_bytes());
        b[36..40].copy_from_slice(&1000u32.to_le_bytes());
        b[44..48].copy_from_slice(&2u32.to_le_bytes());
        b[82..90].copy_from_slice(b"FAT32   ");
        b[510] = 0x55;
        b[511] = 0xAA;
        b
    }

    fn parse(v: Vec<u8>) -> Result<Fat32BootSector, Fat32Error> {
        parse_boot_sector(&MemoryDevice::new(v))
    }

    #[test]
    fn parses_valid() {
        let s = parse(valid()).unwrap();
        assert_eq!(s.bytes_per_sector, 512);
        assert_eq!(s.sectors_per_cluster, 8);
        assert_eq!(s.root_cluster, 2);
    }

    #[test]
    fn rejects_bad_signature() {
        let mut v = valid();
        v[510] = 0;
        assert_eq!(parse(v), Err(Fat32Error::BadSignature));
    }

    #[test]
    fn rejects_zero_bytes_per_sector() {
        let mut v = valid();
        v[11] = 0;
        v[12] = 0;
        assert!(matches!(parse(v), Err(Fat32Error::Invalid(_))));
    }

    #[test]
    fn rejects_non_power_of_two_cluster() {
        let mut v = valid();
        v[13] = 3;
        assert!(matches!(parse(v), Err(Fat32Error::Invalid(_))));
    }

    #[test]
    fn rejects_metadata_larger_than_volume() {
        let mut v = valid();
        v[32..36].copy_from_slice(&100u32.to_le_bytes());
        assert!(matches!(parse(v), Err(Fat32Error::Invalid(_))));
    }

    #[test]
    fn rejects_too_small_device() {
        assert!(matches!(parse(vec![0; 100]), Err(Fat32Error::Device(_))));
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
            v[510] = 0x55;
            v[511] = 0xAA;
            let _ = parse(v);
        }
    }
}
