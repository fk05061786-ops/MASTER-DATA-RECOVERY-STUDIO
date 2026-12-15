//! Tauri 2 bridge for MASTER DATA RECOVERY STUDIO.
//!
//! Step M5.3: only `list_devices` exists. It calls the read-only
//! `mdrs_ports::discovery::discover()` and never opens a device.

use mdrs_engine::control::{CancelToken, Control, NoopSink, Progress, ProgressSink};
use mdrs_engine::fs_detect::{detect_filesystem, FilesystemKind};
use mdrs_engine::scan_types::{Confidence, ScanResult as EngineScanResult};
use mdrs_ports::discovery::{self, DeviceSelection, Discovery};
use mdrs_ports::{FileDevice, ReadOnlyDevice};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};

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
    pub operation_id: Option<String>,
}

/// One scanned entry, sanitized for display. Sizes stay u64 on the Rust side.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanEntryInfo {
    pub path: String,
    pub size_bytes: u64,
    pub first_cluster: u64,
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
    pub report_path: Option<String>,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverResultInfo {
    pub filesystem: String,
    pub confidence: String,
    pub bytes_written: u64,
    pub output_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub operation_id: String,
    pub stage: String,
    pub done: u64,
    pub total: u64,
    pub bad_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub output_path: String,
    pub map_path: Option<String>,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BadRangeInfo {
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResultInfo {
    pub total_bytes: u64,
    pub good_bytes: u64,
    pub bad_bytes: u64,
    pub bad_ranges: Vec<BadRangeInfo>,
    pub resumed_from: u64,
    pub verdict: String,
    pub output_name: String,
    pub map_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarveRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarveHitInfo {
    pub offset: u64,
    pub size: u64,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarveResultInfo {
    pub hits: Vec<CarveHitInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractCarveRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub offset: u64,
    pub output_path: String,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractCarveResultInfo {
    pub offset: u64,
    pub size: u64,
    pub kind: String,
    pub bytes_written: u64,
    pub output_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfoRequest {
    pub session_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfoResult {
    pub filesystem: String,
    pub source_size: u64,
    pub entry_count: usize,
    pub live: usize,
    pub best_effort: usize,
    pub carved: usize,
    pub deleted: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSessionRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub session_path: String,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSessionResult {
    pub filesystem: String,
    pub entry_count: usize,
    pub source_size: u64,
    pub session_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadSessionRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub session_path: String,
}

/// Recover from a saved session: load session, verify source, recover entry.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverFromSessionRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub session_path: String,
    pub entry_path: String,
    pub output_path: String,
    pub report_path: Option<String>,
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverFromSessionResult {
    pub filesystem: String,
    pub confidence: String,
    pub bytes_written: u64,
    pub output_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub entry_path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewBytesRequest {
    pub image_path: Option<String>,
    pub device_id: Option<String>,
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResultInfo {
    pub kind: String,
    pub mime: String,
    pub data_base64: String,
    pub text: Option<String>,
    pub size_bytes: u64,
    pub truncated: bool,
    pub confidence: String,
    pub filesystem: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadSessionResult {
    pub filesystem: String,
    pub source_size: u64,
    pub entry_count: usize,
    pub live: usize,
    pub best_effort: usize,
    pub carved: usize,
    pub deleted: usize,
    pub verified: bool,
}

#[derive(Default)]
pub struct AppState {
    tokens: Mutex<HashMap<String, CancelToken>>,
}

impl AppState {
    fn register(&self, id: &str) -> CancelToken {
        let token = CancelToken::new();
        self.tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id.to_string(), token.clone());
        token
    }

    fn cancel(&self, id: &str) -> bool {
        let token = self
            .tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .cloned();
        match token {
            Some(t) => {
                t.cancel();
                true
            }
            None => false,
        }
    }

    fn unregister(&self, id: &str) {
        self.tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
    }
}

static OP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn begin_operation(state: &AppState, requested: Option<String>) -> (String, CancelToken) {
    let id = match requested {
        Some(raw) => {
            let clean = sanitize(&raw, 128);
            if clean.is_empty() {
                fallback_operation_id()
            } else {
                clean
            }
        }
        None => fallback_operation_id(),
    };
    let token = state.register(&id);
    (id, token)
}

fn fallback_operation_id() -> String {
    format!("op-{}", OP_COUNTER.fetch_add(1, Ordering::Relaxed))
}

struct TauriProgressSink {
    app: AppHandle,
    operation_id: String,
}

impl ProgressSink for TauriProgressSink {
    fn on_progress(&mut self, p: Progress) {
        let _ = self.app.emit(
            "progress",
            ProgressEvent {
                operation_id: self.operation_id.clone(),
                stage: p.stage.to_string(),
                done: p.done,
                total: p.total,
                bad_bytes: p.bad_bytes,
            },
        );
    }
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

fn scan_raw(
    dev: &dyn ReadOnlyDevice,
    control: &mut Control<'_>,
) -> Result<(FilesystemKind, Vec<EngineScanResult>), String> {
    let mut boot = [0u8; 512];
    dev.read_at(0, &mut boot)
        .map_err(|e| format!("cannot read boot sector: {e}"))?;
    match detect_filesystem(&boot) {
        FilesystemKind::Fat32 => {
            let bs = mdrs_engine::fat32::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
            Ok((
                FilesystemKind::Fat32,
                mdrs_engine::fat32_scan::scan_with_control(dev, &bs, control)
                    .map_err(|e| format!("scan failed: {e}"))?,
            ))
        }
        FilesystemKind::ExFat => {
            let bs = mdrs_engine::exfat::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid exFAT volume: {e}"))?;
            Ok((
                FilesystemKind::ExFat,
                mdrs_engine::exfat_scan::scan_with_control(dev, &bs, control)
                    .map_err(|e| format!("scan failed: {e}"))?,
            ))
        }
        FilesystemKind::Ntfs => {
            mdrs_engine::ntfs::parse_boot_sector(dev)
                .map_err(|e| format!("not a valid NTFS volume: {e}"))?;
            Ok((
                FilesystemKind::Ntfs,
                mdrs_engine::ntfs_scan::scan_with_control(dev, control)
                    .map_err(|e| format!("scan failed: {e}"))?,
            ))
        }
        FilesystemKind::Unknown => Err("unknown filesystem".into()),
    }
}

fn scan_read_only(
    dev: &dyn ReadOnlyDevice,
    control: &mut Control<'_>,
) -> Result<ScanResultInfo, String> {
    let (kind, entries) = scan_raw(dev, control)?;
    Ok(ScanResultInfo {
        filesystem: kind.to_string(),
        entries: to_scan_entries(entries),
    })
}

fn scan_blocking(
    request: ScanRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<ScanResultInfo, String> {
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
    let mut control = Control::new(token, sink);
    scan_read_only(dev.as_ref(), &mut control)
}

#[tauri::command]
async fn scan(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ScanRequest,
) -> Result<ScanResultInfo, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        scan_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("scan task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

#[tauri::command]
fn cancel(state: State<'_, AppState>, operation_id: String) -> bool {
    state.cancel(&sanitize(&operation_id, 128))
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

/// Refuse before creating any output when the destination directory
/// provably has less free space than the operation needs. An unqueryable
/// free-space value (`None`) never blocks the operation.
fn ensure_free_space(dir: &Path, needed: u64, what: &str) -> Result<(), String> {
    if needed == 0 {
        return Ok(());
    }
    match mdrs_ports::space::available_space_bytes(dir) {
        Some(free) if free < needed => Err(format!(
            "not enough free space in destination for {what}: need {needed} bytes, only {free} available"
        )),
        _ => Ok(()),
    }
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
    control: &mut Control<'_>,
) -> Result<u64, String> {
    let table = mdrs_engine::ntfs_scan::load_records_with_control(dev, bs, control)
        .map_err(|e| format!("scan failed: {e}"))?;
    let (idx, stream) = mdrs_engine::ntfs_scan::locate_stream_path(&table, path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let res = match (stream.is_empty(), deleted) {
        (true, false) => mdrs_engine::ntfs_recover::recover_live_resolved_with_control(
            dev, bs, &table, idx, out, control,
        ),
        (true, true) => mdrs_engine::ntfs_recover::recover_deleted_resolved_with_control(
            dev, bs, &table, idx, out, control,
        ),
        (false, false) => mdrs_engine::ntfs_recover::recover_live_resolved_named_with_control(
            dev, bs, &table, idx, &stream, out, control,
        ),
        (false, true) => mdrs_engine::ntfs_recover::recover_deleted_resolved_named_with_control(
            dev, bs, &table, idx, &stream, out, control,
        ),
    };
    res.map_err(|e| e.to_string())
}

fn recover_entry(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    entry: &EngineScanResult,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, String> {
    match (target, entry.confidence) {
        (Target::Fat32(bs), Confidence::Live) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            mdrs_engine::fat32_recover::recover_live_with_control(
                dev,
                bs,
                entry.first_cluster,
                size,
                out,
                control,
            )
            .map_err(|e| e.to_string())
        }
        (Target::Fat32(bs), Confidence::BestEffortGuess) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            mdrs_engine::fat32_recover::recover_deleted_with_control(
                dev,
                bs,
                entry.first_cluster,
                size,
                out,
                control,
            )
            .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::Live) => {
            mdrs_engine::exfat_recover::recover_live_with_control(
                dev,
                bs,
                entry.first_cluster,
                entry.size,
                out,
                control,
            )
            .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::BestEffortGuess) => {
            mdrs_engine::exfat_recover::recover_deleted_with_control(
                dev,
                bs,
                entry.first_cluster,
                entry.size,
                out,
                control,
            )
            .map_err(|e| e.to_string())
        }
        (Target::Ntfs(bs), Confidence::Live) => {
            ntfs_recover_one(dev, bs, &entry.path, false, out, control)
        }
        (Target::Ntfs(bs), Confidence::BestEffortGuess) => {
            ntfs_recover_one(dev, bs, &entry.path, true, out, control)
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

fn recover_blocking(
    request: RecoverRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<RecoverResultInfo, String> {
    let image_path = request.image_path.map(|p| sanitize(&p, 4096));
    let device_id = request.device_id.map(|d| sanitize(&d, 256));
    let entry_path = sanitize(&request.entry_path, 1024);
    let output_path = sanitize(&request.output_path, 4096);
    let report_path = request
        .report_path
        .map(|p| sanitize(&p, 4096))
        .filter(|p| !p.is_empty());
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
    let source_display = sanitize(&sources[0].display().to_string(), 512);
    let report_file: Option<PathBuf> = match &report_path {
        Some(rp) => {
            let (rdir, rname) = output_dest(rp)?;
            ensure_no_conflict(&sources, &rdir, &rname, kind)?;
            if rdir.join(&rname) == out_dir.join(&out_name) {
                return Err("report file must differ from the recovery output".into());
            }
            Some(rdir.join(&rname))
        }
        None => None,
    };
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
    ensure_free_space(&out_dir, entry.size, "recovery")?;
    let out_file_path = out_dir.join(&out_name);
    let mut out_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out_file_path)
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let result = {
        let mut control = Control::new(token, sink);
        recover_entry(dev.as_ref(), &target, entry, &mut out_file, &mut control)
    };
    let outcome: Result<RecoverResultInfo, String> = match result {
        Ok(n) if n == entry.size => Ok(make_recover_result(&target, entry, n, &out_name)),
        Ok(n) => {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            Err(sanitize(
                &format!("size mismatch: wrote {n}, expected {}", entry.size),
                512,
            ))
        }
        Err(e) => {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            Err(sanitize(&format!("recover failed: {e}"), 512))
        }
    };
    if let Some(report_file) = &report_file {
        let (size, sha256) = if out_file_path.exists() {
            let size = std::fs::metadata(&out_file_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let sha = mdrs_engine::report::sha256_of_file(&out_file_path)
                .map_err(|e| format!("report failed: {e}"))?;
            (size, sha)
        } else {
            (0, String::new())
        };
        let error = if token.is_cancelled() {
            Some("CANCELLED".to_string())
        } else {
            outcome.as_ref().err().cloned()
        };
        mdrs_engine::report::append_report(
            report_file,
            &mdrs_engine::report::ReportEntry {
                source_path: source_display.clone(),
                output_path: out_file_path.display().to_string(),
                size,
                sha256,
                label: mdrs_engine::report::confidence_label(entry.confidence),
                error,
            },
        )
        .map_err(|e| format!("report failed: {e}"))?;
    }
    outcome
}

#[tauri::command]
async fn recover(
    app: AppHandle,
    state: State<'_, AppState>,
    request: RecoverRequest,
) -> Result<RecoverResultInfo, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        recover_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("recover task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

fn open_source(
    image_path: Option<String>,
    device_id: Option<String>,
    what: &str,
) -> Result<(Box<dyn ReadOnlyDevice>, Vec<PathBuf>, &'static str), String> {
    let image_path = image_path.map(|p| sanitize(&p, 4096));
    let device_id = device_id.map(|d| sanitize(&d, 256));
    match (image_path.as_deref(), device_id.as_deref()) {
        (Some(path), None) if !path.is_empty() => {
            let canon =
                std::fs::canonicalize(path).map_err(|e| format!("cannot resolve image: {e}"))?;
            let dev = FileDevice::open(Path::new(path))
                .map_err(|e| format!("cannot open image read-only: {e}"))?;
            Ok((Box::new(dev), vec![canon], "image"))
        }
        (None, Some(id)) if !id.is_empty() => {
            let disc = discovery::discover().map_err(|e| format!("discovery failed: {e}"))?;
            let sel = discovery::resolve_device_id(&disc, id)?;
            let sources = selection_sources(&sel, id);
            let dev = discovery::open_selection(&sel, &|disk_id| {
                FileDevice::open(&discovery::disk_device_path(disk_id))
            })
            .map_err(|e| format!("cannot open device read-only: {e}"))?;
            Ok((dev, sources, "device"))
        }
        _ => Err(format!(
            "{what} needs exactly one source: imagePath or deviceId"
        )),
    }
}

fn make_image_result(
    report: &mdrs_engine::imaging::ImageReport,
    out_name: &std::ffi::OsStr,
    map_name: &std::ffi::OsStr,
    sector_size: u64,
) -> ImageResultInfo {
    let verdict = if report.bad_bytes == 0 {
        "COMPLETE".to_string()
    } else {
        format!(
            "COMPLETE WITH {} BAD SECTORS",
            report.bad_bytes.div_ceil(sector_size.max(1))
        )
    };
    ImageResultInfo {
        total_bytes: report.total,
        good_bytes: report.good_bytes,
        bad_bytes: report.bad_bytes,
        bad_ranges: report
            .bad_ranges
            .iter()
            .map(|r| BadRangeInfo {
                offset: r.offset,
                length: r.length,
            })
            .collect(),
        resumed_from: report.resumed_from,
        verdict,
        output_name: sanitize(&out_name.to_string_lossy(), 256),
        map_name: sanitize(&map_name.to_string_lossy(), 256),
    }
}

fn create_image_blocking(
    request: ImageRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<ImageResultInfo, String> {
    let output_path = sanitize(&request.output_path, 4096);
    if output_path.is_empty() {
        return Err("create_image needs an output path".into());
    }
    let explicit_map = request
        .map_path
        .map(|p| sanitize(&p, 4096))
        .filter(|p| !p.is_empty());
    let map_path_str = explicit_map.unwrap_or_else(|| format!("{output_path}.map"));
    let (dev, sources, kind) = open_source(request.image_path, request.device_id, "create_image")?;
    let (out_dir, out_name) = output_dest(&output_path)?;
    ensure_no_conflict(&sources, &out_dir, &out_name, kind)?;
    let (map_dir, map_name) = output_dest(&map_path_str)?;
    ensure_no_conflict(&sources, &map_dir, &map_name, kind)?;
    if map_dir.join(&map_name) == out_dir.join(&out_name) {
        return Err("map file must differ from the output image".into());
    }
    let out_full = out_dir.join(&out_name);
    let map_full = map_dir.join(&map_name);
    let out_exists = out_full.exists();
    let map_exists = map_full.exists();
    if out_exists && !map_exists {
        return Err(
            "output image exists without a map file; refusing (remove the image or pass a map to an existing image+map pair)"
                .into(),
        );
    }
    if map_exists && !out_exists {
        return Err("map file exists without an image; refusing".into());
    }
    let mut file = if out_exists {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&out_full)
    } else {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&out_full)
    }
    .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let mut map = if map_exists {
        match mdrs_engine::imaging::ImageMap::load(&map_full) {
            Ok(m) => m,
            Err(e) => {
                // A fresh image with no map is an orphan that would block
                // retry; remove it. Never touch an existing resume pair.
                if !out_exists {
                    drop(file);
                    let _ = std::fs::remove_file(&out_full);
                }
                return Err(format!("cannot load map: {e}"));
            }
        }
    } else {
        mdrs_engine::imaging::ImageMap::new()
    };
    // Space precheck before imaging starts. A fresh image rejected here
    // must not be left behind as a map-less orphan; a resume pair is kept.
    let needed = dev.size().saturating_sub(map.processed());
    if let Err(e) = ensure_free_space(&out_dir, needed, "image output") {
        if !out_exists {
            drop(file);
            let _ = std::fs::remove_file(&out_full);
        }
        return Err(e);
    }
    let opts = mdrs_engine::imaging::ImageOpts {
        map_path: Some(map_full.clone()),
        ..Default::default()
    };
    let sector_size = opts.sector_size;
    let report = match mdrs_engine::imaging::image_device(
        dev.as_ref(),
        &mut file,
        &mut map,
        &opts,
        token,
        sink,
    ) {
        Ok(r) => r,
        Err(e) => {
            // If imaging failed before the first map was saved, a fresh
            // image file with no map is an orphan that blocks retry; remove
            // it. If a map exists the pair is resumable — keep both, and
            // never delete a pre-existing resume image.
            if !out_exists && !map_full.exists() {
                drop(file);
                let _ = std::fs::remove_file(&out_full);
            }
            return Err(sanitize(&format!("imaging failed: {e}"), 512));
        }
    };
    Ok(make_image_result(
        &report,
        &out_name,
        &map_name,
        sector_size,
    ))
}

fn carve_blocking(
    request: CarveRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<CarveResultInfo, String> {
    let (dev, _sources, _kind) = open_source(request.image_path, request.device_id, "carve")?;
    let mut control = Control::new(token, sink);
    let hits = mdrs_engine::carve::scan_carves_with_control(dev.as_ref(), &mut control)
        .map_err(|e| sanitize(&format!("carve failed: {e}"), 512))?;
    Ok(CarveResultInfo {
        hits: hits
            .into_iter()
            .map(|h| CarveHitInfo {
                offset: h.offset,
                size: h.size,
                kind: h.kind.as_str().to_string(),
            })
            .collect(),
    })
}

#[tauri::command]
async fn create_image(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ImageRequest,
) -> Result<ImageResultInfo, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        create_image_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("create_image task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

#[tauri::command]
async fn carve(
    app: AppHandle,
    state: State<'_, AppState>,
    request: CarveRequest,
) -> Result<CarveResultInfo, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        carve_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("carve task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

fn make_extract_result(
    hit: &mdrs_engine::carve::CarveResult,
    bytes_written: u64,
    out_name: &std::ffi::OsStr,
) -> ExtractCarveResultInfo {
    ExtractCarveResultInfo {
        offset: hit.offset,
        size: hit.size,
        kind: hit.kind.as_str().to_string(),
        bytes_written,
        output_name: sanitize(&out_name.to_string_lossy(), 256),
    }
}

fn extract_carve_blocking(
    request: ExtractCarveRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<ExtractCarveResultInfo, String> {
    let output_path = sanitize(&request.output_path, 4096);
    if output_path.is_empty() {
        return Err("extract_carve needs an output path".into());
    }
    let (dev, sources, kind) = open_source(request.image_path, request.device_id, "extract_carve")?;
    let (out_dir, out_name) = output_dest(&output_path)?;
    ensure_no_conflict(&sources, &out_dir, &out_name, kind)?;
    let out_file_path = out_dir.join(&out_name);
    let mut control = Control::new(token, sink);
    let hits = mdrs_engine::carve::scan_carves_with_control(dev.as_ref(), &mut control)
        .map_err(|e| sanitize(&format!("carve failed: {e}"), 512))?;
    let hit = hits
        .iter()
        .find(|h| h.offset == request.offset)
        .ok_or_else(|| {
            format!(
                "no carved hit at offset {} (run carve to list hits)",
                request.offset
            )
        })?
        .clone();
    ensure_free_space(&out_dir, hit.size, "carved extract")?;
    let mut out_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out_file_path)
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let written = mdrs_engine::carve::extract_carve_with_control(
        dev.as_ref(),
        &hit,
        &mut out_file,
        &mut control,
    );
    let bytes = match written {
        Ok(n) if n == hit.size => n,
        Ok(n) => {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            return Err(sanitize(
                &format!("size mismatch: wrote {n}, expected {}", hit.size),
                512,
            ));
        }
        Err(e) => {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            return Err(sanitize(&format!("carve extract failed: {e}"), 512));
        }
    };
    Ok(make_extract_result(&hit, bytes, &out_name))
}

fn make_session_info(session: &mdrs_engine::session::Session) -> SessionInfoResult {
    let (mut live, mut best_effort, mut carved, mut deleted) = (0usize, 0usize, 0usize, 0usize);
    for e in &session.entries {
        match e.confidence {
            Confidence::Live => live += 1,
            Confidence::BestEffortGuess => best_effort += 1,
            Confidence::Carved => carved += 1,
        }
        if e.is_deleted {
            deleted += 1;
        }
    }
    SessionInfoResult {
        filesystem: match session.entries.first() {
            Some(first) => match first.fs {
                mdrs_engine::session::SessionFs::Fat32 => "fat32",
                mdrs_engine::session::SessionFs::ExFat => "exfat",
                mdrs_engine::session::SessionFs::Ntfs => "ntfs",
                mdrs_engine::session::SessionFs::Carve => "carve",
            }
            .to_string(),
            None => "unknown".to_string(),
        },
        source_size: session.source_size,
        entry_count: session.entries.len(),
        live,
        best_effort,
        carved,
        deleted,
    }
}

#[tauri::command]
async fn extract_carve(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ExtractCarveRequest,
) -> Result<ExtractCarveResultInfo, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        extract_carve_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("extract_carve task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

#[tauri::command]
fn session_info(request: SessionInfoRequest) -> Result<SessionInfoResult, String> {
    let path = sanitize(&request.session_path, 4096);
    if path.is_empty() {
        return Err("session_info needs a session path".into());
    }
    let session = mdrs_engine::session::load_session(Path::new(&path))
        .map_err(|e| sanitize(&format!("cannot load session: {e}"), 512))?;
    Ok(make_session_info(&session))
}

fn check_not_source(sources: &[PathBuf], path: &str, kind: &str) -> Result<PathBuf, String> {
    let (dir, name) = output_dest(path)?;
    ensure_no_conflict(sources, &dir, &name, kind)?;
    Ok(dir.join(&name))
}

fn session_fs_kind(dev: &dyn ReadOnlyDevice) -> Option<mdrs_engine::session::SessionFs> {
    let mut boot = [0u8; 512];
    dev.read_at(0, &mut boot).ok()?;
    match detect_filesystem(&boot) {
        FilesystemKind::Fat32 => Some(mdrs_engine::session::SessionFs::Fat32),
        FilesystemKind::ExFat => Some(mdrs_engine::session::SessionFs::ExFat),
        FilesystemKind::Ntfs => Some(mdrs_engine::session::SessionFs::Ntfs),
        FilesystemKind::Unknown => None,
    }
}

fn save_session_blocking(
    request: SaveSessionRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<SaveSessionResult, String> {
    let session_path = sanitize(&request.session_path, 4096);
    if session_path.is_empty() {
        return Err("save_session needs a session path".into());
    }
    let (dev, sources, kind) = open_source(request.image_path, request.device_id, "save_session")?;
    let session_file = check_not_source(&sources, &session_path, kind)?;
    let mut control = Control::new(token, sink);
    let (detected, entries) = scan_raw(dev.as_ref(), &mut control)?;
    let Some(fs) = session_fs_kind(dev.as_ref()) else {
        return Err("unknown filesystem (run detect on the image)".into());
    };
    let session = mdrs_engine::session::session_from_scan(dev.as_ref(), fs, &entries)
        .map_err(|e| format!("session failed: {e}"))?;
    mdrs_engine::session::save_session(&session_file, &session)
        .map_err(|e| format!("cannot save session: {e}"))?;
    Ok(SaveSessionResult {
        filesystem: detected.to_string(),
        entry_count: entries.len(),
        source_size: session.source_size,
        session_name: sanitize(
            &session_file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            256,
        ),
    })
}

fn load_session_blocking(request: LoadSessionRequest) -> Result<LoadSessionResult, String> {
    let session_path = sanitize(&request.session_path, 4096);
    if session_path.is_empty() {
        return Err("load_session needs a session path".into());
    }
    let (dev, sources, kind) = open_source(request.image_path, request.device_id, "load_session")?;
    let session_file = check_not_source(&sources, &session_path, kind)?;
    let session = mdrs_engine::session::load_session(&session_file)
        .map_err(|e| format!("cannot load session: {e}"))?;
    mdrs_engine::session::verify_source(dev.as_ref(), &session)
        .map_err(|e| format!("session refused: {e}"))?;
    let info = make_session_info(&session);
    Ok(LoadSessionResult {
        filesystem: info.filesystem,
        source_size: info.source_size,
        entry_count: info.entry_count,
        live: info.live,
        best_effort: info.best_effort,
        carved: info.carved,
        deleted: info.deleted,
        verified: true,
    })
}

fn recover_from_session_blocking(
    request: RecoverFromSessionRequest,
    token: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<RecoverFromSessionResult, String> {
    let session_path = sanitize(&request.session_path, 4096);
    let entry_path = sanitize(&request.entry_path, 1024);
    let output_path = sanitize(&request.output_path, 4096);
    let report_path = request
        .report_path
        .map(|p| sanitize(&p, 4096))
        .filter(|p| !p.is_empty());
    if session_path.is_empty() {
        return Err("recover_from_session needs a session path".into());
    }
    if entry_path.is_empty() {
        return Err("recover_from_session needs an entry path from scan".into());
    }
    if output_path.is_empty() {
        return Err("recover_from_session needs an output path".into());
    }
    let (dev, sources, kind) = open_source(
        request.image_path,
        request.device_id,
        "recover_from_session",
    )?;
    let session_file = check_not_source(&sources, &session_path, kind)?;
    let session = mdrs_engine::session::load_session(&session_file)
        .map_err(|e| format!("cannot load session: {e}"))?;
    mdrs_engine::session::verify_source(dev.as_ref(), &session)
        .map_err(|e| format!("session refused: {e}"))?;
    let (out_dir, out_name) = output_dest(&output_path)?;
    ensure_no_conflict(&sources, &out_dir, &out_name, kind)?;
    let report_file: Option<PathBuf> = match &report_path {
        Some(rp) => {
            let (rdir, rname) = output_dest(rp)?;
            ensure_no_conflict(&sources, &rdir, &rname, kind)?;
            if rdir.join(&rname) == out_dir.join(&out_name) {
                return Err("report file must differ from the recovery output".into());
            }
            Some(rdir.join(&rname))
        }
        None => None,
    };
    let entry = session
        .entries
        .iter()
        .find(|e| e.path == entry_path)
        .ok_or_else(|| "path not found in session".to_string())?;
    ensure_free_space(&out_dir, entry.size, "recovery")?;
    let out_file_path = out_dir.join(&out_name);
    let mut out_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out_file_path)
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let bytes_written = if entry.fs == mdrs_engine::session::SessionFs::Carve {
        let kind = match entry.carve_kind {
            Some(k) => k,
            None => {
                drop(out_file);
                let _ = std::fs::remove_file(&out_file_path);
                return Err("session carve entry missing kind".to_string());
            }
        };
        let hit = mdrs_engine::carve::CarveResult {
            offset: entry.carve_offset,
            size: entry.size,
            kind,
        };
        let mut control = Control::new(token, sink);
        let n = mdrs_engine::carve::extract_carve_with_control(
            dev.as_ref(),
            &hit,
            &mut out_file,
            &mut control,
        );
        match n {
            Ok(n) if n == entry.size => n,
            Ok(n) => {
                drop(out_file);
                let _ = std::fs::remove_file(&out_file_path);
                return Err(sanitize(
                    &format!("size mismatch: wrote {n}, expected {}", entry.size),
                    512,
                ));
            }
            Err(e) => {
                drop(out_file);
                let _ = std::fs::remove_file(&out_file_path);
                return Err(sanitize(&format!("recover failed: {e}"), 512));
            }
        }
    } else {
        let target = match open_target(dev.as_ref()) {
            Ok(t) => t,
            Err(e) => {
                drop(out_file);
                let _ = std::fs::remove_file(&out_file_path);
                return Err(e);
            }
        };
        let fs_matches = matches!(
            (entry.fs, &target),
            (mdrs_engine::session::SessionFs::Fat32, Target::Fat32(_))
                | (mdrs_engine::session::SessionFs::ExFat, Target::ExFat(_))
                | (mdrs_engine::session::SessionFs::Ntfs, Target::Ntfs(_))
        );
        if !fs_matches {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            return Err("session entry filesystem does not match source".into());
        }
        let sr = mdrs_engine::scan_types::ScanResult {
            path: entry.path.clone(),
            size: entry.size,
            first_cluster: entry.first_cluster,
            is_deleted: entry.is_deleted,
            confidence: entry.confidence,
        };
        let mut control = Control::new(token, sink);
        let n = match recover_entry(dev.as_ref(), &target, &sr, &mut out_file, &mut control) {
            Ok(n) => n,
            Err(e) => {
                drop(out_file);
                let _ = std::fs::remove_file(&out_file_path);
                return Err(e);
            }
        };
        if n != entry.size {
            drop(out_file);
            let _ = std::fs::remove_file(&out_file_path);
            return Err(sanitize(
                &format!("size mismatch: wrote {n}, expected {}", entry.size),
                512,
            ));
        }
        n
    };
    if let Some(report_file) = &report_file {
        let (size, sha256) = if out_file_path.exists() {
            let size = std::fs::metadata(&out_file_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let sha = mdrs_engine::report::sha256_of_file(&out_file_path)
                .map_err(|e| format!("report failed: {e}"))?;
            (size, sha)
        } else {
            (0, String::new())
        };
        let error = if token.is_cancelled() {
            Some("CANCELLED".to_string())
        } else {
            None
        };
        mdrs_engine::report::append_report(
            report_file,
            &mdrs_engine::report::ReportEntry {
                source_path: sanitize(&sources[0].display().to_string(), 512),
                output_path: out_file_path.display().to_string(),
                size,
                sha256,
                label: mdrs_engine::report::confidence_label(entry.confidence),
                error,
            },
        )
        .map_err(|e| format!("report failed: {e}"))?;
    }
    Ok(RecoverFromSessionResult {
        filesystem: match entry.fs {
            mdrs_engine::session::SessionFs::Fat32 => "fat32",
            mdrs_engine::session::SessionFs::ExFat => "exfat",
            mdrs_engine::session::SessionFs::Ntfs => "ntfs",
            mdrs_engine::session::SessionFs::Carve => "carve",
        }
        .to_string(),
        // Local label (not report::confidence_label) so the UI sees the same
        // "Live"/"BestEffortGuess"/"Carved" casing as scan/recover results.
        confidence: confidence_label(entry.confidence).to_string(),
        bytes_written,
        output_name: sanitize(&out_name.to_string_lossy(), 256),
    })
}

// --- Bounded read-only preview (no temp files; encrypted entries refused) ---

const PREVIEW_CAP: usize = 256 * 1024;

/// Write sink that keeps only the first `cap` bytes but reports consuming all
/// input, so `recover_entry` byte accounting still matches the entry size.
struct BoundedWriter {
    buf: Vec<u8>,
    cap: usize,
}

impl std::io::Write for BoundedWriter {
    fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
        let room = self.cap.saturating_sub(self.buf.len());
        let take = room.min(input.len());
        self.buf.extend_from_slice(&input[..take]);
        Ok(input.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Classify preview bytes by magic first, then UTF-8 text heuristics.
/// Returns (kind, mime, is_text).
fn classify_preview(bytes: &[u8]) -> (&'static str, &'static str, bool) {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        ("image", "image/png", false)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("image", "image/jpeg", false)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("image", "image/gif", false)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ("image", "image/webp", false)
    } else if !bytes.is_empty()
        && !bytes.contains(&0)
        && match std::str::from_utf8(bytes) {
            Ok(_) => true,
            // Incomplete trailing sequence: file was cut at the preview cap.
            Err(e) => e.error_len().is_none(),
        }
    {
        ("text", "text/plain", true)
    } else {
        ("binary", "application/octet-stream", false)
    }
}

fn make_preview_result(
    bytes: &[u8],
    full_size: u64,
    confidence: String,
    filesystem: String,
) -> PreviewResultInfo {
    let (kind, mime, is_text) = classify_preview(bytes);
    PreviewResultInfo {
        kind: kind.to_string(),
        mime: mime.to_string(),
        data_base64: if kind == "image" {
            base64_encode(bytes)
        } else {
            String::new()
        },
        text: if is_text {
            Some(
                String::from_utf8_lossy(bytes)
                    .trim_end_matches('\u{fffd}')
                    .to_string(),
            )
        } else {
            None
        },
        size_bytes: full_size,
        truncated: (bytes.len() as u64) < full_size,
        confidence,
        filesystem,
    }
}

fn preview_entry_blocking(request: PreviewRequest) -> Result<PreviewResultInfo, String> {
    let entry_path = sanitize(&request.entry_path, 1024);
    if entry_path.is_empty() {
        return Err("preview_entry needs an entry path from scan".into());
    }
    // Encrypted NTFS entries are excluded from scan results by the engine and
    // the recover path refuses them, so they can never be previewed here.
    let (dev, _sources, _kind) = open_source(request.image_path, request.device_id, "preview_entry")?;
    let target = open_target(dev.as_ref())?;
    let list = scan_for_target(dev.as_ref(), &target)?;
    let entry = list
        .iter()
        .find(|r| r.path == entry_path)
        .ok_or_else(|| {
            "path not found in scan (use the exact path from scan; encrypted entries are refused)"
                .to_string()
        })?;
    let token = CancelToken::new();
    let mut sink = NoopSink;
    let mut control = Control::new(&token, &mut sink);
    let mut writer = BoundedWriter {
        buf: Vec::new(),
        cap: PREVIEW_CAP,
    };
    let n = recover_entry(dev.as_ref(), &target, entry, &mut writer, &mut control)?;
    if n != entry.size {
        return Err(sanitize(
            &format!("size mismatch: wrote {n}, expected {}", entry.size),
            512,
        ));
    }
    Ok(make_preview_result(
        &writer.buf,
        entry.size,
        confidence_label(entry.confidence).to_string(),
        target.filesystem_label().to_string(),
    ))
}

fn preview_bytes_blocking(request: PreviewBytesRequest) -> Result<PreviewResultInfo, String> {
    if request.size == 0 {
        return Err("preview size is 0".into());
    }
    let (dev, _sources, _kind) =
        open_source(request.image_path, request.device_id, "preview_bytes")?;
    let want = request.size.min(PREVIEW_CAP as u64) as usize;
    let mut buf = vec![0u8; want];
    dev.read_at(request.offset, &mut buf)
        .map_err(|e| format!("preview read failed: {e}"))?;
    Ok(make_preview_result(
        &buf,
        request.size,
        "Carved".to_string(),
        "carve".to_string(),
    ))
}

#[tauri::command]
async fn preview_entry(request: PreviewRequest) -> Result<PreviewResultInfo, String> {
    tauri::async_runtime::spawn_blocking(move || preview_entry_blocking(request))
        .await
        .map_err(|e| format!("preview task failed: {e}"))?
}

#[tauri::command]
async fn preview_bytes(request: PreviewBytesRequest) -> Result<PreviewResultInfo, String> {
    tauri::async_runtime::spawn_blocking(move || preview_bytes_blocking(request))
        .await
        .map_err(|e| format!("preview task failed: {e}"))?
}

#[tauri::command]
async fn save_session(
    app: AppHandle,
    state: State<'_, AppState>,
    request: SaveSessionRequest,
) -> Result<SaveSessionResult, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        save_session_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("save_session task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

#[tauri::command]
async fn load_session(request: LoadSessionRequest) -> Result<LoadSessionResult, String> {
    tauri::async_runtime::spawn_blocking(move || load_session_blocking(request))
        .await
        .map_err(|e| format!("load_session task failed: {e}"))?
}

#[tauri::command]
async fn recover_from_session(
    app: AppHandle,
    state: State<'_, AppState>,
    request: RecoverFromSessionRequest,
) -> Result<RecoverFromSessionResult, String> {
    let (operation_id, token) = begin_operation(&state, request.operation_id.clone());
    let sink = TauriProgressSink {
        app: app.clone(),
        operation_id: operation_id.clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut sink = sink;
        recover_from_session_blocking(request, &token, &mut sink)
    })
    .await
    .map_err(|e| format!("recover_from_session task failed: {e}"))?;
    state.unregister(&operation_id);
    result
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            list_devices,
            scan,
            recover,
            cancel,
            create_image,
            carve,
            extract_carve,
            session_info,
            save_session,
            load_session,
            recover_from_session,
            preview_entry,
            preview_bytes
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::discovery::{Partition, PhysicalDisk};

    #[test]
    fn base64_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
    }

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
        let token = CancelToken::new();
        let both = ScanRequest {
            image_path: Some("x.img".into()),
            device_id: Some("sda".into()),
            operation_id: None,
        };
        assert!(
            scan_blocking(both, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("exactly one source")
        );
        let neither = ScanRequest {
            image_path: None,
            device_id: None,
            operation_id: None,
        };
        assert!(
            scan_blocking(neither, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("exactly one source")
        );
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
        let token = CancelToken::new();
        let both = RecoverRequest {
            image_path: Some("x.img".into()),
            device_id: Some("sda".into()),
            entry_path: "a.txt".into(),
            output_path: "/tmp/out.bin".into(),
            report_path: None,
            operation_id: None,
        };
        assert!(
            recover_blocking(both, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("exactly one source")
        );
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
            report_path: None,
            operation_id: None,
        };
        assert!(
            recover_blocking(missing_parent, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("cannot resolve image")
        );
    }

    #[test]
    fn cancel_registry_trips_token_once() {
        let state = AppState::default();
        let token = state.register("op-1");
        assert!(!token.is_cancelled());
        assert!(state.cancel("op-1"));
        assert!(token.is_cancelled());
        assert!(!state.cancel("missing"));
        state.unregister("op-1");
        assert!(!state.cancel("op-1"));
    }

    #[test]
    fn extract_carve_refuses_output_equal_to_source() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-carve-src-{}", std::process::id()));
        std::fs::write(&src, b"hello world, no signatures here").unwrap();
        let req = ExtractCarveRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            offset: 0,
            output_path: src.to_string_lossy().into_owned(),
            operation_id: None,
        };
        let err =
            extract_carve_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        assert!(err.contains("conflicts with the source image"), "{err}");
        let req = ExtractCarveRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            offset: 0,
            output_path: {
                let mut p = src.clone();
                p.set_file_name("carve-out.bin");
                p.to_string_lossy().into_owned()
            },
            operation_id: None,
        };
        let err =
            extract_carve_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        std::fs::remove_file(&src).ok();
        assert!(err.contains("no carved hit at offset 0"), "{err}");
    }

    #[test]
    fn extract_carve_result_mapping() {
        let hit = mdrs_engine::carve::CarveResult {
            offset: 4096,
            size: 128,
            kind: mdrs_engine::carve::CarveKind::Png,
        };
        let info = make_extract_result(&hit, 128, "hit.png".as_ref());
        assert_eq!(info.offset, 4096);
        assert_eq!(info.kind, "png");
        assert_eq!(info.bytes_written, 128);
        assert_eq!(info.output_name, "hit.png");
    }

    #[test]
    fn session_info_mapping_counts() {
        let entry = |confidence, is_deleted| mdrs_engine::session::SessionEntry {
            fs: mdrs_engine::session::SessionFs::Ntfs,
            confidence,
            size: 1,
            first_cluster: 2,
            carve_offset: 0,
            carve_kind: None,
            is_deleted,
            path: "x".into(),
        };
        let session = mdrs_engine::session::Session {
            source_size: 999,
            source_prefix_sha256: "ab".into(),
            entries: vec![
                entry(Confidence::Live, false),
                entry(Confidence::BestEffortGuess, true),
                entry(Confidence::Carved, true),
            ],
        };
        let info = make_session_info(&session);
        assert_eq!(info.filesystem, "ntfs");
        assert_eq!(info.entry_count, 3);
        assert_eq!(info.live, 1);
        assert_eq!(info.best_effort, 1);
        assert_eq!(info.carved, 1);
        assert_eq!(info.deleted, 2);
        assert_eq!(info.source_size, 999);
    }

    #[test]
    fn recover_report_must_differ_from_output() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-rec-src-{}", std::process::id()));
        std::fs::write(&src, b"placeholder").unwrap();
        let out = {
            let mut p = src.clone();
            p.set_file_name("rec-out.bin");
            p.to_string_lossy().into_owned()
        };
        let req = RecoverRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            entry_path: "a.txt".into(),
            output_path: out.clone(),
            report_path: Some(out),
            operation_id: None,
        };
        let err = recover_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        std::fs::remove_file(&src).ok();
        assert!(err.contains("report file must differ"), "{err}");
    }

    #[test]
    fn image_result_mapping_and_verdicts() {
        let clean = mdrs_engine::imaging::ImageReport {
            total: 1000,
            good_bytes: 1000,
            bad_bytes: 0,
            bad_ranges: Vec::new(),
            resumed_from: 0,
        };
        let info = make_image_result(&clean, "out.img".as_ref(), "out.img.map".as_ref(), 512);
        assert_eq!(info.verdict, "COMPLETE");
        assert_eq!(info.total_bytes, 1000);
        let dirty = mdrs_engine::imaging::ImageReport {
            total: 1000,
            good_bytes: 488,
            bad_bytes: 512,
            bad_ranges: vec![mdrs_engine::imaging::MapRange {
                offset: 512,
                length: 512,
                status: mdrs_engine::imaging::RangeStatus::Bad,
            }],
            resumed_from: 256,
        };
        let info = make_image_result(&dirty, "out.img".as_ref(), "out.img.map".as_ref(), 512);
        assert_eq!(info.verdict, "COMPLETE WITH 1 BAD SECTORS");
        assert_eq!(info.bad_ranges[0].offset, 512);
        assert_eq!(info.resumed_from, 256);
    }

    #[test]
    fn image_and_carve_need_exactly_one_source() {
        let token = CancelToken::new();
        let req = ImageRequest {
            image_path: Some("x.img".into()),
            device_id: Some("sda".into()),
            output_path: "/tmp/out.img".into(),
            map_path: None,
            operation_id: None,
        };
        assert!(
            create_image_blocking(req, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("exactly one source")
        );
        let req = CarveRequest {
            image_path: None,
            device_id: None,
            operation_id: None,
        };
        assert!(
            carve_blocking(req, &token, &mut mdrs_engine::control::NoopSink)
                .unwrap_err()
                .contains("exactly one source")
        );
    }

    #[test]
    fn create_image_refuses_output_equal_to_source() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-img-src-{}", std::process::id()));
        std::fs::write(&src, b"not a real image").unwrap();
        let req = ImageRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            output_path: src.to_string_lossy().into_owned(),
            map_path: None,
            operation_id: None,
        };
        let err =
            create_image_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        std::fs::remove_file(&src).ok();
        assert!(err.contains("conflicts with the source image"), "{err}");
    }

    #[test]
    fn save_session_refuses_source_collision() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-sess-src-{}", std::process::id()));
        std::fs::write(&src, b"placeholder image bytes").unwrap();
        let req = SaveSessionRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            session_path: src.to_string_lossy().into_owned(),
            operation_id: None,
        };
        let err =
            save_session_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        std::fs::remove_file(&src).ok();
        assert!(err.contains("conflicts with the source image"), "{err}");
    }

    #[test]
    fn save_session_unknown_filesystem_refused() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-sess-junk-{}", std::process::id()));
        std::fs::write(&src, vec![0u8; 4096]).unwrap();
        let sess = {
            let mut p = src.clone();
            p.set_file_name("junk.session");
            p.to_string_lossy().into_owned()
        };
        let req = SaveSessionRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess,
            operation_id: None,
        };
        let err =
            save_session_blocking(req, &token, &mut mdrs_engine::control::NoopSink).unwrap_err();
        std::fs::remove_file(&src).ok();
        assert!(err.contains("unknown filesystem"), "{err}");
    }

    #[test]
    fn session_round_trip_load_verifies_source() {
        let tag = format!("mdrs-rt-{}", std::process::id());
        let src = std::env::temp_dir().join(format!("{tag}.img"));
        let other = std::env::temp_dir().join(format!("{tag}-other.img"));
        let sess = std::env::temp_dir().join(format!("{tag}.session"));
        std::fs::write(&src, vec![7u8; 2048]).unwrap();
        std::fs::write(&other, vec![9u8; 4096]).unwrap();
        let dev = FileDevice::open(&src).unwrap();
        let session = mdrs_engine::session::session_from_scan(
            &dev,
            mdrs_engine::session::SessionFs::Fat32,
            &[],
        )
        .unwrap();
        mdrs_engine::session::save_session(&sess, &session).unwrap();
        let req = LoadSessionRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess.to_string_lossy().into_owned(),
        };
        let info = load_session_blocking(req).unwrap();
        assert!(info.verified);
        assert_eq!(info.entry_count, 0);
        assert_eq!(info.source_size, 2048);
        let req = LoadSessionRequest {
            image_path: Some(other.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess.to_string_lossy().into_owned(),
        };
        let err = load_session_blocking(req).unwrap_err();
        std::fs::remove_file(&src).ok();
        std::fs::remove_file(&other).ok();
        std::fs::remove_file(&sess).ok();
        assert!(err.contains("session refused"), "{err}");
    }

    #[test]
    fn recover_from_session_refuses_source_mismatch() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-rfs-src-{}", std::process::id()));
        let other = std::env::temp_dir().join(format!("mdrs-rfs-other-{}", std::process::id()));
        let sess = std::env::temp_dir().join(format!("mdrs-rfs-sess-{}", std::process::id()));
        let out = std::env::temp_dir().join(format!("mdrs-rfs-out-{}", std::process::id()));
        std::fs::write(&src, vec![1u8; 4096]).unwrap();
        std::fs::write(&other, vec![2u8; 4096]).unwrap();
        let dev = FileDevice::open(&src).unwrap();
        let session = mdrs_engine::session::session_from_scan(
            &dev,
            mdrs_engine::session::SessionFs::Fat32,
            &[mdrs_engine::scan_types::ScanResult {
                path: "/a.txt".into(),
                size: 10,
                first_cluster: 2,
                is_deleted: false,
                confidence: Confidence::Live,
            }],
        )
        .unwrap();
        mdrs_engine::session::save_session(&sess, &session).unwrap();
        let req = RecoverFromSessionRequest {
            image_path: Some(other.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess.to_string_lossy().into_owned(),
            entry_path: "/a.txt".into(),
            output_path: out.to_string_lossy().into_owned(),
            report_path: None,
            operation_id: None,
        };
        let err = recover_from_session_blocking(req, &token, &mut mdrs_engine::control::NoopSink)
            .unwrap_err();
        std::fs::remove_file(&src).ok();
        std::fs::remove_file(&other).ok();
        std::fs::remove_file(&sess).ok();
        assert!(err.contains("session refused"), "{err}");
    }

    #[test]
    fn recover_from_session_refuses_destination_collision() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-rfs-src2-{}", std::process::id()));
        let sess = std::env::temp_dir().join(format!("mdrs-rfs-sess2-{}", std::process::id()));
        std::fs::write(&src, vec![3u8; 4096]).unwrap();
        let dev = FileDevice::open(&src).unwrap();
        let session = mdrs_engine::session::session_from_scan(
            &dev,
            mdrs_engine::session::SessionFs::Fat32,
            &[mdrs_engine::scan_types::ScanResult {
                path: "/b.txt".into(),
                size: 10,
                first_cluster: 3,
                is_deleted: false,
                confidence: Confidence::Live,
            }],
        )
        .unwrap();
        mdrs_engine::session::save_session(&sess, &session).unwrap();
        let req = RecoverFromSessionRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess.to_string_lossy().into_owned(),
            entry_path: "/b.txt".into(),
            output_path: src.to_string_lossy().into_owned(),
            report_path: None,
            operation_id: None,
        };
        let err = recover_from_session_blocking(req, &token, &mut mdrs_engine::control::NoopSink)
            .unwrap_err();
        std::fs::remove_file(&src).ok();
        std::fs::remove_file(&sess).ok();
        assert!(err.contains("conflicts with the source image"), "{err}");
    }

    #[test]
    fn recover_from_session_success() {
        let token = CancelToken::new();
        let src = std::env::temp_dir().join(format!("mdrs-rfs-src3-{}", std::process::id()));
        let sess = std::env::temp_dir().join(format!("mdrs-rfs-sess3-{}", std::process::id()));
        let out = std::env::temp_dir().join(format!("mdrs-rfs-out3-{}", std::process::id()));
        // Use a valid FAT32 image (51200 bytes = 100 sectors)
        let mut fat32_img = vec![0u8; 100 * 512];
        fat32_img[11..13].copy_from_slice(&512u16.to_le_bytes());
        fat32_img[13] = 1;
        fat32_img[14..16].copy_from_slice(&32u16.to_le_bytes());
        fat32_img[16] = 2;
        fat32_img[32..36].copy_from_slice(&(100u32).to_le_bytes());
        fat32_img[36..40].copy_from_slice(&1u32.to_le_bytes());
        fat32_img[44..48].copy_from_slice(&2u32.to_le_bytes());
        fat32_img[82..90].copy_from_slice(b"FAT32   ");
        fat32_img[510] = 0x55;
        fat32_img[511] = 0xAA;
        let fat_off = 32 * 512;
        for c in 2..=5u32 {
            let o = fat_off + (c as usize) * 4;
            fat32_img[o..o + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
        }
        let root = 34 * 512;
        fat32_img[root..root + 11].copy_from_slice(b"LIVE    TXT");
        fat32_img[root + 11] = 0x20;
        fat32_img[root + 20..root + 22].copy_from_slice(&((5u32 >> 16) as u16).to_le_bytes());
        fat32_img[root + 26..root + 28].copy_from_slice(&((5u32 & 0xFFFF) as u16).to_le_bytes());
        fat32_img[root + 28..root + 32].copy_from_slice(&5u32.to_le_bytes());
        let data = 34 * 512 + (5 - 2) * 512;
        fat32_img[data..data + 10].copy_from_slice(b"0123456789");
        std::fs::write(&src, fat32_img).unwrap();
        let dev = FileDevice::open(&src).unwrap();
        let session = mdrs_engine::session::session_from_scan(
            &dev,
            mdrs_engine::session::SessionFs::Fat32,
            &[mdrs_engine::scan_types::ScanResult {
                path: "/LIVE.TXT".into(),
                size: 10,
                first_cluster: 5,
                is_deleted: false,
                confidence: Confidence::Live,
            }],
        )
        .unwrap();
        mdrs_engine::session::save_session(&sess, &session).unwrap();
        let req = RecoverFromSessionRequest {
            image_path: Some(src.to_string_lossy().into_owned()),
            device_id: None,
            session_path: sess.to_string_lossy().into_owned(),
            entry_path: "/LIVE.TXT".into(),
            output_path: out.to_string_lossy().into_owned(),
            report_path: None,
            operation_id: None,
        };
        let res = recover_from_session_blocking(req, &token, &mut mdrs_engine::control::NoopSink);
        std::fs::remove_file(&src).ok();
        std::fs::remove_file(&sess).ok();
        if out.exists() {
            std::fs::remove_file(&out).ok();
        }
        assert!(res.is_ok(), "{res:?}");
        let info = res.unwrap();
        assert_eq!(info.filesystem, "fat32");
        assert_eq!(info.confidence, "Live");
        assert_eq!(info.bytes_written, 10);
    }
}
