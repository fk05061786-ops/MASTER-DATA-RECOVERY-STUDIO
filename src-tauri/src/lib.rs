//! Tauri 2 bridge for MASTER DATA RECOVERY STUDIO.
//!
//! Step M5.3: only `list_devices` exists. It calls the read-only
//! `mdrs_ports::discovery::discover()` and never opens a device.

use mdrs_engine::fs_detect::{detect_filesystem, FilesystemKind};
use mdrs_engine::scan_types::{Confidence, ScanResult as EngineScanResult};
use mdrs_ports::discovery::{self, Discovery};
use mdrs_ports::{FileDevice, ReadOnlyDevice};
use serde::{Deserialize, Serialize};

/// One disk or partition, with untrusted OS strings sanitized.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub size_bytes: Option<u64>,
    pub kind: String,
    pub parent_id: Option<String>,
    pub removable: Option<bool>,
}

/// Scan request from the UI: exactly one source must be set.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
}

/// One scanned entry, sanitized for display. Sizes stay u64 on the Rust side.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanEntryInfo {
    pub path: String,
    pub size_bytes: u64,
    pub first_cluster: u32,
    pub deleted: bool,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResultInfo {
    pub filesystem: String,
    pub entries: Vec<ScanEntryInfo>,
}

fn sanitize(s: &str, max_len: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

fn to_device_infos(disc: &Discovery) -> Vec<DeviceInfo> {
    let mut out = Vec::with_capacity(disc.physical_disks.len() + disc.partitions.len());
    for d in &disc.physical_disks {
        let id = sanitize(&d.id, 128);
        let name = match &d.model {
            Some(m) if !m.trim().is_empty() => format!("{id} ({})", sanitize(m, 128)),
            _ => id.clone(),
        };
        out.push(DeviceInfo {
            id,
            name,
            size_bytes: d.capacity_bytes,
            kind: "disk".to_string(),
            parent_id: None,
            removable: d.removable,
        });
    }
    for p in &disc.partitions {
        let name = match &p.label {
            Some(l) if !l.trim().is_empty() => {
                format!("{} ({})", sanitize(&p.id, 128), sanitize(l, 128))
            }
            _ => sanitize(&p.id, 128),
        };
        out.push(DeviceInfo {
            id: sanitize(&p.id, 128),
            name,
            size_bytes: p.capacity_bytes,
            kind: "partition".to_string(),
            parent_id: Some(sanitize(&p.parent_id, 128)),
            removable: None,
        });
    }
    out
}

/// List physical disks and partitions (read-only discovery, no device opened).
// Private on purpose: a `pub` command at crate root makes tauri-macros emit
// both `#[macro_export] macro_rules! __tauri_command_name_list_devices` and a
// `pub use` of it here, colliding as E0255. `run()` registers the handler.
#[tauri::command]
fn list_devices() -> Result<Vec<DeviceInfo>, String> {
    discovery::discover()
        .map(|disc| to_device_infos(&disc))
        .map_err(|e| format!("discovery failed: {e}"))
}

fn confidence_label(c: Confidence) -> &'static str {
    match c {
        Confidence::Live => "Live",
        Confidence::BestEffortGuess => "BestEffortGuess",
        Confidence::Carved => "Carved",
    }
}

fn to_scan_entries(entries: Vec<EngineScanResult>) -> Vec<ScanEntryInfo> {
    entries
        .into_iter()
        .map(|e| ScanEntryInfo {
            path: sanitize(&e.path, 1024),
            size_bytes: e.size,
            first_cluster: e.first_cluster,
            deleted: e.is_deleted,
            confidence: confidence_label(e.confidence).to_string(),
        })
        .collect()
}

