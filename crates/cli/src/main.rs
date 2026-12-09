use mdrs_engine::fat32::{parse_boot_sector, Fat32BootSector};
use mdrs_engine::fat32_recover::{recover_deleted_contiguous_guess, recover_live};
use mdrs_engine::fat32_scan::{scan, Confidence};
use mdrs_ports::FileDevice;
use std::fs::OpenOptions;
use std::path::Path;
use std::process::ExitCode;

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}

fn open(image: &str) -> Result<(FileDevice, Fat32BootSector), String> {
    let dev = FileDevice::open(Path::new(image)).map_err(|e| format!("cannot open image: {e}"))?;
    let bs = parse_boot_sector(&dev).map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
    Ok((dev, bs))
}

fn do_scan(image: &str) -> ExitCode {
    let (dev, bs) = match open(image) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    scan_and_print(&dev, &bs)
}

fn open_device(id: &str) -> Result<(Box<dyn mdrs_ports::ReadOnlyDevice>, Fat32BootSector), String> {
    let disc = mdrs_ports::discovery::discover().map_err(|e| {
        format!("discovery failed: {e} (proot/containers may block /sys and /proc)")
    })?;
    let sel = mdrs_ports::discovery::resolve_device_id(&disc, id)?;
    let dev = mdrs_ports::discovery::open_selection(&sel, &|disk_id| {
        mdrs_ports::FileDevice::open(&mdrs_ports::discovery::disk_device_path(disk_id))
    })
    .map_err(|e| {
        let path = match &sel {
            mdrs_ports::discovery::DeviceSelection::WholeDisk { disk_id } => {
                mdrs_ports::discovery::disk_device_path(disk_id)
                    .display()
                    .to_string()
            }
            mdrs_ports::discovery::DeviceSelection::Partition { disk_id, .. } => {
                mdrs_ports::discovery::disk_device_path(disk_id)
                    .display()
                    .to_string()
            }
        };
        format!("cannot open {path} read-only: {e} (check permissions; never opens for write)")
    })?;
    let bs =
        parse_boot_sector(dev.as_ref()).map_err(|e| format!("not a valid FAT32 volume: {e}"))?;
    Ok((dev, bs))
}

fn do_scan_device(id: &str) -> ExitCode {
    let (dev, bs) = match open_device(id) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    scan_and_print(dev.as_ref(), &bs)
}

fn scan_and_print(dev: &dyn mdrs_ports::ReadOnlyDevice, bs: &Fat32BootSector) -> ExitCode {
    match scan(dev, bs) {
        Ok(list) => {
            for r in &list {
                let tag = match r.confidence {
                    Confidence::Live => "LIVE",
                    Confidence::BestEffortGuess => "DELETED (best-effort, unverified)",
                };
                println!(
                    "{:>10}  cluster {:>6}  {}  {}",
                    r.size, r.first_cluster, r.path, tag
                );
            }
            println!("{} entries", list.len());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("scan failed: {e}")),
    }
}

fn do_recover(image: &str, path: &str, out_path: &str) -> ExitCode {
    let src = match std::fs::canonicalize(image) {
        Ok(p) => p,
        Err(e) => return fail(&format!("cannot resolve image: {e}")),
    };
    let out = Path::new(out_path);
    let out_dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => Path::new(".").to_path_buf(),
    };
    let out_dir = match std::fs::canonicalize(&out_dir) {
        Ok(p) => p,
        Err(e) => return fail(&format!("output folder not usable: {e}")),
    };
    let out_name = match out.file_name() {
        Some(n) => n,
        None => return fail("output path has no file name"),
    };
    if out_dir.join(out_name) == src || out_dir.starts_with(&src) {
        return fail("refusing: output conflicts with the source image");
    }
    let (dev, bs) = match open(image) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    let list = match scan(&dev, &bs) {
        Ok(l) => l,
        Err(e) => return fail(&format!("scan failed: {e}")),
    };
    let entry = match list.iter().find(|r| r.path == path) {
        Some(r) => r,
        None => return fail("path not found in scan (use the exact path from scan)"),
    };
    let mut f = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out_dir.join(out_name))
    {
        Ok(f) => f,
        Err(e) => return fail(&format!("cannot create output (it must not exist): {e}")),
    };
    let res = match entry.confidence {
        Confidence::Live => recover_live(&dev, &bs, entry.first_cluster, entry.size, &mut f),
        Confidence::BestEffortGuess => {
            recover_deleted_contiguous_guess(&dev, &bs, entry.first_cluster, entry.size, &mut f)
        }
    };
    match res {
        Ok(n) if n == entry.size as u64 => {
            println!("wrote {n} bytes to {out_path}");
            if entry.confidence == Confidence::BestEffortGuess {
                println!("NOTE: deleted file, best-effort contiguous guess, NOT verified. Check the content yourself.");
            }
            ExitCode::SUCCESS
        }
        Ok(n) => fail(&format!(
            "size mismatch: wrote {n}, expected {}",
            entry.size
        )),
        Err(e) => fail(&format!("recover failed: {e}")),
    }
}

fn opt_str(v: &Option<String>) -> String {
    v.clone().unwrap_or_else(|| "?".into())
}

fn opt_num(v: &Option<u64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "?".into())
}

fn do_list() -> ExitCode {
    let d = match mdrs_ports::discovery::discover() {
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

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match (a.get(1).map(String::as_str), a.len()) {
        (Some("list"), 2) => do_list(),
        (Some("scan"), 3) => do_scan(&a[2]),
        (Some("scan"), 4) if a[2] == "--device" => do_scan_device(&a[3]),
        (Some("recover"), 5) => do_recover(&a[2], &a[3], &a[4]),
        _ => {
            eprintln!(
                "usage:\n  mdrs-cli list\n  mdrs-cli scan <image>\n  mdrs-cli scan --device <id-from-list>\n  mdrs-cli recover <image> <path-from-scan> <output-file>"
            );
            ExitCode::from(2)
        }
    }
}
