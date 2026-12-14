//! exFAT directory walk producing live and deleted entries. Input is untrusted.

use crate::control::{CancelToken, Control, NoopSink, Progress};
use crate::exfat::ExFatBootSector;
use crate::exfat_dir::{compute_name_hash, load_upcase_table, parse_dir};
use crate::exfat_recover::{follow_chain, read_cluster, RecoverError};
use crate::scan_types::{Confidence, ScanResult, MAX_DEPTH, MAX_ENTRIES};
use mdrs_ports::ReadOnlyDevice;
use std::collections::HashSet;

struct Walker<'a, 'c, 'd> {
    dev: &'a dyn ReadOnlyDevice,
    bs: &'a ExFatBootSector,
    visited: HashSet<u32>,
    out: Vec<ScanResult>,
    upcase: Option<Vec<u16>>,
    control: &'c mut Control<'d>,
}

impl<'a, 'c, 'd> Walker<'a, 'c, 'd> {
    fn walk(&mut self, first: u32, prefix: &str, depth: usize) -> Result<(), RecoverError> {
        if self.control.token.is_cancelled() {
            return Err(RecoverError::Cancelled);
        }
        if depth > MAX_DEPTH || !self.visited.insert(first) {
            return Ok(());
        }
        let chain = follow_chain(self.dev, self.bs, first)?;
        let mut buf = Vec::new();
        for c in chain {
            buf.extend_from_slice(&read_cluster(self.dev, self.bs, c)?);
        }
        for mut e in parse_dir(&buf) {
            if self.control.token.is_cancelled() {
                return Err(RecoverError::Cancelled);
            }
            if let Some(table) = &self.upcase {
                e.hash_ok = Some(compute_name_hash(table, &e.name) == e.name_hash);
            }
            if self.out.len() >= MAX_ENTRIES {
                return Ok(());
            }
            let path = format!("{prefix}/{}", e.name);
            if e.is_dir && !e.is_deleted {
                if e.first_cluster >= 2 {
                    // A broken subdirectory must not abort the whole scan.
                    let _ = self.walk(e.first_cluster, &path, depth + 1);
                }
                continue;
            }
            if e.is_dir {
                continue;
            }
            self.out.push(ScanResult {
                path,
                size: e.size,
                first_cluster: u64::from(e.first_cluster),
                is_deleted: e.is_deleted,
                // Live requires a verified set checksum and (when an up-case
                // table was available) a matching name hash.
                confidence: if e.is_deleted || !e.checksum_ok || e.hash_ok == Some(false) {
                    Confidence::BestEffortGuess
                } else {
                    Confidence::Live
                },
            });
            self.control.progress(Progress {
                stage: "scan",
                done: self.out.len() as u64,
                total: 0,
                bad_bytes: 0,
            });
        }
        Ok(())
    }
}

/// Scan from the root cluster, cooperatively cancellable.
pub fn scan_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &ExFatBootSector,
    control: &mut Control<'_>,
) -> Result<Vec<ScanResult>, RecoverError> {
    // Load the up-case table once from the root directory (if usable) so
    // name hashes can be verified during the walk. Any failure leaves
    // hash_ok as None and today's behaviour unchanged.
    let upcase = (|| {
        let chain = follow_chain(dev, bs, bs.root_cluster).ok()?;
        let mut buf = Vec::new();
        for c in chain {
            buf.extend_from_slice(&read_cluster(dev, bs, c).ok()?);
        }
        load_upcase_table(dev, bs, &buf)
    })();
    let mut w = Walker {
        dev,
        bs,
        visited: HashSet::new(),
        out: Vec::new(),
        upcase,
        control,
    };
    let walk_result = w.walk(bs.root_cluster, "", 0);
    let cancelled = w.control.token.is_cancelled();
    let out = w.out;
    walk_result?;
    if cancelled {
        return Err(RecoverError::Cancelled);
    }
    Ok(out)
}

