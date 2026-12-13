//! Tauri 2 bridge for MASTER DATA RECOVERY STUDIO.
//!
//! Step M5.3: only `list_devices` exists. It calls the read-only
//! `mdrs_ports::discovery::discover()` and never opens a device.

use mdrs_engine::fs_detect::{detect_filesystem, FilesystemKind};
use mdrs_engine::scan_types::{Confidence, ScanResult as EngineScanResult};
use mdrs_ports::discovery::{self, DeviceSelection, Discovery};
use mdrs_ports::{FileDevice, ReadOnlyDevice};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Recover request: exactly one source, one scanned entry path, one new output file.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub entry_path: String,
    pub output_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverResultInfo {
    pub filesystem: String,
    pub confidence: String,
    pub bytes_written: u64,
    pub output_name: String,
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

enum Target {
    Fat32(mdrs_engine::fat32::Fat32BootSector),
    ExFat(mdrs_engine::exfat::ExFatBootSector),
    Ntfs(mdrs_engine::ntfs::NtfsBootSector),
}

impl Target {
    fn filesystem_label(&self) -> &'static str {
        match self {
            Target::Fat32(_) => "fat32",
            Target::ExFat(_) => "exfat",
            Target::Ntfs(_) => "ntfs",
        }
    }
}

fn open_target(dev: &dyn ReadOnlyDevice) -> Result<Target, String> {
    let mut boot = [0u8; 512];
    if dev.read_at(0, &mut boot).is_ok() {
        match detect_filesystem(&boot) {
            FilesystemKind::ExFat => {
                return Ok(Target::ExFat(
                    mdrs_engine::exfat::parse_boot_sector(dev)
                        .map_err(|e| format!("not a valid exFAT volume: {e}"))?,
                ));
            }
            FilesystemKind::Ntfs => {
                return Ok(Target::Ntfs(
                    mdrs_engine::ntfs::parse_boot_sector(dev)
                        .map_err(|e| format!("not a valid NTFS volume: {e}"))?,
                ));
            }
            FilesystemKind::Unknown => return Err("unknown filesystem".into()),
            FilesystemKind::Fat32 => {}
        }
    }
    Ok(Target::Fat32(
        mdrs_engine::fat32::parse_boot_sector(dev)
            .map_err(|e| format!("not a valid FAT32 volume: {e}"))?,
    ))
}

fn scan_for_target(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
) -> Result<Vec<EngineScanResult>, String> {
    match target {
        Target::Fat32(bs) => {
            mdrs_engine::fat32_scan::scan(dev, bs).map_err(|e| format!("scan failed: {e}"))
        }
        Target::ExFat(bs) => {
            mdrs_engine::exfat_scan::scan(dev, bs).map_err(|e| format!("scan failed: {e}"))
        }
        Target::Ntfs(_) => {
            mdrs_engine::ntfs_scan::scan(dev).map_err(|e| format!("scan failed: {e}"))
        }
    }
}

fn output_dest(out_path: &str) -> Result<(PathBuf, OsString), String> {
    let out = Path::new(out_path);
    let out_dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => Path::new(".").to_path_buf(),
    };
    let out_dir =
        std::fs::canonicalize(&out_dir).map_err(|e| format!("output folder not usable: {e}"))?;
    let out_name = out
        .file_name()
        .ok_or_else(|| "output path has no file name".to_string())?
        .to_os_string();
    Ok((out_dir, out_name))
}

fn ensure_no_conflict(
    sources: &[PathBuf],
    out_dir: &Path,
    out_name: &std::ffi::OsStr,
    source_kind: &str,
) -> Result<(), String> {
    let full = out_dir.join(out_name);
    for src in sources {
        if full == *src || out_dir.starts_with(src) {
            return Err(format!(
                "refusing: output conflicts with the source {source_kind}"
            ));
        }
    }
    Ok(())
}

fn selection_sources(sel: &DeviceSelection, id: &str) -> Vec<PathBuf> {
    match sel {
        DeviceSelection::WholeDisk { disk_id } => vec![discovery::disk_device_path(disk_id)],
        DeviceSelection::Partition { disk_id, .. } => vec![
            discovery::disk_device_path(disk_id),
            discovery::disk_device_path(id),
        ],
    }
}

