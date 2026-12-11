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

// Fixture mirrors ntfs_scan::tests: 256 sectors × 512, MFT at LCN 100,
// 16 records of 1024 bytes. LIVE.TXT non-resident at LCN 200, GONE.TXT
// deleted at LCN 201, DOCS/CHILD.TXT resident.

fn ntfs_resident_attr(typ: u32, content: &[u8]) -> Vec<u8> {
    let mut a = vec![0u8; 0x18 + content.len()];
    a[0..4].copy_from_slice(&typ.to_le_bytes());
    let len = a.len().next_multiple_of(8);
    a.resize(len, 0);
    a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    a[0x10..0x14].copy_from_slice(&(content.len() as u32).to_le_bytes());
    a[0x14..0x16].copy_from_slice(&(0x18u16).to_le_bytes());
    a[0x18..0x18 + content.len()].copy_from_slice(content);
    a
}

fn ntfs_nonres_attr(typ: u32, real_size: u64, runs: &[u8]) -> Vec<u8> {
    let mut a = vec![0u8; 0x40 + runs.len()];
    a[0..4].copy_from_slice(&typ.to_le_bytes());
    let len = a.len().next_multiple_of(8);
    a.resize(len, 0);
    a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    a[8] = 1;
    a[0x20..0x22].copy_from_slice(&(0x40u16).to_le_bytes());
    a[0x30..0x38].copy_from_slice(&real_size.to_le_bytes());
    a[0x40..0x40 + runs.len()].copy_from_slice(runs);
    a
}