/// Scan from the root cluster. Returns live and deleted file entries.
pub fn scan(
    dev: &dyn ReadOnlyDevice,
    bs: &ExFatBootSector,
) -> Result<Vec<ScanResult>, RecoverError> {
    scan_with_control(
        dev,
        bs,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exfat::parse_boot_sector;
    use mdrs_ports::MemoryDevice;

    const BPS: usize = 512;
    const EOC: u32 = 0x0FFF_FFFF;

    // Boot sector 0, FAT at sector 24 (128 entries), cluster heap at sector 25,
    // 50 clusters of 1 sector (clusters 2..=51).
    fn image() -> Vec<u8> {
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
        v
    }

    fn set_fat(v: &mut [u8], c: usize, val: u32) {
        let o = 24 * BPS + c * 4;
        v[o..o + 4].copy_from_slice(&val.to_le_bytes());
    }

    fn coff(c: usize) -> usize {
        25 * BPS + (c - 2) * BPS
    }

    // Build a complete exFAT file set (file + stream + name entries) with checksum.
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

        // Checksum: rotate-right-1 then add; file bytes 2..3 count as 0.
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

    fn run(v: Vec<u8>) -> Vec<ScanResult> {
        let dev = MemoryDevice::new(v);
        let bs = parse_boot_sector(&dev).unwrap();
        scan(&dev, &bs).unwrap()
    }

    #[test]
    fn lists_live_and_deleted_in_root() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        put_set(&mut v, 2, 0, &file_set("LIVE.TXT", false, false, 5, 100));
        put_set(&mut v, 2, 3, &file_set("ONE.TXT", true, false, 6, 200));
        let r = run(v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].path, "/LIVE.TXT");
        assert_eq!(r[0].confidence, Confidence::Live);
        assert!(!r[0].is_deleted);
        assert_eq!(r[1].path, "/ONE.TXT");
        assert_eq!(r[1].confidence, Confidence::BestEffortGuess);
        assert!(r[1].is_deleted);
    }

    #[test]
    fn finds_deleted_file_in_subfolder() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        set_fat(&mut v, 3, EOC);
        put_set(&mut v, 2, 0, &file_set("DOCS", false, true, 3, 0));
        put_set(&mut v, 3, 0, &file_set("LD.DOC", true, false, 8, 50));
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/DOCS/LD.DOC");
        assert!(r[0].is_deleted);
    }

    #[test]
    fn directory_loop_terminates() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        set_fat(&mut v, 3, EOC);
        put_set(&mut v, 2, 0, &file_set("LOOP", false, true, 3, 0));
        put_set(&mut v, 3, 0, &file_set("BACK", false, true, 2, 0));
        put_set(&mut v, 3, 3, &file_set("F.TXT", false, false, 9, 1));
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/LOOP/F.TXT");
    }

    #[test]
    fn broken_subdirectory_does_not_abort_scan() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        put_set(&mut v, 2, 0, &file_set("BAD", false, true, 5000, 0));
        put_set(&mut v, 2, 3, &file_set("OK.TXT", false, false, 7, 1));
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/OK.TXT");
    }

    #[test]
    fn empty_root_returns_no_entries() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        let r = run(v);
        assert!(r.is_empty());
    }

    fn upcase_table() -> (Vec<u16>, Vec<u8>) {
        let units: Vec<u16> = (0..256u16)
            .map(|c| {
                if (b'a' as u16..=b'z' as u16).contains(&c) {
                    c - 32
                } else {
                    c
                }
            })
            .collect();
        let mut bytes = Vec::new();
        for u in &units {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        (units, bytes)
    }

    fn patch_hash(set: &mut [[u8; 32]], hash: u16) {
        set[1][2..4].copy_from_slice(&hash.to_le_bytes());
        let mut raw = Vec::new();
        for e in set.iter() {
            raw.extend_from_slice(e);
        }
        let mut sum: u16 = 0;
        for (i, &b) in raw.iter().enumerate() {
            let byte = if i < 32 && (i == 2 || i == 3) { 0 } else { b };
            sum = sum.rotate_right(1).wrapping_add(u16::from(byte));
        }
        set[0][2..4].copy_from_slice(&sum.to_le_bytes());
    }

    fn put_upcase_entry(v: &mut [u8], slot: usize, checksum: u32, cluster: u32, len: u64) {
        let o = coff(2) + slot * 32;
        v[o] = 0x82;
        v[o + 2..o + 6].copy_from_slice(&checksum.to_le_bytes());
        v[o + 20..o + 24].copy_from_slice(&cluster.to_le_bytes());
        v[o + 24..o + 32].copy_from_slice(&len.to_le_bytes());
    }

    fn image_with_upcase(
        hash_delta: u16,
        corrupt_table_checksum: bool,
        table_cluster: u32,
    ) -> Vec<u8> {
        let (units, bytes) = upcase_table();
        let good_checksum = crate::exfat_dir::upcase_table_checksum(&bytes);
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        if (2..=51).contains(&table_cluster) {
            set_fat(&mut v, table_cluster as usize, EOC);
            v[coff(table_cluster as usize)..coff(table_cluster as usize) + bytes.len()]
                .copy_from_slice(&bytes);
        }
        let mut set = file_set("live.txt", false, false, 5, 100);
        let h = compute_name_hash(&units, "live.txt").wrapping_add(hash_delta);
        patch_hash(&mut set, h);
        put_set(&mut v, 2, 0, &set);
        let csum = if corrupt_table_checksum {
            good_checksum ^ 0xFFFF_FFFF
        } else {
            good_checksum
        };
        put_upcase_entry(&mut v, 3, csum, table_cluster, bytes.len() as u64);
        v
    }

    #[test]
    fn valid_upcase_hash_keeps_live() {
        let r = run(image_with_upcase(0, false, 3));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/live.txt");
        assert_eq!(r[0].confidence, Confidence::Live);
    }

    #[test]
    fn mismatched_upcase_hash_downgrades_live() {
        let r = run(image_with_upcase(1, false, 3));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/live.txt");
        assert!(!r[0].is_deleted);
        assert_eq!(r[0].confidence, Confidence::BestEffortGuess);
    }

    #[test]
    fn bad_upcase_checksum_table_is_ignored() {
        let r = run(image_with_upcase(7, true, 3));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].confidence, Confidence::Live);
    }

    #[test]
    fn upcase_cluster_out_of_bounds_is_ignored() {
        let r = run(image_with_upcase(7, false, 9999));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].confidence, Confidence::Live);
    }

    #[test]
    fn corrupt_directory_does_not_panic() {
        // Root cluster filled with random bytes; must not panic.
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        let mut x: u64 = 0x1234_5678_9ABC_DEF1;
        for b in v[coff(2)..coff(2) + BPS].iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        let dev = MemoryDevice::new(v);
        let bs = parse_boot_sector(&dev).unwrap();
        let _ = scan(&dev, &bs);
    }

    #[test]
    fn scan_cancelled_token_returns_cancelled() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        put_set(&mut v, 2, 0, &file_set("LIVE.TXT", false, false, 5, 100));
        let dev = MemoryDevice::new(v);
        let bs = parse_boot_sector(&dev).unwrap();
        let token = crate::control::CancelToken::new();
        token.cancel();
        let err = scan_with_control(
            &dev,
            &bs,
            &mut Control::new(&token, &mut crate::control::NoopSink),
        )
        .unwrap_err();
        assert_eq!(err, RecoverError::Cancelled);
    }
}
