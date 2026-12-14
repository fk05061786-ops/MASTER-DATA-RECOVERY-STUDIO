//! NTFS file content extraction from a parsed MFT record. Input is untrusted:
//! sizes and runs come from the disk and are fully validated before any byte
//! is read or written.

use crate::control::{CancelToken, Control, NoopSink, Progress};
use crate::ntfs::NtfsBootSector;
use crate::ntfs_mft::{NtfsData, NtfsRecord, NtfsRun};
use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;
use std::io::Write;

#[derive(Debug, PartialEq, Eq)]
pub enum RecoverError {
    Device(DeviceError),
    Invalid(&'static str),
    Unsupported(&'static str),
    SizeTooLarge,
    RunsExhausted,
    RunOutOfBounds,
    Output(String),
    Cancelled,
    Lznt1(crate::lznt1::Lznt1Error),
}

impl fmt::Display for RecoverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecoverError::Device(e) => write!(f, "device: {e}"),
            RecoverError::Invalid(w) => write!(f, "invalid NTFS data: {w}"),
            RecoverError::Unsupported(w) => write!(f, "unsupported NTFS data: {w}"),
            RecoverError::SizeTooLarge => write!(f, "file size exceeds recovery limit"),
            RecoverError::RunsExhausted => write!(f, "data runs shorter than file size"),
            RecoverError::RunOutOfBounds => write!(f, "data run outside volume"),
            RecoverError::Output(m) => write!(f, "output: {m}"),
            RecoverError::Cancelled => write!(f, "cancelled"),
            RecoverError::Lznt1(e) => write!(f, "lznt1: {e}"),
        }
    }
}

impl std::error::Error for RecoverError {}

impl From<DeviceError> for RecoverError {
    fn from(e: DeviceError) -> Self {
        RecoverError::Device(e)
    }
}

impl From<crate::lznt1::Lznt1Error> for RecoverError {
    fn from(e: crate::lznt1::Lznt1Error) -> Self {
        RecoverError::Lznt1(e)
    }
}

const MAX_DATA_RUNS: usize = 4096;
const MAX_RECOVER_BYTES: u64 = 1 << 30;
const CHUNK_BYTES: usize = 1 << 20;

