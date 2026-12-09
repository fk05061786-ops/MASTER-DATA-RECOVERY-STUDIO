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

/// Resolved open target for a discovery id (whole disk or a partition window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceSelection {
    WholeDisk {
        disk_id: String,
    },
    Partition {
        disk_id: String,
        offset: u64,
        len: u64,
    },
}

/// Map a physical disk id to the OS device path (`/dev/sda`, `\\.\PhysicalDrive0`).
pub fn disk_device_path(disk_id: &str) -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::path::PathBuf::from(format!(r"\\.\{disk_id}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::path::PathBuf::from(format!("/dev/{disk_id}"))
    }
}

/// Resolve a `list` id to a whole-disk or partition window. Partition wins on id clash.
pub fn resolve_device_id(disc: &Discovery, id: &str) -> Result<DeviceSelection, String> {
    if let Some(p) = disc.partitions.iter().find(|p| p.id == id) {
        let offset = p.start_offset_bytes.ok_or_else(|| {
            format!("partition '{id}' has no start offset (cannot open a window)")
        })?;
        let len = p
            .capacity_bytes
            .ok_or_else(|| format!("partition '{id}' has no capacity (cannot open a window)"))?;
        return Ok(DeviceSelection::Partition {
            disk_id: p.parent_id.clone(),
            offset,
            len,
        });
    }
    if disc.physical_disks.iter().any(|d| d.id == id) {
        return Ok(DeviceSelection::WholeDisk {
            disk_id: id.to_string(),
        });
    }
    Err(format!(
        "unknown device id '{id}' (run `mdrs-cli list` to see ids)"
    ))
}

/// Open a selection read-only. `open_disk` maps disk id -> device (injectable for tests).
pub fn open_selection(
    sel: &DeviceSelection,
    open_disk: &dyn Fn(&str) -> Result<crate::FileDevice, crate::DeviceError>,
) -> Result<Box<dyn crate::ReadOnlyDevice>, crate::DeviceError> {
    match sel {
        DeviceSelection::WholeDisk { disk_id } => Ok(Box::new(open_disk(disk_id)?)),
        DeviceSelection::Partition {
            disk_id,
            offset,
            len,
        } => {
            let inner = open_disk(disk_id)?;
            Ok(Box::new(crate::WindowDevice::new(
                Box::new(inner),
                *offset,
                *len,
            )?))
        }
    }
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

    fn sample_disc() -> Discovery {
        Discovery {
            physical_disks: vec![PhysicalDisk {
                id: "sda".into(),
                model: None,
                serial: None,
                capacity_bytes: Some(1000),
                removable: None,
                read_only: None,
            }],
            partitions: vec![Partition {
                id: "sda1".into(),
                parent_id: "sda".into(),
                capacity_bytes: Some(400),
                start_offset_bytes: Some(100),
                partition_number: Some(1),
                partition_type: None,
                label: None,
            }],
        }
    }

    #[test]
    fn resolve_disk_and_partition_ids() {
        let d = sample_disc();
        assert_eq!(
            resolve_device_id(&d, "sda").unwrap(),
            DeviceSelection::WholeDisk {
                disk_id: "sda".into()
            }
        );
        assert_eq!(
            resolve_device_id(&d, "sda1").unwrap(),
            DeviceSelection::Partition {
                disk_id: "sda".into(),
                offset: 100,
                len: 400
            }
        );
    }

    #[test]
    fn resolve_unknown_id_is_error() {
        let d = sample_disc();
        let err = resolve_device_id(&d, "sdb").unwrap_err();
        assert!(err.contains("unknown device id"), "{err}");
    }

    #[test]
    fn resolve_partition_missing_geometry_is_error() {
        let mut d = sample_disc();
        d.partitions[0].start_offset_bytes = None;
        let err = resolve_device_id(&d, "sda1").unwrap_err();
        assert!(err.contains("no start offset"), "{err}");
    }

    #[test]
    fn open_partition_windows_parent_disk() {
        use crate::FileDevice;
        let d = sample_disc();
        let sel = resolve_device_id(&d, "sda1").unwrap();
        let tmp = std::env::temp_dir().join(format!("mdrs-open-sel-{}", std::process::id()));
        std::fs::write(&tmp, vec![7u8; 500]).unwrap();
        let dev = open_selection(&sel, &|_| FileDevice::open(&tmp)).unwrap();
        assert_eq!(dev.size(), 400);
        let mut b = [0u8; 1];
        dev.read_at(0, &mut b).unwrap();
        assert_eq!(b[0], 7);
        std::fs::remove_file(&tmp).ok();
    }

    #[test]
    fn open_selection_propagates_open_error() {
        use crate::DeviceError;
        let d = sample_disc();
        let sel = resolve_device_id(&d, "sda").unwrap();
        let err = match open_selection(&sel, &|_| Err(DeviceError::Io("Permission denied".into())))
        {
            Ok(_) => panic!("expected open failure"),
            Err(e) => e,
        };
        assert!(matches!(err, crate::DeviceError::Io(m) if m.contains("Permission denied")));
    }

    #[test]
    fn disk_device_path_platform_shape() {
        let p = disk_device_path("sda");
        #[cfg(target_os = "windows")]
        assert_eq!(p, std::path::PathBuf::from(r"\\.\sda"));
        #[cfg(not(target_os = "windows"))]
        assert_eq!(p, std::path::PathBuf::from("/dev/sda"));
    }
}
