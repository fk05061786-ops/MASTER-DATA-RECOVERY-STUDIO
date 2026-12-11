//! exFAT 32-byte directory entry parser (file + stream + name sets).
//! Input is untrusted.

use crate::exfat::ExFatBootSector;
use crate::exfat_recover::{follow_chain, read_cluster};
use mdrs_ports::ReadOnlyDevice;

/// File directory entry type (in-use bit set).
const TYPE_FILE: u8 = 0xC0;
/// File directory entry type (deleted: in-use bit clear).
const TYPE_FILE_DELETED: u8 = 0x40;
/// Stream extension (in-use).
const TYPE_STREAM: u8 = 0x85;
/// Stream extension (deleted).
const TYPE_STREAM_DELETED: u8 = 0x05;
/// File name (in-use).
const TYPE_NAME: u8 = 0xC1;
/// File name (deleted).
const TYPE_NAME_DELETED: u8 = 0x41;
/// Up-case table primary entry (in-use).
const TYPE_UPCASE: u8 = 0x82;
/// Hard cap on up-case table bytes loaded from a (hostile) volume.
const MAX_UPCASE_BYTES: u64 = 4 << 20;

const ATTR_DIRECTORY: u16 = 0x10;

/// Cap on secondary entries per file set (spec allows 255; names cap lower).
const MAX_SECONDARY: usize = 64;
/// Max UTF-16 code units in a reconstructed name.
const MAX_NAME_UNITS: usize = 255;

#[derive(Debug, PartialEq, Eq)]
pub struct ExFatDirEntry {
    pub name: String,
    pub is_deleted: bool,
    pub is_dir: bool,
    pub first_cluster: u32,
    pub size: u64,
    pub valid_data_length: u64,
    pub attributes: u16,
    /// False when the set checksum did not match (unverified name/metadata).
    pub checksum_ok: bool,
    /// Name hash stored in the stream entry (bytes 2..4).
    pub name_hash: u16,
    /// `Some(true/false)` when an up-case table was loaded and the name hash
    /// verified/mismatched; `None` when no usable table was present.
    pub hash_ok: Option<bool>,
}

/// Location of the up-case table from its root-directory primary entry.
#[derive(Debug, PartialEq, Eq)]
pub struct UpcaseRef {
    pub checksum: u32,
    pub first_cluster: u32,
    pub data_length: u64,
}

/// exFAT directory-entry-set checksum: rotate-right-1 then add, 16-bit.
/// Bytes 2..4 of the leading file entry (the checksum field itself) count as 0.
fn set_checksum(raw: &[u8]) -> u16 {
    let mut sum: u16 = 0;
    for (i, &b) in raw.iter().enumerate() {
        let byte = if i < 32 && (i == 2 || i == 3) { 0 } else { b };
        sum = sum.rotate_right(1).wrapping_add(u16::from(byte));
    }
    sum
}

fn clean_char(c: char) -> char {
    if c.is_control() || c == '/' || c == '\\' || c == '\0' {
        '_'
    } else {
        c
    }
}

fn name_from_entries(entries: &[[u8; 32]]) -> String {
    let mut units: Vec<u16> = Vec::new();
    for e in entries {
        for pair in e[2..32].as_chunks::<2>().0 {
            let u = u16::from_le_bytes(*pair);
            if u == 0 {
                break;
            }
            units.push(u);
            if units.len() >= MAX_NAME_UNITS {
                break;
            }
        }
        if units.len() >= MAX_NAME_UNITS {
            break;
        }
    }
    if let Some(pos) = units.iter().position(|&u| u == 0) {
        units.truncate(pos);
    }
    char::decode_utf16(units)
        .map(|r| clean_char(r.unwrap_or('\u{FFFD}')))
        .collect()
}

