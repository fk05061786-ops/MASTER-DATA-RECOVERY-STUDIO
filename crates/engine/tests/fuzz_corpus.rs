//! Deterministic seeded fuzz/corrupt-input corpus (M4 Step 5b).
//!
//! No external fuzzer dependency: an xorshift32 PRNG with fixed seeds drives
//! random and magic-stamped buffers through every public parser and the
//! carver. The assertion is the one that matters for hostile media: never
//! panic, always return (typed error or a bounded result). Seeds are fixed
//! constants — a failure reproduces exactly with `cargo test`.
//! All devices are in-memory; nothing touches real disks.

use mdrs_engine::carve::scan_carves;
use mdrs_engine::exfat::parse_boot_sector as parse_exfat;
use mdrs_engine::exfat_dir::{find_upcase_entry, parse_dir, upcase_lookup};
use mdrs_engine::fat32::parse_boot_sector as parse_fat32;
use mdrs_engine::fs_detect::detect_filesystem;
use mdrs_engine::ntfs::parse_boot_sector as parse_ntfs;
use mdrs_engine::ntfs_mft::{parse_attr_list_entries, parse_index_block, parse_record, parse_runs};
use mdrs_ports::{MemoryDevice, ReadOnlyDevice};

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn buf(&mut self, max_len: usize) -> Vec<u8> {
        let len = (self.next() % (max_len as u32 + 1)) as usize;
        (0..len).map(|_| self.next() as u8).collect()
    }

    /// Buffer with a filesystem magic stamped at a plausible offset.
    fn stamped(&mut self, max_len: usize) -> Vec<u8> {
        let mut b = self.buf(max_len);
        match self.next() % 5 {
            0 if b.len() >= 11 => b[3..11].copy_from_slice(b"NTFS    "),
            1 if b.len() >= 11 => b[3..11].copy_from_slice(b"EXFAT   "),
            2 if b.len() >= 90 => b[82..90].copy_from_slice(b"FAT32   "),
            3 if b.len() >= 4 => b[0..4].copy_from_slice(b"FILE"),
            4 if b.len() >= 4 => b[0..4].copy_from_slice(b"INDX"),
            _ => {}
        }
        if b.len() >= 512 && self.next().is_multiple_of(2) {
            b[510] = 0x55;
            b[511] = 0xAA;
        }
        b
    }
}

#[test]
fn boot_parsers_never_panic_on_garbage() {
    let mut rng = Rng(0xC0FF_EE01);
    for _ in 0..600 {
        let buf = rng.stamped(2048);
        let dev = MemoryDevice::new(buf.clone());
        let _ = parse_fat32(&dev);
        let _ = parse_exfat(&dev);
        let _ = parse_ntfs(&dev);
        let _ = detect_filesystem(&buf[..buf.len().min(512)]);
    }
}

#[test]
fn ntfs_record_parsers_never_panic_on_garbage() {
    let mut rng = Rng(0xC0FF_EE02);
    for _ in 0..800 {
        let buf = rng.stamped(2048);
        let _ = parse_record(&buf, 512);
        let _ = parse_record(&buf, 0);
        let _ = parse_runs(&buf);
        let _ = parse_attr_list_entries(&buf);
        let _ = parse_index_block(&buf, 512);
        let _ = parse_index_block(&buf, 4096);
    }
}

#[test]
fn exfat_dir_parsers_never_panic_on_garbage() {
    let mut rng = Rng(0xC0FF_EE03);
    for _ in 0..800 {
        let buf = rng.stamped(4096);
        let _ = parse_dir(&buf);
        let _ = find_upcase_entry(&buf);
        let table: Vec<u16> = (0..(rng.next() % 300)).map(|_| rng.next() as u16).collect();
        for cp in [0u16, 65, 97, 0xFFFF, 0xE9] {
            let _ = upcase_lookup(&table, cp);
        }
    }
}

#[test]
fn carver_never_panics_on_garbage() {
    let mut rng = Rng(0xC0FF_EE04);
    for _ in 0..120 {
        let buf = rng.stamped(16384);
        let dev = MemoryDevice::new(buf);
        let hits = scan_carves(&dev).unwrap();
        assert!(hits.len() <= 10_000);
        for hit in &hits {
            assert!(hit.size > 0 && hit.size <= 64 << 20);
            assert!(hit.offset + hit.size <= dev.size());
            let mut out: Vec<u8> = Vec::new();
            let _ = mdrs_engine::carve::extract_carve(&dev, hit, &mut out);
        }
    }
}

#[test]
fn scan_entrypoints_never_panic_on_garbage() {
    let mut rng = Rng(0xC0FF_EE05);
    for _ in 0..80 {
        let buf = rng.stamped(8192);
        let dev = MemoryDevice::new(buf);
        if let Ok(bs) = parse_ntfs(&dev) {
            let _ = mdrs_engine::ntfs_scan::scan(&dev);
            let _ = bs;
        }
        if let Ok(bs) = parse_exfat(&dev) {
            let _ = mdrs_engine::exfat_scan::scan(&dev, &bs);
        }
        if let Ok(bs) = parse_fat32(&dev) {
            let _ = mdrs_engine::fat32_scan::scan(&dev, &bs);
        }
    }
}
