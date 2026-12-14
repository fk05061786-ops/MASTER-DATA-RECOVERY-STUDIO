//! NTFS MFT record parsing: fixups, attributes, and data runs.
//!
//! Untrusted input: every length and offset read from a record is bounds-checked
//! before use; arithmetic is checked. Malformed records return an error and are
//! skipped by the scanner rather than panicking.

use super::ntfs::{le16, le32, le64, NtfsError};

const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_INDEX_ROOT: u32 = 0x90;
const ATTR_INDEX_ALLOCATION: u32 = 0xA0;
/// Hard cap on index entries retained per record.
const MAX_INDEX_ENTRIES: usize = 4096;
/// Hard cap on attributes per record to bound corrupt-record work.
const MAX_ATTRIBUTES: usize = 64;
/// Hard cap on data runs to bound corrupt-record work.
const MAX_DATA_RUNS: usize = 4096;
/// Hard cap on attribute-list entries to bound corrupt-record work.
const MAX_ATTR_LIST_ENTRIES: usize = 256;
/// Attribute-header flag bits (offset +0x0C) whose auxiliary data cannot be
/// read as plain bytes: any compression format (low byte) or encryption.
/// Sparse (0x8000) is fine — its holes are ordinary `lcn: None` runs.
const ATTR_FLAG_UNSUPPORTED_MASK: u16 = 0x00FF | 0x4000;
/// Encrypted $DATA is always refused.
const ATTR_FLAG_ENCRYPTED: u16 = 0x4000;
/// LZNT1 compression format in the low flag byte (non-resident data only).
const ATTR_FLAG_COMPRESSION_LZNT1: u16 = 0x0001;

/// A parsed `$FILE_NAME` attribute.
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsFileName {
    pub parent_index: u64,
    pub parent_seq: u16,
    pub name: String,
    pub namespace: u8,
    pub size: u64,
}

/// A parsed `$DATA` attribute. `name` is empty for the unnamed stream.
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsData {
    pub name: String,
    pub real_size: u64,
    pub runs: Vec<NtfsRun>,
    /// Inline bytes for resident $DATA; `None` for non-resident.
    pub resident: Option<Vec<u8>>,
    /// LZNT1-compressed (non-resident only); encrypted data never parses.
    pub compressed: bool,
    /// Compression-unit exponent from the attribute header (0 = default).
    pub compression_unit_size: u16,
}

/// One data-run entry: cluster count and optional starting LCN (None = sparse).
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsRun {
    pub lcn: Option<u64>,
    pub len_clusters: u64,
}

/// One `$ATTRIBUTE_LIST` entry: where an attribute actually lives.
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsAttrListEntry {
    pub attr_type: u32,
    pub lowest_vcn: i64,
    pub record_index: u64,
    pub seq: u16,
    pub attr_id: u16,
    pub name: String,
}

/// A parsed MFT record.
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsRecord {
    pub in_use: bool,
    pub is_dir: bool,
    pub seq: u16,
    pub base_index: u64,
    pub file_names: Vec<NtfsFileName>,
    /// Unnamed $DATA (first one wins), as before named streams existed.
    pub data: Option<NtfsData>,
    /// Named $DATA streams in parse order (first per name wins).
    pub named_data: Vec<NtfsData>,
    /// Resident-parsed `$ATTRIBUTE_LIST` entries; empty when absent (a
    /// non-resident list is materialized by the scanner in `attr_list_data`).
    pub attr_list: Vec<NtfsAttrListEntry>,
    /// Non-resident `$ATTRIBUTE_LIST` runs/size, materialized at scan time.
    pub attr_list_data: Option<NtfsData>,
    /// `$I30` directory index entries (root-resident parsed here; allocation
    /// blocks are appended by the scanner).
    pub index_entries: Vec<NtfsIndexEntry>,
    /// Index block size from `$INDEX_ROOT` (0 = unknown).
    pub index_block_size: u32,
    /// Non-resident `$INDEX_ALLOCATION` runs/size, materialized at scan time.
    pub index_alloc_data: Option<NtfsData>,
}

/// One `$I30` index entry backed by a `$FILE_NAME` body.
#[derive(Debug, PartialEq, Eq)]
pub struct NtfsIndexEntry {
    pub parent_index: u64,
    pub parent_seq: u16,
    pub name: String,
    pub namespace: u8,
    pub size: u64,
    pub record_index: u64,
    pub seq: u16,
    pub flags: u16,
    pub subnode_vcn: Option<i64>,
}

/// Read little-endian unsigned integer from `buf` at `pos`, up to 8 bytes.
fn read_uint(buf: &[u8], pos: usize, size: usize) -> u64 {
    let mut v = 0u64;
    for i in 0..size.min(8) {
        v |= u64::from(buf[pos + i]) << (8 * i);
    }
    v
}

