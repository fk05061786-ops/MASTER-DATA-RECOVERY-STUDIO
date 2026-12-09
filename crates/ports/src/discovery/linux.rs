//! Linux discovery via `/sys/block` (primary) and `/proc/partitions` (fallback).
//! Read-only: only open/read sysfs and procfs files, never a block device.

use super::{
    is_partition_of, parse_proc_partitions, Discovery, DiscoveryError, Partition, PhysicalDisk,
};
use std::fs;
use std::path::Path;

const SYS_BLOCK: &str = "/sys/block";
const PROC_PARTITIONS: &str = "/proc/partitions";

pub(crate) fn discover() -> Result<Discovery, DiscoveryError> {
    discover_with(Path::new(SYS_BLOCK), Path::new(PROC_PARTITIONS))
}

fn discover_with(sys_block: &Path, proc_path: &Path) -> Result<Discovery, DiscoveryError> {
    let mut sys_err = None;
    if sys_block.is_dir() {
        match discover_from_sysfs(sys_block) {
            Ok(d) => return Ok(d),
            Err(e) => sys_err = Some(e),
        }
    }
    if proc_path.exists() {
        return discover_from_proc(proc_path);
    }
    Err(sys_err.unwrap_or_else(|| {
        DiscoveryError::Io(format!(
            "no block device info at {} or {}",
            sys_block.display(),
            proc_path.display()
        ))
    }))
}

fn io_err(e: std::io::Error) -> DiscoveryError {
    DiscoveryError::Io(e.to_string())
}

fn read_string(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn read_bool_01(path: &Path) -> Option<bool> {
    read_u64(path).map(|v| v != 0)
}

/// Parse a synthetic (or real) `/sys/block` tree rooted at `sys_block`.
/// Sizes in sysfs `size` / `start` files are 512-byte sectors.
pub(crate) fn discover_from_sysfs(sys_block: &Path) -> Result<Discovery, DiscoveryError> {
    let mut disks = Vec::new();
    let mut partitions = Vec::new();

    let entries = fs::read_dir(sys_block).map_err(io_err)?;
    for entry in entries {
        let entry = entry.map_err(io_err)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }

        let capacity_bytes = read_u64(&dir.join("size")).map(|s| s.saturating_mul(512));
        disks.push(PhysicalDisk {
            id: name.clone(),
            model: read_string(&dir.join("device/model")),
            serial: read_string(&dir.join("device/serial")),
            capacity_bytes,
            removable: read_bool_01(&dir.join("removable")),
            read_only: read_bool_01(&dir.join("ro")),
        });

        let sub = match fs::read_dir(&dir) {
            Ok(s) => s,
            Err(_) => continue,
        };
        for part_entry in sub.flatten() {
            let pname = part_entry.file_name().to_string_lossy().into_owned();
            let pdir = part_entry.path();
            if !pdir.is_dir() || !is_partition_of(&pname, &name) {
                continue;
            }
            let start_sectors = read_u64(&pdir.join("start"));
            let size_sectors = read_u64(&pdir.join("size"));
            let number = pname[name.len()..]
                .trim_start_matches('p')
                .parse::<u32>()
                .ok();
            partitions.push(Partition {
                id: pname,
                parent_id: name.clone(),
                capacity_bytes: size_sectors.map(|s| s.saturating_mul(512)),
                start_offset_bytes: start_sectors.map(|s| s.saturating_mul(512)),
                partition_number: number,
                partition_type: None,
                label: None,
            });
        }
    }

    Ok(Discovery {
        physical_disks: disks,
        partitions,
    })
}

