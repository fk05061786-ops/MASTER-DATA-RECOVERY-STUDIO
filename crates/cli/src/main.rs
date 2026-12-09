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
    match scan(&dev, &bs) {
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

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match (a.get(1).map(String::as_str), a.len()) {
        (Some("scan"), 3) => do_scan(&a[2]),
        (Some("recover"), 5) => do_recover(&a[2], &a[3], &a[4]),
        _ => {
            eprintln!("usage:\n  mdrs-cli scan <image>\n  mdrs-cli recover <image> <path-from-scan> <output-file>");
            ExitCode::from(2)
        }
    }
}