/// Parse a directory buffer into file entries (live and deleted).
/// Stops at end-of-directory (type 0x00) or an incomplete set at the buffer end.
pub fn parse_dir(buf: &[u8]) -> Vec<ExFatDirEntry> {
    let mut out = Vec::new();
    let (chunks, _rem) = buf.as_chunks::<32>();
    let mut i = 0;
    while i < chunks.len() {
        let e = chunks[i];
        let typ = e[0];
        if typ == 0x00 {
            break;
        }
        if typ != TYPE_FILE && typ != TYPE_FILE_DELETED {
            // bitmap / upcase / volume label / orphan stream — not a file set
            i += 1;
            continue;
        }
        let secondary = usize::from(e[1]).min(MAX_SECONDARY);
        if i + 1 + secondary > chunks.len() {
            break; // incomplete set at end of buffer
        }
        let set_end = i + 1 + secondary;
        let mut raw: Vec<u8> = Vec::with_capacity(set_end * 32 - i * 32);
        for c in &chunks[i..set_end] {
            raw.extend_from_slice(c);
        }
        let stored = u16::from_le_bytes([e[2], e[3]]);
        let checksum_ok = set_checksum(&raw) == stored;

        let is_deleted = typ == TYPE_FILE_DELETED;
        let attributes = u16::from_le_bytes([e[4], e[5]]);
        let is_dir = attributes & ATTR_DIRECTORY != 0;

        let mut first_cluster = 0u32;
        let mut size = 0u64;
        let mut valid_data_length = 0u64;
        let mut name_hash = 0u16;
        let mut name_ents: Vec<[u8; 32]> = Vec::new();

        for c in &chunks[i + 1..set_end] {
            match c[0] {
                TYPE_STREAM | TYPE_STREAM_DELETED => {
                    name_hash = u16::from_le_bytes([c[2], c[3]]);
                    valid_data_length = u64::from_le_bytes(c[8..16].try_into().unwrap());
                    first_cluster = u32::from_le_bytes(c[16..20].try_into().unwrap());
                    size = u32::from_le_bytes(c[20..24].try_into().unwrap()) as u64;
                }
                TYPE_NAME | TYPE_NAME_DELETED if name_ents.len() < MAX_SECONDARY => {
                    name_ents.push(*c);
                }
                _ => {}
            }
        }

        // File data length must not be below valid data length.
        if valid_data_length > size {
            i = set_end;
            continue;
        }

        let name = name_from_entries(&name_ents);
        if name.is_empty() {
            i = set_end;
            continue;
        }

        out.push(ExFatDirEntry {
            name,
            is_deleted,
            is_dir,
            first_cluster,
            size,
            valid_data_length,
            attributes,
            checksum_ok,
            name_hash,
            hash_ok: None,
        });
        i = set_end;
    }
    out
}

/// Find the in-use up-case table primary entry in a root directory buffer.
pub fn find_upcase_entry(buf: &[u8]) -> Option<UpcaseRef> {
    let (chunks, _rem) = buf.as_chunks::<32>();
    for e in chunks {
        if e[0] == TYPE_UPCASE {
            return Some(UpcaseRef {
                checksum: u32::from_le_bytes(e[2..6].try_into().ok()?),
                first_cluster: u32::from_le_bytes(e[20..24].try_into().ok()?),
                data_length: u64::from_le_bytes(e[24..32].try_into().ok()?),
            });
        }
        if e[0] == 0x00 {
            break;
        }
    }
    None
}

/// Up-case table checksum: rotate-right-1 then add, 32-bit accumulator.
pub fn upcase_table_checksum(bytes: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    for &b in bytes {
        sum = sum.rotate_right(1).wrapping_add(u32::from(b));
    }
    sum
}