fn ntfs_recover_one(
    dev: &dyn ReadOnlyDevice,
    bs: &mdrs_engine::ntfs::NtfsBootSector,
    path: &str,
    deleted: bool,
    out: &mut dyn Write,
) -> Result<u64, String> {
    let table =
        mdrs_engine::ntfs_scan::load_records(dev, bs).map_err(|e| format!("scan failed: {e}"))?;
    let (idx, stream) = mdrs_engine::ntfs_scan::locate_stream_path(&table, path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let res = match (stream.is_empty(), deleted) {
        (true, false) => {
            mdrs_engine::ntfs_recover::recover_live_resolved(dev, bs, &table, idx, out)
        }
        (true, true) => {
            mdrs_engine::ntfs_recover::recover_deleted_resolved(dev, bs, &table, idx, out)
        }
        (false, false) => mdrs_engine::ntfs_recover::recover_live_resolved_named(
            dev, bs, &table, idx, &stream, out,
        ),
        (false, true) => mdrs_engine::ntfs_recover::recover_deleted_resolved_named(
            dev, bs, &table, idx, &stream, out,
        ),
    };
    res.map_err(|e| e.to_string())
}

fn recover_entry(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    entry: &EngineScanResult,
    out: &mut dyn Write,
) -> Result<u64, String> {
    match (target, entry.confidence) {
        (Target::Fat32(bs), Confidence::Live) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            mdrs_engine::fat32_recover::recover_live(dev, bs, entry.first_cluster, size, out)
                .map_err(|e| e.to_string())
        }
        (Target::Fat32(bs), Confidence::BestEffortGuess) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            mdrs_engine::fat32_recover::recover_deleted_contiguous_guess(
                dev,
                bs,
                entry.first_cluster,
                size,
                out,
            )
            .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::Live) => {
            mdrs_engine::exfat_recover::recover_live(dev, bs, entry.first_cluster, entry.size, out)
                .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::BestEffortGuess) => {
            mdrs_engine::exfat_recover::recover_deleted_contiguous_guess(
                dev,
                bs,
                entry.first_cluster,
                entry.size,
                out,
            )
            .map_err(|e| e.to_string())
        }
        (Target::Ntfs(bs), Confidence::Live) => ntfs_recover_one(dev, bs, &entry.path, false, out),
        (Target::Ntfs(bs), Confidence::BestEffortGuess) => {
            ntfs_recover_one(dev, bs, &entry.path, true, out)
        }
        (_, Confidence::Carved) => {
            Err("carved hits are recovered with 'carve <image> <offset> <out>'".to_string())
        }
    }
}

fn make_recover_result(
    target: &Target,
    entry: &EngineScanResult,
    bytes_written: u64,
    out_name: &std::ffi::OsStr,
) -> RecoverResultInfo {
    RecoverResultInfo {
        filesystem: target.filesystem_label().to_string(),
        confidence: confidence_label(entry.confidence).to_string(),
        bytes_written,
        output_name: sanitize(&out_name.to_string_lossy(), 256),
    }
}

