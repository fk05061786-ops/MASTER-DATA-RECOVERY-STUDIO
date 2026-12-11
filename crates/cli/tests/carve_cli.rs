//! Binary-level CLI checks for `carve`: list, extract, conflict refusal,
//! create_new output. Never opens real disks.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdrs-cli")
}

fn png_bytes(payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    v.extend_from_slice(&[0, 0, 0, 13]);
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&[0u8; 13]);
    v.extend_from_slice(&[0, 0, 0, 0]);
    v.extend_from_slice(payload);
    v.extend_from_slice(&[0, 0, 0, 0]);
    v.extend_from_slice(b"IEND");
    v.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
    v
}

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 0xFF, 0xD9];

fn carve_image() -> Vec<u8> {
    let mut img = vec![0u8; 8192];
    let png = png_bytes(b"hello");
    img[512..512 + png.len()].copy_from_slice(&png);
    img[2048..2048 + JPEG.len()].copy_from_slice(JPEG);
    // Truncated PDF header with no %%EOF: must never appear as a hit.
    img[3000..3000 + 12].copy_from_slice(b"%PDF-1.7-xxx");
    img
}

#[test]
fn carve_list_shows_validated_hits() {
    let img = std::env::temp_dir().join(format!("mdrs-carve-list-{}.img", std::process::id()));
    std::fs::write(&img, carve_image()).unwrap();
    let o = Command::new(bin())
        .args(["carve", img.to_str().unwrap()])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("CARVED (unverified signature hit)"),
        "{stdout}"
    );
    assert!(stdout.contains("png"), "{stdout}");
    assert!(stdout.contains("jpeg"), "{stdout}");
    assert!(stdout.contains("2 carved hits"), "{stdout}");
    assert!(!stdout.contains("pdf"), "{stdout}");
    std::fs::remove_file(&img).ok();
}

#[test]
fn carve_extract_writes_bytes_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-carve-ext-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-carve-ext-{}.bin", std::process::id()));
    let png = png_bytes(b"hello");
    std::fs::write(&img, carve_image()).unwrap();
    let _ = std::fs::remove_file(&out);

    let run = || {
        Command::new(bin())
            .args(["carve", img.to_str().unwrap(), "512", out.to_str().unwrap()])
            .output()
            .expect("run cli")
    };
    let first = run();
    let stdout = String::from_utf8_lossy(&first.stdout);
    let stderr = String::from_utf8_lossy(&first.stderr);
    assert!(first.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains(&format!("wrote {} bytes", png.len())),
        "{stdout}"
    );
    assert!(stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), png);

    let second = run();
    assert!(!second.status.success(), "second run must refuse");
    let stderr2 = String::from_utf8_lossy(&second.stderr);
    assert!(stderr2.contains("must not exist"), "{stderr2}");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn carve_extract_unknown_offset_refused() {
    let img = std::env::temp_dir().join(format!("mdrs-carve-bad-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-carve-bad-{}.bin", std::process::id()));
    std::fs::write(&img, carve_image()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "carve",
            img.to_str().unwrap(),
            "9999",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("no carved hit at offset 9999"), "{stderr}");
    assert!(!out.exists(), "must not create output for unknown offset");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn carve_extract_conflict_refuses_same_path() {
    let img = std::env::temp_dir().join(format!("mdrs-carve-conf-{}.img", std::process::id()));
    std::fs::write(&img, carve_image()).unwrap();
    let img_c = std::fs::canonicalize(&img).unwrap();
    let o = Command::new(bin())
        .args([
            "carve",
            img_c.to_str().unwrap(),
            "512",
            img_c.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("conflicts with the source"), "{stderr}");
    std::fs::remove_file(&img).ok();
}

#[test]
fn carve_device_unknown_id_fails() {
    // In proot, discover() fails (EACCES on /sys,/proc); with a real disk, unknown id fails.
    let o = Command::new(bin())
        .args(["carve", "--device", "nosuch-device-id"])
        .output()
        .expect("run cli");
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.contains("discovery failed")
            || stderr.contains("unknown device id")
            || stderr.contains("cannot open"),
        "{stderr}"
    );
}
