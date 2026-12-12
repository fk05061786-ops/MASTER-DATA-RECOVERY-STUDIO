use mdrs_engine::carve::{extract_carve, scan_carves};
use mdrs_engine::exfat::{parse_boot_sector as parse_exfat_boot_sector, ExFatBootSector};
use mdrs_engine::exfat_recover::{
    recover_deleted_contiguous_guess as exfat_recover_deleted, recover_live as exfat_recover_live,
};
use mdrs_engine::exfat_scan::scan as exfat_scan;
use mdrs_engine::fat32::{parse_boot_sector, Fat32BootSector};
use mdrs_engine::fat32_recover::{recover_deleted_contiguous_guess, recover_live};
use mdrs_engine::fat32_scan::{scan, Confidence};
use mdrs_engine::fs_detect::{detect_filesystem, FilesystemKind};
use mdrs_engine::imaging::{image_device, ImageMap, ImageOpts};
use mdrs_engine::ntfs::{parse_boot_sector as parse_ntfs_boot_sector, NtfsBootSector};
use mdrs_engine::ntfs_recover::{
    recover_deleted_resolved as ntfs_recover_deleted,
    recover_deleted_resolved_named as ntfs_recover_deleted_named,
    recover_live_resolved as ntfs_recover_live,
    recover_live_resolved_named as ntfs_recover_live_named,
};
use mdrs_engine::ntfs_scan::scan as ntfs_scan;
use mdrs_engine::ntfs_scan::{
    load_records as ntfs_load_records, locate_stream_path as ntfs_locate_stream_path,
};
use mdrs_engine::scan_types::ScanResult;
use mdrs_ports::discovery::{self, DeviceSelection};
use mdrs_ports::{FileDevice, ReadOnlyDevice};
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
    let mut b = [0u8; 512];
    dev.read_at(0, &mut b)
        .map_err(|e| format!("cannot read boot sector: {e}"))?;
    match detect_filesystem(&b) {
        FilesystemKind::Fat32 => {
            let bs =
                parse_boot_sector(dev).map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
            scan(dev, &bs).map_err(|e| format!("scan failed: {e}"))
        }
        FilesystemKind::ExFat => {
            let bs = parse_exfat_boot_sector(dev)
                .map_err(|e| format!("not a valid exFAT volume: {e}"))?;
            exfat_scan(dev, &bs).map_err(|e| format!("scan failed: {e}"))
        }
        FilesystemKind::Ntfs => {
            parse_ntfs_boot_sector(dev).map_err(|e| format!("not a valid NTFS volume: {e}"))?;
            ntfs_scan(dev).map_err(|e| format!("scan failed: {e}"))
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

fn do_scan(image: &str) -> ExitCode {
    let dev = match FileDevice::open(Path::new(image)) {
        Ok(d) => d,
        Err(e) => return fail(&format!("cannot open image: {e}")),
    };
    scan_and_print(&dev)
}

fn do_scan_device(id: &str) -> ExitCode {
    let (dev, _) = match open_device_raw(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    scan_and_print(dev.as_ref())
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
) -> Result<u64, String> {
    let table = ntfs_load_records(dev, bs).map_err(|e| format!("scan failed: {e}"))?;
    let (idx, stream) = ntfs_locate_stream_path(&table, path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let res = if stream.is_empty() {
        if deleted {
            ntfs_recover_deleted(dev, bs, &table, idx, out)
        } else {
            ntfs_recover_live(dev, bs, &table, idx, out)
        }
    } else if deleted {
        ntfs_recover_deleted_named(dev, bs, &table, idx, &stream, out)
    } else {
        ntfs_recover_live_named(dev, bs, &table, idx, &stream, out)
    };
    res.map_err(|e| e.to_string())
}

fn recover_entry(
    dev: &dyn ReadOnlyDevice,
    target: &Target,
    path: &str,
    out_dir: &Path,
    out_name: &OsStr,
    out_display: &str,
) -> Result<(), String> {
    let list = match target {
        Target::Fat32(bs) => scan(dev, bs).map_err(|e| format!("scan failed: {e}")),
        Target::ExFat(bs) => exfat_scan(dev, bs).map_err(|e| format!("scan failed: {e}")),
        Target::Ntfs(_) => ntfs_scan(dev).map_err(|e| format!("scan failed: {e}")),
    }?;
    let entry = list
        .iter()
        .find(|r| r.path == path)
        .ok_or_else(|| "path not found in scan (use the exact path from scan)".to_string())?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out_dir.join(out_name))
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let res: Result<u64, String> = match (target, entry.confidence) {
        (Target::Fat32(bs), Confidence::Live) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            recover_live(dev, bs, entry.first_cluster, size, &mut f).map_err(|e| e.to_string())
        }
        (Target::Fat32(bs), Confidence::BestEffortGuess) => {
            let size = u32::try_from(entry.size)
                .map_err(|_| "file size exceeds FAT32 4 GiB limit".to_string())?;
            recover_deleted_contiguous_guess(dev, bs, entry.first_cluster, size, &mut f)
                .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::Live) => {
            exfat_recover_live(dev, bs, entry.first_cluster, entry.size, &mut f)
                .map_err(|e| e.to_string())
        }
        (Target::ExFat(bs), Confidence::BestEffortGuess) => {
            exfat_recover_deleted(dev, bs, entry.first_cluster, entry.size, &mut f)
                .map_err(|e| e.to_string())
        }
        (Target::Ntfs(bs), Confidence::Live) => ntfs_recover(dev, bs, path, false, &mut f),
        (Target::Ntfs(bs), Confidence::BestEffortGuess) => {
            ntfs_recover(dev, bs, path, true, &mut f)
        }
        (_, Confidence::Carved) => {
            Err("carved hits are recovered with 'carve <image> <offset> <out>'".to_string())
        }
    };
    match res {
        Ok(n) if n == entry.size => {
            println!("wrote {n} bytes to {out_display}");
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
    match scan_carves(dev) {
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
        Err(e) => fail(&format!("carve failed: {e}")),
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
    let hits = scan_carves(dev).map_err(|e| format!("carve failed: {e}"))?;
    let hit = hits
        .iter()
        .find(|h| h.offset == offset)
        .ok_or_else(|| format!("no carved hit at offset {offset} (run carve to list hits)"))?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out_dir.join(out_name))
        .map_err(|e| format!("cannot create output (it must not exist): {e}"))?;
    let n = extract_carve(dev, hit, &mut f).map_err(|e| format!("carve failed: {e}"))?;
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

fn do_recover(image: &str, path: &str, out_path: &str) -> ExitCode {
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
    let (dev, target) = match open(image) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    match recover_entry(&dev, &target, path, &out_dir, &out_name, out_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

fn do_recover_device(id: &str, path: &str, out_path: &str) -> ExitCode {
    let (dev, target, sources) = match open_device(id) {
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
    match recover_entry(dev.as_ref(), &target, path, &out_dir, &out_name, out_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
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
    use std::io::Write as _;
    let report = image_device(dev.as_ref(), &mut file, &mut map, &opts, &mut |p| {
        print!("\r{}/{} bytes, {} bad bytes", p.done, p.total, p.bad_bytes);
        let _ = std::io::stdout().flush();
    });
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
        Err(e) => fail(&format!("imaging failed: {e}")),
    }
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match (a.get(1).map(String::as_str), a.len()) {
        (Some("list"), 2) => do_list(),
        (Some("detect"), 3) => do_detect(&a[2]),
        (Some("scan"), 3) => do_scan(&a[2]),
        (Some("scan"), 4) if a[2] == "--device" => do_scan_device(&a[3]),
        (Some("recover"), 5) => do_recover(&a[2], &a[3], &a[4]),
        (Some("recover"), 6) if a[2] == "--device" => do_recover_device(&a[3], &a[4], &a[5]),
        (Some("carve"), 3) => do_carve(&a[2]),
        (Some("carve"), 4) if a[2] == "--device" => do_carve_device(&a[3]),
        (Some("carve"), 5) => do_carve_extract(&a[2], &a[3], &a[4]),
        (Some("carve"), 6) if a[2] == "--device" => do_carve_extract_device(&a[3], &a[4], &a[5]),
        (Some("image"), _) => do_image(&a[2..]),
        _ => {
            eprintln!(
                "usage:\n  mdrs-cli list\n  mdrs-cli detect <image>\n  mdrs-cli scan <image>\n  mdrs-cli scan --device <id-from-list>\n  mdrs-cli recover <image> <path-from-scan> <output-file>\n  mdrs-cli recover --device <id-from-list> <path-from-scan> <output-file>\n  mdrs-cli carve <image>\n  mdrs-cli carve <image> <offset-from-list> <output-file>\n  mdrs-cli carve --device <id-from-list>\n  mdrs-cli carve --device <id-from-list> <offset-from-list> <output-file>\n  mdrs-cli image <source-image-or-device> <output.img> [--map <file>]\n  mdrs-cli image --device <id-from-list> <output.img> [--map <file>]"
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
        recover_entry(&img, &target, "/LIVE.TXT", &out_dir, &name, "test-out").unwrap();
        let got = std::fs::read(out_dir.join(&name)).unwrap();
        assert_eq!(got, b"hello");
        let err =
            recover_entry(&img, &target, "/LIVE.TXT", &out_dir, &name, "test-out").unwrap_err();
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
        let err = recover_entry(&img, &target, "/NOPE.TXT", &out_dir, &name, "x").unwrap_err();
        assert!(err.contains("path not found"), "{err}");
    }
}