/// Parse one MFT record of `sector_size`-byte sectors (the fixup granularity).
///
/// `sector_size` is the device sector size (typically 512); NTFS stamps a
/// USA (update sequence array) over the last two bytes of every sector.
pub fn parse_record(buf: &[u8], sector_size: u16) -> Result<NtfsRecord, NtfsError> {
    let ss = usize::from(sector_size);
    if ss < 2 {
        return Err(NtfsError::Invalid("sector size too small"));
    }
    if buf.len() < 0x30 {
        return Err(NtfsError::Invalid("record too small"));
    }
    if &buf[0..4] != b"FILE" {
        return Err(NtfsError::Invalid("record magic"));
    }

    let usa_off = usize::from(le16(buf, 0x04));
    let usa_count = usize::from(le16(buf, 0x06));
    if usa_count < buf.len() / ss + 1 {
        return Err(NtfsError::Invalid("update sequence count"));
    }
    if usa_off < 0x2A {
        return Err(NtfsError::Invalid("update sequence offset"));
    }
    let usa_end = usa_off + usa_count * 2;
    if usa_end > buf.len() {
        return Err(NtfsError::Invalid("update sequence overflow"));
    }

    // Apply fixups: the USN lives in the original buffer; targets come from the
    // pristine buffer too (targets are non-overlapping so one pass is safe).
    let usn = le16(buf, usa_off);
    let mut b = buf.to_vec();
    for i in 1..usa_count {
        let Some(target) = i.checked_mul(ss) else {
            return Err(NtfsError::Invalid("fixup target overflow"));
        };
        if target > b.len() {
            return Err(NtfsError::Invalid("fixup target past record"));
        }
        if le16(&b, target - 2) != usn {
            return Err(NtfsError::Invalid("fixup usn mismatch"));
        }
        let fix = le16(buf, usa_off + i * 2);
        b[target - 2..target].copy_from_slice(&fix.to_le_bytes());
    }

    let attr_off = usize::from(le16(&b, 0x14));
    if !attr_off.is_multiple_of(8) || attr_off < usa_end || attr_off >= b.len() {
        return Err(NtfsError::Invalid("attribute offset"));
    }
    let end = (le32(&b, 0x18) as usize).min(b.len());
    let in_use = le16(&b, 0x16) & 0x01 != 0;
    let is_dir = le16(&b, 0x16) & 0x02 != 0;
    let seq = le16(&b, 0x10);
    let base_index = le64(&b, 0x20) & 0x0000_FFFF_FFFF_FFFF;

    let mut pos = attr_off;
    let mut file_names = Vec::new();
    let mut data: Option<NtfsData> = None;
    let mut named_data: Vec<NtfsData> = Vec::new();
    let mut attr_list: Vec<NtfsAttrListEntry> = Vec::new();
    let mut attr_list_data: Option<NtfsData> = None;
    let mut index_entries: Vec<NtfsIndexEntry> = Vec::new();
    let mut index_block_size: u32 = 0;
    let mut index_alloc_data: Option<NtfsData> = None;
    let mut n = 0usize;
    while pos + 4 <= end {
        if n >= MAX_ATTRIBUTES {
            break;
        }
        n += 1;
        let typ = le32(&b, pos);
        if typ == 0xFFFF_FFFF {
            break;
        }
        if pos + 16 > end {
            return Err(NtfsError::Invalid("attribute header truncated"));
        }
        let attr_len = le32(&b, pos + 4) as usize;
        if attr_len < 16 || !attr_len.is_multiple_of(8) {
            return Err(NtfsError::Invalid("attribute length"));
        }
        if pos.checked_add(attr_len).is_none_or(|p| p > end) {
            return Err(NtfsError::Invalid("attribute past record"));
        }
        let non_res = b[pos + 8];
        let name_len = b[pos + 9];
        let attr_flags = le16(&b, pos + 0x0C);
        let data_format = attr_flags & 0x00FF;
        let data_supported = attr_flags & ATTR_FLAG_ENCRYPTED == 0
            && (data_format == 0 || (data_format == ATTR_FLAG_COMPRESSION_LZNT1 && non_res == 1));

        if typ == ATTR_ATTRIBUTE_LIST
            && attr_flags & ATTR_FLAG_UNSUPPORTED_MASK == 0
            && attr_list.is_empty()
            && attr_list_data.is_none()
        {
            if non_res == 0 {
                if attr_len < 0x18 {
                    return Err(NtfsError::Invalid("attribute list too short"));
                }
                let content_off = usize::from(le16(&b, pos + 0x14));
                let content_len = le32(&b, pos + 0x10) as usize;
                if content_off < 0x18
                    || content_off
                        .checked_add(content_len)
                        .is_none_or(|c| c > attr_len)
                {
                    return Err(NtfsError::Invalid("attribute list bounds"));
                }
                let content = &b[pos + content_off..pos + content_off + content_len];
                attr_list = parse_attr_list_entries(content)?;
            } else if non_res == 1 {
                if attr_len < 0x40 {
                    return Err(NtfsError::Invalid("attribute list too short"));
                }
                let runs_off = usize::from(le16(&b, pos + 0x20));
                if runs_off < 0x40 || runs_off > attr_len {
                    return Err(NtfsError::Invalid("attribute list run offset"));
                }
                let real_size = le64(&b, pos + 0x30);
                let runs = parse_runs(&b[pos + runs_off..pos + attr_len])?;
                attr_list_data = Some(NtfsData {
                    name: String::new(),
                    real_size,
                    runs,
                    resident: None,
                    compressed: false,
                    compression_unit_size: 0,
                });
            }
            // Other non-residency markers: skip.
        } else if typ == ATTR_INDEX_ROOT || typ == ATTR_INDEX_ALLOCATION {
            // Index data is auxiliary: corrupt index bytes skip this
            // attribute only, never the record.
            let attr_name = if name_len == 0 {
                None
            } else {
                parse_stream_name(&b, pos, attr_len, name_len)
            };
            if attr_name.as_deref() == Some("$I30") && attr_flags & ATTR_FLAG_UNSUPPORTED_MASK == 0
            {
                if typ == ATTR_INDEX_ROOT && non_res == 0 && attr_len >= 0x18 {
                    let content_off = usize::from(le16(&b, pos + 0x14));
                    let content_len = le32(&b, pos + 0x10) as usize;
                    if content_off >= 0x18
                        && content_off
                            .checked_add(content_len)
                            .is_some_and(|c| c <= attr_len)
                    {
                        let content = &b[pos + content_off..pos + content_off + content_len];
                        let (entries, bs) = parse_index_root(content);
                        if index_entries.is_empty() {
                            index_entries = entries;
                        }
                        if index_block_size == 0 {
                            index_block_size = bs;
                        }
                    }
                } else if typ == ATTR_INDEX_ALLOCATION
                    && non_res == 1
                    && attr_len >= 0x40
                    && index_alloc_data.is_none()
                {
                    let runs_off = usize::from(le16(&b, pos + 0x20));
                    if (0x40..=attr_len).contains(&runs_off) {
                        if let Ok(runs) = parse_runs(&b[pos + runs_off..pos + attr_len]) {
                            index_alloc_data = Some(NtfsData {
                                name: String::new(),
                                real_size: le64(&b, pos + 0x30),
                                runs,
                                resident: None,
                                compressed: false,
                                compression_unit_size: 0,
                            });
                        }
                    }
                }
            }
        } else if typ == ATTR_FILE_NAME && non_res == 0 {
            // Resident $FILE_NAME: header 0x18 bytes with content at +0x14/+0x10.
            if attr_len < 0x18 {
                return Err(NtfsError::Invalid("file name attribute too short"));
            }
            let content_off = usize::from(le16(&b, pos + 0x14));
            let content_len = le32(&b, pos + 0x10) as usize;
            if content_off < 0x18
                || content_off
                    .checked_add(content_len)
                    .is_none_or(|c| c > attr_len)
            {
                return Err(NtfsError::Invalid("file name content bounds"));
            }
            let content = &b[pos + content_off..pos + content_off + content_len];
            file_names.push(parse_file_name(content)?);
        } else if typ == ATTR_DATA && data_supported {
            // A corrupt stream name skips only this attribute; the rest of
            // the record (incl. the unnamed stream) remains usable.
            let stream_name = if name_len == 0 {
                Some(String::new())
            } else {
                parse_stream_name(&b, pos, attr_len, name_len)
            };
            let parsed: Option<NtfsData> = if stream_name.is_none() {
                None
            } else if non_res == 0 {
                if attr_len < 0x18 {
                    return Err(NtfsError::Invalid("resident data too short"));
                }
                let content_off = usize::from(le16(&b, pos + 0x14));
                let content_len = le32(&b, pos + 0x10) as usize;
                if content_off < 0x18
                    || content_off
                        .checked_add(content_len)
                        .is_none_or(|c| c > attr_len)
                {
                    return Err(NtfsError::Invalid("resident data content bounds"));
                }
                Some(NtfsData {
                    name: stream_name.clone().unwrap_or_default(),
                    real_size: content_len as u64,
                    runs: vec![],
                    resident: Some(b[pos + content_off..pos + content_off + content_len].to_vec()),
                    compressed: false,
                    compression_unit_size: 0,
                })
            } else if non_res == 1 {
                if attr_len < 0x40 {
                    return Err(NtfsError::Invalid("nonresident data too short"));
                }
                let runs_off = usize::from(le16(&b, pos + 0x20));
                if runs_off < 0x40 || runs_off > attr_len {
                    return Err(NtfsError::Invalid("data run offset"));
                }
                let real_size = le64(&b, pos + 0x30);
                let runs = parse_runs(&b[pos + runs_off..pos + attr_len])?;
                let compressed = data_format == ATTR_FLAG_COMPRESSION_LZNT1;
                Some(NtfsData {
                    name: stream_name.clone().unwrap_or_default(),
                    real_size,
                    runs,
                    resident: None,
                    compressed,
                    compression_unit_size: if compressed { le16(&b, pos + 0x22) } else { 0 },
                })
            } else {
                // Other non-residency markers: skip.
                None
            };
            if let Some(d) = parsed {
                if d.name.is_empty() {
                    if data.is_none() {
                        data = Some(d);
                    }
                } else if !named_data.iter().any(|x| x.name == d.name) {
                    named_data.push(d);
                }
            }
        }
        pos += attr_len;
    }

    Ok(NtfsRecord {
        in_use,
        is_dir,
        seq,
        base_index,
        file_names,
        data,
        named_data,
        attr_list,
        attr_list_data,
        index_entries,
        index_block_size,
        index_alloc_data,
    })
}

