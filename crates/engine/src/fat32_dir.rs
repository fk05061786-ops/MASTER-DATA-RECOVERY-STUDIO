//! FAT32 32-byte directory entry parser. Input is untrusted.

#[derive(Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name_83: String,
    pub is_deleted: bool,
    pub is_dir: bool,
    pub first_cluster: u32,
    pub size: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    EndOfDir,
    Skip,
    Entry(DirEntry),
}

/// Replace anything outside printable ASCII so names are safe to display/log.
fn sanitize(raw: &[u8]) -> String {
    raw.iter()
        .map(|&c| {
            if (0x20..0x7F).contains(&c) {
                c as char
            } else {
                '_'
            }
        })
        .collect()
}

pub fn parse_entry(e: &[u8; 32]) -> Parsed {
    if e[0] == 0x00 {
        return Parsed::EndOfDir;
    }
    let attr = e[11];
    if attr == 0x0F {
        return Parsed::Skip; // long file name fragment
    }
    if attr & 0x08 != 0 {
        return Parsed::Skip; // volume label
    }
    let is_deleted = e[0] == 0xE5;
    let mut name = [0u8; 11];
    name.copy_from_slice(&e[0..11]);
    if is_deleted {
        name[0] = b'?'; // first character is lost on deletion
    }
    let base = sanitize(&name[0..8]).trim_end().to_string();
    let ext = sanitize(&name[8..11]).trim_end().to_string();
    let name_83 = if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    };
    let hi = u16::from_le_bytes([e[20], e[21]]) as u32;
    let lo = u16::from_le_bytes([e[26], e[27]]) as u32;
    Parsed::Entry(DirEntry {
        name_83,
        is_deleted,
        is_dir: attr & 0x10 != 0,
        first_cluster: (hi << 16) | lo,
        size: u32::from_le_bytes([e[28], e[29], e[30], e[31]]),
    })
}

/// Parse a directory buffer; returns entries up to the end-of-directory marker.
pub fn parse_dir(buf: &[u8]) -> Vec<DirEntry> {
    let mut out = Vec::new();
    let (entries, _remainder) = buf.as_chunks::<32>();
    for e in entries {
        match parse_entry(e) {
            Parsed::EndOfDir => break,
            Parsed::Skip => {}
            Parsed::Entry(d) => out.push(d),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &[u8; 11], attr: u8, cluster: u32, size: u32) -> [u8; 32] {
        let mut e = [0u8; 32];
        e[0..11].copy_from_slice(name);
        e[11] = attr;
        e[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
        e[26..28].copy_from_slice(&((cluster & 0xFFFF) as u16).to_le_bytes());
        e[28..32].copy_from_slice(&size.to_le_bytes());
        e
    }

    #[test]
    fn parses_live_file() {
        let e = raw(b"HELLO   TXT", 0x20, 5, 1234);
        match parse_entry(&e) {
            Parsed::Entry(d) => {
                assert_eq!(d.name_83, "HELLO.TXT");
                assert!(!d.is_deleted);
                assert_eq!(d.first_cluster, 5);
                assert_eq!(d.size, 1234);
            }
            _ => panic!("expected entry"),
        }
    }

    #[test]
    fn detects_deleted_file() {
        let mut e = raw(b"HELLO   TXT", 0x20, 7, 10);
        e[0] = 0xE5;
        match parse_entry(&e) {
            Parsed::Entry(d) => {
                assert!(d.is_deleted);
                assert_eq!(d.name_83, "?ELLO.TXT");
            }
            _ => panic!("expected entry"),
        }
    }

    #[test]
    fn combines_high_and_low_cluster() {
        let e = raw(b"BIG     BIN", 0x20, 0x0001_0002, 1);
        match parse_entry(&e) {
            Parsed::Entry(d) => assert_eq!(d.first_cluster, 0x0001_0002),
            _ => panic!("expected entry"),
        }
    }

    #[test]
    fn skips_lfn_and_label_and_stops_at_end() {
        let lfn = raw(b"AAAAAAAAAAA", 0x0F, 0, 0);
        let label = raw(b"MYDISK     ", 0x08, 0, 0);
        let file = raw(b"A       TXT", 0x20, 3, 1);
        let end = [0u8; 32];
        let after = raw(b"B       TXT", 0x20, 4, 1);
        let mut buf = Vec::new();
        for e in [lfn, label, file, end, after] {
            buf.extend_from_slice(&e);
        }
        let v = parse_dir(&buf);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name_83, "A.TXT");
    }

    #[test]
    fn sanitizes_hostile_names() {
        let e = raw(b"\x01\x1b\n\x7f\xffAAAAAA", 0x20, 2, 1);
        match parse_entry(&e) {
            Parsed::Entry(d) => assert!(d
                .name_83
                .chars()
                .all(|c| c == '_' || c == '.' || c.is_ascii_graphic())),
            _ => panic!("expected entry"),
        }
    }

    #[test]
    fn ignores_trailing_partial_entry() {
        let mut buf = raw(b"A       TXT", 0x20, 3, 1).to_vec();
        buf.extend_from_slice(&[0xAA; 10]);
        assert_eq!(parse_dir(&buf).len(), 1);
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut x: u64 = 0x1234_5678_9ABC_DEF1;
        for _ in 0..5000 {
            let mut e = [0u8; 32];
            for b in e.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *b = x as u8;
            }
            let _ = parse_entry(&e);
        }
    }
}