/// Load and checksum-verify the up-case table named by the root directory.
/// Any failure (missing entry, out-of-bounds cluster, oversize, odd length,
/// checksum mismatch, broken chain) yields None — never a partial table.
pub fn load_upcase_table(
    dev: &dyn ReadOnlyDevice,
    bs: &ExFatBootSector,
    root_buf: &[u8],
) -> Option<Vec<u16>> {
    let r = find_upcase_entry(root_buf)?;
    if r.first_cluster < 2 || r.first_cluster > bs.cluster_count.saturating_add(1) {
        return None;
    }
    if r.data_length == 0 || r.data_length % 2 != 0 || r.data_length > MAX_UPCASE_BYTES {
        return None;
    }
    let chain = follow_chain(dev, bs, r.first_cluster).ok()?;
    let want = usize::try_from(r.data_length).ok()?;
    let mut bytes: Vec<u8> = Vec::new();
    for c in chain {
        if bytes.len() >= want {
            break;
        }
        bytes.extend_from_slice(&read_cluster(dev, bs, c).ok()?);
    }
    bytes.truncate(want);
    if bytes.len() != want || upcase_table_checksum(&bytes) != r.checksum {
        return None;
    }
    let (chunks, _rem) = bytes.as_chunks::<2>();
    Some(
        chunks
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect::<Vec<u16>>(),
    )
}

/// Map one UTF-16 code unit through a (possibly range-compressed) up-case
/// table. `0xFFFF` escapes to a run: next unit is the extra count, the one
/// after is the base mapping for the escapee's codepoint, incrementing.
/// Codepoints past the table map to themselves.
pub fn upcase_lookup(table: &[u16], ch: u16) -> u16 {
    let target = u32::from(ch);
    let mut cp: u32 = 0;
    let mut i = 0usize;
    while i < table.len() {
        let v = table[i];
        if v == 0xFFFF {
            if i + 2 >= table.len() {
                return ch;
            }
            let skip = u32::from(table[i + 1]);
            let base = u32::from(table[i + 2]);
            if target >= cp && target <= cp.saturating_add(skip) {
                return (base + (target - cp)) as u16;
            }
            cp = cp.saturating_add(skip).saturating_add(1);
            i += 3;
        } else {
            if cp == target {
                return v;
            }
            cp += 1;
            i += 1;
        }
    }
    ch
}