/// Walk index entries whose INDEX_HEADER starts at `hdr` in `buf`.
fn parse_index_entries(buf: &[u8], hdr: usize) -> Vec<NtfsIndexEntry> {
    let mut out = Vec::new();
    if hdr + 16 > buf.len() {
        return out;
    }
    let off = le32(buf, hdr) as usize;
    let len = le32(buf, hdr + 4) as usize;
    if len < 16 {
        return out;
    }
    let Some(start) = hdr.checked_add(off) else {
        return out;
    };
    let end = hdr.checked_add(len).map(|e| e.min(buf.len()));
    let Some(end) = end else { return out };
    if start >= end {
        return out;
    }
    let mut pos = start;
    while pos + 16 <= end && out.len() < MAX_INDEX_ENTRIES {
        let entry_len = usize::from(le16(buf, pos + 8));
        if entry_len < 16 || pos.checked_add(entry_len).is_none_or(|e| e > end) {
            break;
        }
        let flags = le16(buf, pos + 12);
        let stream_len = usize::from(le16(buf, pos + 10));
        if stream_len >= 0x42 && 16 + stream_len <= entry_len {
            let fo = pos + 16;
            let name_len = usize::from(buf[fo + 0x40]);
            if 0x42 + name_len * 2 <= stream_len {
                let units: Vec<u16> = (0..name_len)
                    .map(|i| u16::from_le_bytes([buf[fo + 0x42 + i * 2], buf[fo + 0x43 + i * 2]]))
                    .take_while(|&u| u != 0)
                    .collect();
                let name: String = char::decode_utf16(units.iter().copied())
                    .map(|r| clean_char(r.unwrap_or('\u{FFFD}')))
                    .collect();
                if !name.is_empty() {
                    let record_ref = le64(buf, pos);
                    let subnode_vcn = if flags & 0x0001 != 0 && entry_len >= 24 {
                        Some(le64(buf, pos + entry_len - 8) as i64)
                    } else {
                        None
                    };
                    out.push(NtfsIndexEntry {
                        parent_index: le64(buf, fo) & 0x0000_FFFF_FFFF_FFFF,
                        parent_seq: (le64(buf, fo) >> 48) as u16,
                        name,
                        namespace: buf[fo + 0x41],
                        size: le64(buf, fo + 0x30),
                        record_index: record_ref & 0x0000_FFFF_FFFF_FFFF,
                        seq: (record_ref >> 48) as u16,
                        flags,
                        subnode_vcn,
                    });
                }
            }
        }
        pos += entry_len;
        if flags & 0x0002 != 0 {
            break;
        }
    }
    out
}

/// Parse `$INDEX_ROOT` content: (entries, index block size).
fn parse_index_root(content: &[u8]) -> (Vec<NtfsIndexEntry>, u32) {
    if content.len() < 0x20 {
        return (Vec::new(), 0);
    }
    let block_size = le32(content, 8);
    if le32(content, 0) != ATTR_FILE_NAME {
        return (Vec::new(), block_size);
    }
    (parse_index_entries(content, 0x10), block_size)
}

/// Parse one INDX block (fixups applied); corrupt blocks yield no entries.
pub fn parse_index_block(buf: &[u8], sector_size: u16) -> Vec<NtfsIndexEntry> {
    let ss = usize::from(sector_size);
    if ss < 2 || buf.len() < 0x18 + 16 || &buf[0..4] != b"INDX" {
        return Vec::new();
    }
    let usa_off = usize::from(le16(buf, 0x04));
    let usa_count = usize::from(le16(buf, 0x06));
    if usa_count < buf.len() / ss + 1 || usa_off < 0x18 {
        return Vec::new();
    }
    let usa_end = usa_off + usa_count * 2;
    if usa_end > buf.len() {
        return Vec::new();
    }
    let usn = le16(buf, usa_off);
    let mut b = buf.to_vec();
    for i in 1..usa_count {
        let Some(target) = i.checked_mul(ss) else {
            return Vec::new();
        };
        if target > b.len() || le16(&b, target - 2) != usn {
            return Vec::new();
        }
        let fix = le16(buf, usa_off + i * 2);
        b[target - 2..target].copy_from_slice(&fix.to_le_bytes());
    }
    parse_index_entries(&b, 0x18)
}