fn recover_blocking(request: RecoverRequest) -> Result<RecoverResultInfo, String> {
    let image_path = request.image_path.map(|p| sanitize(&p, 4096));
    let device_id = request.device_id.map(|d| sanitize(&d, 256));
    let entry_path = sanitize(&request.entry_path, 1024);
    let output_path = sanitize(&request.output_path, 4096);
    if entry_path.is_empty() {
        return Err("recover needs an entry path from scan".into());
    }
    if output_path.is_empty() {
        return Err("recover needs an output path".into());
    }
    let (kind, sources, selection) = match (image_path.as_deref(), device_id.as_deref()) {
        (Some(path), None) if !path.is_empty() => {
            let canon =
                std::fs::canonicalize(path).map_err(|e| format!("cannot resolve image: {e}"))?;
            ("image", vec![canon], None)
        }
        (None, Some(id)) if !id.is_empty() => {
            let disc = discovery::discover().map_err(|e| format!("discovery failed: {e}"))?;
            let sel = discovery::resolve_device_id(&disc, id)?;
            let sources = selection_sources(&sel, id);
            ("device", sources, Some(sel))
        }
        _ => return Err("recover needs exactly one source: imagePath or deviceId".into()),
    };
    let (out_dir, out_name) = output_dest(&output_path)?;
    ensure_no_conflict(&sources, &out_dir, &out_name, kind)?;
    let dev: Box<dyn ReadOnlyDevice> = match &selection {
        Some(sel) => discovery::open_selection(sel, &|disk_id| {
            FileDevice::open(&discovery::disk_device_path(disk_id))
        })
        .map_err(|e| format!("cannot open device read-only: {e}"))?,
        None => Box::new(
            FileDevice::open(Path::new(image_path.as_deref().unwrap_or_default()))
                .map_err(|e| format!("cannot open image read-only: {e}"))?,
        ),
    };
    let target = open_target(dev.as_ref())?;
    let list = scan_for_target(dev.as_ref(), &target)?;
    let entry = list
        .iter()
        .find(|r| r.path == entry_path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let out_file_path = out_dir.join(&out_name);
    let mut out_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out_file_path)
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let result = recover_entry(dev.as_ref(), &target, entry, &mut out_file);
    let bytes = match result {
        Ok(n) if n == entry.size => n,
        Ok(n) => {
            let _ = std::fs::remove_file(&out_file_path);
            return Err(sanitize(
                &format!("size mismatch: wrote {n}, expected {}", entry.size),
                512,
            ));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&out_file_path);
            return Err(sanitize(&format!("recover failed: {e}"), 512));
        }
    };
    Ok(make_recover_result(&target, entry, bytes, &out_name))
}

#[tauri::command]
async fn recover(request: RecoverRequest) -> Result<RecoverResultInfo, String> {
    tauri::async_runtime::spawn_blocking(move || recover_blocking(request))
        .await
        .map_err(|e| format!("recover task failed: {e}"))?
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_devices, scan, recover])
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

    #[test]
    fn destination_collision_rejected() {
        let sources = vec![PathBuf::from("/tmp/src.img")];
        let err = ensure_no_conflict(&sources, Path::new("/tmp"), "src.img".as_ref(), "image")
            .unwrap_err();
        assert!(err.contains("conflicts with the source image"), "{err}");
        let under = ensure_no_conflict(
            &[PathBuf::from("/dev/sda")],
            Path::new("/dev/sda/sub"),
            "out.bin".as_ref(),
            "device",
        )
        .unwrap_err();
        assert!(
            under.contains("conflicts with the source device"),
            "{under}"
        );
    }

    #[test]
    fn separate_destination_allowed() {
        let sources = vec![PathBuf::from("/tmp/src.img")];
        assert!(ensure_no_conflict(
            &sources,
            Path::new("/tmp/other"),
            "out.bin".as_ref(),
            "image",
        )
        .is_ok());
    }

    #[test]
    fn recover_request_validation_and_mapping() {
        let both = RecoverRequest {
            image_path: Some("x.img".into()),
            device_id: Some("sda".into()),
            entry_path: "a.txt".into(),
            output_path: "/tmp/out.bin".into(),
        };
        assert!(recover_blocking(both)
            .unwrap_err()
            .contains("exactly one source"));
        let entry = EngineScanResult {
            path: "a.txt".into(),
            size: 3,
            first_cluster: 2,
            is_deleted: false,
            confidence: Confidence::Live,
        };
        let target = Target::Fat32(mdrs_engine::fat32::Fat32BootSector {
            bytes_per_sector: 512,
            sectors_per_cluster: 1,
            reserved_sectors: 1,
            num_fats: 1,
            total_sectors: 100,
            fat_size_sectors: 1,
            root_cluster: 2,
        });
        let info = make_recover_result(&target, &entry, 3, "out.bin".as_ref());
        assert_eq!(info.filesystem, "fat32");
        assert_eq!(info.confidence, "Live");
        assert_eq!(info.bytes_written, 3);
        assert_eq!(info.output_name, "out.bin");
        let missing_parent = RecoverRequest {
            image_path: Some("x.img".into()),
            device_id: None,
            entry_path: "a.txt".into(),
            output_path: "/definitely/not/a/real/dir/out.bin".into(),
        };
        assert!(recover_blocking(missing_parent)
            .unwrap_err()
            .contains("cannot resolve image"));
    }
}
