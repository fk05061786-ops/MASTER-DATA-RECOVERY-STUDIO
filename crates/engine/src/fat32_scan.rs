//! Directory walk producing a list of live and deleted entries. Input is untrusted.

use crate::control::{CancelToken, Control, NoopSink, Progress};
use crate::fat32::Fat32BootSector;
use crate::fat32_dir::parse_dir;
use crate::fat32_recover::{follow_chain, read_cluster, RecoverError};
use crate::scan_types::{MAX_DEPTH, MAX_ENTRIES};
use mdrs_ports::ReadOnlyDevice;
use std::collections::HashSet;

pub use crate::scan_types::{Confidence, ScanResult};

struct Walker<'a, 'c, 'd> {
    dev: &'a dyn ReadOnlyDevice,
    bs: &'a Fat32BootSector,
    visited: HashSet<u32>,
    out: Vec<ScanResult>,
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
        for e in parse_dir(&buf) {
            if self.control.token.is_cancelled() {
                return Err(RecoverError::Cancelled);
            }
            if self.out.len() >= MAX_ENTRIES {
                return Ok(());
            }
            if e.name_83 == "." || e.name_83 == ".." {
                continue;
            }
            let name = e.long_name.as_deref().unwrap_or(&e.name_83);
            let path = format!("{prefix}/{name}");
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
                size: e.size as u64,
                first_cluster: u64::from(e.first_cluster),
                is_deleted: e.is_deleted,
                confidence: if e.is_deleted {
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
    bs: &Fat32BootSector,
    control: &mut Control<'_>,
) -> Result<Vec<ScanResult>, RecoverError> {
    let mut w = Walker {
        dev,
        bs,
        visited: HashSet::new(),
        out: Vec::new(),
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
    bs: &Fat32BootSector,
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
    use crate::fat32::parse_boot_sector;
    use mdrs_ports::MemoryDevice;

    const BPS: usize = 512;
    const EOC: u32 = 0x0FFF_FFFF;

    // 100 sectors, 1 sector/cluster, 32 reserved, 2 FATs of 1 sector.
    // Data starts at sector 34; cluster c is at 34 + (c - 2) sectors.
    fn image() -> Vec<u8> {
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
        v
    }

    fn set_fat(v: &mut [u8], c: usize, val: u32) {
        let o = 32 * BPS + c * 4;
        v[o..o + 4].copy_from_slice(&val.to_le_bytes());
    }

    fn coff(c: usize) -> usize {
        34 * BPS + (c - 2) * BPS
    }

    fn put_entry(
        v: &mut [u8],
        cluster: usize,
        slot: usize,
        name: &[u8; 11],
        attr: u8,
        first: u32,
        size: u32,
    ) {
        let o = coff(cluster) + slot * 32;
        v[o..o + 11].copy_from_slice(name);
        v[o + 11] = attr;
        v[o + 20..o + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        v[o + 26..o + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
        v[o + 28..o + 32].copy_from_slice(&size.to_le_bytes());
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
        put_entry(&mut v, 2, 0, b"LIVE    TXT", 0x20, 5, 100);
        put_entry(&mut v, 2, 1, b"\xE5ONE    TXT", 0x20, 6, 200);
        let r = run(v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].path, "/LIVE.TXT");
        assert_eq!(r[0].confidence, Confidence::Live);
        assert!(!r[0].is_deleted);
        assert_eq!(r[1].path, "/?ONE.TXT");
        assert_eq!(r[1].confidence, Confidence::BestEffortGuess);
        assert!(r[1].is_deleted);
    }

    #[test]
    fn finds_deleted_file_in_subfolder() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        set_fat(&mut v, 3, EOC);
        put_entry(&mut v, 2, 0, b"DOCS       ", 0x10, 3, 0);
        put_entry(&mut v, 3, 0, b"\xE5LD     DOC", 0x20, 8, 50);
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/DOCS/?LD.DOC");
        assert!(r[0].is_deleted);
    }

    #[test]
    fn directory_loop_terminates() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        set_fat(&mut v, 3, EOC);
        // root -> LOOP(3); LOOP contains a link back to root (cluster 2).
        put_entry(&mut v, 2, 0, b"LOOP       ", 0x10, 3, 0);
        put_entry(&mut v, 3, 0, b"BACK       ", 0x10, 2, 0);
        put_entry(&mut v, 3, 1, b"F       TXT", 0x20, 9, 1);
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/LOOP/F.TXT");
    }

    #[test]
    fn broken_subdirectory_does_not_abort_scan() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        put_entry(&mut v, 2, 0, b"BAD        ", 0x10, 5000, 0);
        put_entry(&mut v, 2, 1, b"OK      TXT", 0x20, 7, 1);
        let r = run(v);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].path, "/OK.TXT");
    }

    #[test]
    fn scan_cancelled_token_returns_cancelled() {
        let mut v = image();
        set_fat(&mut v, 2, EOC);
        put_entry(&mut v, 2, 0, b"LIVE    TXT", 0x20, 5, 100);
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
        // Uncancelled control scan reports progress and succeeds.
        let mut seen = 0u64;
        let rows = scan_with_control(
            &dev,
            &bs,
            &mut crate::control::Control::new(
                &crate::control::CancelToken::new(),
                &mut |p: crate::control::Progress| {
                    seen = p.done;
                },
            ),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(seen >= 1);
    }
}
