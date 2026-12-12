use mdrs_engine::carve::{extract_carve_with_control, scan_carves_with_control};
use mdrs_engine::control::{
    install_ctrlc_handler, CancelToken, Control, NoopSink, Progress, ProgressSink,
};
use mdrs_engine::exfat::{parse_boot_sector as parse_exfat_boot_sector, ExFatBootSector};
use mdrs_engine::exfat_scan::scan as exfat_scan;
use mdrs_engine::fat32::{parse_boot_sector, Fat32BootSector};
use mdrs_engine::fat32_scan::{scan, Confidence};
use mdrs_engine::fs_detect::{detect_filesystem, FilesystemKind};
use mdrs_engine::imaging::{image_device, ImageMap, ImageOpts};
use mdrs_engine::ntfs::{parse_boot_sector as parse_ntfs_boot_sector, NtfsBootSector};
use mdrs_engine::ntfs_recover::{
    recover_deleted_resolved_named_with_control as ntfs_recover_deleted_named_with,
    recover_deleted_resolved_with_control as ntfs_recover_deleted_with,
    recover_live_resolved_named_with_control as ntfs_recover_live_named_with,
    recover_live_resolved_with_control as ntfs_recover_live_with,
};
use mdrs_engine::ntfs_scan::locate_stream_path as ntfs_locate_stream_path;
use mdrs_engine::ntfs_scan::scan as ntfs_scan;
use mdrs_engine::report::{append_report, confidence_label, sha256_of_file, ReportEntry};
use mdrs_engine::scan_types::ScanResult;
use mdrs_engine::session::{
    load_session, save_session, session_from_scan, verify_source, Session, SessionEntry, SessionFs,
};
use mdrs_ports::discovery::{self, DeviceSelection};
use mdrs_ports::{FileDevice, ReadOnlyDevice};
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

static CLI_TOKEN: std::sync::OnceLock<CancelToken> = std::sync::OnceLock::new();

/// Process-wide cancellation token wired to Ctrl-C (installed once).
fn cli_token() -> CancelToken {
    CLI_TOKEN
        .get_or_init(|| {
            let t = CancelToken::new();
            install_ctrlc_handler(t.clone());
            t
        })
        .clone()
}

