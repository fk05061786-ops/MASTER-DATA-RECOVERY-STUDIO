//! FAT32 32-byte directory entry parser. Input is untrusted.

#[derive(Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name_83: String,
    pub is_deleted: bool,
    pub is_dir: bool,
    pub first_cluster: u32,
    pub size: u32,
    /// Long name from LFN entries, only if checksum and order validated.
    pub long_name: Option<String>,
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
        long_name: None,
    })
}

/// Parse a directory buffer; returns entries up to the end-of-directory marker.
pub fn parse_dir(buf: &[u8]) -> Vec<DirEntry> {
    let mut out = Vec::new();
    let mut pending: Vec<[u8; 32]> = Vec::new();
    let (entries, _remainder) = buf.as_chunks::<32>();
    for e in entries {
        if e[0] != 0x00 && e[11] == 0x0F {
            if pending.len() <= MAX_LFN_ENTRIES {
                pending.push(*e);
            }
            continue;
        }
        match parse_entry(e) {
            Parsed::EndOfDir => break,
            Parsed::Skip => pending.clear(),
            Parsed::Entry(mut d) => {
                d.long_name = lfn_name(&pending, e);
                pending.clear();
                out.push(d);
            }
        }
    }
    out
}

const MAX_LFN_ENTRIES: usize = 20;

fn lfn_checksum(name: &[u8]) -> u8 {
    name.iter().fold(0u8, |s, &c| {
        ((s & 1) << 7).wrapping_add(s >> 1).wrapping_add(c)
    })
}

fn clean_char(c: char) -> char {
    if c.is_control() || c == '/' || c == '\\' {
        '_'
    } else {
        c
    }
}