fn ntfs_file_name_content(
    parent_index: u64,
    parent_seq: u16,
    name: &str,
    namespace: u8,
    size: u64,
) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut c = vec![0u8; 0x42 + units.len() * 2];
    let parent_ref = ((parent_seq as u64) << 48) | (parent_index & 0xFFFF_FFFF_FFFF);
    c[0..8].copy_from_slice(&parent_ref.to_le_bytes());
    c[0x30..0x38].copy_from_slice(&size.to_le_bytes());
    c[0x40] = units.len() as u8;
    c[0x41] = namespace;
    for (i, u) in units.iter().enumerate() {
        c[0x42 + i * 2..0x44 + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    c
}

fn ntfs_build_record(flags: u16, seq: u16, base_index: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut attr_off = 0x38usize;
    let (mut body, size, usa_count) = loop {
        let mut b = vec![0u8; 0x30];
        b[0..4].copy_from_slice(b"FILE");
        b[0x10..0x12].copy_from_slice(&seq.to_le_bytes());
        b[0x14..0x16].copy_from_slice(&(attr_off as u16).to_le_bytes());
        b[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
        b[0x20..0x28].copy_from_slice(&base_index.to_le_bytes());
        b[0x04..0x06].copy_from_slice(&(0x30u16).to_le_bytes());
        b.resize(attr_off, 0);
        for a in attrs {
            b.extend_from_slice(a);
        }
        b.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        b.extend_from_slice(&[0u8; 4]);
        let bytes_used = b.len();
        let size = b.len().next_multiple_of(1024);
        let usa_count = size / 512 + 1;
        let needed = (0x30 + usa_count * 2).next_multiple_of(8);
        if needed == attr_off {
            b[0x06..0x08].copy_from_slice(&(usa_count as u16).to_le_bytes());
            b[0x18..0x1C].copy_from_slice(&(bytes_used as u32).to_le_bytes());
            break (b, size, usa_count);
        }
        attr_off = needed;
    };
    body.resize(size, 0);
    let usn: u16 = 0x0001;
    body[0x30..0x32].copy_from_slice(&usn.to_le_bytes());
    for i in 1..usa_count {
        let target = i * 512;
        let saved = [body[target - 2], body[target - 1]];
        body[0x30 + i * 2..0x32 + i * 2].copy_from_slice(&saved);
        body[target - 2..target].copy_from_slice(&usn.to_le_bytes());
    }
    body
}

const NTFS_REC: usize = 1024;
const NTFS_MFT_LCN: u64 = 100;
const NTFS_MFT_BYTES: usize = 16 * NTFS_REC;

fn ntfs_write_rec(img: &mut [u8], idx: usize, rec: &[u8]) {
    let off = NTFS_MFT_LCN as usize * 512 + idx * NTFS_REC;
    img[off..off + NTFS_REC].copy_from_slice(rec);
}

fn ntfs_named_resident_attr(name: &str, content: &[u8]) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let content_off = 0x18 + units.len() * 2;
    let mut a = vec![0u8; content_off + content.len()];
    a[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    let len = a.len().next_multiple_of(8);
    a.resize(len, 0);
    a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    a[9] = units.len() as u8;
    a[0x0A..0x0C].copy_from_slice(&0x18u16.to_le_bytes());
    a[0x10..0x14].copy_from_slice(&(content.len() as u32).to_le_bytes());
    a[0x14..0x16].copy_from_slice(&(content_off as u16).to_le_bytes());
    for (i, u) in units.iter().enumerate() {
        a[0x18 + i * 2..0x1A + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    a[content_off..content_off + content.len()].copy_from_slice(content);
    a
}

fn ntfs_index_entry(record_index: u64, seq: u16, parent: u64, name: &str, size: u64) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let stream_len = 0x42 + units.len() * 2;
    let entry_len = (16 + stream_len).next_multiple_of(8);
    let mut e = vec![0u8; entry_len];
    let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
    e[0..8].copy_from_slice(&record_ref.to_le_bytes());
    e[8..10].copy_from_slice(&(entry_len as u16).to_le_bytes());
    e[10..12].copy_from_slice(&(stream_len as u16).to_le_bytes());
    let parent_ref = ((1u64) << 48) | (parent & 0xFFFF_FFFF_FFFF);
    e[16..24].copy_from_slice(&parent_ref.to_le_bytes());
    e[16 + 0x30..16 + 0x38].copy_from_slice(&size.to_le_bytes());
    e[16 + 0x40] = units.len() as u8;
    e[16 + 0x41] = 1;
    for (i, u) in units.iter().enumerate() {
        e[16 + 0x42 + i * 2..16 + 0x44 + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    e
}

fn ntfs_index_root_content(entries: &[u8]) -> Vec<u8> {
    let mut end = vec![0u8; 16];
    end[8..10].copy_from_slice(&16u16.to_le_bytes());
    end[12..14].copy_from_slice(&0x0002u16.to_le_bytes());
    let total = 0x20 + entries.len() + end.len();
    let mut c = vec![0u8; total];
    c[0..4].copy_from_slice(&0x30u32.to_le_bytes());
    c[8..12].copy_from_slice(&4096u32.to_le_bytes());
    c[12] = 1;
    c[0x10..0x14].copy_from_slice(&0x10u32.to_le_bytes());
    c[0x14..0x18].copy_from_slice(&((total - 0x10) as u32).to_le_bytes());
    c[0x18..0x1C].copy_from_slice(&((total - 0x10) as u32).to_le_bytes());
    c[0x20..0x20 + entries.len()].copy_from_slice(entries);
    c[0x20 + entries.len()..].copy_from_slice(&end);
    c
}

fn ntfs_named_typed_attr(typ: u32, name: &str, content: &[u8]) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let content_off = 0x18 + units.len() * 2;
    let mut a = vec![0u8; content_off + content.len()];
    a[0..4].copy_from_slice(&typ.to_le_bytes());
    let len = a.len().next_multiple_of(8);
    a.resize(len, 0);
    a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    a[9] = units.len() as u8;
    a[0x0A..0x0C].copy_from_slice(&0x18u16.to_le_bytes());
    a[0x10..0x14].copy_from_slice(&(content.len() as u32).to_le_bytes());
    a[0x14..0x16].copy_from_slice(&(content_off as u16).to_le_bytes());
    for (i, u) in units.iter().enumerate() {
        a[0x18 + i * 2..0x1A + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    a[content_off..content_off + content.len()].copy_from_slice(content);
    a
}

fn ntfs_attr_list_entry(typ: u32, record_index: u64, seq: u16) -> Vec<u8> {
    let mut e = vec![0u8; 0x1A];
    e[0..4].copy_from_slice(&typ.to_le_bytes());
    e[4..6].copy_from_slice(&0x1Au16.to_le_bytes());
    e[7] = 0x1A;
    let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
    e[16..24].copy_from_slice(&record_ref.to_le_bytes());
    e
}

fn ntfs_image_with_files() -> Vec<u8> {
    let mut img = vec![0u8; 256 * 512];
    img[3..11].copy_from_slice(b"NTFS    ");
    img[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
    img[0x0D] = 1;
    img[0x28..0x30].copy_from_slice(&256u64.to_le_bytes());
    img[0x30..0x38].copy_from_slice(&NTFS_MFT_LCN.to_le_bytes());
    img[0x38..0x40].copy_from_slice(&4u64.to_le_bytes());
    img[0x40] = 2;
    img[0x1FE] = 0x55;
    img[0x1FF] = 0xAA;

    let r0 = ntfs_build_record(
        0x01,
        1,
        0,
        &[ntfs_nonres_attr(
            0x80,
            NTFS_MFT_BYTES as u64,
            &[0x11, 0x20, 0x64, 0x00],
        )],
    );
    img[NTFS_MFT_LCN as usize * 512..NTFS_MFT_LCN as usize * 512 + NTFS_REC].copy_from_slice(&r0);

    let r5 = ntfs_build_record(
        0x03,
        1,
        0,
        &[ntfs_resident_attr(
            0x30,
            &ntfs_file_name_content(5, 1, ".", 1, 0),
        )],
    );
    ntfs_write_rec(&mut img, 5, &r5);

    let r6 = ntfs_build_record(
        0x01,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "LIVE.TXT", 1, 5)),
            ntfs_nonres_attr(0x80, 5, &[0x21, 0x01, 0xC8, 0x00]),
        ],
    );
    ntfs_write_rec(&mut img, 6, &r6);

    let r7 = ntfs_build_record(
        0x00,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "GONE.TXT", 1, 5)),
            ntfs_nonres_attr(0x80, 5, &[0x21, 0x01, 0xC9, 0x00]),
        ],
    );
    ntfs_write_rec(&mut img, 7, &r7);

    let mut idx_entries = ntfs_index_entry(9, 1, 8, "CHILD.TXT", 4);
    idx_entries.extend_from_slice(&ntfs_index_entry(4, 1, 8, "ORPHAN.TXT", 5));
    idx_entries.extend_from_slice(&ntfs_index_entry(3, 1, 8, "DELORPH.TXT", 7));
    let r8 = ntfs_build_record(
        0x03,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "DOCS", 1, 0)),
            ntfs_named_typed_attr(0x90, "$I30", &ntfs_index_root_content(&idx_entries)),
        ],
    );
    ntfs_write_rec(&mut img, 8, &r8);

    let r9 = ntfs_build_record(
        0x01,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(8, 1, "CHILD.TXT", 1, 4)),
            ntfs_resident_attr(0x80, b"kid!"),
        ],
    );
    ntfs_write_rec(&mut img, 9, &r9);

    // Record 4: ORPHAN.TXT live, parent 99 — reachable only via DOCS index.
    let r4 = ntfs_build_record(
        0x01,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(99, 1, "ORPHAN.TXT", 1, 5)),
            ntfs_resident_attr(0x80, b"orph!"),
        ],
    );
    ntfs_write_rec(&mut img, 4, &r4);

    // Record 3: DELORPH.TXT deleted, parent 99 — index-only, best-effort.
    let r3 = ntfs_build_record(
        0x00,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(99, 1, "DELORPH.TXT", 1, 7)),
            ntfs_resident_attr(0x80, b"delorph"),
        ],
    );
    ntfs_write_rec(&mut img, 3, &r3);

    // Records 11+12: EXT.TXT live, $DATA in extension record 12 at LCN 202.
    let mut entries = ntfs_attr_list_entry(0x30, 11, 1);
    entries.extend_from_slice(&ntfs_attr_list_entry(0x80, 12, 1));
    let r11 = ntfs_build_record(
        0x01,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "EXT.TXT", 1, 5)),
            ntfs_resident_attr(0x20, &entries),
        ],
    );
    ntfs_write_rec(&mut img, 11, &r11);
    let r12 = ntfs_build_record(
        0x01,
        1,
        11,
        &[ntfs_nonres_attr(0x80, 5, &[0x21, 0x01, 0xCA, 0x00])],
    );
    ntfs_write_rec(&mut img, 12, &r12);

    // Records 13+14: EXTDEL.TXT deleted, $DATA in extension record 14 at LCN 203.
    let mut entries = ntfs_attr_list_entry(0x30, 13, 1);
    entries.extend_from_slice(&ntfs_attr_list_entry(0x80, 14, 1));
    let r13 = ntfs_build_record(
        0x00,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "EXTDEL.TXT", 1, 5)),
            ntfs_resident_attr(0x20, &entries),
        ],
    );
    ntfs_write_rec(&mut img, 13, &r13);
    let r14 = ntfs_build_record(
        0x00,
        1,
        13,
        &[ntfs_nonres_attr(0x80, 5, &[0x21, 0x01, 0xCB, 0x00])],
    );
    ntfs_write_rec(&mut img, 14, &r14);

    // Record 15: STREAM.TXT live with named stream alt="side".
    let r15 = ntfs_build_record(
        0x01,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "STREAM.TXT", 1, 4)),
            ntfs_resident_attr(0x80, b"main"),
            ntfs_named_resident_attr("alt", b"side"),
        ],
    );
    ntfs_write_rec(&mut img, 15, &r15);

    // Record 10: STREAMDEL.TXT deleted with named stream alt="side".
    let r16 = ntfs_build_record(
        0x00,
        1,
        0,
        &[
            ntfs_resident_attr(0x30, &ntfs_file_name_content(5, 1, "STREAMDEL.TXT", 1, 4)),
            ntfs_resident_attr(0x80, b"main"),
            ntfs_named_resident_attr("alt", b"side"),
        ],
    );
    ntfs_write_rec(&mut img, 10, &r16);

    img[200 * 512..200 * 512 + 5].copy_from_slice(b"hello");
    img[201 * 512..201 * 512 + 5].copy_from_slice(b"gone!");
    img[202 * 512..202 * 512 + 5].copy_from_slice(b"ext!!");
    img[203 * 512..203 * 512 + 5].copy_from_slice(b"exdel");

    img
}