/// exFAT name hash: rotate-left-5 then add the up-cased code unit, per char.
pub fn compute_name_hash(table: &[u16], name: &str) -> u16 {
    let mut hash: u16 = 0;
    for unit in name.encode_utf16() {
        hash = hash.rotate_left(5).wrapping_add(upcase_lookup(table, unit));
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a complete file set: file + stream + N name entries.
    fn file_set(name: &str, deleted: bool, dir: bool, cluster: u32, size: u32) -> Vec<[u8; 32]> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let n_name = units.len().div_ceil(15).max(1);
        let secondary = 1 + n_name; // stream + names
        assert!(secondary <= 255);

        let mut file = [0u8; 32];
        file[0] = if deleted {
            TYPE_FILE_DELETED
        } else {
            TYPE_FILE
        };
        file[1] = secondary as u8;
        file[4] = if dir { 0x10 } else { 0x20 }; // attributes LE low byte

        let mut stream = [0u8; 32];
        stream[0] = if deleted {
            TYPE_STREAM_DELETED
        } else {
            TYPE_STREAM
        };
        stream[8..16].copy_from_slice(&(size as u64).to_le_bytes()); // VDL
        stream[16..20].copy_from_slice(&cluster.to_le_bytes());
        stream[20..24].copy_from_slice(&size.to_le_bytes());

        let mut names = Vec::new();
        for chunk in units.chunks(15) {
            let mut n = [0u8; 32];
            n[0] = if deleted {
                TYPE_NAME_DELETED
            } else {
                TYPE_NAME
            };
            for (k, &u) in chunk.iter().enumerate() {
                n[2 + k * 2..4 + k * 2].copy_from_slice(&u.to_le_bytes());
            }
            names.push(n);
        }

        let mut set = vec![file];
        set.push(stream);
        set.extend(names);
        // Fill set checksum over raw bytes (file checksum field zeroed by algorithm).
        let mut raw = Vec::new();
        for e in &set {
            raw.extend_from_slice(e);
        }
        let sum = set_checksum(&raw);
        set[0][2..4].copy_from_slice(&sum.to_le_bytes());
        set
    }

    fn to_buf(set: &[[u8; 32]]) -> Vec<u8> {
        let mut b = Vec::new();
        for e in set {
            b.extend_from_slice(e);
        }
        b
    }

    #[test]
    fn parses_live_file_with_long_name() {
        let set = file_set("Hello World Report.txt", false, false, 5, 1234);
        let d = parse_dir(&to_buf(&set));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "Hello World Report.txt");
        assert!(!d[0].is_deleted);
        assert!(!d[0].is_dir);
        assert_eq!(d[0].first_cluster, 5);
        assert_eq!(d[0].size, 1234);
        assert!(d[0].checksum_ok);
    }

    #[test]
    fn parses_deleted_file() {
        let set = file_set("gone.bin", true, false, 7, 10);
        let d = parse_dir(&to_buf(&set));
        assert_eq!(d.len(), 1);
        assert!(d[0].is_deleted);
        assert_eq!(d[0].name, "gone.bin");
        assert!(d[0].checksum_ok);
    }

    #[test]
    fn parses_directory_flag() {
        let set = file_set("subdir", false, true, 9, 0);
        let d = parse_dir(&to_buf(&set));
        assert!(d[0].is_dir);
    }

    #[test]
    fn stops_at_end_of_directory() {
        let set = file_set("a.txt", false, false, 3, 1);
        let mut buf = to_buf(&set);
        buf.extend_from_slice(&[0u8; 32]); // end marker
        let after = file_set("b.txt", false, false, 4, 1);
        buf.extend_from_slice(&to_buf(&after));
        let d = parse_dir(&buf);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "a.txt");
    }

    #[test]
    fn name_hash_captured_from_stream_entry() {
        let mut set = file_set("x.txt", false, false, 3, 1);
        set[1][2..4].copy_from_slice(&0xBEEFu16.to_le_bytes());
        let mut raw = Vec::new();
        for e in &set {
            raw.extend_from_slice(e);
        }
        let sum = set_checksum(&raw);
        set[0][2..4].copy_from_slice(&sum.to_le_bytes());
        let d = parse_dir(&to_buf(&set));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name_hash, 0xBEEF);
        assert_eq!(d[0].hash_ok, None);
    }

    fn identity_table() -> Vec<u16> {
        (0..256u16)
            .map(|c| {
                if (b'a' as u16..=b'z' as u16).contains(&c) {
                    c - 32
                } else {
                    c
                }
            })
            .collect()
    }

    #[test]
    fn upcase_lookup_plain_and_range() {
        let t = identity_table();
        assert_eq!(upcase_lookup(&t, u16::from(b'a')), u16::from(b'A'));
        assert_eq!(upcase_lookup(&t, u16::from(b'A')), u16::from(b'A'));
        assert_eq!(upcase_lookup(&t, 0xE9), 0xE9);
        // Range escape at codepoint 97 ('a'): skip=2, base 'A' covers a,b,c.
        let mut r: Vec<u16> = (0..97u16).collect();
        r.extend_from_slice(&[0xFFFF, 2, u16::from(b'A')]);
        assert_eq!(upcase_lookup(&r, u16::from(b'a')), u16::from(b'A'));
        assert_eq!(upcase_lookup(&r, u16::from(b'b')), u16::from(b'B'));
        assert_eq!(upcase_lookup(&r, u16::from(b'c')), u16::from(b'C'));
        assert_eq!(upcase_lookup(&r, u16::from(b'd')), u16::from(b'd'));
        // Truncated escape: identity, no panic.
        assert_eq!(
            upcase_lookup(&[0xFFFF, 5], u16::from(b'x')),
            u16::from(b'x')
        );
    }

    #[test]
    fn compute_name_hash_known_values() {
        let t = identity_table();
        assert_eq!(compute_name_hash(&t, ""), 0);
        assert_eq!(compute_name_hash(&t, "a"), u16::from(b'A'));
        // rotate-left-5(65) = 2080; + 'B' (66) = 2146. Case-insensitive via table.
        assert_eq!(compute_name_hash(&t, "Ab"), 2146);
        assert_eq!(compute_name_hash(&t, "ab"), 2146);
        assert_eq!(compute_name_hash(&t, "AB"), 2146);
    }

    #[test]
    fn bad_checksum_marks_unverified() {
        let mut set = file_set("x.txt", false, false, 3, 1);
        set[0][2] ^= 0xFF;
        let d = parse_dir(&to_buf(&set));
        assert_eq!(d.len(), 1);
        assert!(!d[0].checksum_ok);
        assert_eq!(d[0].name, "x.txt");
    }

    #[test]
    fn incomplete_set_at_end_is_dropped() {
        let set = file_set("full.txt", false, false, 3, 1);
        let mut buf = to_buf(&set);
        // Truncate last name entry so secondary count exceeds buffer.
        buf.truncate(buf.len() - 32);
        // Rebuild: only file+stream present but secondary still claims names.
        // Simpler: file entry with secondary=5 but only 1 following chunk.
        let mut file = [0u8; 32];
        file[0] = TYPE_FILE;
        file[1] = 5;
        let mut buf2 = file.to_vec();
        buf2.extend_from_slice(&[0u8; 32]); // one secondary only
        let d = parse_dir(&buf2);
        assert!(d.is_empty());
        let _ = buf;
    }

    #[test]
    fn vdl_greater_than_size_rejects_entry() {
        let mut set = file_set("bad.txt", false, false, 3, 10);
        // stream VDL at offset 8 of stream entry (index 1 in set)
        set[1][8..16].copy_from_slice(&99u64.to_le_bytes());
        // recompute checksum
        let mut raw = Vec::new();
        for e in &set {
            raw.extend_from_slice(e);
        }
        let sum = set_checksum(&raw);
        set[0][2..4].copy_from_slice(&sum.to_le_bytes());
        let d = parse_dir(&to_buf(&set));
        assert!(d.is_empty());
    }

    #[test]
    fn sanitizes_hostile_names() {
        // units include control chars and path separators
        let hostile = "a/b\\c\u{1}\u{1b}\u{7f}d";
        let set = file_set(hostile, false, false, 2, 1);
        let d = parse_dir(&to_buf(&set));
        assert_eq!(d.len(), 1);
        let n = &d[0].name;
        assert!(!n.contains('/'));
        assert!(!n.contains('\\'));
        assert!(n.chars().all(|c| !c.is_control()));
        assert!(n.starts_with("a_b_c"));
    }

    #[test]
    fn skips_non_file_entries() {
        let mut buf = Vec::new();
        let mut label = [0u8; 32];
        label[0] = 0x83; // volume label in-use type (not a file)
        buf.extend_from_slice(&label);
        let set = file_set("keep.txt", false, false, 3, 1);
        buf.extend_from_slice(&to_buf(&set));
        let d = parse_dir(&buf);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "keep.txt");
    }

    #[test]
    fn empty_name_is_skipped() {
        let set = file_set("x", false, false, 3, 1);
        // Zero out name units in name entry
        let mut set = set;
        let last = set.len() - 1;
        set[last][2..32].fill(0);
        let mut raw = Vec::new();
        for e in &set {
            raw.extend_from_slice(e);
        }
        let sum = set_checksum(&raw);
        set[0][2..4].copy_from_slice(&sum.to_le_bytes());
        assert!(parse_dir(&to_buf(&set)).is_empty());
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut x: u64 = 0x1234_5678_9ABC_DEF1;
        for _ in 0..5000 {
            let mut buf = Vec::with_capacity(32 * 8);
            for _ in 0..8 {
                let mut e = [0u8; 32];
                for b in e.iter_mut() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    *b = x as u8;
                }
                buf.extend_from_slice(&e);
            }
            let _ = parse_dir(&buf);
        }
    }

    #[test]
    fn random_partial_buffers_never_panic() {
        let mut x: u64 = 0x0BAD_C0DE_5678_9ABC;
        for _ in 0..3000 {
            let len = (x % 200) as usize;
            let mut buf = vec![0u8; len];
            for b in buf.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *b = x as u8;
            }
            // Bias toward looking like file entries so more paths run.
            if buf.len() >= 32 {
                buf[0] = TYPE_FILE;
                buf[1] = (x % 8) as u8;
            }
            let _ = parse_dir(&buf);
        }
    }
}