fn note_if_cancelled(token: &CancelToken) {
    if token.is_cancelled() {
        eprintln!("cancelled, state saved/resumable");
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}

#[derive(Debug)]
enum Target {
    Fat32(Fat32BootSector),
    ExFat(ExFatBootSector),
    Ntfs(NtfsBootSector),
}

fn open_target(dev: &dyn ReadOnlyDevice) -> Result<Target, String> {
    let mut b = [0u8; 512];
    if dev.read_at(0, &mut b).is_ok() {
        match detect_filesystem(&b) {
            FilesystemKind::ExFat => {
                let bs = parse_exfat_boot_sector(dev)
                    .map_err(|e| format!("not a valid exFAT volume: {e}"))?;
                return Ok(Target::ExFat(bs));
            }
            FilesystemKind::Ntfs => {
                let bs = parse_ntfs_boot_sector(dev)
                    .map_err(|e| format!("not a valid NTFS volume: {e}"))?;
                return Ok(Target::Ntfs(bs));
            }
            FilesystemKind::Unknown => return Err("unknown filesystem".into()),
            FilesystemKind::Fat32 => {}
        }
    }
    let bs = parse_boot_sector(dev).map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
    Ok(Target::Fat32(bs))
}

fn open(image: &str) -> Result<(FileDevice, Target), String> {
    let dev = FileDevice::open(Path::new(image)).map_err(|e| format!("cannot open image: {e}"))?;
    let target = open_target(&dev)?;
    Ok((dev, target))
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

type OpenedDevice = (Box<dyn ReadOnlyDevice>, Target, Vec<PathBuf>);

fn open_device_raw(id: &str) -> Result<(Box<dyn ReadOnlyDevice>, Vec<PathBuf>), String> {
    let disc = discovery::discover().map_err(|e| {
        format!("discovery failed: {e} (proot/containers may block /sys and /proc)")
    })?;
    let sel = discovery::resolve_device_id(&disc, id)?;
    let sources = selection_sources(&sel, id);
    let dev = discovery::open_selection(&sel, &|disk_id| {
        FileDevice::open(&discovery::disk_device_path(disk_id))
    })
    .map_err(|e| {
        let path = discovery::disk_device_path(match &sel {
            DeviceSelection::WholeDisk { disk_id } => disk_id.as_str(),
            DeviceSelection::Partition { disk_id, .. } => disk_id.as_str(),
        });
        format!(
            "cannot open {} read-only: {e} (check permissions; never opens for write)",
            path.display()
        )
    })?;
    Ok((dev, sources))
}

fn open_device(id: &str) -> Result<OpenedDevice, String> {
    let (dev, sources) = open_device_raw(id)?;
    let target = open_target(dev.as_ref())?;
    Ok((dev, target, sources))
}

fn print_scan(list: &[ScanResult]) -> ExitCode {
    for r in list {
        let tag = match r.confidence {
            Confidence::Live => "LIVE",
            Confidence::BestEffortGuess => "DELETED (best-effort, unverified)",
            Confidence::Carved => "CARVED (unverified signature hit)",
        };
        println!(
            "{:>10}  cluster {:>6}  {}  {}",
            r.size, r.first_cluster, r.path, tag
        );
    }
    println!("{} entries", list.len());
    ExitCode::SUCCESS
}

fn scan_results(dev: &dyn ReadOnlyDevice) -> Result<Vec<ScanResult>, String> {
    scan_results_with_control(dev, &mut Control::new(&CancelToken::new(), &mut NoopSink))
}

fn scan_results_with_control(
    dev: &dyn ReadOnlyDevice,
    control: &mut Control<'_>,
) -> Result<Vec<ScanResult>, String> {
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b)
        .map_err(|e| format!("cannot read boot sector: {e}"))?;
    match detect_filesystem(&b) {
        FilesystemKind::Fat32 => {
            let bs =
                parse_boot_sector(dev).map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
            mdrs_engine::fat32_scan::scan_with_control(dev, &bs, control)
                .map_err(|e| format!("scan failed: {e}"))
        }
        FilesystemKind::ExFat => {
            let bs = parse_exfat_boot_sector(dev)
                .map_err(|e| format!("not a valid exFAT volume: {e}"))?;
            mdrs_engine::exfat_scan::scan_with_control(dev, &bs, control)
                .map_err(|e| format!("scan failed: {e}"))
        }
        FilesystemKind::Ntfs => {
            parse_ntfs_boot_sector(dev).map_err(|e| format!("not a valid NTFS volume: {e}"))?;
            mdrs_engine::ntfs_scan::scan_with_control(dev, control)
                .map_err(|e| format!("scan failed: {e}"))
        }
        FilesystemKind::Unknown => Err("unknown filesystem (run detect on the image)".into()),
    }
}

fn scan_and_print(dev: &dyn ReadOnlyDevice) -> ExitCode {
    match scan_results(dev) {
        Ok(list) => print_scan(&list),
        Err(e) => fail(&e),
    }
}

fn do_detect(image: &str) -> ExitCode {
    let dev = match FileDevice::open(Path::new(image)) {
        Ok(d) => d,
        Err(e) => return fail(&format!("cannot open image: {e}")),
    };
    let mut b = [0u8; 512];
    if let Err(e) = dev.read_at(0, &mut b) {
        return fail(&format!("cannot read boot sector: {e}"));
    }
    println!("{}", detect_filesystem(&b));
    ExitCode::SUCCESS
}

struct CliProgress;

impl ProgressSink for CliProgress {
    fn on_progress(&mut self, p: Progress) {
        if p.stage == "imaging" {
            print!("\r{}/{} bytes, {} bad bytes", p.done, p.total, p.bad_bytes);
        } else if p.total > 0 {
            print!("\r{}: {}/{}", p.stage, p.done, p.total);
        }
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
    }
}

#[derive(Clone, Copy)]
enum ScanSessionMode<'a> {
    None,
    Save(&'a str),
    Load(&'a str),
}

fn session_fs_kind(dev: &dyn ReadOnlyDevice) -> Option<SessionFs> {
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b).ok()?;
    match detect_filesystem(&b) {
        FilesystemKind::Fat32 => Some(SessionFs::Fat32),
        FilesystemKind::ExFat => Some(SessionFs::ExFat),
        FilesystemKind::Ntfs => Some(SessionFs::Ntfs),
        FilesystemKind::Unknown => None,
    }
}

fn check_not_source(sources: &[PathBuf], path: &str, kind: &str) -> Result<(), String> {
    let (dir, name) = output_dest(path)?;
    ensure_no_conflict(sources, &dir, &name, kind)
}

fn scan_with_session(
    dev: &dyn ReadOnlyDevice,
    sources: &[PathBuf],
    kind: &str,
    mode: ScanSessionMode,
) -> ExitCode {
    match mode {
        ScanSessionMode::None => scan_and_print(dev),
        ScanSessionMode::Save(path) => {
            if let Err(e) = check_not_source(sources, path, kind) {
                return fail(&e);
            }
            let token = cli_token();
            let list =
                match scan_results_with_control(dev, &mut Control::new(&token, &mut CliProgress)) {
                    Ok(l) => l,
                    Err(e) => {
                        note_if_cancelled(&token);
                        return fail(&e);
                    }
                };
            let Some(fs) = session_fs_kind(dev) else {
                return fail("unknown filesystem (run detect on the image)");
            };
            let session = match session_from_scan(dev, fs, &list) {
                Ok(s) => s,
                Err(e) => return fail(&format!("session failed: {e}")),
            };
            if let Err(e) = save_session(Path::new(path), &session) {
                return fail(&format!("cannot save session: {e}"));
            }
            let code = print_scan(&list);
            println!("saved session: {} entries to {path}", list.len());
            code
        }
        ScanSessionMode::Load(path) => {
            if let Err(e) = check_not_source(sources, path, kind) {
                return fail(&e);
            }
            let session = match load_session(Path::new(path)) {
                Ok(s) => s,
                Err(e) => return fail(&format!("cannot load session: {e}")),
            };
            if let Err(e) = verify_source(dev, &session) {
                return fail(&format!("session refused: {e}"));
            }
            let list: Vec<ScanResult> = session
                .entries
                .iter()
                .map(|e: &SessionEntry| ScanResult {
                    path: e.path.clone(),
                    size: e.size,
                    first_cluster: e.first_cluster,
                    is_deleted: e.is_deleted,
                    confidence: e.confidence,
                })
                .collect();
            let code = print_scan(&list);
            println!(
                "loaded session: {} entries (source verified, scan skipped)",
                list.len()
            );
            code
        }
    }
}

fn do_scan(image: &str) -> ExitCode {
    do_scan_mode(image, ScanSessionMode::None)
}

fn do_scan_mode(image: &str, mode: ScanSessionMode) -> ExitCode {
    let dev = match FileDevice::open(Path::new(image)) {
        Ok(d) => d,
        Err(e) => return fail(&format!("cannot open image: {e}")),
    };
    let sources = match std::fs::canonicalize(image) {
        Ok(p) => vec![p],
        Err(_) => Vec::new(),
    };
    scan_with_session(&dev, &sources, "image", mode)
}

fn do_scan_device(id: &str) -> ExitCode {
    do_scan_device_mode(id, ScanSessionMode::None)
}

fn do_scan_device_mode(id: &str, mode: ScanSessionMode) -> ExitCode {
    let (dev, sources) = match open_device_raw(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    scan_with_session(dev.as_ref(), &sources, "device", mode)
}

fn output_dest(out_path: &str) -> Result<(PathBuf, std::ffi::OsString), String> {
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
    out_name: &OsStr,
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

/// Loads the MFT record for `path` and extracts it. Reloads the table
/// `recover_entry` already scanned — acceptable: the source is read-only and
/// this keeps one record-location code path (`locate_by_path`).
fn ntfs_recover(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    path: &str,
    deleted: bool,
    out: &mut dyn std::io::Write,
    control: &mut Control<'_>,
) -> Result<u64, String> {
    let table = mdrs_engine::ntfs_scan::load_records_with_control(dev, bs, control)
        .map_err(|e| format!("scan failed: {e}"))?;
    let (idx, stream) = ntfs_locate_stream_path(&table, path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let res = if stream.is_empty() {
        if deleted {
            ntfs_recover_deleted_with(dev, bs, &table, idx, out, control)
        } else {
            ntfs_recover_live_with(dev, bs, &table, idx, out, control)
        }
    } else if deleted {
        ntfs_recover_deleted_named_with(dev, bs, &table, idx, &stream, out, control)
    } else {
        ntfs_recover_live_named_with(dev, bs, &table, idx, &stream, out, control)
    };
    res.map_err(|e| e.to_string())
}

fn scan_for_target(dev: &dyn ReadOnlyDevice, target: &Target) -> Result<Vec<ScanResult>, String> {
    match target {
        Target::Fat32(bs) => scan(dev, bs).map_err(|e| format!("scan failed: {e}")),
        Target::ExFat(bs) => exfat_scan(dev, bs).map_err(|e| format!("scan failed: {e}")),
        Target::Ntfs(_) => ntfs_scan(dev).map_err(|e| format!("scan failed: {e}")),
    }
}

struct RecoverCtx<'a> {
    path: &'a str,
    out_dir: &'a Path,
    out_name: &'a OsStr,
    out_display: &'a str,
    list: &'a [ScanResult],
}

fn recover_with_list_control(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    ctx: &RecoverCtx<'_>,
    control: &mut Control<'_>,
) -> Result<(), String> {
    let entry = ctx
        .list
        .iter()
        .find(|r| r.path == ctx.path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(ctx.out_dir.join(ctx.out_name))
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let res: Result<u64, String> = match (target, entry.confidence) {
        (Target::Fat32(bs), Confidence::Live) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            mdrs_engine::fat32_recover::recover_live_with_control(
                dev,
                bs,
                entry.first_cluster,
                size,
                &mut f,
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
                &mut f,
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
                &mut f,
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
                &mut f,
                control,
            )
            .map_err(|e| e.to_string())
        }
        (Target::Ntfs(bs), Confidence::Live) => {
            ntfs_recover(dev, bs, ctx.path, false, &mut f, control)
        }
        (Target::Ntfs(bs), Confidence::BestEffortGuess) => {
            ntfs_recover(dev, bs, ctx.path, true, &mut f, control)
        }
        (_, Confidence::Carved) => {
            Err("carved hits are recovered with 'carve <image> <offset> <out>'".to_string())
        }
    };
    if control.token.is_cancelled() {
        let _ = std::fs::remove_file(ctx.out_dir.join(ctx.out_name));
        return Err("cancelled".to_string());
    }
    match res {
        Ok(n) if n == entry.size => {
            println!("wrote {n} bytes to {}", ctx.out_display);
            if entry.confidence == Confidence::BestEffortGuess {
                match target {
                    Target::Ntfs(_) => println!(
                        "NOTE: deleted NTFS file, best-effort runlist recovery, NOT verified. Check the content yourself."
                    ),
                    _ => println!(
                        "NOTE: deleted file, best-effort contiguous guess, NOT verified. Check the content yourself."
                    ),
                }
            }
            Ok(())
        }
        Ok(n) => Err(format!("size mismatch: wrote {n}, expected {}", entry.size)),
        Err(e) => Err(format!("recover failed: {e}")),
    }
}

fn print_carves(dev: &dyn ReadOnlyDevice) -> ExitCode {
    let token = cli_token();
    match scan_carves_with_control(dev, &mut Control::new(&token, &mut CliProgress)) {
        Ok(hits) => {
            for h in &hits {
                println!(
                    "{:>10}  offset {:>10}  {}  CARVED (unverified signature hit)",
                    h.size,
                    h.offset,
                    h.kind.as_str()
                );
            }
            println!("{} carved hits", hits.len());
            ExitCode::SUCCESS
        }
        Err(e) => {
            note_if_cancelled(&token);
            fail(&format!("carve failed: {e}"))
        }
    }
}

fn do_carve(image: &str) -> ExitCode {
    let dev = match FileDevice::open(Path::new(image)) {
        Ok(d) => d,
        Err(e) => return fail(&format!("cannot open image: {e}")),
    };
    print_carves(&dev)
}

fn do_carve_device(id: &str) -> ExitCode {
    let (dev, _sources) = match open_device_raw(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    print_carves(dev.as_ref())
}

fn carve_extract_entry(
    dev: &dyn ReadOnlyDevice,
    offset: u64,
    out_dir: &Path,
    out_name: &OsStr,
    out_display: &str,
) -> Result<(), String> {
    let token = cli_token();
    let hits = scan_carves_with_control(dev, &mut Control::new(&token, &mut CliProgress))
        .map_err(|e| format!("carve failed: {e}"))?;
    let hit = hits
        .iter()
        .find(|h| h.offset == offset)
        .ok_or_else(|| format!("no carved hit at offset {offset} (run carve to list hits)"))?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out_dir.join(out_name))
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let n = match extract_carve_with_control(
        dev,
        hit,
        &mut f,
        &mut Control::new(&token, &mut NoopSink),
    ) {
        Ok(n) => n,
        Err(e) => {
            if token.is_cancelled() {
                let _ = std::fs::remove_file(out_dir.join(out_name));
                return Err("cancelled".to_string());
            }
            return Err(format!("carve failed: {e}"));
        }
    };
    println!("wrote {n} bytes to {out_display}");
    println!(
        "NOTE: carved file, signature-based recovery, NOT verified. Check the content yourself."
    );
    Ok(())
}

fn parse_carve_offset(s: &str) -> Result<u64, String> {
    s.parse::<u64>().map_err(|_| format!("invalid offset: {s}"))
}

fn do_carve_extract(image: &str, offset_s: &str, out_path: &str) -> ExitCode {
    let offset = match parse_carve_offset(offset_s) {
        Ok(n) => n,
        Err(e) => return fail(&e),
    };
    let src = match std::fs::canonicalize(image) {
        Ok(p) => p,
        Err(e) => return fail(&format!("cannot resolve image: {e}")),
    };
    let (out_dir, out_name) = match output_dest(out_path) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(std::slice::from_ref(&src), &out_dir, &out_name, "image") {
        return fail(&e);
    }
    let dev = match FileDevice::open(Path::new(image)) {
        Ok(d) => d,
        Err(e) => return fail(&format!("cannot open image: {e}")),
    };
    match carve_extract_entry(&dev, offset, &out_dir, &out_name, out_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

fn do_carve_extract_device(id: &str, offset_s: &str, out_path: &str) -> ExitCode {
    let offset = match parse_carve_offset(offset_s) {
        Ok(n) => n,
        Err(e) => return fail(&e),
    };
    let (dev, sources) = match open_device_raw(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    let (out_dir, out_name) = match output_dest(out_path) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(&sources, &out_dir, &out_name, "device") {
        return fail(&e);
    }
    match carve_extract_entry(dev.as_ref(), offset, &out_dir, &out_name, out_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

struct RecoverFlags {
    session: Option<String>,
    report: Option<String>,
}

fn parse_recover_flags(rest: &[String]) -> Result<RecoverFlags, String> {
    let mut flags = RecoverFlags {
        session: None,
        report: None,
    };
    let mut i = 0;
    while i < rest.len() {
        let flag = rest[i].as_str();
        let value = rest
            .get(i + 1)
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag {
            "--load-session" if flags.session.is_none() => flags.session = Some(value.clone()),
            "--report" if flags.report.is_none() => flags.report = Some(value.clone()),
            _ => return Err(format!("unknown recover flag: {flag}")),
        }
        i += 2;
    }
    Ok(flags)
}

fn session_entry_result(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    session: &Session,
    ctx: &RecoverCtx<'_>,
    control: &mut Control<'_>,
) -> Result<(), String> {
    let path = ctx.path;
    let out_dir = ctx.out_dir;
    let out_name = ctx.out_name;
    let out_display = ctx.out_display;
    let entry = session
        .entries
        .iter()
        .find(|e| e.path == path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    if entry.fs == SessionFs::Carve {
        let kind = entry
            .carve_kind
            .ok_or_else(|| "session carve entry missing kind".to_string())?;
        let hit = mdrs_engine::carve::CarveResult {
            offset: entry.carve_offset,
            size: entry.size,
            kind,
        };
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out_dir.join(out_name))
            .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
        let n = match extract_carve_with_control(dev, &hit, &mut f, control) {
            Ok(n) => n,
            Err(e) => {
                if control.token.is_cancelled() {
                    let _ = std::fs::remove_file(out_dir.join(out_name));
                    return Err("cancelled".to_string());
                }
                return Err(format!("recover failed: {e}"));
            }
        };
        if n != entry.size {
            return Err(format!("size mismatch: wrote {n}, expected {}", entry.size));
        }
        println!("wrote {n} bytes to {out_display}");
        println!(
            "NOTE: carved file, signature-based recovery, NOT verified. Check the content yourself."
        );
        return Ok(());
    }
    let fs_matches = matches!(
        (entry.fs, target),
        (SessionFs::Fat32, Target::Fat32(_))
            | (SessionFs::ExFat, Target::ExFat(_))
            | (SessionFs::Ntfs, Target::Ntfs(_))
    );
    if !fs_matches {
        return Err("session entry filesystem does not match source".to_string());
    }
    let sr = ScanResult {
        path: entry.path.clone(),
        size: entry.size,
        first_cluster: entry.first_cluster,
        is_deleted: entry.is_deleted,
        confidence: entry.confidence,
    };
    recover_with_list_control(
        dev,
        target,
        &RecoverCtx {
            path,
            out_dir,
            out_name,
            out_display,
            list: &[sr],
        },
        control,
    )
}

fn write_report_for(
    report_path: &str,
    source_path: &str,
    confidence: Confidence,
    out_file: &Path,
    error: Option<String>,
) -> Result<(), String> {
    let (size, sha256) = if out_file.exists() {
        let size = std::fs::metadata(out_file).map(|m| m.len()).unwrap_or(0);
        let sha = sha256_of_file(out_file).map_err(|e| format!("report failed: {e}"))?;
        (size, sha)
    } else {
        (0, String::new())
    };
    append_report(
        Path::new(report_path),
        &ReportEntry {
            source_path: source_path.to_string(),
            output_path: out_file.display().to_string(),
            size,
            sha256,
            label: confidence_label(confidence),
            error,
        },
    )
    .map_err(|e| format!("report failed: {e}"))
}

struct RecoverFlowCtx<'a> {
    path: &'a str,
    out_path: &'a str,
}

fn recover_flow(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    flow: &RecoverFlowCtx<'_>,
    sources: &[PathBuf],
    kind: &str,
    flags: RecoverFlags,
    control: &mut Control<'_>,
) -> ExitCode {
    let path = flow.path;
    let out_path = flow.out_path;
    let (out_dir, out_name) = match output_dest(out_path) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(sources, &out_dir, &out_name, kind) {
        return fail(&e);
    }
    let session = match &flags.session {
        Some(session_path) => {
            if let Err(e) = check_not_source(sources, session_path, kind) {
                return fail(&e);
            }
            let loaded = match load_session(Path::new(session_path)) {
                Ok(s) => s,
                Err(e) => return fail(&format!("cannot load session: {e}")),
            };
            if let Err(e) = verify_source(dev, &loaded) {
                return fail(&format!("session refused: {e}"));
            }
            Some(loaded)
        }
        None => None,
    };
    if let Some(report_path) = &flags.report {
        if let Err(e) = check_not_source(sources, report_path, kind) {
            return fail(&e);
        }
        if let Ok((rdir, rname)) = output_dest(report_path) {
            if rdir.join(&rname) == out_dir.join(&out_name) {
                return fail("report file must differ from the recovery output");
            }
        }
    }

    // Determine the entry (for dispatch + report) and run the recovery.
    let result: Result<(), String> = match &session {
        Some(sess) => session_entry_result(
            dev,
            target,
            sess,
            &RecoverCtx {
                path,
                out_dir: &out_dir,
                out_name: &out_name,
                out_display: out_path,
                list: &[],
            },
            control,
        ),
        None => recover_with_list_control(
            dev,
            target,
            &RecoverCtx {
                path,
                out_dir: &out_dir,
                out_name: &out_name,
                out_display: out_path,
                list: &match scan_for_target(dev, target) {
                    Ok(l) => l,
                    Err(e) => return fail(&e),
                },
            },
            control,
        ),
    };
    // Confidence for the report: session/scan entry when found.
    let confidence = match &session {
        Some(sess) => sess
            .entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.confidence)
            .unwrap_or(Confidence::BestEffortGuess),
        None => scan_for_target(dev, target)
            .ok()
            .and_then(|list| list.iter().find(|r| r.path == path).map(|r| r.confidence))
            .unwrap_or(Confidence::BestEffortGuess),
    };
    if let Some(report_path) = &flags.report {
        let report_err = if control.token.is_cancelled() {
            Some("CANCELLED".to_string())
        } else {
            match &result {
                Ok(()) => None,
                Err(e) => Some(e.clone()),
            }
        };
        if let Err(e) = write_report_for(
            report_path,
            path,
            confidence,
            &out_dir.join(&out_name),
            report_err,
        ) {
            return fail(&e);
        }
    }
    if control.token.is_cancelled() {
        note_if_cancelled(control.token);
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

fn do_recover(image: &str, path: &str, out_path: &str, rest: &[String]) -> ExitCode {
    let flags = match parse_recover_flags(rest) {
        Ok(f) => f,
        Err(e) => return fail(&e),
    };
    let src = match std::fs::canonicalize(image) {
        Ok(p) => p,
        Err(e) => return fail(&format!("cannot resolve image: {e}")),
    };
    // Conflict check precedes opening/parsing the source (as before).
    let (pre_dir, pre_name) = match output_dest(out_path) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(std::slice::from_ref(&src), &pre_dir, &pre_name, "image") {
        return fail(&e);
    }
    let (dev, target) = match open(image) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    recover_flow(
        &dev,
        &target,
        &RecoverFlowCtx { path, out_path },
        std::slice::from_ref(&src),
        "image",
        flags,
        &mut Control::new(&cli_token(), &mut CliProgress),
    )
}

fn do_recover_device(id: &str, path: &str, out_path: &str, rest: &[String]) -> ExitCode {
    let flags = match parse_recover_flags(rest) {
        Ok(f) => f,
        Err(e) => return fail(&e),
    };
    let (dev, target, sources) = match open_device(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    recover_flow(
        dev.as_ref(),
        &target,
        &RecoverFlowCtx { path, out_path },
        &sources,
        "device",
        flags,
        &mut Control::new(&cli_token(), &mut CliProgress),
    )
}

fn opt_str(v: &Option<String>) -> String {
    v.clone().unwrap_or_else(|| "?".into())
}

fn opt_num(v: &Option<u64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "?".into())
}

fn do_list() -> ExitCode {
    let d = match discovery::discover() {
        Ok(d) => d,
        Err(e) => return fail(&format!("discovery failed: {e}")),
    };
    if d.physical_disks.is_empty() {
        println!("no block devices discovered (missing sysfs/proc, or access denied)");
        return ExitCode::SUCCESS;
    }
    for disk in &d.physical_disks {
        println!(
            "DISK {}  model={}  serial={}  capacity={}  removable={}  ro={}",
            disk.id,
            opt_str(&disk.model),
            opt_str(&disk.serial),
            opt_num(&disk.capacity_bytes),
            disk.removable
                .map(|b| b.to_string())
                .unwrap_or_else(|| "?".into()),
            disk.read_only
                .map(|b| b.to_string())
                .unwrap_or_else(|| "?".into()),
        );
    }
    for p in &d.partitions {
        println!(
            "  PART {}  parent={}  capacity={}  start={}  type={}  label={}",
            p.id,
            p.parent_id,
            opt_num(&p.capacity_bytes),
            opt_num(&p.start_offset_bytes),
            opt_str(&p.partition_type),
            opt_str(&p.label),
        );
    }
    println!(
        "{} disks, {} partitions",
        d.physical_disks.len(),
        d.partitions.len()
    );
    ExitCode::SUCCESS
}

fn image_verdict(bad_bytes: u64, sector_size: u64) -> String {
    if bad_bytes == 0 {
        "COMPLETE".to_string()
    } else {
        format!(
            "COMPLETE WITH {} BAD SECTORS",
            bad_bytes.div_ceil(sector_size)
        )
    }
}

fn do_image(args: &[String]) -> ExitCode {
    // Forms: image <source-image-or-device-id> <output.img> [--map <file>]
    //        image --device <id> <output.img> [--map <file>]
    let usage = || {
        fail(
            "usage:\n  mdrs-cli image <source-image-or-device> <output.img> [--map <file>]\n  mdrs-cli image --device <id-from-list> <output.img> [--map <file>]",
        )
    };
    let (device_id, out_path): (Option<String>, String) =
        if args.first().map(String::as_str) == Some("--device") {
            if args.len() < 3 {
                return usage();
            }
            (Some(args[1].clone()), args[2].clone())
        } else {
            if args.len() < 2 {
                return usage();
            }
            (None, args[1].clone())
        };
    // Optional --map <file> after the positional output already consumed
    // above (args layout differs by form, so re-derive it directly).
    let rest: &[String] = if device_id.is_some() {
        &args[3.min(args.len())..]
    } else {
        &args[2.min(args.len())..]
    };
    let map_explicit: Option<String> = if rest.is_empty() {
        None
    } else if rest.len() == 2 && rest[0] == "--map" {
        Some(rest[1].clone())
    } else {
        return usage();
    };
    let map_path = PathBuf::from(map_explicit.unwrap_or_else(|| format!("{out_path}.map")));

    // Resolve the source read-only (image file, or device discovery).
    let (dev, sources, source_kind): (Box<dyn ReadOnlyDevice>, Vec<PathBuf>, &str) =
        if let Some(id) = &device_id {
            match open_device_raw(id) {
                Ok((d, srcs)) => (d, srcs, "device"),
                Err(e) => return fail(&e),
            }
        } else {
            let src = &args[0];
            if Path::new(src).exists() {
                let canon = match std::fs::canonicalize(src) {
                    Ok(p) => p,
                    Err(e) => return fail(&format!("cannot resolve image: {e}")),
                };
                match FileDevice::open(Path::new(src)) {
                    Ok(d) => (Box::new(d), vec![canon], "image"),
                    Err(e) => return fail(&format!("cannot open image: {e}")),
                }
            } else {
                // Not an existing path: treat as a discovery device id.
                match open_device_raw(src) {
                    Ok((d, srcs)) => (d, srcs, "device"),
                    Err(e) => {
                        return fail(&format!(
                            "cannot open source '{src}' as image or device: {e}"
                        ))
                    }
                }
            }
        };

    let (out_dir, out_name) = match output_dest(&out_path) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(&sources, &out_dir, &out_name, source_kind) {
        return fail(&e);
    }
    // The map file must not collide with the source either.
    let map_dest = match output_dest(&map_path.to_string_lossy()) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if let Err(e) = ensure_no_conflict(&sources, &map_dest.0, &map_dest.1, source_kind) {
        return fail(&e);
    }

    let out_exists = Path::new(&out_path).exists();
    let map_exists = map_path.exists();
    if out_exists && !map_exists {
        return fail(
            "output image exists without a map file; refusing (remove the image or pass --map to an existing image+map pair)",
        );
    }
    if map_exists && !out_exists {
        return fail("map file exists without an image; refusing");
    }
    let mut file = match if out_exists {
        OpenOptions::new().read(true).write(true).open(&out_path)
    } else {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&out_path)
    } {
        Ok(f) => f,
        Err(e) => return fail(&format!("cannot create output (it must not exist): {e}")),
    };
    let mut map = if map_exists {
        match ImageMap::load(&map_path) {
            Ok(m) => m,
            Err(e) => return fail(&format!("cannot load map: {e}")),
        }
    } else {
        ImageMap::new()
    };
    let opts = ImageOpts {
        map_path: Some(map_path.clone()),
        ..ImageOpts::default()
    };
    let sector_size = opts.sector_size;
    let token = cli_token();
    let report = image_device(
        dev.as_ref(),
        &mut file,
        &mut map,
        &opts,
        &token,
        &mut CliProgress,
    );
    println!();
    match report {
        Ok(report) => {
            if report.resumed_from > 0 {
                println!("resumed from byte {}", report.resumed_from);
            }
            println!("total: {} bytes", report.total);
            println!(
                "bad sectors: {} ({} bytes in {} ranges)",
                report.bad_bytes.div_ceil(sector_size),
                report.bad_bytes,
                report.bad_ranges.len()
            );
            println!("{}", image_verdict(report.bad_bytes, sector_size));
            ExitCode::SUCCESS
        }
        Err(e) => {
            note_if_cancelled(&token);
            fail(&format!("imaging failed: {e}"))
        }
    }
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match (a.get(1).map(String::as_str), a.len()) {
        (Some("list"), 2) => do_list(),
        (Some("detect"), 3) => do_detect(&a[2]),
        (Some("scan"), 3) => do_scan(&a[2]),
        (Some("scan"), 4) if a[2] == "--device" => do_scan_device(&a[3]),
        (Some("scan"), 5) if a[3] == "--save-session" => {
            do_scan_mode(&a[2], ScanSessionMode::Save(&a[4]))
        }
        (Some("scan"), 5) if a[3] == "--load-session" => {
            do_scan_mode(&a[2], ScanSessionMode::Load(&a[4]))
        }
        (Some("scan"), 6) if a[2] == "--device" && a[4] == "--save-session" => {
            do_scan_device_mode(&a[3], ScanSessionMode::Save(&a[5]))
        }
        (Some("scan"), 6) if a[2] == "--device" && a[4] == "--load-session" => {
            do_scan_device_mode(&a[3], ScanSessionMode::Load(&a[5]))
        }
        (Some("recover"), 5) => do_recover(&a[2], &a[3], &a[4], &[]),
        (Some("recover"), 6) if a[2] == "--device" => do_recover_device(&a[3], &a[4], &a[5], &[]),
        (Some("recover"), 7) if a[2] != "--device" => do_recover(&a[2], &a[3], &a[4], &a[5..]),
        (Some("recover"), 8) if a[2] == "--device" => {
            do_recover_device(&a[3], &a[4], &a[5], &a[6..])
        }
        (Some("recover"), 9) if a[2] != "--device" => do_recover(&a[2], &a[3], &a[4], &a[5..]),
        (Some("recover"), 10) if a[2] == "--device" => {
            do_recover_device(&a[3], &a[4], &a[5], &a[6..])
        }
        (Some("carve"), 3) => do_carve(&a[2]),
        (Some("carve"), 4) if a[2] == "--device" => do_carve_device(&a[3]),
        (Some("carve"), 5) => do_carve_extract(&a[2], &a[3], &a[4]),
        (Some("carve"), 6) if a[2] == "--device" => do_carve_extract_device(&a[3], &a[4], &a[5]),
        (Some("image"), _) => do_image(&a[2..]),
        _ => {
            eprintln!(
                "usage:\n  mdrs-cli list\n  mdrs-cli detect <image>\n  mdrs-cli scan <image>\n  mdrs-cli scan --device <id-from-list>\n  mdrs-cli scan <image> --save-session <file>\n  mdrs-cli scan <image> --load-session <file>\n  mdrs-cli scan --device <id-from-list> --save-session <file>\n  mdrs-cli scan --device <id-from-list> --load-session <file>\n  mdrs-cli recover <image> <path-from-scan> <output-file>\n  mdrs-cli recover <image> <path-from-scan> <output-file> [--load-session <file>] [--report <file>]\n  mdrs-cli recover --device <id-from-list> <path-from-scan> <output-file>\n  mdrs-cli recover --device <id-from-list> <path-from-scan> <output-file> [--load-session <file>] [--report <file>]\n  mdrs-cli carve <image>\n  mdrs-cli carve <image> <offset-from-list> <output-file>\n  mdrs-cli carve --device <id-from-list>\n  mdrs-cli carve --device <id-from-list> <offset-from-list> <output-file>\n  mdrs-cli image <source-image-or-device> <output.img> [--map <file>]\n  mdrs-cli image --device <id-from-list> <output.img> [--map <file>]"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;

    const BPS: usize = 512;
    const EOC: u32 = 0x0FFF_FFFF;

    fn fat32_image_with_file() -> Vec<u8> {
        let total = 100usize;
        let mut v = vec![0u8; total * BPS];
        v[11..13].copy_from_slice(&512u16.to_le_bytes());
        v[13] = 1;
        v[14..16].copy_from_slice(&32u16.to_le_bytes());
        v[16] = 2;
        v[32..36].copy_from_slice(&(total as u32).to_le_bytes());
        v[36..40].copy_from_slice(&1u32.to_le_bytes());
        v[44..48].copy_from_slice(&2u32.to_le_bytes());
        v[82..90].copy_from_slice(b"FAT32   ");
        v[510] = 0x55;
        v[511] = 0xAA;
        let fat_off = 32 * BPS;
        for c in 2..=5u32 {
            let o = fat_off + (c as usize) * 4;
            v[o..o + 4].copy_from_slice(&EOC.to_le_bytes());
        }
        let root = 34 * BPS;
        v[root..root + 11].copy_from_slice(b"LIVE    TXT");
        v[root + 11] = 0x20;
        v[root + 20..root + 22].copy_from_slice(&((5u32 >> 16) as u16).to_le_bytes());
        v[root + 26..root + 28].copy_from_slice(&((5u32 & 0xFFFF) as u16).to_le_bytes());
        v[root + 28..root + 32].copy_from_slice(&5u32.to_le_bytes());
        let data = 34 * BPS + (5 - 2) * BPS;
        v[data..data + 5].copy_from_slice(b"hello");
        v
    }

    #[test]
    fn conflict_refuses_output_equal_to_source_image() {
        let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let src = dir.join("mdrs-conflict-src.img");
        std::fs::write(&src, b"x").unwrap();
        let src = std::fs::canonicalize(&src).unwrap();
        let name = OsStr::new("mdrs-conflict-src.img");
        let err = ensure_no_conflict(std::slice::from_ref(&src), &dir, name, "image").unwrap_err();
        assert!(err.contains("conflicts with the source image"), "{err}");
        std::fs::remove_file(&src).ok();
    }

    #[test]
    fn conflict_refuses_output_equal_to_device_path() {
        let dev = PathBuf::from("/dev/sda1");
        let parent = PathBuf::from("/dev");
        let err = ensure_no_conflict(
            &[PathBuf::from("/dev/sda"), dev.clone()],
            &parent,
            OsStr::new("sda1"),
            "device",
        )
        .unwrap_err();
        assert!(err.contains("conflicts with the source device"), "{err}");
    }

    #[test]
    fn conflict_allows_separate_destination() {
        let dir = std::env::temp_dir();
        let src = PathBuf::from("/dev/sda1");
        ensure_no_conflict(&[src], &dir, OsStr::new("recovered.bin"), "device").unwrap();
    }

    #[test]
    fn selection_sources_include_parent_and_partition_nodes() {
        let sel = DeviceSelection::Partition {
            disk_id: "sda".into(),
            offset: 0,
            len: 100,
        };
        let srcs = selection_sources(&sel, "sda1");
        assert_eq!(srcs.len(), 2);
        assert!(srcs[0].to_string_lossy().ends_with("sda"));
        assert!(srcs[1].to_string_lossy().ends_with("sda1"));
    }

    fn exfat_image() -> Vec<u8> {
        let total = 75usize;
        let mut v = vec![0u8; total * BPS];
        v[3..11].copy_from_slice(b"EXFAT   ");
        v[72..80].copy_from_slice(&(total as u64).to_le_bytes());
        v[80..84].copy_from_slice(&24u32.to_le_bytes());
        v[84..88].copy_from_slice(&1u32.to_le_bytes());
        v[88..92].copy_from_slice(&25u32.to_le_bytes());
        v[92..96].copy_from_slice(&50u32.to_le_bytes());
        v[96..100].copy_from_slice(&2u32.to_le_bytes());
        v[104..106].copy_from_slice(&0x0100u16.to_le_bytes());
        v[108] = 9;
        v[109] = 0;
        v[110] = 1;
        v[510] = 0x55;
        v[511] = 0xAA;
        v
    }

    fn fat32_target(v: &[u8]) -> Target {
        let dev = MemoryDevice::new(v.to_vec());
        match open_target(&dev).unwrap() {
            Target::Fat32(bs) => Target::Fat32(bs),
            _ => panic!("expected FAT32"),
        }
    }

    #[test]
    fn open_target_detects_exfat() {
        let dev = MemoryDevice::new(exfat_image());
        match open_target(&dev) {
            Ok(Target::ExFat(bs)) => assert_eq!(bs.cluster_count, 50),
            Ok(_) => panic!("expected exFAT"),
            Err(e) => panic!("unexpected error: {e}"),
        }
    }

    #[test]
    fn open_target_parses_fat32() {
        let dev = MemoryDevice::new(fat32_image_with_file());
        assert!(matches!(open_target(&dev), Ok(Target::Fat32(_))));
    }

    fn ntfs_boot_image() -> Vec<u8> {
        let mut v = vec![0u8; BPS];
        v[3..11].copy_from_slice(b"NTFS    ");
        v[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        v[0x0D] = 1;
        v[0x28..0x30].copy_from_slice(&256u64.to_le_bytes());
        v[0x30..0x38].copy_from_slice(&100u64.to_le_bytes());
        v[0x38..0x40].copy_from_slice(&4u64.to_le_bytes());
        v[0x40] = 2;
        v[510] = 0x55;
        v[511] = 0xAA;
        v
    }

    #[test]
    fn open_target_parses_ntfs() {
        let dev = MemoryDevice::new(ntfs_boot_image());
        match open_target(&dev) {
            Ok(Target::Ntfs(bs)) => assert_eq!(bs.mft_lcn, 100),
            Ok(_) => panic!("expected NTFS"),
            Err(e) => panic!("unexpected error: {e}"),
        }
    }

    #[test]
    fn open_target_rejects_invalid_ntfs() {
        let mut v = vec![0u8; BPS];
        v[3..11].copy_from_slice(b"NTFS    ");
        let dev = MemoryDevice::new(v);
        let err = open_target(&dev).unwrap_err();
        assert!(err.contains("not a valid NTFS"), "{err}");
    }

    #[test]
    fn scan_results_dispatches_ntfs() {
        let mut v = vec![0u8; BPS];
        v[3..11].copy_from_slice(b"NTFS    ");
        v[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        v[0x0D] = 1;
        v[0x28..0x30].copy_from_slice(&256u64.to_le_bytes());
        v[0x30..0x38].copy_from_slice(&100u64.to_le_bytes());
        v[0x38..0x40].copy_from_slice(&4u64.to_le_bytes());
        v[0x40] = 2;
        v[510] = 0x55;
        v[511] = 0xAA;
        let dev = MemoryDevice::new(v);
        let err = scan_results(&dev).unwrap_err();
        assert!(!err.contains("not supported"), "{err}");
        assert!(!err.contains("not implemented"), "{err}");
        assert!(!err.contains("unknown filesystem"), "{err}");
        assert!(
            err.contains("scan failed") || err.contains("not a valid NTFS"),
            "{err}"
        );
    }

    #[test]
    fn open_target_rejects_unknown() {
        let dev = MemoryDevice::new(vec![0u8; BPS]);
        let err = open_target(&dev).unwrap_err();
        assert!(err.contains("unknown filesystem"), "{err}");
    }

    #[test]
    fn recover_entry_writes_live_file_via_create_new() {
        let img = MemoryDevice::new(fat32_image_with_file());
        let target = fat32_target(&fat32_image_with_file());
        let out_dir = std::env::temp_dir();
        let name =
            std::ffi::OsString::from(format!("mdrs-recover-entry-{}-out.bin", std::process::id()));
        let _ = std::fs::remove_file(out_dir.join(&name));
        let list = scan_for_target(&img, &target).unwrap();
        recover_with_list_control(
            &img,
            &target,
            &RecoverCtx {
                path: "/LIVE.TXT",
                out_dir: &out_dir,
                out_name: &name,
                out_display: "test-out",
                list: &list,
            },
            &mut Control::new(&CancelToken::new(), &mut NoopSink),
        )
        .unwrap();
        let got = std::fs::read(out_dir.join(&name)).unwrap();
        assert_eq!(got, b"hello");
        let err = recover_with_list_control(
            &img,
            &target,
            &RecoverCtx {
                path: "/LIVE.TXT",
                out_dir: &out_dir,
                out_name: &name,
                out_display: "test-out",
                list: &list,
            },
            &mut Control::new(&CancelToken::new(), &mut NoopSink),
        )
        .unwrap_err();
        assert!(err.contains("must not exist"), "{err}");
        std::fs::remove_file(out_dir.join(&name)).ok();
    }

    #[test]
    fn recover_entry_missing_path_errors() {
        let img = MemoryDevice::new(fat32_image_with_file());
        let target = fat32_target(&fat32_image_with_file());
        let out_dir = std::env::temp_dir();
        let name = std::ffi::OsString::from(format!(
            "mdrs-recover-missing-{}-out.bin",
            std::process::id()
        ));
        let list = scan_for_target(&img, &target).unwrap();
        let err = recover_with_list_control(
            &img,
            &target,
            &RecoverCtx {
                path: "/NOPE.TXT",
                out_dir: &out_dir,
                out_name: &name,
                out_display: "x",
                list: &list,
            },
            &mut Control::new(&CancelToken::new(), &mut NoopSink),
        )
        .unwrap_err();
        assert!(err.contains("path not found"), "{err}");
    }

    #[test]
    fn cancelled_recover_removes_partial_and_reports_cancelled() {
        let img_bytes = fat32_image_with_file();
        let dev = MemoryDevice::new(img_bytes.clone());
        let target = fat32_target(&img_bytes);
        let out_dir = std::env::temp_dir();
        let name =
            std::ffi::OsString::from(format!("mdrs-cancel-out-{}-out.bin", std::process::id()));
        let out_path = out_dir.join(&name);
        let _ = std::fs::remove_file(&out_path);
        let report_path = out_dir.join(format!("mdrs-cancel-report-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&report_path);
        let token = CancelToken::new();
        token.cancel();
        let flags = RecoverFlags {
            session: None,
            report: Some(report_path.display().to_string()),
        };
        let code = recover_flow(
            &dev,
            &target,
            &RecoverFlowCtx {
                path: "/LIVE.TXT",
                out_path: out_path.to_str().unwrap(),
            },
            &[out_dir.join("source.img")],
            "image",
            flags,
            &mut Control::new(&token, &mut NoopSink),
        );
        assert_ne!(code, ExitCode::SUCCESS);
        assert!(
            !out_path.exists(),
            "partial output must be removed on cancel"
        );
        let report = std::fs::read_to_string(&report_path).unwrap();
        assert!(report.contains("CANCELLED"), "{report}");
        std::fs::remove_file(&report_path).ok();
    }
}
