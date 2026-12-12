//! NTFS scan: walk the MFT and emit `ScanResult` rows for named base files.
//!
//! Untrusted input: record sizes, run lengths, and MFT extents come from the
//! disk. Every offset is bounds-checked, arithmetic is checked, and the walk
//! is depth-limited (`MAX_DEPTH`) and entry-capped (`MAX_ENTRIES`).

use super::ntfs::{parse_boot_sector, NtfsBootSector, NtfsError};
use super::ntfs_mft::{
    parse_attr_list_entries, parse_index_block, parse_record, NtfsAttrListEntry, NtfsData,
    NtfsFileName, NtfsIndexEntry, NtfsRecord, NtfsRun,
};
use super::scan_types::{Confidence, ScanResult, MAX_DEPTH, MAX_ENTRIES};
use crate::control::{CancelToken, Control, NoopSink, Progress};
use mdrs_ports::ReadOnlyDevice;
use std::collections::HashSet;

/// Hard cap on materialized non-resident attribute-list bytes.
const MAX_ATTR_LIST_BYTES: u64 = 1 << 20;
/// Hard cap on materialized $INDEX_ALLOCATION bytes per directory.
const MAX_INDEX_ALLOC_BYTES: u64 = 16 << 20;
const ATTR_FILE_NAME_TY: u32 = 0x30;
const ATTR_DATA_TY: u32 = 0x80;

/// A contiguous piece of the MFT on disk.
#[derive(Debug, PartialEq, Eq)]
struct Segment {
    abs_start: u64,
    len: u64,
    rel_start: u64,
}

/// MFT layout as a set of dense segments covering `[0, total)` of the MFT.
#[derive(Debug)]
struct Layout {
    segs: Vec<Segment>,
    total: u64,
}

impl Layout {
    /// Map a relative MFT offset to the segment containing it.
    fn seg_for(&self, rel: u64) -> Option<&Segment> {
        let i = self.segs.partition_point(|s| s.rel_start <= rel);
        let s = self.segs.get(i.wrapping_sub(1))?;
        if rel < s.rel_start + s.len {
            Some(s)
        } else {
            None
        }
    }
}

/// Map relative MFT range to absolute device bytes, reading through segments.
fn read_range(
    dev: &dyn ReadOnlyDevice,
    lay: &Layout,
    rel_start: u64,
    len: u64,
) -> Result<Vec<u8>, NtfsError> {
    let mut out = Vec::new();
    let mut rel = rel_start;
    let mut remaining = len;
    while remaining > 0 {
        let seg = lay
            .seg_for(rel)
            .ok_or(NtfsError::Invalid("mft offset outside layout"))?;
        let off = rel - seg.rel_start;
        let take = remaining.min(seg.len - off);
        let abs = seg
            .abs_start
            .checked_add(off)
            .ok_or(NtfsError::Invalid("abs offset overflow"))?;
        let n = usize::try_from(take).map_err(|_| NtfsError::Invalid("range too large"))?;
        let mut chunk = vec![0u8; n];
        dev.read_at(abs, &mut chunk)?;
        out.extend_from_slice(&chunk);
        rel = rel
            .checked_add(take)
            .ok_or(NtfsError::Invalid("rel offset overflow"))?;
        remaining -= take;
    }
    Ok(out)
}

/// Build the MFT layout from the base record's data runs.
fn build_layout(runs: &[NtfsRun], bs: &NtfsBootSector) -> Result<Layout, NtfsError> {
    let cs = u64::from(bs.cluster_size);
    let total_clusters = bs.total_sectors / u64::from(bs.sectors_per_cluster);
    let device_size = bs
        .total_sectors
        .checked_mul(u64::from(bs.bytes_per_sector))
        .ok_or(NtfsError::Invalid("device size overflow"))?;
    let mut segs = Vec::new();
    let mut rel: u64 = 0;
    for r in runs {
        let lcn = r.lcn.ok_or(NtfsError::Invalid("sparse mft run"))?;
        let end_lcn = lcn
            .checked_add(r.len_clusters)
            .ok_or(NtfsError::Invalid("mft lcn overflow"))?;
        if end_lcn > total_clusters {
            return Err(NtfsError::Invalid("mft run past volume"));
        }
        let abs = lcn
            .checked_mul(cs)
            .ok_or(NtfsError::Invalid("mft abs overflow"))?;
        let len = r
            .len_clusters
            .checked_mul(cs)
            .ok_or(NtfsError::Invalid("mft len overflow"))?;
        segs.push(Segment {
            abs_start: abs,
            len,
            rel_start: rel,
        });
        rel = rel
            .checked_add(len)
            .ok_or(NtfsError::Invalid("mft total overflow"))?;
    }
    if rel == 0 || rel > device_size {
        return Err(NtfsError::Invalid("mft size outside volume"));
    }
    Ok(Layout { segs, total: rel })
}

/// Parse one MFT record from a full record-sized buffer.
fn parse_one(buf: &[u8], sector_size: u16) -> Option<NtfsRecord> {
    parse_record(buf, sector_size).ok()
}

/// Read the record table (None = corrupt/unreadable record).
fn read_table(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    lay: &Layout,
    rec_size: u64,
    count: u64,
    token: &CancelToken,
) -> Result<Vec<Option<NtfsRecord>>, NtfsError> {
    let n = usize::try_from(count).map_err(|_| NtfsError::Invalid("too many records"))?;
    let rec_len = usize::try_from(rec_size).map_err(|_| NtfsError::Invalid("record too large"))?;
    let mut table = Vec::with_capacity(n);
    for i in 0..n {
        if token.is_cancelled() {
            return Err(NtfsError::Cancelled);
        }
        let rel = u64::try_from(i)
            .ok()
            .and_then(|i| i.checked_mul(rec_size))
            .ok_or(NtfsError::Invalid("record offset overflow"))?;
        let buf = read_range(dev, lay, rel, rec_size)?;
        debug_assert_eq!(buf.len(), rec_len);
        table.push(parse_one(&buf, bs.bytes_per_sector));
    }
    Ok(table)
}

/// Pick the best-ranked name among aliases that share a parent.
/// Windows32 > POSIX > DOS/Win32DOS > other, first-seen wins ties.
fn rank(n: &NtfsFileName) -> u8 {
    match n.namespace {
        0 | 1 => 0, // Win32 / Win32+DOS (or POSIX when both empty)
        3 => 1,     // POSIX
        2 => 2,     // DOS (8.3)
        _ => 3,     // unknown namespaces rank last
    }
}

/// Build a full path from a first component's parent up to the root (MFT 5).
/// Returns None on any inconsistency (bad index, seq mismatch, cycle, depth).
fn build_path(first: &NtfsFileName, table: &[Option<NtfsRecord>]) -> Option<String> {
    let mut names = vec![first.name.clone()];
    let mut idx = first.parent_index;
    let mut seq = first.parent_seq;
    let mut visited = HashSet::new();
    let mut depth = 0usize;
    loop {
        let rec = table.get(usize::try_from(idx).ok()?)?.as_ref()?;
        if rec.seq != seq {
            return None;
        }
        if idx == 5 {
            names.reverse();
            return Some(format!("/{}", names.join("/")));
        }
        if !visited.insert(idx) {
            return None; // cycle
        }
        depth += 1;
        if depth >= MAX_DEPTH {
            return None;
        }
        let n = by_parent_best(&rec.file_names)?;
        names.push(n.name.clone());
        idx = n.parent_index;
        seq = n.parent_seq;
    }
}

/// Best-ranked name for walking up the directory chain.
fn by_parent_best(names: &[NtfsFileName]) -> Option<&NtfsFileName> {
    names.iter().min_by_key(|n| rank(n))
}

