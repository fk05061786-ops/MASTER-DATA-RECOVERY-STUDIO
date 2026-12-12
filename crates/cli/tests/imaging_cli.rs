//! Binary-level CLI checks for `image`: copy, resume, conflict refusal,
//! zero-length source. Sources are regular files opened read-only.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdrs-cli")
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin()).args(args).output().expect("run cli")
}

#[test]
fn image_copies_file_and_writes_map() {
    let src = std::env::temp_dir().join(format!("mdrs-image-src-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-image-out-{}.img", std::process::id()));
    let map = std::path::PathBuf::from(format!("{}.map", out.display()));
    let data = pattern(5000);
    std::fs::write(&src, &data).unwrap();
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&map);

    let o = run(&["image", src.to_str().unwrap(), out.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("total: 5000 bytes"), "{stdout}");
    assert!(stdout.contains("bad sectors: 0"), "{stdout}");
    assert!(stdout.trim_end().ends_with("COMPLETE"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), data);
    let map_text = std::fs::read_to_string(&map).unwrap();
    assert_eq!(map_text, "0 5000 good\n");

    // Second run: image+map exist -> resumes (already complete) and verifies.
    let o2 = run(&["image", src.to_str().unwrap(), out.to_str().unwrap()]);
    let stdout2 = String::from_utf8_lossy(&o2.stdout);
    let stderr2 = String::from_utf8_lossy(&o2.stderr);
    assert!(o2.status.success(), "stdout={stdout2} stderr={stderr2}");
    assert!(stdout2.contains("resumed from byte 5000"), "{stdout2}");
    assert!(stdout2.trim_end().ends_with("COMPLETE"), "{stdout2}");
    assert_eq!(std::fs::read(&out).unwrap(), data);

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&out).ok();
    std::fs::remove_file(&map).ok();
}

#[test]
fn image_conflict_refuses_output_equals_source() {
    let src = std::env::temp_dir().join(format!("mdrs-image-conf-{}.img", std::process::id()));
    std::fs::write(&src, pattern(1024)).unwrap();
    let src_c = std::fs::canonicalize(&src).unwrap();
    let o = run(&["image", src_c.to_str().unwrap(), src_c.to_str().unwrap()]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("conflicts with the source"), "{stderr}");
    std::fs::remove_file(&src).ok();
}

#[test]
fn image_existing_without_map_refused() {
    let src = std::env::temp_dir().join(format!("mdrs-image-nomap-src-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-image-nomap-out-{}.img", std::process::id()));
    let map = std::path::PathBuf::from(format!("{}.map", out.display()));
    std::fs::write(&src, pattern(2048)).unwrap();
    std::fs::write(&out, b"pre-existing").unwrap();
    let _ = std::fs::remove_file(&map);

    let o = run(&["image", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("without a map file"), "{stderr}");
    assert_eq!(std::fs::read(&out).unwrap(), b"pre-existing");

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&out).ok();
    std::fs::remove_file(&map).ok();
}

#[test]
fn image_zero_length_source() {
    let src = std::env::temp_dir().join(format!("mdrs-image-zero-src-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-image-zero-out-{}.img", std::process::id()));
    let map = std::path::PathBuf::from(format!("{}.map", out.display()));
    std::fs::write(&src, b"").unwrap();
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&map);

    let o = run(&[
        "image",
        src.to_str().unwrap(),
        out.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("total: 0 bytes"), "{stdout}");
    assert!(stdout.trim_end().ends_with("COMPLETE"), "{stdout}");
    assert_eq!(std::fs::metadata(&out).unwrap().len(), 0);

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&out).ok();
    std::fs::remove_file(&map).ok();
}