fn scan_read_only(dev: &dyn ReadOnlyDevice) -> Result<ScanResultInfo, String> {
    let mut boot = [0u8; 512];
    dev.read_at(0, &mut boot)
        .map_err(|e| format!("cannot read boot sector: {e}"))?;
    let (filesystem, entries) = match detect_filesystem(&boot) {
        FilesystemKind::Fat32 => {
            let bs = mdrs_engine::fat32::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
            (
                "fat32",
                mdrs_engine::fat32_scan::scan(dev, &bs).map_err(|e| format!("scan failed: {e}"))?,
            )
        }
        FilesystemKind::ExFat => {
            let bs = mdrs_engine::exfat::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid exFAT volume: {e}"))?;
            (
                "exfat",
                mdrs_engine::exfat_scan::scan(dev, &bs).map_err(|e| format!("scan failed: {e}"))?,
            )
        }
        FilesystemKind::Ntfs => {
            mdrs_engine::ntfs::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid NTFS volume: {e}"))?;
            (
                "ntfs",
                mdrs_engine::ntfs_scan::scan(dev).map_err(|e| format!("scan failed: {e}"))?,
            )
        }
        FilesystemKind::Unknown => return Err("unknown filesystem".into()),
    };
    Ok(ScanResultInfo {
        filesystem: filesystem.to_string(),
        entries: to_scan_entries(entries),
    })
}

fn scan_blocking(request: ScanRequest) -> Result<ScanResultInfo, String> {
    let image_path = request.image_path.map(|p| sanitize(&p, 4096));
    let device_id = request.device_id.map(|d| sanitize(&d, 256));
    let dev: Box<dyn ReadOnlyDevice> = match (image_path.as_deref(), device_id.as_deref()) {
        (Some(path), None) if !path.is_empty() => Box::new(
            FileDevice::open(std::path::Path::new(path))
                .map_err(|e| format!("cannot open image read-only: {e}"))?,
        ),
        (None, Some(id)) if !id.is_empty() => {
            let disc = discovery::discover().map_err(|e| format!("discovery failed: {e}"))?;
            let sel = discovery::resolve_device_id(&disc, id)?;
            discovery::open_selection(&sel, &|disk_id| {
                FileDevice::open(&discovery::disk_device_path(disk_id))
            })
            .map_err(|e| format!("cannot open device read-only: {e}"))?
        }
        _ => return Err("scan needs exactly one source: imagePath or deviceId".into()),
    };
    scan_read_only(dev.as_ref())
}

#[tauri::command]
async fn scan(request: ScanRequest) -> Result<ScanResultInfo, String> {
    tauri::async_runtime::spawn_blocking(move || scan_blocking(request))
        .await
        .map_err(|e| format!("scan task failed: {e}"))?
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_devices, scan])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::discovery::{Partition, PhysicalDisk};

    #[test]
    fn maps_disks_and_partitions_with_sanitized_names() {
        let disc = Discovery {
            physical_disks: vec![PhysicalDisk {
                id: "sda".into(),
                model: Some("Good\x01Model".into()),
                serial: None,
                capacity_bytes: Some(1000),
                removable: Some(false),
                read_only: None,
            }],
            partitions: vec![Partition {
                id: "sda1".into(),
                parent_id: "sda".into(),
                capacity_bytes: None,
                start_offset_bytes: Some(0),
                partition_number: Some(1),
                partition_type: None,
                label: Some("Data\x07".into()),
            }],
        };
        let v = to_device_infos(&disc);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].kind, "disk");
        assert_eq!(v[0].name, "sda (GoodModel)");
        assert_eq!(v[1].kind, "partition");
        assert_eq!(v[1].name, "sda1 (Data)");
        assert_eq!(v[1].parent_id.as_deref(), Some("sda"));
    }

    #[test]
    fn scan_request_needs_exactly_one_source() {
        let both = ScanRequest {
            image_path: Some("x.img".into()),
            device_id: Some("sda".into()),
        };
        assert!(scan_blocking(both)
            .unwrap_err()
            .contains("exactly one source"));
        let neither = ScanRequest {
            image_path: None,
            device_id: None,
        };
        assert!(scan_blocking(neither)
            .unwrap_err()
            .contains("exactly one source"));
    }

    #[test]
    fn maps_scan_entries() {
        let entries = vec![EngineScanResult {
            path: "dir/\x01file.txt".into(),
            size: 42,
            first_cluster: 7,
            is_deleted: true,
            confidence: Confidence::BestEffortGuess,
        }];
        let v = to_scan_entries(entries);
        assert_eq!(v[0].path, "dir/file.txt");
        assert_eq!(v[0].confidence, "BestEffortGuess");
        assert!(v[0].deleted);
    }
}