/// Load the full MFT record table for a parsed boot sector.
/// The root directory record (index 5) must be present and parseable.
pub fn load_records_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    control: &mut Control<'_>,
) -> Result<Vec<Option<NtfsRecord>>, NtfsError> {
    let rec_size = u64::from(bs.mft_record_size);
    let cs = u64::from(bs.cluster_size);
    let mft_abs = bs
        .mft_lcn
        .checked_mul(cs)
        .ok_or(NtfsError::Invalid("mft abs overflow"))?;
    let mut rec0 = vec![0u8; bs.mft_record_size as usize];
    dev.read_at(mft_abs, &mut rec0)?;
    let base = parse_record(&rec0, bs.bytes_per_sector)?;

    let data = base
        .data
        .as_ref()
        .ok_or(NtfsError::Invalid("base record has no data"))?;
    if data.runs.is_empty() || data.runs.iter().any(|r| r.lcn.is_none()) {
        return Err(NtfsError::Invalid("base record data runs invalid"));
    }
    // The first run must match the boot sector's MFT LCN (self-consistency).
    if data.runs[0].lcn != Some(bs.mft_lcn) {
        return Err(NtfsError::Invalid("mft lcn mismatch"));
    }
    let lay = build_layout(&data.runs, bs)?;

    let usable = data.real_size.min(lay.total);
    let count = (usable / rec_size).min(MAX_ENTRIES as u64);
    if count == 0 {
        return Err(NtfsError::Invalid("empty mft"));
    }
    let table = read_table(dev, bs, &lay, rec_size, count, control.token)?;
    control.progress(Progress {
        stage: "scan",
        done: table.len() as u64,
        total: table.len() as u64,
        bad_bytes: 0,
    });

    // Root directory must be present and parseable.
    table
        .get(5)
        .and_then(Option::as_ref)
        .ok_or(NtfsError::Invalid("missing root directory record"))?;

    // Materialize non-resident attribute lists (best-effort: any failure
    // leaves the entries empty and resolution falls back to base-only).
    let mut table = table;
    let mut materialized: Vec<(usize, Vec<NtfsAttrListEntry>)> = Vec::new();
    for (idx, rec_opt) in table.iter().enumerate() {
        if control.token.is_cancelled() {
            return Err(NtfsError::Cancelled);
        }
        control.progress(Progress {
            stage: "scan",
            done: idx as u64 + 1,
            total: table.len() as u64,
            bad_bytes: 0,
        });
        let Some(rec) = rec_opt.as_ref() else {
            continue;
        };
        if !rec.attr_list.is_empty() {
            continue;
        }
        if let Some(list_data) = &rec.attr_list_data {
            if let Ok(bytes) = read_attr_list_bytes(dev, bs, list_data) {
                if let Ok(entries) = parse_attr_list_entries(&bytes) {
                    materialized.push((idx, entries));
                }
            }
        }
    }
    for (idx, entries) in materialized {
        if let Some(Some(rec)) = table.get_mut(idx) {
            rec.attr_list = entries;
        }
    }

    // Materialize $INDEX_ALLOCATION blocks (best-effort per directory:
    // corrupt blocks are skipped, failures leave root entries only).
    let mut idx_materialized: Vec<(usize, Vec<NtfsIndexEntry>)> = Vec::new();
    for (idx, rec_opt) in table.iter().enumerate() {
        let Some(rec) = rec_opt.as_ref() else {
            continue;
        };
        let Some(alloc) = &rec.index_alloc_data else {
            continue;
        };
        let block_size = if rec.index_block_size >= 512 {
            rec.index_block_size as usize
        } else {
            4096
        };
        if let Ok(bytes) = read_runs_bytes(dev, bs, alloc, MAX_INDEX_ALLOC_BYTES) {
            let mut entries: Vec<NtfsIndexEntry> = Vec::new();
            for chunk in bytes.chunks(block_size) {
                if entries.len() >= 4096 {
                    break;
                }
                entries.extend(parse_index_block(chunk, bs.bytes_per_sector));
            }
            idx_materialized.push((idx, entries));
        }
    }
    for (idx, entries) in idx_materialized {
        if let Some(Some(rec)) = table.get_mut(idx) {
            rec.index_entries.extend(entries);
        }
    }

    Ok(table)
}

/// Read a non-resident attribute list's bytes through its runs (bounded).
fn read_attr_list_bytes(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    data: &NtfsData,
) -> Result<Vec<u8>, NtfsError> {
    read_runs_bytes(dev, bs, data, MAX_ATTR_LIST_BYTES)
}

fn read_runs_bytes(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    data: &NtfsData,
    max_bytes: u64,
) -> Result<Vec<u8>, NtfsError> {
    if data.real_size > max_bytes {
        return Err(NtfsError::Invalid("attribute list too large"));
    }
    let cs = u64::from(bs.cluster_size);
    if cs == 0 || bs.sectors_per_cluster == 0 {
        return Err(NtfsError::Invalid("cluster geometry"));
    }
    let total_clusters = bs.total_sectors / u64::from(bs.sectors_per_cluster);
    let mut out: Vec<u8> = Vec::with_capacity(data.real_size as usize);
    let mut remaining = data.real_size;
    for run in &data.runs {
        if remaining == 0 {
            break;
        }
        let lcn = run.lcn.ok_or(NtfsError::Invalid("sparse attribute list"))?;
        let run_bytes = run
            .len_clusters
            .checked_mul(cs)
            .ok_or(NtfsError::Invalid("attribute list run overflow"))?;
        let take = run_bytes.min(remaining);
        let end = lcn
            .checked_add(take.div_ceil(cs))
            .ok_or(NtfsError::Invalid("attribute list run overflow"))?;
        if end > total_clusters {
            return Err(NtfsError::Invalid("attribute list run past volume"));
        }
        let abs = lcn
            .checked_mul(cs)
            .ok_or(NtfsError::Invalid("attribute list run overflow"))?;
        let mut done: u64 = 0;
        while done < take {
            let n = usize::try_from((take - done).min(1 << 16))
                .map_err(|_| NtfsError::Invalid("attribute list chunk"))?;
            let at = abs
                .checked_add(done)
                .ok_or(NtfsError::Invalid("attribute list run overflow"))?;
            let start = out.len();
            out.resize(start + n, 0);
            dev.read_at(at, &mut out[start..])?;
            done += n as u64;
        }
        remaining -= take;
    }
    if remaining > 0 {
        return Err(NtfsError::Invalid("attribute list runs short"));
    }
    Ok(out)
}