#[test]
fn recover_ntfs_live_file_writes_verified_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-live-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-live-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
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
fn recover_ntfs_deleted_file_marks_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-gone-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-gone-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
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
    assert!(stdout.contains("NTFS"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"gone!");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_resident_file_writes_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-resident-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-resident-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/DOCS/CHILD.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 4 bytes"), "{stdout}");
    assert!(!stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"kid!");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_extension_file_writes_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-ext-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-ext-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/EXT.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 5 bytes"), "{stdout}");
    assert!(!stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"ext!!");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_deleted_extension_file_marks_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-extdel-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-extdel-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/EXTDEL.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 5 bytes"), "{stdout}");
    assert!(stdout.contains("NOT verified"), "{stdout}");
    assert!(stdout.contains("NTFS"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"exdel");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_named_stream_writes_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-stream-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-stream-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/STREAM.TXT:alt",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 4 bytes"), "{stdout}");
    assert!(!stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"side");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_deleted_named_stream_marks_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-streamdel-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-streamdel-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/STREAMDEL.TXT:alt",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 4 bytes"), "{stdout}");
    assert!(stdout.contains("NOT verified"), "{stdout}");
    assert!(stdout.contains("NTFS"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"side");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_unknown_stream_refused() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-nostream-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-nostream-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/STREAM.TXT:nope",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!o.status.success(), "unknown stream must be refused");
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("path not found"), "{stderr}");
    assert!(!out.exists(), "must not create output for unknown stream");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_index_orphan_file_writes_bytes() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-orphan-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-orphan-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/DOCS/ORPHAN.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 5 bytes"), "{stdout}");
    assert!(!stdout.contains("NOT verified"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"orph!");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}

#[test]
fn recover_ntfs_index_deleted_orphan_marks_unverified() {
    let img = std::env::temp_dir().join(format!("mdrs-ntfs-delorph-{}.img", std::process::id()));
    let out = std::env::temp_dir().join(format!("mdrs-ntfs-delorph-{}.bin", std::process::id()));
    std::fs::write(&img, ntfs_image_with_files()).unwrap();
    let _ = std::fs::remove_file(&out);

    let o = Command::new(bin())
        .args([
            "recover",
            img.to_str().unwrap(),
            "/DOCS/DELORPH.TXT",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("wrote 7 bytes"), "{stdout}");
    assert!(stdout.contains("NOT verified"), "{stdout}");
    assert!(stdout.contains("NTFS"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap(), b"delorph");

    std::fs::remove_file(&img).ok();
    std::fs::remove_file(&out).ok();
}
