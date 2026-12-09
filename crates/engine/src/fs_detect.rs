//! Read-only filesystem signature detection from a boot sector image.
//! Input is untrusted; never writes.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesystemKind {
    Fat32,
    ExFat,
    Ntfs,
    Unknown,
}

impl fmt::Display for FilesystemKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            FilesystemKind::Fat32 => "fat32",
            FilesystemKind::ExFat => "exfat",
            FilesystemKind::Ntfs => "ntfs",
            FilesystemKind::Unknown => "unknown",
        };
        f.write_str(s)
    }
}

/// Classify a boot-sector image (at least the first 512 bytes when available).
/// Does not validate the volume; use the type-specific parsers for that.
pub fn detect_filesystem(boot: &[u8]) -> FilesystemKind {
    if boot.len() < 11 {
        return FilesystemKind::Unknown;
    }
    // exFAT / NTFS OEM name at offset 3..11
    if &boot[3..11] == b"EXFAT   " {
        return FilesystemKind::ExFat;
    }
    if &boot[3..11] == b"NTFS    " {
        return FilesystemKind::Ntfs;
    }
    if boot.len() >= 90 && &boot[82..90] == b"FAT32   " {
        return FilesystemKind::Fat32;
    }
    FilesystemKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Vec<u8> {
        vec![0u8; 512]
    }

    #[test]
    fn detects_exfat() {
        let mut b = base();
        b[3..11].copy_from_slice(b"EXFAT   ");
        assert_eq!(detect_filesystem(&b), FilesystemKind::ExFat);
    }

    #[test]
    fn detects_ntfs() {
        let mut b = base();
        b[3..11].copy_from_slice(b"NTFS    ");
        assert_eq!(detect_filesystem(&b), FilesystemKind::Ntfs);
    }

    #[test]
    fn detects_fat32() {
        let mut b = base();
        b[82..90].copy_from_slice(b"FAT32   ");
        assert_eq!(detect_filesystem(&b), FilesystemKind::Fat32);
    }

    #[test]
    fn unknown_when_no_signature() {
        assert_eq!(detect_filesystem(&base()), FilesystemKind::Unknown);
    }

    #[test]
    fn short_buffer_is_unknown() {
        assert_eq!(detect_filesystem(b""), FilesystemKind::Unknown);
        assert_eq!(detect_filesystem(b"EXF"), FilesystemKind::Unknown);
    }

    #[test]
    fn display_is_stable() {
        assert_eq!(FilesystemKind::ExFat.to_string(), "exfat");
        assert_eq!(FilesystemKind::Unknown.to_string(), "unknown");
    }

    #[test]
    fn random_never_panics() {
        let mut x: u64 = 0xDEAD_BEEF_CAFE_F00D;
        for _ in 0..2000 {
            let mut v = vec![0u8; 512];
            for byte in v.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *byte = x as u8;
            }
            let _ = detect_filesystem(&v);
            let _ = detect_filesystem(&v[..(x as usize % 64)]);
        }
    }
}