/// Load the full MFT record table (uncancellable convenience wrapper).
pub fn load_records(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
) -> Result<Vec<Option<NtfsRecord>>, NtfsError> {
    load_records_with_control(
        dev,
        bs,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

/// Validate an attribute-list reference to an extension record of `base_idx`.
fn ref_ok(
    table: &[Option<NtfsRecord>],
    base_idx: usize,
    entry: &NtfsAttrListEntry,
) -> Option<usize> {
    let idx = usize::try_from(entry.record_index).ok()?;
    let rec = table.get(idx)?.as_ref()?;
    if entry.seq != 0 && rec.seq != entry.seq {
        return None;
    }
    if idx != base_idx && rec.base_index != base_idx as u64 {
        return None;
    }
    Some(idx)
}

/// Resolve the unnamed `$DATA` for a base record, following its attribute
/// list into extension records when the base record carries none. Corrupt,
/// cyclic, or dangling lists fall back to the base record's own data.
pub fn resolved_data(table: &[Option<NtfsRecord>], base_idx: usize) -> Option<&NtfsData> {
    let base = table.get(base_idx)?.as_ref()?;
    if let Some(data) = &base.data {
        return Some(data);
    }
    let mut visited: HashSet<usize> = HashSet::new();
    visited.insert(base_idx);
    for entry in &base.attr_list {
        if entry.attr_type != ATTR_DATA_TY || !entry.name.is_empty() {
            continue;
        }
        let Some(eidx) = ref_ok(table, base_idx, entry) else {
            continue;
        };
        if !visited.insert(eidx) {
            continue;
        }
        if let Some(ext) = table[eidx].as_ref() {
            if let Some(data) = &ext.data {
                return Some(data);
            }
        }
    }
    None
}

fn resolved_file_names(
    table: &[Option<NtfsRecord>],
    base_idx: usize,
) -> Option<&Vec<NtfsFileName>> {
    let base = table.get(base_idx)?.as_ref()?;
    if !base.file_names.is_empty() {
        return Some(&base.file_names);
    }
    let mut visited: HashSet<usize> = HashSet::new();
    visited.insert(base_idx);
    for entry in &base.attr_list {
        if entry.attr_type != ATTR_FILE_NAME_TY {
            continue;
        }
        let Some(eidx) = ref_ok(table, base_idx, entry) else {
            continue;
        };
        if !visited.insert(eidx) {
            continue;
        }
        if let Some(ext) = table[eidx].as_ref() {
            if !ext.file_names.is_empty() {
                return Some(&ext.file_names);
            }
        }
    }
    None
}

/// Named streams for a base record: its own, plus extension-resolved ones
/// referenced by name in its attribute list (deduped by name, first wins).
fn resolved_named_streams(table: &[Option<NtfsRecord>], base_idx: usize) -> Vec<&NtfsData> {
    let mut out: Vec<&NtfsData> = Vec::new();
    let Some(base) = table.get(base_idx).and_then(Option::as_ref) else {
        return out;
    };
    for d in &base.named_data {
        if !out.iter().any(|x| x.name == d.name) {
            out.push(d);
        }
    }
    let mut visited: HashSet<usize> = HashSet::new();
    visited.insert(base_idx);
    for entry in &base.attr_list {
        if entry.attr_type != ATTR_DATA_TY || entry.name.is_empty() {
            continue;
        }
        if out.iter().any(|x| x.name == entry.name) {
            continue;
        }
        let Some(eidx) = ref_ok(table, base_idx, entry) else {
            continue;
        };
        if !visited.insert(eidx) {
            continue;
        }
        if let Some(ext) = table[eidx].as_ref() {
            if let Some(d) = ext.named_data.iter().find(|x| x.name == entry.name) {
                out.push(d);
            }
        }
    }
    out
}

/// Resolve one named stream (empty name = the unnamed stream).
pub fn resolved_stream_data<'a>(
    table: &'a [Option<NtfsRecord>],
    base_idx: usize,
    stream_name: &str,
) -> Option<&'a NtfsData> {
    if stream_name.is_empty() {
        return resolved_data(table, base_idx);
    }
    let base = table.get(base_idx)?.as_ref()?;
    if let Some(d) = base.named_data.iter().find(|x| x.name == stream_name) {
        return Some(d);
    }
    let mut visited: HashSet<usize> = HashSet::new();
    visited.insert(base_idx);
    for entry in &base.attr_list {
        if entry.attr_type != ATTR_DATA_TY || entry.name != stream_name {
            continue;
        }
        let eidx = ref_ok(table, base_idx, entry)?;
        if !visited.insert(eidx) {
            continue;
        }
        let ext = table[eidx].as_ref()?;
        if let Some(d) = ext.named_data.iter().find(|x| x.name == stream_name) {
            return Some(d);
        }
    }
    None
}

fn collect_entries(table: &[Option<NtfsRecord>]) -> Vec<(ScanResult, usize)> {
    collect_entries_with_control(table, &mut Control::new(&CancelToken::new(), &mut NoopSink))
        .unwrap_or_default()
}

fn collect_entries_with_control(
    table: &[Option<NtfsRecord>],
    control: &mut Control<'_>,
) -> Result<Vec<(ScanResult, usize)>, NtfsError> {
    // Emit one row per (record, parent) pair: DOS/Win32 aliases of the same
    // file under one parent collapse to the best-ranked name; hard links under
    // different parents each get a path.
    let mut out = Vec::new();
    for (idx, rec_opt) in table.iter().enumerate() {
        if control.token.is_cancelled() {
            return Err(NtfsError::Cancelled);
        }
        control.progress(Progress {
            stage: "scan",
            done: idx as u64 + 1,
            total: table.len() as u64,
            bad_bytes: 0,
        });
        let Some(rec) = rec_opt.as_ref() else {
            continue;
        };
        if rec.base_index != 0 || rec.is_dir {
            continue;
        }
        let Some(names) = resolved_file_names(table, idx) else {
            continue;
        };
        let data = resolved_data(table, idx);
        let mut by_parent: Vec<&NtfsFileName> = Vec::new();
        for n in names {
            match by_parent
                .iter_mut()
                .find(|b| b.parent_index == n.parent_index)
            {
                Some(slot) => {
                    if rank(n) < rank(slot) {
                        *slot = n;
                    }
                }
                None => by_parent.push(n),
            }
        }
        for name in by_parent {
            let Some(path) = build_path(name, table) else {
                continue;
            };
            if out.len() >= MAX_ENTRIES {
                return Ok(out);
            }
            let size = data.map(|d| d.real_size).unwrap_or(name.size);
            let first_cluster = data
                .and_then(|d| d.runs.iter().find_map(|r| r.lcn))
                .and_then(|l| u32::try_from(l).ok())
                .unwrap_or(0);
            out.push((
                ScanResult {
                    path: path.clone(),
                    size,
                    first_cluster,
                    is_deleted: !rec.in_use,
                    confidence: if rec.in_use {
                        Confidence::Live
                    } else {
                        Confidence::BestEffortGuess
                    },
                },
                idx,
            ));
            for stream in resolved_named_streams(table, idx) {
                if out.len() >= MAX_ENTRIES {
                    return Ok(out);
                }
                let sfc = stream
                    .runs
                    .iter()
                    .find_map(|r| r.lcn)
                    .and_then(|l| u32::try_from(l).ok())
                    .unwrap_or(0);
                out.push((
                    ScanResult {
                        path: format!("{}:{}", path, stream.name),
                        size: stream.real_size,
                        first_cluster: sfc,
                        is_deleted: !rec.in_use,
                        confidence: if rec.in_use {
                            Confidence::Live
                        } else {
                            Confidence::BestEffortGuess
                        },
                    },
                    idx,
                ));
            }
        }
    }

    // Orphan rescue: $I30 entries whose target the MFT walk did not emit
    // (broken parent chain, deleted index entry). MFT-walk rows win on
    // duplicate paths; dangling/wrong-seq references produce no row.
    let mut emitted: HashSet<String> = out.iter().map(|(r, _)| r.path.clone()).collect();
    'outer: for (didx, rec_opt) in table.iter().enumerate() {
        let Some(rec) = rec_opt.as_ref() else {
            continue;
        };
        if !rec.is_dir || rec.index_entries.is_empty() {
            continue;
        }
        let Some(dir_names) = resolved_file_names(table, didx) else {
            continue;
        };
        let Some(best) = dir_names.iter().min_by_key(|n| rank(n)) else {
            continue;
        };
        let Some(dir_path) = build_path(best, table) else {
            continue;
        };
        let prefix: String = if didx == 5 { String::new() } else { dir_path };
        for entry in &rec.index_entries {
            if out.len() >= MAX_ENTRIES {
                break 'outer;
            }
            if entry.parent_index != didx as u64 {
                continue;
            }
            let candidate = format!("{}/{}", prefix, entry.name);
            if emitted.contains(&candidate) {
                continue;
            }
            let Some(tidx) = usize::try_from(entry.record_index).ok() else {
                continue;
            };
            let Some(target) = table.get(tidx).and_then(Option::as_ref) else {
                continue;
            };
            if entry.seq != 0 && target.seq != entry.seq {
                continue;
            }
            if target.base_index != 0 {
                continue;
            }
            let data = resolved_data(table, tidx);
            let confidence = if target.in_use {
                Confidence::Live
            } else {
                Confidence::BestEffortGuess
            };
            let size = data.map(|d| d.real_size).unwrap_or(entry.size);
            let first_cluster = data
                .and_then(|d| d.runs.iter().find_map(|r| r.lcn))
                .and_then(|l| u32::try_from(l).ok())
                .unwrap_or(0);
            out.push((
                ScanResult {
                    path: candidate.clone(),
                    size,
                    first_cluster,
                    is_deleted: !target.in_use,
                    confidence,
                },
                tidx,
            ));
            emitted.insert(candidate.clone());
            for stream in resolved_named_streams(table, tidx) {
                if out.len() >= MAX_ENTRIES {
                    break 'outer;
                }
                let spath = format!("{}:{}", candidate, stream.name);
                if emitted.contains(&spath) {
                    continue;
                }
                let sfc = stream
                    .runs
                    .iter()
                    .find_map(|r| r.lcn)
                    .and_then(|l| u32::try_from(l).ok())
                    .unwrap_or(0);
                out.push((
                    ScanResult {
                        path: spath.clone(),
                        size: stream.real_size,
                        first_cluster: sfc,
                        is_deleted: !target.in_use,
                        confidence,
                    },
                    tidx,
                ));
                emitted.insert(spath);
            }
        }
    }
    Ok(out)
}

