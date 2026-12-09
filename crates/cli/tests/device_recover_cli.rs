//! Binary-level CLI checks for `recover --device` argument handling and errors.
//! Uses only the compiled binary; never opens real disks.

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
