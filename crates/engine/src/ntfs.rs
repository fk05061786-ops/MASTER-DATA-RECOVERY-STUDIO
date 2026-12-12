//! NTFS boot sector parser. Treats all input as untrusted.

use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum NtfsError {
    Device(DeviceError),
    Cancelled,
    BadSignature,
    Invalid(&'static str),
}

impl fmt::Display for NtfsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NtfsError::Cancelled => write!(f, "cancelled"),
            NtfsError::Device(e) => write!(f, "device: {e}"),
            NtfsError::BadSignature => write!(f, "missing NTFS signature or 0x55AA"),
            NtfsError::Invalid(w) => write!(f, "invalid boot sector field: {w}"),
        }
    }
}

impl std::error::Error for NtfsError {}

impl From<DeviceError> for NtfsError {
    fn from(e: DeviceError) -> Self {
        NtfsError::Device(e)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct NtfsBootSector {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u32,
    pub cluster_size: u32,
    pub total_sectors: u64,
    pub mft_lcn: u64,
    pub mftmirr_lcn: u64,
    pub mft_record_size: u32,
}

pub(crate) fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

pub(crate) fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub(crate) fn le64(b: &[u8], o: usize) -> u64 {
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

pub fn parse_boot_sector(dev: &dyn ReadOnlyDevice) -> Result<NtfsBootSector, NtfsError> {
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b)?;

    if &b[3..11] != b"NTFS    " {
        return Err(NtfsError::BadSignature);
    }
    if b[510] != 0x55 || b[511] != 0xAA {
        return Err(NtfsError::BadSignature);
    }

    let bps = le16(&b, 0x0B);
    if !(512..=4096).contains(&bps) || !bps.is_power_of_two() {
        return Err(NtfsError::Invalid("bytes_per_sector"));
    }
    let spc_raw = b[0x0D];
    if spc_raw == 0 || !spc_raw.is_power_of_two() {
        return Err(NtfsError::Invalid("sectors_per_cluster"));
    }
    let sectors_per_cluster = u32::from(spc_raw);
    // bps <= 4096 and spc <= 128, so the product always fits u32.
    let cluster_size = u32::from(bps) * sectors_per_cluster;

    let total_sectors = le64(&b, 0x28);
    if total_sectors == 0 {
        return Err(NtfsError::Invalid("total_sectors"));
    }
    let total_clusters = total_sectors / u64::from(sectors_per_cluster);
    if total_clusters == 0 {
        return Err(NtfsError::Invalid("total_clusters"));
    }

    let mft_lcn = le64(&b, 0x30);
    if mft_lcn == 0 || mft_lcn >= total_clusters {
        return Err(NtfsError::Invalid("mft_lcn"));
    }
    let mftmirr_lcn = le64(&b, 0x38);
    if mftmirr_lcn >= total_clusters {
        return Err(NtfsError::Invalid("mftmirr_lcn"));
    }

    // Clusters per MFT record: positive = count, negative = 2^-n bytes.
    let cpr = b[0x40] as i8;
    if cpr == 0 {
        return Err(NtfsError::Invalid("clusters_per_mft_record"));
    }
    let mft_record_size = if cpr > 0 {
        cluster_size * (cpr as u32)
    } else {
        let exp = i32::from(cpr).unsigned_abs();
        // Cap before shifting so 1u32 << exp can never panic or exceed 64 KiB.
        if exp > 16 {
            return Err(NtfsError::Invalid("clusters_per_mft_record"));
        }
        1u32 << exp
    };
    if !(512..=65536).contains(&mft_record_size) {
        return Err(NtfsError::Invalid("mft_record_size"));
    }

    Ok(NtfsBootSector {
        bytes_per_sector: bps,
        sectors_per_cluster,
        cluster_size,
        total_sectors,
        mft_lcn,
        mftmirr_lcn,
        mft_record_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;

    fn valid() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[3..11].copy_from_slice(b"NTFS    ");
        b[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        b[0x0D] = 1;
        b[0x28..0x30].copy_from_slice(&256u64.to_le_bytes());
        b[0x30..0x38].copy_from_slice(&100u64.to_le_bytes()); // mft_lcn
        b[0x38..0x40].copy_from_slice(&4u64.to_le_bytes()); // mftmirr_lcn
        b[0x40] = 2; // 2 * 512 = 1024-byte records
        b[510] = 0x55;
        b[511] = 0xAA;
        b
    }

    fn parse(v: Vec<u8>) -> Result<NtfsBootSector, NtfsError> {
        parse_boot_sector(&MemoryDevice::new(v))
    }

    #[test]
    fn parses_valid() {
        let s = parse(valid()).unwrap();
        assert_eq!(s.bytes_per_sector, 512);
        assert_eq!(s.sectors_per_cluster, 1);
        assert_eq!(s.cluster_size, 512);
        assert_eq!(s.total_sectors, 256);
        assert_eq!(s.mft_lcn, 100);
        assert_eq!(s.mftmirr_lcn, 4);
        assert_eq!(s.mft_record_size, 1024);
    }

    #[test]
    fn parses_max_cluster_and_negative_record() {
        let mut v = valid();
        v[0x0B..0x0D].copy_from_slice(&4096u16.to_le_bytes());
        v[0x0D] = 128; // 512 KiB cluster
        v[0x28..0x30].copy_from_slice(&u64::MAX.to_le_bytes());
        v[0x40] = (-9i8) as u8; // 2^9 = 512-byte records
        let s = parse(v).unwrap();
        assert_eq!(s.cluster_size, 4096 * 128);
        assert_eq!(s.mft_record_size, 512);
    }

    #[test]
    fn rejects_missing_ntfs_magic() {
        let mut v = valid();
        v[3] = b'X';
        assert_eq!(parse(v), Err(NtfsError::BadSignature));
    }

    #[test]
    fn rejects_bad_55aa() {
        let mut v = valid();
        v[510] = 0;
        assert_eq!(parse(v), Err(NtfsError::BadSignature));
    }

    #[test]
    fn rejects_bad_bytes_per_sector() {
        for bps in [0u16, 100, 256, 8192] {
            let mut v = valid();
            v[0x0B..0x0D].copy_from_slice(&bps.to_le_bytes());
            assert!(matches!(parse(v), Err(NtfsError::Invalid(_))), "bps={bps}");
        }
    }

    #[test]
    fn rejects_bad_sectors_per_cluster() {
        for spc in [0u8, 3, 5] {
            let mut v = valid();
            v[0x0D] = spc;
            assert!(matches!(parse(v), Err(NtfsError::Invalid(_))), "spc={spc}");
        }
    }

    #[test]
    fn rejects_zero_total_sectors() {
        let mut v = valid();
        v[0x28..0x30].copy_from_slice(&0u64.to_le_bytes());
        assert!(matches!(parse(v), Err(NtfsError::Invalid(_))));
    }

    #[test]
    fn rejects_mft_lcn_out_of_range() {
        for lcn in [0u64, 256, u64::MAX] {
            let mut v = valid();
            v[0x30..0x38].copy_from_slice(&lcn.to_le_bytes());
            assert!(matches!(parse(v), Err(NtfsError::Invalid(_))), "lcn={lcn}");
        }
    }

    #[test]
    fn rejects_mftmirr_lcn_out_of_range() {
        let mut v = valid();
        v[0x38..0x40].copy_from_slice(&256u64.to_le_bytes());
        assert!(matches!(parse(v), Err(NtfsError::Invalid(_))));
    }

    #[test]
    fn rejects_zero_clusters_per_record() {
        let mut v = valid();
        v[0x40] = 0;
        assert!(matches!(parse(v), Err(NtfsError::Invalid(_))));
    }

    #[test]
    fn rejects_huge_negative_record_exponent() {
        let mut v = valid();
        v[0x40] = (-17i8) as u8; // would be 2^17 > 64 KiB
        assert!(matches!(parse(v.clone()), Err(NtfsError::Invalid(_))));
        v[0x40] = i8::MIN as u8; // unsigned_abs = 128, would panic if shifted
        assert!(matches!(parse(v), Err(NtfsError::Invalid(_))));
    }

    #[test]
    fn rejects_record_size_below_512() {
        let mut v = valid();
        v[0x40] = (-4i8) as u8; // 2^4 = 16
        assert!(matches!(parse(v), Err(NtfsError::Invalid(_))));
    }

    #[test]
    fn rejects_too_small_device() {
        assert!(matches!(parse(vec![0; 100]), Err(NtfsError::Device(_))));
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
            v[3..11].copy_from_slice(b"NTFS    ");
            v[510] = 0x55;
            v[511] = 0xAA;
            let _ = parse(v);
        }
    }
}