/// Fallback when `/sys/block` is unavailable: capacity-only listing from `/proc/partitions`.
fn discover_from_proc(proc_path: &Path) -> Result<Discovery, DiscoveryError> {
    let content = fs::read_to_string(proc_path).map_err(io_err)?;
    let entries = parse_proc_partitions(&content);
    let mut disks = Vec::new();
    let mut partitions = Vec::new();

    for (name, bytes) in &entries {
        let is_part = entries
            .iter()
            .any(|(d, _)| d != name && is_partition_of(name, d));
        if is_part {
            let parent = entries
                .iter()
                .map(|(d, _)| d.as_str())
                .find(|d| is_partition_of(name, d))
                .unwrap_or_default()
                .to_string();
            let number = name
                .rsplit_once(&parent)
                .and_then(|(_, rest)| rest.trim_start_matches('p').parse::<u32>().ok());
            partitions.push(Partition {
                id: name.clone(),
                parent_id: parent,
                capacity_bytes: Some(*bytes),
                start_offset_bytes: None,
                partition_number: number,
                partition_type: None,
                label: None,
            });
        } else {
            disks.push(PhysicalDisk {
                id: name.clone(),
                model: None,
                serial: None,
                capacity_bytes: Some(*bytes),
                removable: None,
                read_only: None,
            });
        }
    }

    Ok(Discovery {
        physical_disks: disks,
        partitions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    /// Synthetic sysfs tree: sda with two partitions, nvme0n1 with p1, plus a loop device.
    fn fixture_sysfs(root: &Path) {
        write(&root.join("sda/size"), "41943040\n");
        write(&root.join("sda/ro"), "0\n");
        write(&root.join("sda/removable"), "0\n");
        write(&root.join("sda/device/model"), "FakeDisk 1TB\n");
        write(&root.join("sda/device/serial"), "FAKE001\n");
        write(&root.join("sda/sda1/start"), "2048\n");
        write(&root.join("sda/sda1/size"), "1048576\n");
        write(&root.join("sda/sda2/start"), "1050624\n");
        write(&root.join("sda/sda2/size"), "40892416\n");

        write(&root.join("nvme0n1/size"), "2097152\n");
        write(&root.join("nvme0n1/device/model"), "FakeNVMe\n");
        write(&root.join("nvme0n1/nvme0n1p1/start"), "0\n");
        write(&root.join("nvme0n1/nvme0n1p1/size"), "2097152\n");

        write(&root.join("loop0/size"), "8\n");
    }

    #[test]
    fn sysfs_fixture_discovers_disks_and_partitions() {
        let tmp = std::env::temp_dir().join(format!("mdrs-sysfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fixture_sysfs(&tmp);

        let d = discover_from_sysfs(&tmp).unwrap();
        assert_eq!(d.physical_disks.len(), 3);

        let sda = d.physical_disks.iter().find(|p| p.id == "sda").unwrap();
        assert_eq!(sda.capacity_bytes, Some(41943040 * 512));
        assert_eq!(sda.model.as_deref(), Some("FakeDisk 1TB"));
        assert_eq!(sda.serial.as_deref(), Some("FAKE001"));
        assert_eq!(sda.removable, Some(false));
        assert_eq!(sda.read_only, Some(false));

        let nvme = d.physical_disks.iter().find(|p| p.id == "nvme0n1").unwrap();
        assert_eq!(nvme.model.as_deref(), Some("FakeNVMe"));

        assert_eq!(d.partitions.len(), 3);
        let p1 = d.partitions.iter().find(|p| p.id == "sda1").unwrap();
        assert_eq!(p1.parent_id, "sda");
        assert_eq!(p1.capacity_bytes, Some(1048576 * 512));
        assert_eq!(p1.start_offset_bytes, Some(2048 * 512));
        assert_eq!(p1.partition_number, Some(1));
        assert_eq!(p1.partition_type, None);

        let np = d.partitions.iter().find(|p| p.id == "nvme0n1p1").unwrap();
        assert_eq!(np.parent_id, "nvme0n1");
        assert_eq!(np.partition_number, Some(1));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sysfs_missing_optional_fields_yield_none() {
        let tmp = std::env::temp_dir().join(format!("mdrs-sysfs-min-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        write(&tmp.join("vda/size"), "1024\n");

        let d = discover_from_sysfs(&tmp).unwrap();
        assert_eq!(d.physical_disks.len(), 1);
        let vda = &d.physical_disks[0];
        assert_eq!(vda.model, None);
        assert_eq!(vda.serial, None);
        assert_eq!(vda.capacity_bytes, Some(1024 * 512));
        assert!(d.partitions.is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sysfs_empty_dir_is_empty_discovery() {
        let tmp = std::env::temp_dir().join(format!("mdrs-sysfs-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let d = discover_from_sysfs(&tmp).unwrap();
        assert!(d.physical_disks.is_empty());
        assert!(d.partitions.is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sysfs_missing_root_is_io_error() {
        let err = discover_from_sysfs(Path::new("/nonexistent/mdrs/sysfs")).unwrap_err();
        assert!(matches!(err, DiscoveryError::Io(_)));
    }

    #[test]
    fn proc_fallback_classifies_disks_and_partitions() {
        let tmp = std::env::temp_dir().join(format!("mdrs-proc-{}", std::process::id()));
        write(
            &tmp,
            "major minor  #blocks  name\n\n   8        0  41943040 sda\n   8        1    104857 sda1\n 259        0   2097152 nvme0n1\n 259        1   2097152 nvme0n1p1\n",
        );
        let d = discover_from_proc(&tmp).unwrap();
        assert_eq!(d.physical_disks.len(), 2);
        assert_eq!(d.partitions.len(), 2);
        let sda = d.physical_disks.iter().find(|p| p.id == "sda").unwrap();
        assert_eq!(sda.capacity_bytes, Some(41943040 * 1024));
        let p = d.partitions.iter().find(|p| p.id == "sda1").unwrap();
        assert_eq!(p.parent_id, "sda");
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn proc_missing_file_is_io_error() {
        let err = discover_from_proc(Path::new("/nonexistent/proc/partitions")).unwrap_err();
        assert!(matches!(err, DiscoveryError::Io(_)));
    }

    #[test]
    fn discover_with_prefers_readable_sysfs() {
        let tmp = std::env::temp_dir().join(format!("mdrs-discover-sys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fixture_sysfs(&tmp.join("sys"));
        write(
            &tmp.join("partitions"),
            "major minor  #blocks  name\n   8        0     1024 sdb\n",
        );
        let d = discover_with(&tmp.join("sys"), &tmp.join("partitions")).unwrap();
        assert_eq!(d.physical_disks.len(), 3);
        assert!(d.physical_disks.iter().any(|p| p.id == "sda"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn discover_with_falls_back_when_sysfs_absent() {
        let tmp = std::env::temp_dir().join(format!("mdrs-discover-proc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        write(
            &tmp.join("partitions"),
            "major minor  #blocks  name\n   8        0  41943040 sda\n   8        1    104857 sda1\n",
        );
        let d = discover_with(&tmp.join("no-sys"), &tmp.join("partitions")).unwrap();
        assert_eq!(d.physical_disks.len(), 1);
        assert_eq!(d.partitions.len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn discover_with_both_missing_is_io_error() {
        let base = std::env::temp_dir().join(format!("mdrs-discover-none-{}", std::process::id()));
        let err = discover_with(&base.join("sys"), &base.join("proc")).unwrap_err();
        match err {
            DiscoveryError::Io(m) => assert!(m.contains("no block device info"), "{m}"),
            other => panic!("expected Io, got {other:?}"),
        }
    }
}
