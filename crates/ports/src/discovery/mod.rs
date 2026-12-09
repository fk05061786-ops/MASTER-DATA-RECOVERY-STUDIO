//! Read-only storage discovery: physical disks and their partitions.
//! No API here can write, format, or modify source media.

use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    Io(String),
    Unsupported(&'static str),
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiscoveryError::Io(m) => write!(f, "discovery io: {m}"),
            DiscoveryError::Unsupported(m) => write!(f, "discovery unsupported: {m}"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

/// A physical block device as reported by the OS (not a partition, not a file image).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalDisk {
    /// OS identifier: `sda` / `nvme0n1` on Linux, `PhysicalDrive0` on Windows.
    pub id: String,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub capacity_bytes: Option<u64>,
    pub removable: Option<bool>,
    pub read_only: Option<bool>,
}

/// A partition (logical slice of a physical disk).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    /// OS identifier: `sda1` on Linux, `PhysicalDrive0:1` on Windows.
    pub id: String,
    /// `PhysicalDisk.id` this partition belongs to.
    pub parent_id: String,
    pub capacity_bytes: Option<u64>,
    /// Byte offset from the start of the parent disk.
    pub start_offset_bytes: Option<u64>,
    pub partition_number: Option<u32>,
    /// GPT type GUID or MBR type code (e.g. `0x07`), when the OS reports it.
    pub partition_type: Option<String>,
    /// GPT partition name, when present.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Discovery {
    pub physical_disks: Vec<PhysicalDisk>,
    pub partitions: Vec<Partition>,
}

/// Discover physical disks and partitions using read-only OS queries.
pub fn discover() -> Result<Discovery, DiscoveryError> {
    #[cfg(target_os = "linux")]
    {
        linux::discover()
    }
    #[cfg(target_os = "windows")]
    {
        windows::discover()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err(DiscoveryError::Unsupported(
            "device discovery is only implemented for Linux and Windows",
        ))
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

/// Parse `/proc/partitions` (name -> size in 1024-byte blocks).
/// Lines: `major minor #blocks name`. Header lines are skipped.
pub fn parse_proc_partitions(content: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for line in content.lines() {
        let mut it = line.split_whitespace();
        let (Some(_major), Some(_minor), Some(blocks), Some(name)) =
            (it.next(), it.next(), it.next(), it.next())
        else {
            continue;
        };
        if name == "name" || !blocks.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(kib) = blocks.parse::<u64>() else {
            continue;
        };
        out.push((name.to_string(), kib.saturating_mul(1024)));
    }
    out
}

/// True if `part` is a partition of `disk` (`sda1` of `sda`, `nvme0n1p1` of `nvme0n1`).
pub fn is_partition_of(part: &str, disk: &str) -> bool {
    if disk.is_empty() || !part.starts_with(disk) || part.len() == disk.len() {
        return false;
    }
    let rest = &part[disk.len()..];
    if rest.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    rest.strip_prefix('p')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_partitions() {
        let fixture = "major minor  #blocks  name\n\n   8        0  41943040 sda\n   8        1    104857 sda1\n   7        0     1024 loop0\n";
        let v = parse_proc_partitions(fixture);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], ("sda".into(), 41943040 * 1024));
        assert_eq!(v[1], ("sda1".into(), 104857 * 1024));
        assert_eq!(v[2].0, "loop0");
    }

    #[test]
    fn ignores_proc_header_and_garbage() {
        let v = parse_proc_partitions("major minor  #blocks  name\nfoo bar baz\n");
        assert!(v.is_empty());
    }

    #[test]
    fn partition_of_detection() {
        assert!(is_partition_of("sda1", "sda"));
        assert!(is_partition_of("nvme0n1p1", "nvme0n1"));
        assert!(!is_partition_of("sda", "sda"));
        assert!(!is_partition_of("sdb1", "sda"));
        assert!(!is_partition_of("sda", ""));
        assert!(!is_partition_of("sda1p", "sda1"));
    }

    #[test]
    fn discovery_has_no_mutation_surface() {
        let d = Discovery::default();
        assert!(d.physical_disks.is_empty());
        assert!(d.partitions.is_empty());
    }
}
