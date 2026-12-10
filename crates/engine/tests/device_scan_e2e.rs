//! End-to-end: synthetic discovery id -> read-only window -> FAT32 scan.
//! Uses a fixture image file only; never touches real disks.

use mdrs_engine::fat32::parse_boot_sector;
use mdrs_engine::fat32_scan::{scan, Confidence};
use mdrs_ports::discovery::{
    open_selection, resolve_device_id, Discovery, Partition, PhysicalDisk,
};
use mdrs_ports::FileDevice;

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

fn write_fixture(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("mdrs-e2e-{}-{}", std::process::id(), name));
    std::fs::write(&p, bytes).unwrap();
    p
}

fn synthetic_disc(part_len: u64, offset: u64) -> Discovery {
    Discovery {
        physical_disks: vec![PhysicalDisk {
            id: "fakedisk0".into(),
            model: Some("Fixture".into()),
            serial: None,
            capacity_bytes: Some(offset + part_len),
            removable: None,
            read_only: None,
        }],
        partitions: vec![Partition {
            id: "fakedisk0p1".into(),
            parent_id: "fakedisk0".into(),
            capacity_bytes: Some(part_len),
            start_offset_bytes: Some(offset),
            partition_number: Some(1),
            partition_type: Some("0x0c".into()),
            label: None,
        }],
    }
}

fn open_fixture_for_disk(
    path: &std::path::Path,
) -> impl Fn(&str) -> Result<FileDevice, mdrs_ports::DeviceError> + '_ {
    move |_| FileDevice::open(path)
}

#[test]
fn scan_through_partition_window_finds_live_file() {
    let fat = fat32_image_with_file();
    let pad = vec![0u8; 1024];
    let mut disk = pad.clone();
    disk.extend_from_slice(&fat);
    let path = write_fixture("disk.img", &disk);

    let disc = synthetic_disc(fat.len() as u64, 1024);
    let sel = resolve_device_id(&disc, "fakedisk0p1").unwrap();
    let dev = open_selection(&sel, &open_fixture_for_disk(&path)).unwrap();
    assert_eq!(dev.size(), fat.len() as u64);

    let bs = parse_boot_sector(dev.as_ref()).unwrap();
    let list = scan(dev.as_ref(), &bs).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].path, "/LIVE.TXT");
    assert_eq!(list[0].confidence, Confidence::Live);

    std::fs::remove_file(&path).ok();
}

#[test]
fn whole_disk_selection_scans_from_byte_zero() {
    let fat = fat32_image_with_file();
    let path = write_fixture("whole.img", &fat);

    let disc = synthetic_disc(fat.len() as u64, 0);
    let sel = resolve_device_id(&disc, "fakedisk0").unwrap();
    let dev = open_selection(&sel, &open_fixture_for_disk(&path)).unwrap();
    let bs = parse_boot_sector(dev.as_ref()).unwrap();
    let list = scan(dev.as_ref(), &bs).unwrap();
    assert!(list.iter().any(|r| r.path == "/LIVE.TXT"));

    std::fs::remove_file(&path).ok();
}

#[test]
fn unknown_device_id_errors_before_open() {
    let disc = synthetic_disc(100, 0);
    let err = resolve_device_id(&disc, "nosuch").unwrap_err();
    assert!(err.contains("unknown device id"), "{err}");
}

#[test]
fn open_error_surfaces_permission_style_failures() {
    use mdrs_ports::DeviceError;
    let disc = synthetic_disc(100, 0);
    let sel = resolve_device_id(&disc, "fakedisk0").unwrap();
    let err = match open_selection(&sel, &|_| {
        Err(DeviceError::Io("Permission denied (os error 13)".into()))
    }) {
        Ok(_) => panic!("expected open failure"),
        Err(e) => e,
    };
    match err {
        DeviceError::Io(m) => assert!(m.contains("Permission denied"), "{m}"),
        other => panic!("expected Io, got {other:?}"),
    }
}

#[test]
fn recover_through_partition_window_writes_live_bytes() {
    use mdrs_engine::fat32_recover::recover_live;

    let fat = fat32_image_with_file();
    let pad = vec![0u8; 1024];
    let mut disk = pad.clone();
    disk.extend_from_slice(&fat);
    let path = write_fixture("disk-recover.img", &disk);

    let disc = synthetic_disc(fat.len() as u64, 1024);
    let sel = resolve_device_id(&disc, "fakedisk0p1").unwrap();
    let dev = open_selection(&sel, &open_fixture_for_disk(&path)).unwrap();
    let bs = parse_boot_sector(dev.as_ref()).unwrap();
    let list = scan(dev.as_ref(), &bs).unwrap();
    let entry = list.iter().find(|r| r.path == "/LIVE.TXT").unwrap();
    assert_eq!(entry.confidence, Confidence::Live);

    let mut out = Vec::new();
    let n = recover_live(
        dev.as_ref(),
        &bs,
        entry.first_cluster,
        entry.size as u32,
        &mut out,
    )
    .unwrap();
    assert_eq!(n, 5);
    assert_eq!(out, b"hello");

    std::fs::remove_file(&path).ok();
}

#[test]
fn partition_window_outside_disk_is_rejected() {
    use mdrs_ports::DeviceError;
    let fat = fat32_image_with_file();
    let path = write_fixture("small.img", &fat[..512]);
    let disc = synthetic_disc(4096, 0);
    let sel = resolve_device_id(&disc, "fakedisk0p1").unwrap();
    let err = match open_selection(&sel, &open_fixture_for_disk(&path)) {
        Ok(_) => panic!("expected window rejection"),
        Err(e) => e,
    };
    assert!(matches!(err, DeviceError::Io(_)), "{err:?}");
    std::fs::remove_file(&path).ok();
}