/// Build a long name from the LFN entries that precede `short`.
/// Returns None unless checksum (and order, for live entries) validate.
fn lfn_name(pending: &[[u8; 32]], short: &[u8; 32]) -> Option<String> {
    let n = pending.len();
    if n == 0 || n > MAX_LFN_ENTRIES {
        return None;
    }
    let sum = pending[0][13];
    if pending.iter().any(|p| p[13] != sum) {
        return None;
    }
    let ok = if short[0] == 0xE5 {
        // First byte of the 8.3 name is lost on deletion: accept any first byte.
        let mut nm = [0u8; 11];
        nm.copy_from_slice(&short[0..11]);
        (0..=255u8).any(|b| {
            nm[0] = b;
            lfn_checksum(&nm) == sum
        })
    } else {
        lfn_checksum(&short[0..11]) == sum
    };
    if !ok {
        return None;
    }
    for (i, p) in pending.iter().enumerate() {
        if p[0] == 0xE5 {
            continue; // deleted: order byte is lost
        }
        let flag = if i == 0 { 0x40 } else { 0 };
        if p[0] != ((n - i) as u8 | flag) {
            return None;
        }
    }
    let mut units: Vec<u16> = Vec::new();
    for p in pending.iter().rev() {
        for r in [1..11, 14..26, 28..32] {
            let (pairs, _) = p[r].as_chunks::<2>();
            for pr in pairs {
                units.push(u16::from_le_bytes(*pr));
            }
        }
    }
    if let Some(pos) = units.iter().position(|&u| u == 0) {
        units.truncate(pos);
    }
    let name: String = char::decode_utf16(units)
        .map(|r| clean_char(r.unwrap_or('\u{FFFD}')))
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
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

#[cfg(test)]
mod lfn_tests {
    use super::*;

    fn raw(name: &[u8; 11], attr: u8) -> [u8; 32] {
        let mut e = [0u8; 32];
        e[0..11].copy_from_slice(name);
        e[11] = attr;
        e
    }

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn lfn_entries(units: &[u16], short: &[u8; 11]) -> Vec<[u8; 32]> {
        let n = units.len().div_ceil(13);
        let sum = lfn_checksum(short);
        let mut out = Vec::new();
        for i in (0..n).rev() {
            let mut e = [0u8; 32];
            let mut seq = (i + 1) as u8;
            if i == n - 1 {
                seq |= 0x40;
            }
            e[0] = seq;
            e[11] = 0x0F;
            e[13] = sum;
            for k in 0..13 {
                let idx = i * 13 + k;
                let u = if idx < units.len() {
                    units[idx]
                } else if idx == units.len() {
                    0
                } else {
                    0xFFFF
                };
                let off = if k < 5 {
                    1 + k * 2
                } else if k < 11 {
                    14 + (k - 5) * 2
                } else {
                    28 + (k - 11) * 2
                };
                e[off..off + 2].copy_from_slice(&u.to_le_bytes());
            }
            out.push(e);
        }
        out
    }

    fn buf(entries: Vec<[u8; 32]>, short: [u8; 32]) -> Vec<u8> {
        let mut b = Vec::new();
        for e in entries.iter().chain(std::iter::once(&short)) {
            b.extend_from_slice(e);
        }
        b
    }

    #[test]
    fn live_long_name() {
        let short = *b"MYLONG~1TXT";
        let b = buf(
            lfn_entries(&utf16("My Long Report 2026.txt"), &short),
            raw(&short, 0x20),
        );
        let d = parse_dir(&b);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].long_name.as_deref(), Some("My Long Report 2026.txt"));
        assert_eq!(d[0].name_83, "MYLONG~1.TXT");
    }

    #[test]
    fn deleted_long_name_keeps_first_letter() {
        let short = *b"ANOTHE~1TXT";
        let mut ents = lfn_entries(&utf16("Another Document Name.txt"), &short);
        for e in &mut ents {
            e[0] = 0xE5;
        }
        let mut s = raw(&short, 0x20);
        s[0] = 0xE5;
        let d = parse_dir(&buf(ents, s));
        assert!(d[0].is_deleted);
        assert_eq!(d[0].long_name.as_deref(), Some("Another Document Name.txt"));
    }

    #[test]
    fn wrong_checksum_is_rejected() {
        let b = buf(
            lfn_entries(&utf16("Whatever Name Here.txt"), b"OTHER   TXT"),
            raw(b"MYLONG~1TXT", 0x20),
        );
        let d = parse_dir(&b);
        assert_eq!(d.len(), 1);
        assert!(d[0].long_name.is_none());
    }

    #[test]
    fn too_many_entries_rejected() {
        let short = *b"XXXXXX~1TXT";
        let long = "x".repeat(21 * 13);
        let d = parse_dir(&buf(lfn_entries(&utf16(&long), &short), raw(&short, 0x20)));
        assert_eq!(d.len(), 1);
        assert!(d[0].long_name.is_none());
    }

    #[test]
    fn invalid_utf16_is_replaced() {
        let short = *b"BAD     TXT";
        let units = [0x61u16, 0xD800, 0x62];
        let d = parse_dir(&buf(lfn_entries(&units, &short), raw(&short, 0x20)));
        assert_eq!(d[0].long_name.as_deref(), Some("a\u{FFFD}b"));
    }

    #[test]
    fn separators_are_sanitized() {
        let short = *b"SEP     TXT";
        let d = parse_dir(&buf(
            lfn_entries(&utf16("a/b\\c"), &short),
            raw(&short, 0x20),
        ));
        assert_eq!(d[0].long_name.as_deref(), Some("a_b_c"));
    }

    #[test]
    fn random_lfn_never_panics() {
        let mut x: u64 = 0x0BAD_C0DE_1234_5678;
        for _ in 0..3000 {
            let mut b = Vec::new();
            for i in 0..6 {
                let mut e = [0u8; 32];
                for byte in e.iter_mut() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    *byte = x as u8;
                }
                if i < 5 {
                    e[11] = 0x0F;
                }
                b.extend_from_slice(&e);
            }
            let _ = parse_dir(&b);
        }
    }
}
