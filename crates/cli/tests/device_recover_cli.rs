//! Binary-level CLI checks for `recover`: argument handling, conflict
//! refusal, and image-based recovery (FAT32/exFAT). Never opens real disks.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdrs-cli")
}

#[test]
fn recover_device_requires_five_args_after_command() {
    // recover --device <id> <path> <out> => 6 total argv entries including argv0
    let out = Command::new(bin())
        .args(["recover", "--device", "only-id"])
        .output()
        .expect("run cli");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("usage"), "{stderr}");
    assert!(stderr.contains("recover --device"), "{stderr}");
}

#[test]
fn recover_device_unknown_or_discovery_failure_exits_nonzero() {
    // In proot, discover() fails (EACCES on /sys,/proc); with a real disk, unknown id fails.
    // Either way the binary must exit non-zero with a clear error, never write.
    let tmp = std::env::temp_dir().join(format!("mdrs-cli-dev-out-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let out = Command::new(bin())
        .args([
            "recover",
            "--device",
            "nosuch-device-id",
            "/NOPE.TXT",
            tmp.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("discovery failed")
            || stderr.contains("unknown device id")
            || stderr.contains("not a valid FAT32"),
        "{stderr}"
    );
    assert!(!tmp.exists(), "must not create output on failure");
}

#[test]
fn recover_image_conflict_refuses_same_path() {
    let img = std::env::temp_dir().join(format!("mdrs-cli-conflict-{}.img", std::process::id()));
    std::fs::write(&img, b"not fat32").unwrap();
    let img_c = std::fs::canonicalize(&img).unwrap();
    let out = Command::new(bin())
        .args([
            "recover",
            img_c.to_str().unwrap(),
            "/LIVE.TXT",
            img_c.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("conflicts with the source"), "{stderr}");
    std::fs::remove_file(&img).ok();
}

const BPS: usize = 512;
const EOC: u32 = 0x0FFF_FFFF;

// Fixture mirrors exfat_scan::tests: 75 sectors, FAT at 24, heap at 25,
// 50 clusters of 1 sector, root cluster 2. LIVE.TXT lives in cluster 5,
// GONE.TXT (deleted) sits in cluster 6 with FAT[6] left free so the
// contiguous guess must succeed without any FAT help.
fn exfat_image_with_files() -> Vec<u8> {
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
    set_fat(&mut v, 2, EOC);
    set_fat(&mut v, 5, EOC);
    put_set(&mut v, 2, 0, &file_set("LIVE.TXT", false, false, 5, 5));
    put_set(&mut v, 2, 3, &file_set("GONE.TXT", true, false, 6, 5));
    v[coff(5)..coff(5) + 5].copy_from_slice(b"hello");
    v[coff(6)..coff(6) + 5].copy_from_slice(b"world");
    v
}

fn set_fat(v: &mut [u8], c: usize, val: u32) {
    let o = 24 * BPS + c * 4;
    v[o..o + 4].copy_from_slice(&val.to_le_bytes());
}

fn coff(c: usize) -> usize {
    25 * BPS + (c - 2) * BPS
}

fn file_set(name: &str, deleted: bool, dir: bool, cluster: u32, size: u32) -> Vec<[u8; 32]> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let n_name = units.len().div_ceil(15).max(1);
    let secondary = 1 + n_name;

    let mut file = [0u8; 32];
    file[0] = if deleted { 0x40 } else { 0xC0 };
    file[1] = secondary as u8;
    file[4] = if dir { 0x10 } else { 0x20 };

    let mut stream = [0u8; 32];
    stream[0] = if deleted { 0x05 } else { 0x85 };
    stream[8..16].copy_from_slice(&(size as u64).to_le_bytes());
    stream[16..20].copy_from_slice(&cluster.to_le_bytes());
    stream[20..24].copy_from_slice(&size.to_le_bytes());

    let mut names = Vec::new();
    for chunk in units.chunks(15) {
        let mut n = [0u8; 32];
        n[0] = if deleted { 0x41 } else { 0xC1 };
        for (k, &u) in chunk.iter().enumerate() {
            n[2 + k * 2..4 + k * 2].copy_from_slice(&u.to_le_bytes());
        }
        names.push(n);
    }

    let mut set = vec![file];
    set.push(stream);
    set.extend(names);

    let mut raw = Vec::new();
    for e in &set {
        raw.extend_from_slice(e);
    }
    let mut sum: u16 = 0;
    for (i, &b) in raw.iter().enumerate() {
        let byte = if i < 32 && (i == 2 || i == 3) { 0 } else { b };
        sum = sum.rotate_right(1).wrapping_add(u16::from(byte));
    }
    set[0][2..4].copy_from_slice(&sum.to_le_bytes());
    set
}

fn put_set(v: &mut [u8], cluster: usize, slot: usize, set: &[[u8; 32]]) {
    let base = coff(cluster) + slot * 32;
    for (i, e) in set.iter().enumerate() {
        let o = base + i * 32;
        v[o..o + 32].copy_from_slice(e);
    }
}

#[test]
fn recover_exfat_live_file_writes_verified_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-exfat-live-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-exfat-live-{}.bin", std::process::id()));
    std::fs::write(&img, exfat_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let run = || {
        Command::new(bin())
            .args([
                "recover",
                img.to_str().unwrap(),
                "/LIVE.TXT",
                out.to_str().unwrap(),
            ])
            .output()
            .expect("run cli")
    };

    let first = run();
    let stdout = String::from_utf8_lossy(&first.stdout);
    let stderr = String::from_utf8_lossy(&first.stderr);
    assert!(first.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 5 bytes"), "{stdout}");
    assert!(!stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"hello");

    let second = run();
    assert!(!second.status.success(), "second run must refuse");
    let stderr2 = String::from_utf8_lossy(&second.stderr);
    assert!(stderr2.contains("must not exist"), "{stderr2}");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_exfat_deleted_file_marks_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-exfat-gone-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-exfat-gone-{}.bin", std::process::id()));
    std::fs::write(&img, exfat_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/GONE.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 5 bytes"), "{stdout}");
    assert!(stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"world");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}