/// Live file: resident bytes or runlist extraction. Returns bytes written.
pub fn recover_live(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    record: &NtfsRecord,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_live_with_control(
        dev,
        bs,
        record,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_live_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    record: &NtfsRecord,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_record(dev, bs, record, out, control)
}

/// Deleted file: identical extraction — NTFS retains the runlist/inline bytes
/// on delete — but the result is a best-effort guess; callers must label it
/// BestEffortGuess/NOT verified, never verified.
pub fn recover_deleted(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    record: &NtfsRecord,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_deleted_with_control(
        dev,
        bs,
        record,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_deleted_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    record: &NtfsRecord,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_record(dev, bs, record, out, control)
}

/// Live file resolved through the record table: `$DATA` may live in an
/// extension record referenced by the base record's `$ATTRIBUTE_LIST`.
/// Returns bytes written.
pub fn recover_live_resolved(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_live_resolved_with_control(
        dev,
        bs,
        table,
        base_index,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_live_resolved_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_resolved(dev, bs, table, base_index, out, "", control)
}

/// Deleted file resolved through the record table (see `recover_live_resolved`).
/// Best-effort only; callers must label it NOT verified.
pub fn recover_deleted_resolved(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_deleted_resolved_with_control(
        dev,
        bs,
        table,
        base_index,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_deleted_resolved_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_resolved(dev, bs, table, base_index, out, "", control)
}

/// Live named-$DATA-stream extraction through the record table. An unknown
/// stream is refused; deleted files stay best-effort (caller's label duty).
pub fn recover_live_resolved_named(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    stream_name: &str,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_live_resolved_named_with_control(
        dev,
        bs,
        table,
        base_index,
        stream_name,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_live_resolved_named_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    stream_name: &str,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_resolved(dev, bs, table, base_index, out, stream_name, control)
}

/// Deleted named-$DATA-stream extraction (see `recover_live_resolved_named`).
pub fn recover_deleted_resolved_named(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    stream_name: &str,
    out: &mut dyn Write,
) -> Result<u64, RecoverError> {
    recover_deleted_resolved_named_with_control(
        dev,
        bs,
        table,
        base_index,
        stream_name,
        out,
        &mut Control::new(&CancelToken::new(), &mut NoopSink),
    )
}

pub fn recover_deleted_resolved_named_with_control(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    stream_name: &str,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    recover_resolved(dev, bs, table, base_index, out, stream_name, control)
}

fn recover_resolved(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    table: &[Option<NtfsRecord>],
    base_index: usize,
    out: &mut dyn Write,
    stream_name: &str,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    let Some(base) = table.get(base_index).and_then(Option::as_ref) else {
        return Err(RecoverError::Invalid("record index out of bounds"));
    };
    if base.is_dir {
        return Err(RecoverError::Unsupported("directory record"));
    }
    if base.base_index != 0 {
        return Err(RecoverError::Unsupported("extension record"));
    }
    if stream_name.is_empty() {
        let Some(data) = crate::ntfs_scan::resolved_data(table, base_index) else {
            return Err(RecoverError::Unsupported("no $DATA attribute"));
        };
        return recover_data(dev, bs, data, out, control);
    }
    let Some(data) = crate::ntfs_scan::resolved_stream_data(table, base_index, stream_name) else {
        return Err(RecoverError::Unsupported("unknown $DATA stream"));
    };
    recover_data(dev, bs, data, out, control)
}

fn recover_record(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    record: &NtfsRecord,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    if record.is_dir {
        return Err(RecoverError::Unsupported("directory record"));
    }
    if record.base_index != 0 {
        return Err(RecoverError::Unsupported("extension record"));
    }
    let Some(data) = record.data.as_ref() else {
        return Err(RecoverError::Unsupported("no $DATA attribute"));
    };
    recover_data(dev, bs, data, out, control)
}

fn recover_data(
    dev: &dyn ReadOnlyDevice,
    bs: &NtfsBootSector,
    data: &NtfsData,
    out: &mut dyn Write,
    control: &mut Control<'_>,
) -> Result<u64, RecoverError> {
    if control.token.is_cancelled() {
        return Err(RecoverError::Cancelled);
    }
    let cs = u64::from(bs.cluster_size);
    if cs == 0 || bs.sectors_per_cluster == 0 {
        return Err(RecoverError::Invalid("cluster geometry"));
    }
    let total_clusters = bs.total_sectors / u64::from(bs.sectors_per_cluster);
    if data.real_size > MAX_RECOVER_BYTES {
        return Err(RecoverError::SizeTooLarge);
    }
    if data.runs.len() > MAX_DATA_RUNS {
        return Err(RecoverError::Invalid("too many data runs"));
    }
    if let Some(bytes) = &data.resident {
        if bytes.len() as u64 != data.real_size {
            return Err(RecoverError::Invalid("resident size mismatch"));
        }
        out.write_all(bytes)
            .map_err(|e| RecoverError::Output(e.to_string()))?;
        return Ok(data.real_size);
    }
    if data.compressed {
        return recover_compressed_data(dev, data, out, control, cs, total_clusters);
    }
    if data.real_size == 0 {
        return Ok(0);
    }

    // Pre-validation over consumed runs only, strictly before the first
    // write, so every error below leaves `out` untouched.
    let mut remaining = data.real_size;
    for run in &data.runs {
        if remaining == 0 {
            break;
        }
        if run.len_clusters == 0 {
            return Err(RecoverError::Invalid("data run length"));
        }
        let run_bytes = run
            .len_clusters
            .checked_mul(cs)
            .ok_or(RecoverError::Invalid("data run size overflow"))?;
        let take = run_bytes.min(remaining);
        if let Some(lcn) = run.lcn {
            let need_clusters = take.div_ceil(cs);
            let end = lcn
                .checked_add(need_clusters)
                .ok_or(RecoverError::RunOutOfBounds)?;
            if end > total_clusters {
                return Err(RecoverError::RunOutOfBounds);
            }
            if lcn.checked_mul(cs).is_none() {
                return Err(RecoverError::RunOutOfBounds);
            }
        }
        remaining -= take;
    }
    if remaining > 0 {
        return Err(RecoverError::RunsExhausted);
    }

    let mut buf = vec![0u8; CHUNK_BYTES];
    let zero = vec![0u8; CHUNK_BYTES];
    let mut remaining = data.real_size;
    for run in &data.runs {
        if remaining == 0 {
            break;
        }
        let run_bytes = run
            .len_clusters
            .checked_mul(cs)
            .ok_or(RecoverError::Invalid("data run size overflow"))?;
        let take_run = run_bytes.min(remaining);
        let mut take = take_run;
        let mut within: u64 = 0;
        while take > 0 {
            if control.token.is_cancelled() {
                return Err(RecoverError::Cancelled);
            }
            let n = take.min(CHUNK_BYTES as u64) as usize;
            match run.lcn {
                None => out
                    .write_all(&zero[..n])
                    .map_err(|e| RecoverError::Output(e.to_string()))?,
                Some(lcn) => {
                    let abs = lcn
                        .checked_mul(cs)
                        .and_then(|a| a.checked_add(within))
                        .ok_or(RecoverError::RunOutOfBounds)?;
                    dev.read_at(abs, &mut buf[..n])?;
                    out.write_all(&buf[..n])
                        .map_err(|e| RecoverError::Output(e.to_string()))?;
                }
            }
            within += n as u64;
            take -= n as u64;
            control.progress(Progress {
                stage: "recover",
                done: data.real_size - (remaining - take_run) - take,
                total: data.real_size,
                bad_bytes: 0,
            });
        }
        remaining -= take_run;
    }
    Ok(data.real_size)
}

/// LZNT1-compressed non-resident extraction. The runlist spans the real
/// (uncompressed) VCN space: each compression unit is stored raw (all
/// clusters present), compressed (a real prefix, then a hole), or sparse
/// (hole first, reads as zeros). Any other layout is refused during
/// validation, before the first write.
fn recover_compressed_data(
    dev: &dyn ReadOnlyDevice,
    data: &NtfsData,
    out: &mut dyn Write,
    control: &mut Control<'_>,
    cs: u64,
    total_clusters: u64,
) -> Result<u64, RecoverError> {
    let exp = data.compression_unit_size;
    if exp > 6 {
        return Err(RecoverError::Invalid("lznt1 compression unit too large"));
    }
    let unit_clusters: u64 = if exp == 0 { 16 } else { 1u64 << exp };
    let unit_bytes = unit_clusters
        .checked_mul(cs)
        .ok_or(RecoverError::Invalid("lznt1 unit overflow"))?;
    if unit_bytes == 0 || unit_bytes > crate::lznt1::MAX_BLOCK_OUTPUT as u64 {
        return Err(RecoverError::Invalid("lznt1 unit size out of range"));
    }
    if data.real_size == 0 {
        return Ok(0);
    }
    let needed_vcns = data.real_size.div_ceil(cs);
    // Validation: run bounds, coverage, and per-unit layout (real prefix
    // then holes) — all before the first write.
    let mut covered: u64 = 0;
    let mut pos_in_block: u64 = 0;
    let mut hole_seen = false;
    for run in &data.runs {
        if covered >= needed_vcns {
            break;
        }
        if run.len_clusters == 0 {
            return Err(RecoverError::Invalid("data run length"));
        }
        if let Some(lcn) = run.lcn {
            let end = lcn
                .checked_add(run.len_clusters)
                .ok_or(RecoverError::RunOutOfBounds)?;
            if end > total_clusters {
                return Err(RecoverError::RunOutOfBounds);
            }
            if lcn.checked_mul(cs).is_none() {
                return Err(RecoverError::RunOutOfBounds);
            }
        }
        let mut take = run.len_clusters.min(needed_vcns - covered);
        while take > 0 {
            let seg = take.min(unit_clusters - pos_in_block);
            if run.lcn.is_some() && hole_seen {
                return Err(RecoverError::Invalid("lznt1 block layout"));
            }
            if run.lcn.is_none() {
                hole_seen = true;
            }
            pos_in_block += seg;
            covered += seg;
            take -= seg;
            if pos_in_block == unit_clusters {
                pos_in_block = 0;
                hole_seen = false;
            }
        }
    }
    if covered < needed_vcns {
        return Err(RecoverError::RunsExhausted);
    }

    let mut block_buf = vec![0u8; unit_bytes as usize];
    let zero_buf = vec![0u8; unit_bytes as usize];
    let mut cursor = VcnCursor {
        runs: &data.runs,
        idx: 0,
        off: 0,
    };
    let mut real_pos: u64 = 0;
    while real_pos < data.real_size {
        if control.token.is_cancelled() {
            return Err(RecoverError::Cancelled);
        }
        let block_len = unit_bytes.min(data.real_size - real_pos);
        let is_final = real_pos + unit_bytes >= data.real_size;
        let mut prefix: u64 = 0;
        let mut exhausted = false;
        for k in 0..unit_clusters {
            match cursor.next_lcn() {
                Some(Some(lcn)) => {
                    let abs = lcn.checked_mul(cs).ok_or(RecoverError::RunOutOfBounds)?;
                    let start = (k * cs) as usize;
                    dev.read_at(abs, &mut block_buf[start..start + cs as usize])?;
                    prefix += 1;
                }
                Some(None) => break,
                None => {
                    exhausted = true;
                    break;
                }
            }
        }
        if !exhausted && prefix < unit_clusters {
            // Consume the rest of this unit's VCNs to keep the cursor aligned.
            for _ in prefix + 1..unit_clusters {
                let _ = cursor.next_lcn();
            }
        }
        if prefix == 0 {
            out.write_all(&zero_buf[..block_len as usize])
                .map_err(|e| RecoverError::Output(e.to_string()))?;
        } else if prefix == unit_clusters {
            out.write_all(&block_buf[..block_len as usize])
                .map_err(|e| RecoverError::Output(e.to_string()))?;
        } else {
            let input = &block_buf[..(prefix * cs) as usize];
            let mut decoded = vec![0u8; block_len as usize];
            let produced = crate::lznt1::decompress_block(input, &mut decoded)?;
            if (produced as u64) < block_len && !is_final {
                return Err(RecoverError::Invalid("lznt1 block short"));
            }
            out.write_all(&decoded)
                .map_err(|e| RecoverError::Output(e.to_string()))?;
        }
        real_pos += block_len;
        control.progress(Progress {
            stage: "recover",
            done: real_pos,
            total: data.real_size,
            bad_bytes: 0,
        });
    }
    Ok(data.real_size)
}

struct VcnCursor<'a> {
    runs: &'a [NtfsRun],
    idx: usize,
    off: u64,
}

impl VcnCursor<'_> {
    /// Next cluster's LCN: `Some(Some(lcn))` real, `Some(None)` sparse
    /// hole, `None` when the runlist is exhausted.
    fn next_lcn(&mut self) -> Option<Option<u64>> {
        while self.idx < self.runs.len() && self.off >= self.runs[self.idx].len_clusters {
            self.idx += 1;
            self.off = 0;
        }
        self.runs.get(self.idx).map(|r| {
            let lcn = r.lcn.map(|base| base + self.off);
            self.off += 1;
            lcn
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfs_mft::{NtfsData, NtfsRun};
    use mdrs_ports::MemoryDevice;
    use std::io;

    fn bs() -> NtfsBootSector {
        NtfsBootSector {
            bytes_per_sector: 512,
            sectors_per_cluster: 1,
            cluster_size: 512,
            total_sectors: 512,
            mft_lcn: 4,
            mftmirr_lcn: 4,
            mft_record_size: 1024,
        }
    }

    fn record(in_use: bool, data: Option<NtfsData>) -> NtfsRecord {
        NtfsRecord {
            in_use,
            is_dir: false,
            seq: 1,
            base_index: 0,
            file_names: vec![],
            data,
            named_data: vec![],
            attr_list: vec![],
            attr_list_data: None,
            index_entries: vec![],
            index_block_size: 0,
            index_alloc_data: None,
        }
    }

    fn image(stamps: &[(u64, &[u8])]) -> MemoryDevice {
        let mut img = vec![0u8; 512 * 512];
        for &(lcn, bytes) in stamps {
            let off = (lcn * 512) as usize;
            img[off..off + bytes.len()].copy_from_slice(bytes);
        }
        MemoryDevice::new(img)
    }

    fn run(lcn: Option<u64>, len_clusters: u64) -> NtfsRun {
        NtfsRun { lcn, len_clusters }
    }

    struct FailWriter;

    impl io::Write for FailWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("boom"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn resident_live_recovers_inline_bytes() {
        let dev = image(&[]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 4,
                runs: vec![],
                resident: Some(b"kid!".to_vec()),
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(4));
        assert_eq!(out, b"kid!");
    }

    #[test]
    fn resident_deleted_recovers_inline_bytes() {
        let dev = image(&[]);
        let rec = record(
            false,
            Some(NtfsData {
                name: String::new(),
                real_size: 4,
                runs: vec![],
                resident: Some(b"kid!".to_vec()),
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_deleted(&dev, &bs(), &rec, &mut out), Ok(4));
        assert_eq!(out, b"kid!");
    }

    #[test]
    fn nonresident_single_run_recovers_exact_bytes() {
        let dev = image(&[(200, b"hello")]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 5,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(5));
        assert_eq!(out, b"hello");
    }

    #[test]
    fn nonresident_multi_run_recovers_fragmented() {
        let a = vec![b'A'; 512];
        let b = vec![b'B'; 512];
        let dev = image(&[(10, &a), (20, &b)]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 600,
                runs: vec![run(Some(10), 1), run(Some(20), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(600));
        let mut expected = vec![b'A'; 512];
        expected.resize(600, b'B');
        assert_eq!(out, expected);
    }

    #[test]
    fn sparse_run_zero_filled_between_runs() {
        let b = vec![b'B'; 512];
        let dev = image(&[(20, &b)]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 600,
                runs: vec![run(None, 1), run(Some(20), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(600));
        let mut expected = vec![0u8; 512];
        expected.resize(600, b'B');
        assert_eq!(out, expected);
    }

    #[test]
    fn partial_final_cluster_writes_only_real_size() {
        let dev = image(&[(200, b"hello")]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 5,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(5));
        assert_eq!(out.len(), 5);
        assert_eq!(out, b"hello");
    }

    #[test]
    fn runs_exhausted_leaves_output_empty() {
        let dev = image(&[(200, b"hello")]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 1000,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::RunsExhausted)
        );
        assert!(out.is_empty());
    }

    #[test]
    fn run_past_volume_leaves_output_empty() {
        let dev = image(&[]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 10,
                runs: vec![run(Some(600), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::RunOutOfBounds)
        );
        assert!(out.is_empty());
    }

    #[test]
    fn size_too_large_leaves_output_empty() {
        let dev = image(&[]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: MAX_RECOVER_BYTES + 1,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::SizeTooLarge)
        );
        assert!(out.is_empty());
    }

    #[test]
    fn too_many_runs_is_invalid() {
        let dev = image(&[]);
        let runs: Vec<NtfsRun> = (0..4097).map(|_| run(Some(200), 1)).collect();
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 10,
                runs,
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::Invalid("too many data runs"))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn missing_data_is_unsupported() {
        let dev = image(&[]);
        let rec = record(true, None);
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::Unsupported("no $DATA attribute"))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn directory_record_is_unsupported() {
        let dev = image(&[]);
        let mut rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 1,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        rec.is_dir = true;
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::Unsupported("directory record"))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn extension_record_is_unsupported() {
        let dev = image(&[]);
        let mut rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 1,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        rec.base_index = 7;
        let mut out = Vec::new();
        assert_eq!(
            recover_live(&dev, &bs(), &rec, &mut out),
            Err(RecoverError::Unsupported("extension record"))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn zero_size_file_writes_nothing() {
        let dev = image(&[]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 0,
                runs: vec![],
                resident: Some(vec![]),
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(0));
        assert!(out.is_empty());

        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 0,
                runs: vec![],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut out = Vec::new();
        assert_eq!(recover_live(&dev, &bs(), &rec, &mut out), Ok(0));
        assert!(out.is_empty());
    }

    #[test]
    fn failing_writer_surfaces_output_error() {
        let dev = image(&[]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 2,
                runs: vec![],
                resident: Some(b"hi".to_vec()),
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let mut w = FailWriter;
        let res = recover_live(&dev, &bs(), &rec, &mut w);
        assert!(matches!(res, Err(RecoverError::Output(_))));
    }

    fn ext_entry(record_index: u64, seq: u16) -> crate::ntfs_mft::NtfsAttrListEntry {
        crate::ntfs_mft::NtfsAttrListEntry {
            attr_type: 0x80,
            lowest_vcn: 0,
            record_index,
            seq,
            attr_id: 0,
            name: String::new(),
        }
    }

    fn table_with_extension(ext_data: Option<NtfsData>) -> Vec<Option<NtfsRecord>> {
        let mut base = record(true, None);
        base.attr_list = vec![ext_entry(1, 1)];
        let mut ext = record(true, ext_data);
        ext.base_index = 0;
        vec![Some(base), Some(ext)]
    }

    #[test]
    fn resolved_extension_resident_recovers_inline_bytes() {
        let dev = image(&[]);
        let table = table_with_extension(Some(NtfsData {
            name: String::new(),
            real_size: 5,
            runs: vec![],
            resident: Some(b"inl!!".to_vec()),
            compressed: false,
            compression_unit_size: 0,
        }));
        let mut out = Vec::new();
        assert_eq!(
            recover_live_resolved(&dev, &bs(), &table, 0, &mut out),
            Ok(5)
        );
        assert_eq!(out, b"inl!!");
    }

    #[test]
    fn resolved_extension_nonresident_recovers_runs() {
        let dev = image(&[(200, b"hello")]);
        let mut table = table_with_extension(Some(NtfsData {
            name: String::new(),
            real_size: 5,
            runs: vec![run(Some(200), 1)],
            resident: None,
            compressed: false,
            compression_unit_size: 0,
        }));
        table[1].as_mut().unwrap().base_index = 0;
        let mut out = Vec::new();
        assert_eq!(
            recover_deleted_resolved(&dev, &bs(), &table, 0, &mut out),
            Ok(5)
        );
        assert_eq!(out, b"hello");
    }

    #[test]
    fn resolved_unresolved_extension_is_unsupported_and_writes_nothing() {
        let dev = image(&[]);
        // Self-cycle: entry points back at the base record, which has no data.
        let mut base = record(true, None);
        base.attr_list = vec![ext_entry(0, 1)];
        let table = vec![Some(base)];
        let mut out = Vec::new();
        assert_eq!(
            recover_live_resolved(&dev, &bs(), &table, 0, &mut out),
            Err(RecoverError::Unsupported("no $DATA attribute"))
        );
        assert!(out.is_empty());
        // Out-of-bounds reference.
        let mut base = record(true, None);
        base.attr_list = vec![ext_entry(99, 1)];
        let table = vec![Some(base)];
        let mut out = Vec::new();
        assert!(matches!(
            recover_live_resolved(&dev, &bs(), &table, 0, &mut out),
            Err(RecoverError::Unsupported(_))
        ));
        assert!(out.is_empty());
    }

    fn named_data(name: &str, bytes: &[u8]) -> NtfsData {
        NtfsData {
            name: name.to_string(),
            real_size: bytes.len() as u64,
            runs: vec![],
            resident: Some(bytes.to_vec()),
            compressed: false,
            compression_unit_size: 0,
        }
    }

    #[test]
    fn resolved_named_stream_recovers() {
        let dev = image(&[]);
        let mut base = record(true, None);
        base.named_data = vec![named_data("alt", b"side")];
        let table = vec![Some(base)];
        let mut out = Vec::new();
        assert_eq!(
            recover_live_resolved_named(&dev, &bs(), &table, 0, "alt", &mut out),
            Ok(4)
        );
        assert_eq!(out, b"side");
    }

    #[test]
    fn resolved_unknown_stream_is_refused_and_writes_nothing() {
        let dev = image(&[]);
        let mut base = record(true, None);
        base.named_data = vec![named_data("alt", b"side")];
        let table = vec![Some(base)];
        let mut out = Vec::new();
        assert_eq!(
            recover_live_resolved_named(&dev, &bs(), &table, 0, "nope", &mut out),
            Err(RecoverError::Unsupported("unknown $DATA stream"))
        );
        assert!(out.is_empty());
        assert_eq!(
            recover_deleted_resolved_named(&dev, &bs(), &table, 0, "nope", &mut out),
            Err(RecoverError::Unsupported("unknown $DATA stream"))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn garbage_records_never_panic() {
        let mut state: u32 = 0x9E37_79B9;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let dev = MemoryDevice::new(vec![0u8; 512 * 512]);
        for i in 0..500u32 {
            let real_size = if i % 100 == 99 {
                u64::from(next()) * u64::from(next()) + MAX_RECOVER_BYTES + 1
            } else {
                u64::from(next() % 4096)
            };
            let n_runs = (next() % 7) as usize;
            let mut runs = Vec::new();
            for _ in 0..n_runs {
                let lcn = match next() % 4 {
                    0 => None,
                    1 => Some(u64::from(next() % 700)),
                    2 => Some(u64::MAX - u64::from(next() % 10)),
                    _ => Some(u64::from(next()) << 32 | u64::from(next())),
                };
                let len_clusters = if next() % 50 == 0 {
                    u64::MAX / 512 + 1
                } else {
                    u64::from(next() % 4)
                };
                runs.push(NtfsRun { lcn, len_clusters });
            }
            let resident = if next() % 4 == 0 {
                Some(vec![b'x'; (next() % 9) as usize])
            } else {
                None
            };
            let rec = record(
                next() % 2 == 0,
                Some(NtfsData {
                    name: String::new(),
                    real_size,
                    runs,
                    resident,
                    compressed: false,
                    compression_unit_size: 0,
                }),
            );
            let mut out = Vec::new();
            let _ = recover_live(&dev, &bs(), &rec, &mut out);
            let mut out = Vec::new();
            let _ = recover_deleted(&dev, &bs(), &rec, &mut out);
        }
    }

    #[test]
    fn cancelled_token_aborts_recovery() {
        let dev = image(&[(200, b"hello")]);
        let rec = record(
            true,
            Some(NtfsData {
                name: String::new(),
                real_size: 5,
                runs: vec![run(Some(200), 1)],
                resident: None,
                compressed: false,
                compression_unit_size: 0,
            }),
        );
        let token = crate::control::CancelToken::new();
        token.cancel();
        let mut out = Vec::new();
        let err = recover_live_with_control(
            &dev,
            &bs(),
            &rec,
            &mut out,
            &mut Control::new(&token, &mut crate::control::NoopSink),
        )
        .unwrap_err();
        assert_eq!(err, RecoverError::Cancelled);
        assert!(out.is_empty());
    }

    fn lznt1_data(real_size: u64, runs: Vec<NtfsRun>) -> NtfsData {
        NtfsData {
            name: String::new(),
            real_size,
            runs,
            resident: None,
            compressed: true,
            compression_unit_size: 4,
        }
    }

    fn literal_block(text: &[u8]) -> Vec<u8> {
        // One compressed sub-block of literal tokens, chunked 8 per tag.
        let mut payload = Vec::new();
        for chunk in text.chunks(8) {
            payload.push(0u8);
            payload.extend_from_slice(chunk);
        }
        let total = payload.len() + 2;
        let hdr = ((total - 3) as u16 & 0x0FFF) | 0x8000;
        let mut v = hdr.to_le_bytes().to_vec();
        v.extend_from_slice(&payload);
        v.extend_from_slice(&[0, 0]);
        v
    }

    #[test]
    fn compressed_block_recovers_via_lznt1() {
        let dev = image(&[(10, &literal_block(b"hello world!"))]);
        let rec = record(
            true,
            Some(lznt1_data(12, vec![run(Some(10), 1), run(None, 15)])),
        );
        let mut out = Vec::new();
        let n = recover_live(&dev, &bs(), &rec, &mut out).unwrap();
        assert_eq!(n, 12);
        assert_eq!(out, b"hello world!");
    }

    #[test]
    fn compressed_raw_block_copied_verbatim() {
        let pattern: Vec<u8> = (0..8192u32).map(|i| (i % 251) as u8).collect();
        let dev = image(&[(20, &pattern)]);
        let rec = record(true, Some(lznt1_data(8192, vec![run(Some(20), 16)])));
        let mut out = Vec::new();
        let n = recover_live(&dev, &bs(), &rec, &mut out).unwrap();
        assert_eq!(n, 8192);
        assert_eq!(out, pattern);
    }

    #[test]
    fn compressed_sparse_block_zero_filled() {
        let dev = image(&[]);
        let rec = record(true, Some(lznt1_data(8192, vec![run(None, 16)])));
        let mut out = Vec::new();
        let n = recover_live(&dev, &bs(), &rec, &mut out).unwrap();
        assert_eq!(n, 8192);
        assert!(out.iter().all(|&b| b == 0));
    }

    #[test]
    fn compressed_bomb_block_rejected_before_write() {
        // Two 6-byte sub-blocks each expanding to 4096 bytes, but the file
        // is only 4097 bytes: the second must be refused, nothing written.
        let mut stamp = vec![0x03u8, 0x80, 0x02, b'A', 0xFC, 0x0F];
        stamp.extend_from_slice(&[0x03, 0x80, 0x02, b'A', 0xFC, 0x0F]);
        let dev = image(&[(10, &stamp)]);
        let rec = record(
            true,
            Some(lznt1_data(4097, vec![run(Some(10), 1), run(None, 15)])),
        );
        let mut out = Vec::new();
        let err = recover_live(&dev, &bs(), &rec, &mut out).unwrap_err();
        assert!(matches!(err, RecoverError::Lznt1(_)), "{err:?}");
        assert!(out.is_empty());
    }

    #[test]
    fn compressed_short_nonfinal_block_rejected() {
        // First unit decompresses to only 4096 of 8192 bytes; not the final
        // unit, so the shortfall is corruption, not EOF padding.
        let stamp = [0x03u8, 0x80, 0x02, b'A', 0xFC, 0x0F];
        let dev = image(&[(10, &stamp)]);
        let rec = record(
            true,
            Some(lznt1_data(
                12288,
                vec![
                    run(Some(10), 1),
                    run(None, 15),
                    run(Some(30), 1),
                    run(None, 15),
                ],
            )),
        );
        let mut out = Vec::new();
        let err = recover_live(&dev, &bs(), &rec, &mut out).unwrap_err();
        assert_eq!(err, RecoverError::Invalid("lznt1 block short"));
        assert!(out.is_empty());
    }

    #[test]
    fn compressed_hole_then_real_layout_rejected() {
        let dev = image(&[(10, b"data")]);
        let rec = record(
            true,
            Some(lznt1_data(8192, vec![run(None, 1), run(Some(10), 15)])),
        );
        let mut out = Vec::new();
        let err = recover_live(&dev, &bs(), &rec, &mut out).unwrap_err();
        assert_eq!(err, RecoverError::Invalid("lznt1 block layout"));
        assert!(out.is_empty());
    }
}
