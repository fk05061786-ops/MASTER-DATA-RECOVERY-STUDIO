//! Binary-level CLI checks for scan sessions (`--save-session`/`--load-session`).
//! Sources are regular FAT32 fixture files opened read-only.

use std::process::Command;

const BPS: usize = 512;
const EOC: u32 = 0x0FFF_FFFF;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdrs-cli")
}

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

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin()).args(args).output().expect("run cli")
}

fn tmp(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mdrs-session-{tag}-{}.img", std::process::id()))
}

#[test]
fn scan_save_then_load_session_skips_rescan() {
    let src = tmp("src");
    let session =
        std::env::temp_dir().join(format!("mdrs-session-save-{}.txt", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let _ = std::fs::remove_file(&session);

    let save = run(&[
        "scan",
        src.to_str().unwrap(),
        "--save-session",
        session.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&save.stdout);
    let stderr = String::from_utf8_lossy(&save.stderr);
    assert!(save.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("/LIVE.TXT"), "{stdout}");
    assert!(stdout.contains("saved session: 1 entries"), "{stdout}");
    let text = std::fs::read_to_string(&session).unwrap();
    assert!(text.starts_with("MDRS-SESSION 1\n"), "{text}");

    let load = run(&[
        "scan",
        src.to_str().unwrap(),
        "--load-session",
        session.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&load.stdout);
    let stderr = String::from_utf8_lossy(&load.stderr);
    assert!(load.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("/LIVE.TXT"), "{stdout}");
    assert!(
        stdout.contains("loaded session: 1 entries (source verified, scan skipped)"),
        "{stdout}"
    );

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&session).ok();
}

#[test]
fn load_session_source_mismatch_refused() {
    let src = tmp("mismatch");
    let other = tmp("other");
    let session =
        std::env::temp_dir().join(format!("mdrs-session-mismatch-{}.txt", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let mut other_bytes = fat32_image_with_file();
    other_bytes[600] = 0xFF; // inside first 1 MiB identity window
    std::fs::write(&other, other_bytes).unwrap();
    let _ = std::fs::remove_file(&session);
    assert!(run(&[
        "scan",
        src.to_str().unwrap(),
        "--save-session",
        session.to_str().unwrap(),
    ])
    .status
    .success());

    let o = run(&[
        "scan",
        other.to_str().unwrap(),
        "--load-session",
        session.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("source mismatch"), "{stderr}");

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&other).ok();
    std::fs::remove_file(&session).ok();
}

#[test]
fn load_corrupt_session_refused() {
    let src = tmp("corrupt");
    let session =
        std::env::temp_dir().join(format!("mdrs-session-corrupt-{}.txt", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    std::fs::write(&session, "MDRS-SESSION 99\ngarbage\n").unwrap();

    let o = run(&[
        "scan",
        src.to_str().unwrap(),
        "--load-session",
        session.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("cannot load session"), "{stderr}");

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&session).ok();
}

#[test]
fn save_session_conflicting_with_source_refused() {
    let src = tmp("conflict");
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let src_c = std::fs::canonicalize(&src).unwrap();
    let o = run(&[
        "scan",
        src_c.to_str().unwrap(),
        "--save-session",
        src_c.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("conflicts with the source"), "{stderr}");
    std::fs::remove_file(&src).ok();
}

#[test]
fn recover_from_loaded_session_and_report() {
    let src = tmp("recsrc");
    let session = std::env::temp_dir().join(format!("mdrs-session-rec-{}.txt", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-session-rec-{}.bin", std::process::id()));
    let report =
        std::env::temp_dir().join(format!("mdrs-session-report-{}.txt", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let _ = std::fs::remove_file(&session);
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&report);
    assert!(run(&[
        "scan",
        src.to_str().unwrap(),
        "--save-session",
        session.to_str().unwrap(),
    ])
    .status
    .success());

    let o = run(&[
        "recover",
        src.to_str().unwrap(),
        "/LIVE.TXT",
        out.to_str().unwrap(),
        "--load-session",
        session.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert_eq!(std::fs::read(&out).unwrap(), b"hello");
    // SHA-256("hello") verified in the report, labelled LIVE.
    let report_text = std::fs::read_to_string(&report).unwrap();
    assert!(report_text.starts_with("MDRS-REPORT 1\n"), "{report_text}");
    assert!(report_text.contains("/LIVE.TXT"), "{report_text}");
    assert!(
        report_text.contains("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"),
        "{report_text}"
    );
    assert!(report_text.contains("\tLIVE\t"), "{report_text}");

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&session).ok();
    std::fs::remove_file(&out).ok();
    std::fs::remove_file(&report).ok();
}

#[test]
fn recover_report_records_failure() {
    let src = tmp("recfail");
    let out = std::env::temp_dir().join(format!("mdrs-session-fail-{}.bin", std::process::id()));
    let report =
        std::env::temp_dir().join(format!("mdrs-session-failrep-{}.txt", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&report);

    let o = run(&[
        "recover",
        src.to_str().unwrap(),
        "/NOPE.TXT",
        out.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    let report_text = std::fs::read_to_string(&report).unwrap();
    assert!(report_text.contains("/NOPE.TXT"), "{report_text}");
    assert!(report_text.contains("path not found"), "{report_text}");
    assert!(!out.exists());

    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&out).ok();
    std::fs::remove_file(&report).ok();
}

#[test]
fn recover_report_conflicting_with_source_refused() {
    let src = tmp("repconf");
    let out = std::env::temp_dir().join(format!("mdrs-session-repconf-{}.bin", std::process::id()));
    std::fs::write(&src, fat32_image_with_file()).unwrap();
    let src_c = std::fs::canonicalize(&src).unwrap();
    let _ = std::fs::remove_file(&out);
    let o = run(&[
        "recover",
        src_c.to_str().unwrap(),
        "/LIVE.TXT",
        out.to_str().unwrap(),
        "--report",
        src_c.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("conflicts with the source"), "{stderr}");
    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&out).ok();
}