/// Locate the MFT record index for a scan path, reusing scan's ranking and
/// path rules so a located record is the row `scan` printed for that path.
pub fn locate_by_path(table: &[Option<NtfsRecord>], path: &str) -> Option<usize> {
    collect_entries(table)
        .into_iter()
        .find(|(r, _)| r.path == path)
        .map(|(_, i)| i)
}

/// Locate a scan path, splitting a trailing `:stream` when it names a real
/// stream of the located file. Returns (record index, stream name);
/// stream is empty for the unnamed stream. No match => None (never a
/// silent fallback to the unnamed stream for an unknown stream name,
/// except when the whole path matches an unnamed row verbatim).
pub fn locate_stream_path(table: &[Option<NtfsRecord>], path: &str) -> Option<(usize, String)> {
    if let Some(pos) = path.rfind(':') {
        let (base_path, stream) = (&path[..pos], &path[pos + 1..]);
        if !stream.is_empty() {
            if let Some(idx) = locate_by_path(table, base_path) {
                if resolved_stream_data(table, idx, stream).is_some() {
                    return Some((idx, stream.to_string()));
                }
            }
        }
    }
    locate_by_path(table, path).map(|idx| (idx, String::new()))
}

/// Scan an NTFS volume: read the MFT and emit rows for named base files.
///
/// Live entries get `Confidence::Live`; deleted ones get
/// `Confidence::BestEffortGuess`. Paths are best-effort: entries whose
/// parent chain cannot be verified are skipped rather than guessed.
pub fn scan_with_control(
    dev: &dyn ReadOnlyDevice,
    control: &mut Control<'_>,
) -> Result<Vec<ScanResult>, NtfsError> {
    let bs = parse_boot_sector(dev)?;
    let table = load_records_with_control(dev, &bs, control)?;
    Ok(collect_entries_with_control(&table, control)?
        .into_iter()
        .map(|(r, _)| r)
        .collect())
}