/// Parse a $DATA stream name (UTF-16 at name_off, +0x0A). `:` is mapped to
/// `_` so a stream name can never forge a `path:stream` separator.
fn parse_stream_name(b: &[u8], pos: usize, attr_len: usize, name_len: u8) -> Option<String> {
    let n = usize::from(name_len);
    let name_off = usize::from(le16(b, pos + 0x0A));
    let end = name_off.checked_add(n.checked_mul(2)?)?;
    if name_off < 0x10 || end > attr_len {
        return None;
    }
    let units: Vec<u16> = (0..n)
        .map(|i| u16::from_le_bytes([b[pos + name_off + i * 2], b[pos + name_off + i * 2 + 1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(
        char::decode_utf16(units.iter().copied())
            .map(|r| {
                let c = clean_char(r.unwrap_or('\u{FFFD}'));
                if c == ':' {
                    '_'
                } else {
                    c
                }
            })
            .collect(),
    )
}

/// Parse `$ATTRIBUTE_LIST` entries (26-byte header each, name at name_off).
pub fn parse_attr_list_entries(buf: &[u8]) -> Result<Vec<NtfsAttrListEntry>, NtfsError> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        if entries.len() >= MAX_ATTR_LIST_ENTRIES {
            break;
        }
        if pos + 0x1A > buf.len() {
            return Err(NtfsError::Invalid("attribute list entry truncated"));
        }
        let attr_type = le32(buf, pos);
        let entry_len = usize::from(le16(buf, pos + 4));
        if entry_len < 0x1A || pos.checked_add(entry_len).is_none_or(|e| e > buf.len()) {
            return Err(NtfsError::Invalid("attribute list entry length"));
        }
        let name_len = usize::from(buf[pos + 6]);
        let name_off = usize::from(buf[pos + 7]);
        let mut name = String::new();
        if name_len > 0 {
            let name_bytes = name_len * 2;
            if name_off < 0x1A
                || name_off
                    .checked_add(name_bytes)
                    .is_none_or(|e| e > entry_len)
            {
                return Err(NtfsError::Invalid("attribute list name bounds"));
            }
            let units: Vec<u16> = (0..name_len)
                .map(|i| {
                    u16::from_le_bytes([
                        buf[pos + name_off + i * 2],
                        buf[pos + name_off + i * 2 + 1],
                    ])
                })
                .take_while(|&u| u != 0)
                .collect();
            name = char::decode_utf16(units.iter().copied())
                .map(|r| clean_char(r.unwrap_or('\u{FFFD}')))
                .collect();
        }
        let record_ref = le64(buf, pos + 16);
        entries.push(NtfsAttrListEntry {
            attr_type,
            lowest_vcn: le64(buf, pos + 8) as i64,
            record_index: record_ref & 0x0000_FFFF_FFFF_FFFF,
            seq: (record_ref >> 48) as u16,
            attr_id: le16(buf, pos + 24),
            name,
        });
        pos += entry_len;
    }
    Ok(entries)
}

/// Parse a resident `$FILE_NAME` attribute body (≥ 0x42 bytes).
fn parse_file_name(c: &[u8]) -> Result<NtfsFileName, NtfsError> {
    if c.len() < 0x42 {
        return Err(NtfsError::Invalid("file name body too short"));
    }
    let parent_ref = le64(c, 0);
    let name_units = usize::from(c[0x40]);
    let namespace = c[0x41];
    let need = 0x42usize.checked_add(name_units * 2);
    let Some(need) = need else {
        return Err(NtfsError::Invalid("file name units overflow"));
    };
    if need > c.len() {
        return Err(NtfsError::Invalid("file name units past body"));
    }
    let units: Vec<u16> = (0..name_units)
        .map(|i| u16::from_le_bytes([c[0x42 + i * 2], c[0x42 + i * 2 + 1]]))
        .take_while(|&u| u != 0)
        .collect();
    let name: String = char::decode_utf16(units.iter().copied())
        .map(|r| clean_char(r.unwrap_or('\u{FFFD}')))
        .collect();
    Ok(NtfsFileName {
        parent_index: parent_ref & 0xFFFF_FFFF_FFFF,
        parent_seq: (parent_ref >> 48) as u16,
        name,
        namespace,
        size: le64(c, 0x30),
    })
}

/// Replace path-hostile characters in a decoded file-name character.
fn clean_char(c: char) -> char {
    if c.is_control() || c == '/' || c == '\\' {
        '_'
    } else {
        c
    }
}

/// Parse a runlist (the tail of a non-resident `$DATA` attribute).
pub fn parse_runs(buf: &[u8]) -> Result<Vec<NtfsRun>, NtfsError> {
    let mut runs = Vec::new();
    let mut pos = 0usize;
    let mut prev: u64 = 0;
    while pos < buf.len() {
        if runs.len() >= MAX_DATA_RUNS {
            break;
        }
        let hdr = buf[pos];
        if hdr == 0 {
            break;
        }
        let len_size = usize::from(hdr & 0x0F);
        let off_size = usize::from(hdr >> 4);
        if !(1..=8).contains(&len_size) || off_size > 8 {
            return Err(NtfsError::Invalid("data run header"));
        }
        let need = 1 + len_size + off_size;
        if pos.checked_add(need).is_none_or(|p| p > buf.len()) {
            return Err(NtfsError::Invalid("data run truncated"));
        }
        let len = read_uint(buf, pos + 1, len_size);
        if len == 0 {
            return Err(NtfsError::Invalid("data run length"));
        }
        if off_size == 0 {
            runs.push(NtfsRun {
                lcn: None,
                len_clusters: len,
            });
            pos += need;
            continue;
        }
        let raw = read_uint(buf, pos + 1 + len_size, off_size);
        let shift = 64 - off_size * 8;
        // Sign-extend the offset field to recover negative deltas.
        let delta = ((raw << shift) as i64) >> shift;
        let next = prev
            .checked_add_signed(delta)
            .ok_or(NtfsError::Invalid("data run lcn overflow"))?;
        runs.push(NtfsRun {
            lcn: Some(next),
            len_clusters: len,
        });
        prev = next;
        pos += need;
    }
    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resident attribute with an 0x18-byte header (content starts at +0x18).
    fn resident_attr(typ: u32, content: &[u8]) -> Vec<u8> {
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

    /// Non-resident attribute with an 0x40-byte header (runs start at +0x40).
    fn nonres_attr(typ: u32, real_size: u64, runs: &[u8]) -> Vec<u8> {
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

    /// Resident `$FILE_NAME` body: 0x42-byte header + UTF-16 name.
    fn file_name_content(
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

    /// Build a minimal 1024-byte record: header + attrs + terminator + fixups.
    ///
    /// `attr_off` is chosen by a convergent fixed-point loop so the built
    /// record satisfies the parser's own alignment and USA bounds.
    fn build_record(flags: u16, seq: u16, base_index: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut attr_off = 0x38usize;
        let (mut body, size, usa_count) = loop {
            let mut b = vec![0u8; 0x30];
            b[0..4].copy_from_slice(b"FILE");
            b[0x10..0x12].copy_from_slice(&seq.to_le_bytes());
            b[0x14..0x16].copy_from_slice(&(attr_off as u16).to_le_bytes());
            b[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
            b[0x20..0x28].copy_from_slice(&base_index.to_le_bytes());
            b[0x04..0x06].copy_from_slice(&(0x30u16).to_le_bytes()); // usa_off
                                                                     // Placeholder usa_count until the fixed point converges below.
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

        // Stamp fixups: save each sector's last two bytes into the USA, then
        // overwrite them with the USN. The final sector may end at body.len().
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

    fn parse(body: &[u8]) -> Result<NtfsRecord, NtfsError> {
        parse_record(body, 512)
    }

    #[test]
    fn parses_resident_file_name() {
        let fn_attr = resident_attr(ATTR_FILE_NAME, &file_name_content(5, 1, "hello.txt", 1, 42));
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        let rec = parse(&body).unwrap();
        assert!(rec.in_use);
        assert!(!rec.is_dir);
        assert_eq!(rec.seq, 1);
        assert_eq!(rec.base_index, 0);
        assert_eq!(rec.file_names.len(), 1);
        let n = &rec.file_names[0];
        assert_eq!(n.parent_index, 5);
        assert_eq!(n.parent_seq, 1);
        assert_eq!(n.name, "hello.txt");
        assert_eq!(n.namespace, 1);
        assert_eq!(n.size, 42);
        assert!(rec.data.is_none());
    }

    #[test]
    fn parses_nonresident_data() {
        let data_attr = nonres_attr(ATTR_DATA, 8192, &[0x11, 0x10, 0x04]);
        let body = build_record(0x01, 1, 0, &[data_attr]);
        let rec = parse(&body).unwrap();
        let d = rec.data.unwrap();
        assert_eq!(d.real_size, 8192);
        assert_eq!(
            d.runs,
            vec![NtfsRun {
                lcn: Some(4),
                len_clusters: 16
            }]
        );
        assert!(d.resident.is_none());
    }

    #[test]
    fn parses_resident_data() {
        let data_attr = resident_attr(ATTR_DATA, b"hi");
        let body = build_record(0x01, 1, 0, &[data_attr]);
        let rec = parse(&body).unwrap();
        let d = rec.data.unwrap();
        assert_eq!(d.real_size, 2);
        assert!(d.runs.is_empty());
        assert_eq!(d.resident, Some(b"hi".to_vec()));
    }

    #[test]
    fn compressed_nonresident_data_parses_as_compressed() {
        let mut a = nonres_attr(ATTR_DATA, 100, &[0x11, 0x01, 0x10]);
        a[0x0C..0x0E].copy_from_slice(&1u16.to_le_bytes());
        a[0x22..0x24].copy_from_slice(&4u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        let d = rec.data.unwrap();
        assert!(d.compressed);
        assert_eq!(d.compression_unit_size, 4);
        assert_eq!(d.real_size, 100);
        assert_eq!(
            d.runs,
            vec![NtfsRun {
                lcn: Some(16),
                len_clusters: 1
            }]
        );
        assert!(d.resident.is_none());
    }

    #[test]
    fn resident_compressed_and_unknown_format_skipped() {
        let mut a = resident_attr(ATTR_DATA, b"hi");
        a[0x0C..0x0E].copy_from_slice(&1u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_none());
        let mut a = nonres_attr(ATTR_DATA, 100, &[0x11, 0x01, 0x10]);
        a[0x0C..0x0E].copy_from_slice(&2u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_none());
    }

    #[test]
    fn encrypted_lznt1_nonresident_data_is_skipped() {
        let mut a = nonres_attr(ATTR_DATA, 100, &[0x11, 0x01, 0x10]);
        a[0x0C..0x0E].copy_from_slice(&0x4001u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_none());
    }

    #[test]
    fn encrypted_resident_data_is_skipped() {
        let mut a = resident_attr(ATTR_DATA, b"hi");
        a[0x0C..0x0E].copy_from_slice(&0x4000u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_none());
    }

    #[test]
    fn sparse_flag_nonresident_data_still_parses() {
        let mut a = nonres_attr(ATTR_DATA, 8192, &[0x11, 0x10, 0x04]);
        a[0x0C..0x0E].copy_from_slice(&0x8000u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        let d = rec.data.unwrap();
        assert_eq!(d.real_size, 8192);
        assert_eq!(
            d.runs,
            vec![NtfsRun {
                lcn: Some(4),
                len_clusters: 16
            }]
        );
        assert!(d.resident.is_none());
    }

    /// One `$ATTRIBUTE_LIST` entry: 26-byte header + UTF-16 name.
    fn attr_list_entry(typ: u32, record_index: u64, seq: u16, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = 0x1A + units.len() * 2;
        let mut e = vec![0u8; len];
        e[0..4].copy_from_slice(&typ.to_le_bytes());
        e[4..6].copy_from_slice(&(len as u16).to_le_bytes());
        e[6] = units.len() as u8;
        e[7] = 0x1A;
        let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
        e[16..24].copy_from_slice(&record_ref.to_le_bytes());
        e[24..26].copy_from_slice(&7u16.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            e[0x1A + i * 2..0x1C + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        e
    }

    #[test]
    fn parses_resident_attribute_list() {
        let mut list = attr_list_entry(ATTR_FILE_NAME, 6, 1, "");
        list.extend_from_slice(&attr_list_entry(ATTR_DATA, 9, 2, ""));
        let body = build_record(0x01, 1, 0, &[resident_attr(ATTR_ATTRIBUTE_LIST, &list)]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.attr_list.len(), 2);
        assert_eq!(rec.attr_list[0].attr_type, ATTR_FILE_NAME);
        assert_eq!(rec.attr_list[0].record_index, 6);
        assert_eq!(rec.attr_list[0].seq, 1);
        assert_eq!(rec.attr_list[0].attr_id, 7);
        assert_eq!(rec.attr_list[1].attr_type, ATTR_DATA);
        assert_eq!(rec.attr_list[1].record_index, 9);
        assert_eq!(rec.attr_list[1].seq, 2);
        assert!(rec.attr_list[1].name.is_empty());
        assert!(rec.attr_list_data.is_none());
    }

    #[test]
    fn parses_nonresident_attribute_list_runs() {
        let a = nonres_attr(ATTR_ATTRIBUTE_LIST, 26, &[0x21, 0x01, 0xC8, 0x00]);
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.attr_list.is_empty());
        let d = rec.attr_list_data.expect("nonresident list stored");
        assert_eq!(d.real_size, 26);
        assert_eq!(
            d.runs,
            vec![NtfsRun {
                lcn: Some(200),
                len_clusters: 1
            }]
        );
        assert!(d.resident.is_none());
    }

    #[test]
    fn garbage_attribute_list_never_panics() {
        let mut state: u32 = 0x2545_F491;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..500 {
            let len = (next() % 300) as usize;
            let buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            let _ = parse_attr_list_entries(&buf);
            // Also through the record parser as a resident 0x20 attribute.
            let body = build_record(0x01, 1, 0, &[resident_attr(ATTR_ATTRIBUTE_LIST, &buf)]);
            let _ = parse(&body);
        }
    }

    #[test]
    fn truncated_attribute_list_entry_is_error() {
        let mut e = attr_list_entry(ATTR_DATA, 9, 1, "");
        e.truncate(10);
        let body = build_record(0x01, 1, 0, &[resident_attr(ATTR_ATTRIBUTE_LIST, &e)]);
        assert!(parse(&body).is_err());
    }

    /// Named resident $DATA: name units between header and content.
    fn named_resident_attr(name: &str, content: &[u8]) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let content_off = 0x18 + units.len() * 2;
        let mut a = vec![0u8; content_off + content.len()];
        a[0..4].copy_from_slice(&ATTR_DATA.to_le_bytes());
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

    #[test]
    fn parses_named_data_stream() {
        let body = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(ATTR_DATA, b"hi"),
                named_resident_attr("alt", b"xy"),
            ],
        );
        let rec = parse(&body).unwrap();
        let d = rec.data.expect("unnamed");
        assert!(d.name.is_empty());
        assert_eq!(d.resident, Some(b"hi".to_vec()));
        assert_eq!(rec.named_data.len(), 1);
        assert_eq!(rec.named_data[0].name, "alt");
        assert_eq!(rec.named_data[0].real_size, 2);
        assert_eq!(rec.named_data[0].resident, Some(b"xy".to_vec()));
    }

    #[test]
    fn stream_name_colon_and_separators_sanitized() {
        let body = build_record(0x01, 1, 0, &[named_resident_attr("a:b/c\\d", b"z")]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.named_data.len(), 1);
        assert_eq!(rec.named_data[0].name, "a_b_c_d");
    }

    #[test]
    fn corrupt_stream_name_skips_only_that_stream() {
        let mut bad = named_resident_attr("alt", b"xy");
        // name_off far past the attribute.
        bad[0x0A..0x0C].copy_from_slice(&0x0FE0u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[resident_attr(ATTR_DATA, b"hi"), bad]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_some());
        assert!(rec.named_data.is_empty());
    }

    #[test]
    fn resident_compressed_named_stream_is_skipped() {
        let mut a = named_resident_attr("alt", b"xy");
        a[0x0C..0x0E].copy_from_slice(&1u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.named_data.is_empty());
        assert!(rec.data.is_none());
    }

    #[test]
    fn duplicate_stream_name_keeps_first() {
        let body = build_record(
            0x01,
            1,
            0,
            &[
                named_resident_attr("alt", b"one!"),
                named_resident_attr("alt", b"two!"),
            ],
        );
        let rec = parse(&body).unwrap();
        assert_eq!(rec.named_data.len(), 1);
        assert_eq!(rec.named_data[0].resident, Some(b"one!".to_vec()));
    }

    fn index_entry(
        record_index: u64,
        seq: u16,
        parent_index: u64,
        parent_seq: u16,
        name: &str,
        size: u64,
        flags: u16,
    ) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let stream_len = 0x42 + units.len() * 2;
        let raw_len = 16 + stream_len + if flags & 0x0001 != 0 { 8 } else { 0 };
        let entry_len = raw_len.next_multiple_of(8);
        let mut e = vec![0u8; entry_len];
        let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
        e[0..8].copy_from_slice(&record_ref.to_le_bytes());
        e[8..10].copy_from_slice(&(entry_len as u16).to_le_bytes());
        e[10..12].copy_from_slice(&(stream_len as u16).to_le_bytes());
        e[12..14].copy_from_slice(&flags.to_le_bytes());
        let parent_ref = ((u64::from(parent_seq)) << 48) | (parent_index & 0xFFFF_FFFF_FFFF);
        e[16..24].copy_from_slice(&parent_ref.to_le_bytes());
        e[16 + 0x30..16 + 0x38].copy_from_slice(&size.to_le_bytes());
        e[16 + 0x40] = units.len() as u8;
        e[16 + 0x41] = 1;
        for (i, u) in units.iter().enumerate() {
            e[16 + 0x42 + i * 2..16 + 0x44 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        if flags & 0x0001 != 0 {
            e[entry_len - 8..entry_len].copy_from_slice(&64i64.to_le_bytes());
        }
        e
    }

    fn index_root_content(entries: &[u8], block_size: u32) -> Vec<u8> {
        let mut end = vec![0u8; 16];
        end[8..10].copy_from_slice(&16u16.to_le_bytes());
        end[12..14].copy_from_slice(&0x0002u16.to_le_bytes());
        let total = 0x10 + 0x10 + entries.len() + end.len();
        let mut c = vec![0u8; total];
        c[0..4].copy_from_slice(&0x30u32.to_le_bytes());
        c[8..12].copy_from_slice(&block_size.to_le_bytes());
        c[12] = 1;
        c[0x10..0x14].copy_from_slice(&0x10u32.to_le_bytes());
        c[0x14..0x18].copy_from_slice(&((total - 0x10) as u32).to_le_bytes());
        c[0x18..0x1C].copy_from_slice(&((total - 0x10) as u32).to_le_bytes());
        c[0x20..0x20 + entries.len()].copy_from_slice(entries);
        c[0x20 + entries.len()..].copy_from_slice(&end);
        c
    }

    fn named_attr(typ: u32, name: &str, content: &[u8]) -> Vec<u8> {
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

    #[test]
    fn parses_index_root_entries() {
        let mut entries = index_entry(9, 1, 8, 1, "CHILD.TXT", 4, 0);
        entries.extend_from_slice(&index_entry(11, 1, 8, 1, "ORPHAN.TXT", 5, 0x0001));
        let content = index_root_content(&entries, 4096);
        let body = build_record(0x03, 1, 0, &[named_attr(ATTR_INDEX_ROOT, "$I30", &content)]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.index_block_size, 4096);
        assert_eq!(rec.index_entries.len(), 2);
        let e = &rec.index_entries[0];
        assert_eq!(e.name, "CHILD.TXT");
        assert_eq!(e.record_index, 9);
        assert_eq!(e.parent_index, 8);
        assert_eq!(e.size, 4);
        assert_eq!(e.subnode_vcn, None);
        let e = &rec.index_entries[1];
        assert_eq!(e.name, "ORPHAN.TXT");
        assert_eq!(e.record_index, 11);
        assert_eq!(e.subnode_vcn, Some(64));
    }

    #[test]
    fn parses_indx_block_and_rejects_bad_magic() {
        let entries = index_entry(11, 1, 8, 1, "ORPHAN.TXT", 5, 0);
        let mut block = vec![0u8; 512];
        block[0..4].copy_from_slice(b"INDX");
        block[0x04..0x06].copy_from_slice(&0x28u16.to_le_bytes());
        block[0x06..0x08].copy_from_slice(&2u16.to_le_bytes());
        // Index header at 0x18; entries at 0x2C (after the 2-slot USA at 0x28).
        let index_len = 0x10 + (0x2C - 0x18) + entries.len() + 16;
        block[0x18..0x1C].copy_from_slice(&0x14u32.to_le_bytes());
        block[0x1C..0x20].copy_from_slice(&(index_len as u32).to_le_bytes());
        block[0x20..0x24].copy_from_slice(&(index_len as u32).to_le_bytes());
        block[0x2C..0x2C + entries.len()].copy_from_slice(&entries);
        block[0x2C + entries.len()..0x2C + entries.len() + 16]
            .copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 2, 0, 0, 0]);
        // USA: slot0 = USN, slot1 = saved last two bytes; stamp USN at 510.
        block[0x28..0x2A].copy_from_slice(&1u16.to_le_bytes());
        let saved = [block[510], block[511]];
        block[0x2A..0x2C].copy_from_slice(&saved);
        block[510..512].copy_from_slice(&1u16.to_le_bytes());
        let got = parse_index_block(&block, 512);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "ORPHAN.TXT");
        assert_eq!(got[0].record_index, 11);
        block[0..4].copy_from_slice(b"XXXX");
        assert!(parse_index_block(&block, 512).is_empty());
    }

    #[test]
    fn garbage_index_never_panics() {
        let mut state: u32 = 0x51AB_3F19;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..500 {
            let len = (next() % 600) as usize;
            let mut buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if len >= 4 && next() % 2 == 0 {
                buf[0..4].copy_from_slice(b"INDX");
            }
            let _ = parse_index_block(&buf, 512);
            let body = build_record(0x03, 1, 0, &[named_attr(ATTR_INDEX_ROOT, "$I30", &buf)]);
            let _ = parse(&body);
        }
    }

    #[test]
    fn masks_base_index_to_48_bits() {
        let body = build_record(0x01, 1, 0xABCD_0000_0000_1234, &[]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.base_index, 0x1234);
    }

    #[test]
    fn flags_decode_in_use_and_dir() {
        for (flags, in_use, is_dir) in [
            (0u16, false, false),
            (1, true, false),
            (2, false, true),
            (3, true, true),
        ] {
            let body = build_record(flags, 1, 0, &[]);
            let rec = parse(&body).unwrap();
            assert_eq!(rec.in_use, in_use, "flags={flags}");
            assert_eq!(rec.is_dir, is_dir, "flags={flags}");
        }
    }

    #[test]
    fn hostile_name_is_sanitized() {
        let fn_attr = resident_attr(ATTR_FILE_NAME, &file_name_content(5, 1, "a/b\\c\nd", 1, 0));
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.file_names[0].name, "a_b_c_d");
    }

    #[test]
    fn name_stops_at_first_nul() {
        let fn_attr = resident_attr(ATTR_FILE_NAME, &file_name_content(5, 1, "ab\0cd", 1, 0));
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.file_names[0].name, "ab");
    }

    #[test]
    fn rejects_usn_mismatch() {
        let body = build_record(0x01, 1, 0, &[]);
        let mut bad = body.clone();
        bad[510] ^= 0xFF;
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("fixup usn mismatch"))
        ));
    }

    #[test]
    fn rejects_usa_count_too_small() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x06..0x08].copy_from_slice(&1u16.to_le_bytes());
        assert!(parse(&bad).is_err());
    }

    #[test]
    fn rejects_usa_off_below_min() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x04..0x06].copy_from_slice(&0x20u16.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("update sequence offset"))
        ));
    }

    #[test]
    fn rejects_usa_end_past_record() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x06..0x08].copy_from_slice(&0x7FFFu16.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("update sequence overflow"))
        ));
    }

    #[test]
    fn rejects_unaligned_attr_off() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x14..0x16].copy_from_slice(&0x39u16.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute offset"))
        ));
    }

    #[test]
    fn rejects_attr_off_inside_usa() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x14..0x16].copy_from_slice(&0x30u16.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute offset"))
        ));
    }

    #[test]
    fn rejects_attr_off_past_record() {
        let mut bad = build_record(0x01, 1, 0, &[]);
        bad[0x14..0x16].copy_from_slice(&1024u16.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute offset"))
        ));
    }

    #[test]
    fn rejects_attr_len_too_small() {
        let mut bad = build_record(0x01, 1, 0, &[resident_attr(0x10, &[])]);
        let attr_off = 0x38usize;
        bad[attr_off + 4..attr_off + 8].copy_from_slice(&8u32.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute length"))
        ));
    }

    #[test]
    fn rejects_attr_len_unaligned() {
        let mut bad = build_record(0x01, 1, 0, &[resident_attr(0x10, &[])]);
        let attr_off = 0x38usize;
        bad[attr_off + 4..attr_off + 8].copy_from_slice(&17u32.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute length"))
        ));
    }

    #[test]
    fn rejects_attr_len_past_record() {
        let mut bad = build_record(0x01, 1, 0, &[resident_attr(0x10, &[])]);
        let attr_off = 0x38usize;
        bad[attr_off + 4..attr_off + 8].copy_from_slice(&0x1000u32.to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute past record"))
        ));
    }

    #[test]
    fn rejects_truncated_attr_header() {
        let mut bad = build_record(0x01, 1, 0, &[resident_attr(0x10, &[])]);
        let attr_off = 0x38usize;
        // Claim bytes_used ends inside the first attribute's header.
        bad[0x18..0x1C].copy_from_slice(&((attr_off + 8) as u32).to_le_bytes());
        assert!(matches!(
            parse(&bad),
            Err(NtfsError::Invalid("attribute header truncated"))
        ));
    }

    #[test]
    fn rejects_short_file_name_attr() {
        // $FILE_NAME resident attribute shorter than its 0x18-byte header.
        let mut a = resident_attr(ATTR_FILE_NAME, b"x");
        a[4..8].copy_from_slice(&16u32.to_le_bytes()); // claim 16-byte length
        a[0x10..0x14].copy_from_slice(&0u32.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[a]);
        assert!(parse(&body).is_err());
    }

    #[test]
    fn rejects_short_file_name_body() {
        // Content shorter than the 0x42-byte $FILE_NAME fixed header.
        let fn_attr = resident_attr(ATTR_FILE_NAME, &[0u8; 0x40]);
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        assert!(matches!(
            parse(&body),
            Err(NtfsError::Invalid("file name body too short"))
        ));
    }

    #[test]
    fn rejects_name_units_past_body() {
        let mut c = file_name_content(5, 1, "ok", 1, 0);
        c[0x40] = 200; // claim 200 UTF-16 units
        let fn_attr = resident_attr(ATTR_FILE_NAME, &c);
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        assert!(matches!(
            parse(&body),
            Err(NtfsError::Invalid("file name units past body"))
        ));
    }

    #[test]
    fn rejects_bad_content_off() {
        let mut fn_attr = resident_attr(ATTR_FILE_NAME, &file_name_content(5, 1, "ok", 1, 0));
        fn_attr[0x14..0x16].copy_from_slice(&0x10u16.to_le_bytes());
        let body = build_record(0x01, 1, 0, &[fn_attr]);
        assert!(matches!(
            parse(&body),
            Err(NtfsError::Invalid("file name content bounds"))
        ));
    }

    #[test]
    fn first_unnamed_data_wins() {
        let a1 = nonres_attr(ATTR_DATA, 100, &[0x11, 0x01, 0x10]);
        let a2 = nonres_attr(ATTR_DATA, 200, &[0x11, 0x01, 0x30]);
        let body = build_record(0x01, 1, 0, &[a1, a2]);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.data.unwrap().real_size, 100);
    }

    #[test]
    fn named_data_stream_is_ignored() {
        let mut a = nonres_attr(ATTR_DATA, 100, &[0x11, 0x01, 0x10]);
        a[9] = 1; // name length > 0 → alternate stream
        let body = build_record(0x01, 1, 0, &[a]);
        let rec = parse(&body).unwrap();
        assert!(rec.data.is_none());
    }

    #[test]
    fn parse_runs_multi_and_sparse() {
        let runs = parse_runs(&[0x11, 0x04, 0x10, 0x11, 0x02, 0x08]).unwrap();
        assert_eq!(
            runs,
            vec![
                NtfsRun {
                    lcn: Some(0x10),
                    len_clusters: 4
                },
                NtfsRun {
                    lcn: Some(0x18),
                    len_clusters: 2
                },
            ]
        );
        let sparse = parse_runs(&[0x01, 0x03, 0x11, 0x01, 0x10]).unwrap();
        assert_eq!(
            sparse,
            vec![
                NtfsRun {
                    lcn: None,
                    len_clusters: 3
                },
                NtfsRun {
                    lcn: Some(0x10),
                    len_clusters: 1
                },
            ]
        );
    }

    #[test]
    fn parse_runs_negative_delta() {
        // First run needs a 2-byte offset: 0x00C8 = 200 (1-byte 0xC8 would
        // sign-extend to -56). Second: 0xCE = -50 → LCN 150.
        let runs = parse_runs(&[0x21, 0x01, 0xC8, 0x00, 0x11, 0x01, 0xCE]).unwrap();
        assert_eq!(runs[0].lcn, Some(200));
        assert_eq!(runs[1].lcn, Some(150));
    }

    #[test]
    fn parse_runs_lcn_underflow_is_error() {
        // prev = 0, delta = i64::MIN via 0x80 shift → checked_add_signed fails.
        // First run sets prev = 0; second run needs two entries.
        let mut two = vec![0x11, 0x01, 0x80, 0x11, 0x01, 0x80];
        two[2] = 0x80;
        two[5] = 0x80;
        assert!(matches!(
            parse_runs(&two),
            Err(NtfsError::Invalid("data run lcn overflow"))
        ));
    }

    #[test]
    fn parse_runs_zero_length_is_error() {
        assert!(matches!(
            parse_runs(&[0x11, 0x00, 0x01]),
            Err(NtfsError::Invalid("data run length"))
        ));
    }

    #[test]
    fn parse_runs_zero_len_size_is_error() {
        assert!(matches!(
            parse_runs(&[0x10, 0x01]),
            Err(NtfsError::Invalid("data run header"))
        ));
    }

    #[test]
    fn parse_runs_off_size_gt_8_is_error() {
        assert!(matches!(
            parse_runs(&[0x91, 0x01]),
            Err(NtfsError::Invalid("data run header"))
        ));
    }

    #[test]
    fn parse_runs_truncated_is_error() {
        assert!(matches!(
            parse_runs(&[0x11]),
            Err(NtfsError::Invalid("data run truncated"))
        ));
    }

    #[test]
    fn parse_runs_caps_at_max() {
        let mut buf = vec![0x11, 0x01, 0x01];
        for _ in 0..4100 {
            buf.extend_from_slice(&[0x11, 0x01, 0x01]);
        }
        let runs = parse_runs(&buf).unwrap();
        assert_eq!(runs.len(), MAX_DATA_RUNS);
    }

    #[test]
    fn record_attribute_count_caps() {
        let fn_attr = resident_attr(ATTR_FILE_NAME, &file_name_content(5, 1, "n", 1, 0));
        let mut attrs = vec![fn_attr];
        for _ in 0..70 {
            attrs.push(resident_attr(0x10, &[])); // $STANDARD_INFORMATION, empty
        }
        let body = build_record(0x01, 1, 0, &attrs);
        let rec = parse(&body).unwrap();
        assert_eq!(rec.file_names.len(), 1);
    }

    #[test]
    fn garbage_records_never_panic() {
        // xorshift32: deterministic, fast; force "FILE" magic + plausible USA
        // fields on half the inputs to reach the fixup/attribute paths.
        let mut state: u32 = 0x2E05_D17E;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..2000 {
            let len = (next() % 1500) as usize;
            let mut buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if len >= 4 && next() % 2 == 0 {
                buf[0..4].copy_from_slice(b"FILE");
                if len >= 0x18 {
                    // Plausible-looking USA: offset 0x30, count covering the record.
                    let usa_count = (len / 512 + 1) as u16;
                    buf[0x04..0x06].copy_from_slice(&0x30u16.to_le_bytes());
                    buf[0x06..0x08].copy_from_slice(&usa_count.to_le_bytes());
                }
            }
            let _ = parse_record(&buf, 512);
            let _ = parse_record(&buf, 0);
            let _ = parse_runs(&buf);
        }
    }

    #[test]
    fn rejects_bad_magic() {
        let mut body = build_record(0x01, 1, 0, &[]);
        body[0..4].copy_from_slice(b"XILE");
        assert!(matches!(
            parse(&body),
            Err(NtfsError::Invalid("record magic"))
        ));
    }
}