pub fn scan(dev: &dyn ReadOnlyDevice) -> Result<Vec<ScanResult>, NtfsError> {
    scan_with_control(dev, &mut Control::new(&CancelToken::new(), &mut NoopSink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::MemoryDevice;

    // --- fixture helpers -------------------------------------------------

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

    /// Build a 1024-byte MFT record with fixups (same scheme as ntfs_mft tests).
    fn build_record(flags: u16, seq: u16, base_index: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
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

    const BPS: u16 = 512;
    const REC: usize = 1024;
    const MFT_LCN: u64 = 100;
    const MFT_BYTES: usize = 16 * REC; // 16 records

    /// Build the standard fixture image (256 sectors × 512 = 131072 bytes).
    fn fixture_image() -> Vec<u8> {
        let mut img = vec![0u8; 256 * 512];
        // Boot sector.
        img[3..11].copy_from_slice(b"NTFS    ");
        img[0x0B..0x0D].copy_from_slice(&BPS.to_le_bytes());
        img[0x0D] = 1; // sectors per cluster
        img[0x28..0x30].copy_from_slice(&256u64.to_le_bytes()); // total sectors
        img[0x30..0x38].copy_from_slice(&MFT_LCN.to_le_bytes());
        img[0x38..0x40].copy_from_slice(&4u64.to_le_bytes()); // mftmirr
                                                              // Positive cpr: 2 clusters × 512 = 1024-byte records.
        img[0x40] = 2;
        img[0x1FE] = 0x55;
        img[0x1FF] = 0xAA;

        // Record 0: $MFT, flags 0x01, non-resident $DATA covering the MFT itself.
        let r0 = build_record(
            0x01,
            1,
            0,
            &[nonres_attr(
                0x80,
                MFT_BYTES as u64,
                &[0x11, 0x20, 0x64, 0x00],
            )], // len=0x20, lcn=0x64=100
        );
        img[MFT_LCN as usize * 512..MFT_LCN as usize * 512 + REC].copy_from_slice(&r0);

        // Record 5: root directory ".", flags 0x03.
        let r5 = build_record(
            0x03,
            1,
            0,
            &[resident_attr(0x30, &file_name_content(5, 1, ".", 1, 0))],
        );
        write_rec(&mut img, 5, &r5);

        // Record 6: LIVE.TXT (live, parent 5, LCN 200).
        let r6 = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "LIVE.TXT", 1, 5)),
                nonres_attr(0x80, 5, &[0x21, 0x01, 0xC8, 0x00]), // len=1, 2-byte lcn=200
            ],
        );
        write_rec(&mut img, 6, &r6);

        // Record 7: GONE.TXT (deleted, parent 5, LCN 201).
        let r7 = build_record(
            0x00,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "GONE.TXT", 1, 5)),
                nonres_attr(0x80, 5, &[0x21, 0x01, 0xC9, 0x00]), // len=1, 2-byte lcn=201
            ],
        );
        write_rec(&mut img, 7, &r7);

        // Record 8: DOCS directory, flags 0x03.
        let r8 = build_record(
            0x03,
            1,
            0,
            &[resident_attr(0x30, &file_name_content(5, 1, "DOCS", 1, 0))],
        );
        write_rec(&mut img, 8, &r8);

        // Record 9: DOCS/CHILD.TXT (live, resident data "kid!").
        let r9 = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(8, 1, "CHILD.TXT", 1, 4)),
                resident_attr(0x80, b"kid!"),
            ],
        );
        write_rec(&mut img, 9, &r9);

        img[200 * 512..200 * 512 + 5].copy_from_slice(b"hello");
        img[201 * 512..201 * 512 + 5].copy_from_slice(b"gone!");

        img
    }

    fn write_rec(img: &mut [u8], idx: usize, rec: &[u8]) {
        let off = MFT_LCN as usize * 512 + idx * REC;
        img[off..off + REC].copy_from_slice(rec);
    }

    #[test]
    fn scan_fixture_emits_three_entries() {
        let dev = MemoryDevice::new(fixture_image());
        let out = scan(&dev).unwrap();
        assert_eq!(out.len(), 3, "{out:?}");

        let live = out.iter().find(|r| r.path == "/LIVE.TXT").expect("live");
        assert_eq!(live.size, 5);
        assert_eq!(live.first_cluster, 200);
        assert!(!live.is_deleted);
        assert_eq!(live.confidence, Confidence::Live);

        let gone = out.iter().find(|r| r.path == "/GONE.TXT").expect("gone");
        assert_eq!(gone.size, 5);
        assert_eq!(gone.first_cluster, 201);
        assert!(gone.is_deleted);
        assert_eq!(gone.confidence, Confidence::BestEffortGuess);

        let child = out
            .iter()
            .find(|r| r.path == "/DOCS/CHILD.TXT")
            .expect("child");
        assert_eq!(child.size, 4);
        assert_eq!(child.first_cluster, 0); // resident
        assert!(!child.is_deleted);
        assert_eq!(child.confidence, Confidence::Live);
    }

    fn recover_fixture_path(img: &[u8], path: &str) -> (u64, Vec<u8>, bool) {
        let dev = MemoryDevice::new(img.to_vec());
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let idx = locate_by_path(&table, path).expect("path must locate");
        let rec = table[idx].as_ref().expect("located record must exist");
        let in_use = rec.in_use;
        let mut out = Vec::new();
        let n = if in_use {
            crate::ntfs_recover::recover_live(&dev, &bs, rec, &mut out).unwrap()
        } else {
            crate::ntfs_recover::recover_deleted(&dev, &bs, rec, &mut out).unwrap()
        };
        (n, out, in_use)
    }

    fn scan_confidence(img: &[u8], path: &str) -> Confidence {
        let dev = MemoryDevice::new(img.to_vec());
        scan(&dev)
            .unwrap()
            .into_iter()
            .find(|r| r.path == path)
            .expect("scan row")
            .confidence
    }

    #[test]
    fn recover_live_nonresident_fixture_file() {
        let img = fixture_image();
        let (n, out, in_use) = recover_fixture_path(&img, "/LIVE.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"hello".as_slice(), true));
        assert_eq!(scan_confidence(&img, "/LIVE.TXT"), Confidence::Live);
    }

    #[test]
    fn recover_deleted_nonresident_fixture_file() {
        let img = fixture_image();
        let (n, out, in_use) = recover_fixture_path(&img, "/GONE.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"gone!".as_slice(), false));
        assert_eq!(
            scan_confidence(&img, "/GONE.TXT"),
            Confidence::BestEffortGuess
        );
    }

    #[test]
    fn recover_resident_fixture_file() {
        let img = fixture_image();
        let (n, out, in_use) = recover_fixture_path(&img, "/DOCS/CHILD.TXT");
        assert_eq!((n, out.as_slice(), in_use), (4, b"kid!".as_slice(), true));
    }

    #[test]
    fn recover_deleted_resident_fixture_file() {
        let mut img = fixture_image();
        write_rec(
            &mut img,
            10,
            &build_record(
                0x00,
                1,
                0,
                &[
                    resident_attr(0x30, &file_name_content(5, 1, "DEAD.TXT", 1, 4)),
                    resident_attr(0x80, b"dead"),
                ],
            ),
        );
        let (n, out, in_use) = recover_fixture_path(&img, "/DEAD.TXT");
        assert_eq!((n, out.as_slice(), in_use), (4, b"dead".as_slice(), false));
        assert_eq!(
            scan_confidence(&img, "/DEAD.TXT"),
            Confidence::BestEffortGuess
        );
    }

    #[test]
    fn corrupt_record_is_not_locatable_for_recovery() {
        let mut img = fixture_image();
        let off = MFT_LCN as usize * 512 + 6 * REC;
        img[off..off + REC].fill(0xAA);
        let dev = MemoryDevice::new(img);
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        assert!(table[6].is_none());
        assert!(locate_by_path(&table, "/LIVE.TXT").is_none());
    }

    fn attr_list_entry_bytes(typ: u32, record_index: u64, seq: u16) -> Vec<u8> {
        let mut e = vec![0u8; 0x1A];
        e[0..4].copy_from_slice(&typ.to_le_bytes());
        e[4..6].copy_from_slice(&0x1Au16.to_le_bytes());
        e[7] = 0x1A;
        let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
        e[16..24].copy_from_slice(&record_ref.to_le_bytes());
        e
    }

    /// Records 11 (base, EXT.TXT) + 12 (extension holding $DATA at LCN 202).
    fn extension_image(deleted: bool) -> Vec<u8> {
        let mut img = fixture_image();
        let flag: u16 = if deleted { 0x00 } else { 0x01 };
        let mut entries = attr_list_entry_bytes(0x30, 11, 1);
        entries.extend_from_slice(&attr_list_entry_bytes(0x80, 12, 1));
        let base = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "EXT.TXT", 1, 5)),
                resident_attr(0x20, &entries),
            ],
        );
        write_rec(&mut img, 11, &base);
        let ext = build_record(
            flag,
            1,
            11,
            &[nonres_attr(0x80, 5, &[0x21, 0x01, 0xCA, 0x00])],
        );
        write_rec(&mut img, 12, &ext);
        img[202 * 512..202 * 512 + 5].copy_from_slice(b"ext!!");
        img
    }

    fn recover_resolved_path(img: &[u8], path: &str) -> (u64, Vec<u8>, bool) {
        let dev = MemoryDevice::new(img.to_vec());
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let idx = locate_by_path(&table, path).expect("path must locate");
        let in_use = table[idx].as_ref().unwrap().in_use;
        let mut out = Vec::new();
        let n = if in_use {
            crate::ntfs_recover::recover_live_resolved(&dev, &bs, &table, idx, &mut out).unwrap()
        } else {
            crate::ntfs_recover::recover_deleted_resolved(&dev, &bs, &table, idx, &mut out).unwrap()
        };
        (n, out, in_use)
    }

    #[test]
    fn scan_extension_record_file_emits_once() {
        let img = extension_image(false);
        let dev = MemoryDevice::new(img);
        let rows = scan(&dev).unwrap();
        let ext_rows: Vec<_> = rows.iter().filter(|r| r.path == "/EXT.TXT").collect();
        assert_eq!(ext_rows.len(), 1, "{rows:?}");
        assert_eq!(ext_rows[0].size, 5);
        assert_eq!(ext_rows[0].first_cluster, 202);
        assert_eq!(ext_rows[0].confidence, Confidence::Live);
    }

    #[test]
    fn recover_live_extension_file() {
        let img = extension_image(false);
        let (n, out, in_use) = recover_resolved_path(&img, "/EXT.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"ext!!".as_slice(), true));
    }

    #[test]
    fn recover_deleted_extension_file() {
        let img = extension_image(true);
        assert_eq!(
            scan_confidence(&img, "/EXT.TXT"),
            Confidence::BestEffortGuess
        );
        let (n, out, in_use) = recover_resolved_path(&img, "/EXT.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"ext!!".as_slice(), false));
    }

    #[test]
    fn corrupt_attribute_list_falls_back_to_base_only() {
        let mut img = fixture_image();
        let flag: u16 = 0x01;
        // Data entry points out of bounds (99) and at itself (cycle).
        let mut entries = attr_list_entry_bytes(0x80, 99, 1);
        entries.extend_from_slice(&attr_list_entry_bytes(0x80, 11, 1));
        let base = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "EXT.TXT", 1, 5)),
                resident_attr(0x20, &entries),
            ],
        );
        write_rec(&mut img, 11, &base);
        let dev = MemoryDevice::new(img.clone());
        let rows = scan(&dev).unwrap();
        let row = rows
            .iter()
            .find(|r| r.path == "/EXT.TXT")
            .expect("base row");
        // Base-only fallback: no resolved data, size from $FILE_NAME.
        assert_eq!(row.size, 5);
        assert_eq!(row.first_cluster, 0);

        let dev = MemoryDevice::new(img);
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        assert!(resolved_data(&table, 11).is_none());
        let mut out = Vec::new();
        assert!(
            crate::ntfs_recover::recover_live_resolved(&dev, &bs, &table, 11, &mut out).is_err()
        );
        assert!(out.is_empty());
    }

    #[test]
    fn nonresident_attribute_list_resolves_extension_data() {
        let mut img = fixture_image();
        let flag: u16 = 0x01;
        let mut entries = attr_list_entry_bytes(0x30, 11, 1);
        entries.extend_from_slice(&attr_list_entry_bytes(0x80, 12, 1));
        // Entries live in one cluster at LCN 210.
        img[210 * 512..210 * 512 + entries.len()].copy_from_slice(&entries);
        let base = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "EXT.TXT", 1, 5)),
                nonres_attr(0x20, entries.len() as u64, &[0x21, 0x01, 0xD2, 0x00]),
            ],
        );
        write_rec(&mut img, 11, &base);
        let ext = build_record(
            flag,
            1,
            11,
            &[nonres_attr(0x80, 5, &[0x21, 0x01, 0xCA, 0x00])],
        );
        write_rec(&mut img, 12, &ext);
        img[202 * 512..202 * 512 + 5].copy_from_slice(b"ext!!");

        let (n, out, in_use) = recover_resolved_path(&img, "/EXT.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"ext!!".as_slice(), true));
    }

    #[test]
    fn extension_resident_data_recovers_inline() {
        let mut img = fixture_image();
        let flag: u16 = 0x01;
        let entries = attr_list_entry_bytes(0x80, 12, 1);
        let base = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "EXT.TXT", 1, 5)),
                resident_attr(0x20, &entries),
            ],
        );
        write_rec(&mut img, 11, &base);
        let ext = build_record(flag, 1, 11, &[resident_attr(0x80, b"inl!!")]);
        write_rec(&mut img, 12, &ext);

        let (n, out, in_use) = recover_resolved_path(&img, "/EXT.TXT");
        assert_eq!((n, out.as_slice(), in_use), (5, b"inl!!".as_slice(), true));
    }

    fn named_resident_attr(name: &str, content: &[u8]) -> Vec<u8> {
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

    fn named_nonres_attr(name: &str, real_size: u64, runs: &[u8]) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let runs_off = 0x40 + units.len() * 2;
        let mut a = vec![0u8; runs_off + runs.len()];
        a[0..4].copy_from_slice(&0x80u32.to_le_bytes());
        let len = a.len().next_multiple_of(8);
        a.resize(len, 0);
        a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        a[8] = 1;
        a[9] = units.len() as u8;
        a[0x0A..0x0C].copy_from_slice(&0x40u16.to_le_bytes());
        a[0x20..0x22].copy_from_slice(&(runs_off as u16).to_le_bytes());
        a[0x30..0x38].copy_from_slice(&real_size.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            a[0x40 + i * 2..0x42 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        a[runs_off..runs_off + runs.len()].copy_from_slice(runs);
        a
    }

    fn named_attr_list_entry(typ: u32, record_index: u64, seq: u16, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = 0x1A + units.len() * 2;
        let mut e = vec![0u8; len];
        e[0..4].copy_from_slice(&typ.to_le_bytes());
        e[4..6].copy_from_slice(&(len as u16).to_le_bytes());
        e[6] = units.len() as u8;
        e[7] = 0x1A;
        let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
        e[16..24].copy_from_slice(&record_ref.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            e[0x1A + i * 2..0x1C + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        e
    }

    /// Record 11: STREAM.TXT with unnamed + alt (resident) + big (LCN 212).
    fn stream_image(deleted: bool) -> Vec<u8> {
        let mut img = fixture_image();
        let flag: u16 = if deleted { 0x00 } else { 0x01 };
        let rec = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "STREAM.TXT", 1, 4)),
                resident_attr(0x80, b"main"),
                named_resident_attr("alt", b"side"),
                named_nonres_attr("big", 5, &[0x21, 0x01, 0xD4, 0x00]),
            ],
        );
        write_rec(&mut img, 11, &rec);
        img[212 * 512..212 * 512 + 5].copy_from_slice(b"big!!");
        img
    }

    #[test]
    fn scan_lists_named_streams() {
        let img = stream_image(false);
        let rows = scan(&MemoryDevice::new(img)).unwrap();
        let main = rows.iter().find(|r| r.path == "/STREAM.TXT").expect("main");
        assert_eq!(main.size, 4);
        assert_eq!(main.confidence, Confidence::Live);
        let alt = rows
            .iter()
            .find(|r| r.path == "/STREAM.TXT:alt")
            .expect("alt row");
        assert_eq!(alt.size, 4);
        assert_eq!(alt.confidence, Confidence::Live);
        let big = rows
            .iter()
            .find(|r| r.path == "/STREAM.TXT:big")
            .expect("big row");
        assert_eq!(big.size, 5);
        assert_eq!(big.first_cluster, 212);
    }

    #[test]
    fn recover_named_streams_live_and_deleted() {
        let img = stream_image(false);
        let dev = MemoryDevice::new(img.clone());
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let (idx, stream) = locate_stream_path(&table, "/STREAM.TXT:alt").expect("alt locates");
        assert_eq!(stream, "alt");
        let mut out = Vec::new();
        assert_eq!(
            crate::ntfs_recover::recover_live_resolved_named(
                &dev, &bs, &table, idx, &stream, &mut out
            ),
            Ok(4)
        );
        assert_eq!(out, b"side");

        let (idx, stream) = locate_stream_path(&table, "/STREAM.TXT:big").expect("big locates");
        let mut out = Vec::new();
        assert_eq!(
            crate::ntfs_recover::recover_live_resolved_named(
                &dev, &bs, &table, idx, &stream, &mut out
            ),
            Ok(5)
        );
        assert_eq!(out, b"big!!");

        // Unknown stream: no locate, no fallback to unnamed.
        assert!(locate_stream_path(&table, "/STREAM.TXT:nope").is_none());

        // Deleted variant: row is BestEffortGuess, bytes still recover.
        let img = stream_image(true);
        assert_eq!(
            scan_confidence(&img, "/STREAM.TXT:alt"),
            Confidence::BestEffortGuess
        );
        let dev = MemoryDevice::new(img);
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let (idx, stream) = locate_stream_path(&table, "/STREAM.TXT:alt").expect("alt locates");
        let mut out = Vec::new();
        assert_eq!(
            crate::ntfs_recover::recover_deleted_resolved_named(
                &dev, &bs, &table, idx, &stream, &mut out
            ),
            Ok(4)
        );
        assert_eq!(out, b"side");
    }

    #[test]
    fn scan_extension_named_stream() {
        let mut img = fixture_image();
        let flag: u16 = 0x01;
        let entries = named_attr_list_entry(0x80, 12, 1, "alt");
        let base = build_record(
            flag,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "EXT2.TXT", 1, 4)),
                resident_attr(0x80, b"main"),
                resident_attr(0x20, &entries),
            ],
        );
        write_rec(&mut img, 11, &base);
        let ext = build_record(flag, 1, 11, &[named_resident_attr("alt", b"extside")]);
        write_rec(&mut img, 12, &ext);

        let rows = scan(&MemoryDevice::new(img.clone())).unwrap();
        let row = rows
            .iter()
            .find(|r| r.path == "/EXT2.TXT:alt")
            .expect("extension alt row");
        assert_eq!(row.size, 7);

        let dev = MemoryDevice::new(img);
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let (idx, stream) = locate_stream_path(&table, "/EXT2.TXT:alt").expect("locates");
        let mut out = Vec::new();
        assert_eq!(
            crate::ntfs_recover::recover_live_resolved_named(
                &dev, &bs, &table, idx, &stream, &mut out
            ),
            Ok(7)
        );
        assert_eq!(out, b"extside");
    }

    #[test]
    fn colon_in_stream_name_cannot_forge_separator() {
        let mut img = fixture_image();
        let rec = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "X.TXT", 1, 1)),
                resident_attr(0x80, b"m"),
                named_resident_attr("a:b", b"z"),
            ],
        );
        write_rec(&mut img, 11, &rec);
        let rows = scan(&MemoryDevice::new(img.clone())).unwrap();
        assert!(rows.iter().any(|r| r.path == "/X.TXT:a_b"), "{rows:?}");
        assert!(!rows.iter().any(|r| r.path == "/X.TXT:a:b"), "{rows:?}");

        let dev = MemoryDevice::new(img);
        let bs = parse_boot_sector(&dev).unwrap();
        let table = load_records(&dev, &bs).unwrap();
        let (_, stream) = locate_stream_path(&table, "/X.TXT:a_b").expect("sanitized locates");
        assert_eq!(stream, "a_b");
        assert!(locate_stream_path(&table, "/X.TXT:a:b").is_none());
    }

    fn idx_entry(record_index: u64, seq: u16, parent: u64, name: &str, size: u64) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let stream_len = 0x42 + units.len() * 2;
        let entry_len = (16 + stream_len).next_multiple_of(8);
        let mut e = vec![0u8; entry_len];
        let record_ref = ((u64::from(seq)) << 48) | (record_index & 0xFFFF_FFFF_FFFF);
        e[0..8].copy_from_slice(&record_ref.to_le_bytes());
        e[8..10].copy_from_slice(&(entry_len as u16).to_le_bytes());
        e[10..12].copy_from_slice(&(stream_len as u16).to_le_bytes());
        e[12..14].copy_from_slice(&0u16.to_le_bytes());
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

    fn idx_root_content(entries: &[u8], block_size: u32) -> Vec<u8> {
        let mut end = vec![0u8; 16];
        end[8..10].copy_from_slice(&16u16.to_le_bytes());
        end[12..14].copy_from_slice(&0x0002u16.to_le_bytes());
        let total = 0x20 + entries.len() + end.len();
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

    fn named_typed_attr(typ: u32, name: &str, content: &[u8]) -> Vec<u8> {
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

    fn named_typed_nonres_attr(typ: u32, name: &str, real_size: u64, runs: &[u8]) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let runs_off = 0x40 + units.len() * 2;
        let mut a = vec![0u8; runs_off + runs.len()];
        a[0..4].copy_from_slice(&typ.to_le_bytes());
        let len = a.len().next_multiple_of(8);
        a.resize(len, 0);
        a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        a[8] = 1;
        a[9] = units.len() as u8;
        a[0x0A..0x0C].copy_from_slice(&0x40u16.to_le_bytes());
        a[0x20..0x22].copy_from_slice(&(runs_off as u16).to_le_bytes());
        a[0x30..0x38].copy_from_slice(&real_size.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            a[0x40 + i * 2..0x42 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        a[runs_off..runs_off + runs.len()].copy_from_slice(runs);
        a
    }

    /// DOCS (record 8) gains an $I30 root naming CHILD (dedupe), ORPHAN
    /// (record 11, broken parent), DELORPH (record 12, deleted), a dangling
    /// ref (record 15, empty) and a wrong-seq ref (record 9 seq 99).
    fn orphan_image() -> Vec<u8> {
        let mut img = fixture_image();
        let orphan = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(99, 1, "ORPHAN.TXT", 1, 5)),
                resident_attr(0x80, b"orph!"),
            ],
        );
        write_rec(&mut img, 11, &orphan);
        let delorph = build_record(
            0x00,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(99, 1, "DELORPH.TXT", 1, 7)),
                resident_attr(0x80, b"delorph"),
            ],
        );
        write_rec(&mut img, 12, &delorph);
        let mut entries = idx_entry(9, 1, 8, "CHILD.TXT", 4);
        entries.extend_from_slice(&idx_entry(11, 1, 8, "ORPHAN.TXT", 5));
        entries.extend_from_slice(&idx_entry(12, 1, 8, "DELORPH.TXT", 7));
        entries.extend_from_slice(&idx_entry(15, 1, 8, "DANGLING.TXT", 3));
        entries.extend_from_slice(&idx_entry(9, 99, 8, "WRONGSEQ.TXT", 4));
        let docs = build_record(
            0x03,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "DOCS", 1, 0)),
                named_typed_attr(0x90, "$I30", &idx_root_content(&entries, 4096)),
            ],
        );
        write_rec(&mut img, 8, &docs);
        img
    }

    #[test]
    fn scan_rescues_index_orphans_with_dedupe() {
        let rows = scan(&MemoryDevice::new(orphan_image())).unwrap();
        let child_count = rows.iter().filter(|r| r.path == "/DOCS/CHILD.TXT").count();
        assert_eq!(child_count, 1, "{rows:?}");
        let orphan = rows
            .iter()
            .find(|r| r.path == "/DOCS/ORPHAN.TXT")
            .expect("orphan row");
        assert_eq!(orphan.size, 5);
        assert_eq!(orphan.confidence, Confidence::Live);
        let del = rows
            .iter()
            .find(|r| r.path == "/DOCS/DELORPH.TXT")
            .expect("deleted orphan row");
        assert_eq!(del.confidence, Confidence::BestEffortGuess);
        assert!(del.is_deleted);
        assert!(
            !rows.iter().any(|r| r.path.contains("DANGLING")),
            "{rows:?}"
        );
        assert!(
            !rows.iter().any(|r| r.path.contains("WRONGSEQ")),
            "{rows:?}"
        );
    }

    #[test]
    fn recover_index_orphans() {
        let img = orphan_image();
        let (n, out, _in_use) = recover_resolved_path(&img, "/DOCS/ORPHAN.TXT");
        assert_eq!((n, out.as_slice()), (5, b"orph!".as_slice()));
        let (n, out, in_use) = recover_resolved_path(&img, "/DOCS/DELORPH.TXT");
        assert_eq!(
            (n, out.as_slice(), in_use),
            (7, b"delorph".as_slice(), false)
        );
    }

    #[test]
    fn corrupt_index_root_is_skipped_not_fatal() {
        let mut img = fixture_image();
        let garbage: Vec<u8> = (0..200u32).map(|i| (i * 37) as u8).collect();
        let docs = build_record(
            0x03,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "DOCS", 1, 0)),
                named_typed_attr(0x90, "$I30", &garbage),
            ],
        );
        write_rec(&mut img, 8, &docs);
        let rows = scan(&MemoryDevice::new(img)).unwrap();
        assert!(rows.iter().any(|r| r.path == "/DOCS/CHILD.TXT"), "{rows:?}");
        assert!(rows.iter().any(|r| r.path == "/LIVE.TXT"), "{rows:?}");
    }

    #[test]
    fn index_allocation_block_rescues_orphan() {
        let mut img = fixture_image();
        let orphan = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(99, 1, "ORPHAN.TXT", 1, 5)),
                resident_attr(0x80, b"orph!"),
            ],
        );
        write_rec(&mut img, 11, &orphan);
        // One 512-byte INDX block at LCN 213 naming the orphan under DOCS.
        let entries = idx_entry(11, 1, 8, "ORPHAN.TXT", 5);
        let mut block = vec![0u8; 512];
        block[0..4].copy_from_slice(b"INDX");
        block[0x04..0x06].copy_from_slice(&0x28u16.to_le_bytes());
        block[0x06..0x08].copy_from_slice(&2u16.to_le_bytes());
        let index_len = 0x10 + (0x2C - 0x18) + entries.len() + 16;
        block[0x18..0x1C].copy_from_slice(&0x14u32.to_le_bytes());
        block[0x1C..0x20].copy_from_slice(&(index_len as u32).to_le_bytes());
        block[0x20..0x24].copy_from_slice(&(index_len as u32).to_le_bytes());
        block[0x2C..0x2C + entries.len()].copy_from_slice(&entries);
        block[0x2C + entries.len()..0x2C + entries.len() + 16]
            .copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 2, 0, 0, 0]);
        block[0x28..0x2A].copy_from_slice(&1u16.to_le_bytes());
        let saved = [block[510], block[511]];
        block[0x2A..0x2C].copy_from_slice(&saved);
        block[510..512].copy_from_slice(&1u16.to_le_bytes());
        img[213 * 512..214 * 512].copy_from_slice(&block);

        let docs = build_record(
            0x03,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "DOCS", 1, 0)),
                named_typed_attr(0x90, "$I30", &idx_root_content(&[], 512)),
                named_typed_nonres_attr(0xA0, "$I30", 512, &[0x21, 0x01, 0xD5, 0x00]),
            ],
        );
        write_rec(&mut img, 8, &docs);

        let rows = scan(&MemoryDevice::new(img.clone())).unwrap();
        assert!(
            rows.iter().any(|r| r.path == "/DOCS/ORPHAN.TXT"),
            "{rows:?}"
        );
        let (n, out, _) = recover_resolved_path(&img, "/DOCS/ORPHAN.TXT");
        assert_eq!((n, out.as_slice()), (5, b"orph!".as_slice()));
    }

    #[test]
    fn corrupt_record_is_skipped_not_fatal() {
        let mut img = fixture_image();
        // Clobber record 6 (LIVE.TXT) body but keep it inside the MFT.
        let off = MFT_LCN as usize * 512 + 6 * REC;
        img[off..off + REC].fill(0xAA);
        let dev = MemoryDevice::new(img);
        let out = scan(&dev).unwrap();
        assert!(out.iter().all(|r| r.path != "/LIVE.TXT"));
        // Other entries still found.
        assert!(out.iter().any(|r| r.path == "/GONE.TXT"));
    }

    #[test]
    fn missing_root_is_error() {
        let mut img = fixture_image();
        let off = MFT_LCN as usize * 512 + 5 * REC;
        img[off..off + REC].fill(0);
        let dev = MemoryDevice::new(img);
        assert!(matches!(
            scan(&dev),
            Err(NtfsError::Invalid("missing root directory record"))
        ));
    }

    #[test]
    fn corrupt_base_record_is_error() {
        let mut img = fixture_image();
        let off = MFT_LCN as usize * 512;
        img[off..off + 4].copy_from_slice(b"XXXX");
        let dev = MemoryDevice::new(img);
        assert!(scan(&dev).is_err());
    }

    #[test]
    fn broken_parent_chain_skips_entry() {
        let mut img = fixture_image();
        // Point LIVE.TXT's name at parent 99 (no record there).
        let fn_body = file_name_content(99, 1, "LIVE.TXT", 1, 5);
        let attr = resident_attr(0x30, &fn_body);
        let r6 = build_record(
            0x01,
            1,
            0,
            &[attr, nonres_attr(0x80, 5, &[0x21, 0x01, 0xC8, 0x00])],
        );
        write_rec(&mut img, 6, &r6);
        let dev = MemoryDevice::new(img);
        let out = scan(&dev).unwrap();
        assert!(out.iter().all(|r| r.path != "/LIVE.TXT"));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn parent_cycle_skips_entry() {
        let mut img = fixture_image();
        // Make DOCS' parent itself (8 → 8): CHILD.TXT walk hits visited-set.
        let r8 = build_record(
            0x03,
            1,
            0,
            &[resident_attr(0x30, &file_name_content(8, 1, "DOCS", 1, 0))],
        );
        write_rec(&mut img, 8, &r8);
        let dev = MemoryDevice::new(img);
        let out = scan(&dev).unwrap();
        assert!(out.iter().all(|r| !r.path.contains("CHILD")));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn hard_link_two_parents_emits_two_paths() {
        let mut img = fixture_image();
        // Two $FILE_NAME attributes on record 6: parent 5 and parent 8.
        let r6 = build_record(
            0x01,
            1,
            0,
            &[
                resident_attr(0x30, &file_name_content(5, 1, "LINK.TXT", 1, 5)),
                resident_attr(0x30, &file_name_content(8, 1, "LINK2.TXT", 1, 5)),
                nonres_attr(0x80, 5, &[0x21, 0x01, 0xC8, 0x00]),
            ],
        );
        write_rec(&mut img, 6, &r6);
        // Remove LIVE/GONE so counts stay predictable: rewrite 6 already done;
        // records 7 stays GONE.TXT.
        let dev = MemoryDevice::new(img);
        let out = scan(&dev).unwrap();
        assert!(out.iter().any(|r| r.path == "/LINK.TXT"), "{out:?}");
        assert!(out.iter().any(|r| r.path == "/DOCS/LINK2.TXT"), "{out:?}");
    }

    #[test]
    fn namespace_rank_prefers_win32_over_dos() {
        // Same parent, same file: DOS short name vs Win32 long name.
        let dos = NtfsFileName {
            parent_index: 5,
            parent_seq: 1,
            name: "LIVE~1.TXT".into(),
            namespace: 2,
            size: 5,
        };
        let win32 = NtfsFileName {
            parent_index: 5,
            parent_seq: 1,
            name: "LIVE.TXT".into(),
            namespace: 1,
            size: 5,
        };
        assert!(rank(&win32) < rank(&dos));
        let names = vec![
            NtfsFileName {
                namespace: 2,
                name: "A~1".into(),
                parent_index: 5,
                parent_seq: 1,
                size: 0,
            },
            NtfsFileName {
                namespace: 1,
                name: "AAAA".into(),
                parent_index: 5,
                parent_seq: 1,
                size: 0,
            },
        ];
        assert_eq!(by_parent_best(&names).unwrap().name, "AAAA");
    }

    #[test]
    fn garbage_image_never_panics() {
        let mut state: u32 = 0xC0FF_EE11;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..300 {
            let len = 512 + (next() % 4096) as usize;
            let mut buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if next() % 2 == 0 {
                buf[3..11].copy_from_slice(b"NTFS    ");
                buf[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
                buf[0x0D] = 1;
                buf[0x28..0x30].copy_from_slice(&(len as u64 / 512).to_le_bytes());
                buf[0x30..0x38].copy_from_slice(&1u64.to_le_bytes()); // mft_lcn
                buf[0x40] = 2;
                buf[0x1FE] = 0x55;
                buf[0x1FF] = 0xAA;
            }
            let dev = MemoryDevice::new(buf);
            let _ = scan(&dev);
        }
    }

    #[test]
    fn layout_seg_for_maps_interior_and_rejects_past_end() {
        let lay = Layout {
            segs: vec![
                Segment {
                    abs_start: 51200,
                    len: 8192,
                    rel_start: 0,
                },
                Segment {
                    abs_start: 90000,
                    len: 4096,
                    rel_start: 8192,
                },
            ],
            total: 12288,
        };
        assert_eq!(lay.seg_for(0).unwrap().abs_start, 51200);
        assert_eq!(lay.seg_for(8191).unwrap().abs_start, 51200);
        assert_eq!(lay.seg_for(8192).unwrap().abs_start, 90000);
        assert_eq!(lay.seg_for(12287).unwrap().abs_start, 90000);
        assert!(lay.seg_for(12288).is_none());
        assert!(lay.seg_for(u64::MAX).is_none());
    }

    #[test]
    fn read_range_spans_segments() {
        // Two segments; read across the boundary.
        let mut img = vec![0u8; 200_000];
        for i in 0..8192u64 {
            img[51200 + i as usize] = (i % 251) as u8;
        }
        for i in 0..4096u64 {
            img[90000 + i as usize] = ((i + 7) % 251) as u8;
        }
        let dev = MemoryDevice::new(img);
        let lay = Layout {
            segs: vec![
                Segment {
                    abs_start: 51200,
                    len: 8192,
                    rel_start: 0,
                },
                Segment {
                    abs_start: 90000,
                    len: 4096,
                    rel_start: 8192,
                },
            ],
            total: 12288,
        };
        let got = read_range(&dev, &lay, 8190, 4).unwrap();
        assert_eq!(got, vec![(8190 % 251) as u8, (8191 % 251) as u8, 7u8, 8u8,]);
        // Past the end → error.
        assert!(read_range(&dev, &lay, 12287, 4).is_err());
    }

    #[test]
    fn scan_cancelled_token_returns_cancelled() {
        let dev = MemoryDevice::new(fixture_image());
        let token = crate::control::CancelToken::new();
        token.cancel();
        let err = scan_with_control(
            &dev,
            &mut Control::new(&token, &mut crate::control::NoopSink),
        )
        .unwrap_err();
        assert_eq!(err, NtfsError::Cancelled);
    }
}
