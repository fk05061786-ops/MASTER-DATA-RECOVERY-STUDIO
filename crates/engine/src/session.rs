//! Scan session save/load/resume.
//!
//! Format v1 (plain text, LF lines):
//! ```text
//! MDRS-SESSION 1
//! source-size <u64>
//! source-sha256 <64 hex chars of the first 1 MiB of the source>
//! entries <count>
//! <fs>\t<confidence>\t<size>\t<first_cluster>\t<carve_offset>\t<carve_kind|- >\t<deleted 0|1>\t<path>
//! ```
//! fs is `fat32|exfat|ntfs|carve`; confidence is `live|best-effort|carved`.
//! A session file is **untrusted input** on load: version, total size, entry
//! count, per-line bounds and enum values are all validated before use, and
//! the session is refused when the current source's identity (size + hash
//! of its first 1 MiB) differs from the saved identity.

use crate::carve::CarveKind;
use crate::imaging::Sha256;
use crate::scan_types::{Confidence, ScanResult};
use mdrs_ports::{DeviceError, ReadOnlyDevice};
use std::fmt;
use std::io::Read;
use std::path::Path;

pub const SESSION_VERSION: u32 = 1;
/// Hard cap on session file size accepted on load.
const MAX_SESSION_BYTES: u64 = 64 << 20;
/// Hard cap on entries in a session (aligns with scan MAX_ENTRIES).
const MAX_SESSION_ENTRIES: usize = 100_000;
/// Hard cap on a single path's length on load.
const MAX_PATH_BYTES: usize = 4096;
/// Identity hash covers at most this many leading source bytes.
const IDENTITY_BYTES: u64 = 1 << 20;

#[derive(Debug, PartialEq, Eq)]
pub enum SessionError {
    Io(String),
    Invalid(&'static str),
    SourceMismatch,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Io(m) => write!(f, "io: {m}"),
            SessionError::Invalid(w) => write!(f, "invalid session: {w}"),
            SessionError::SourceMismatch => {
                write!(
                    f,
                    "source mismatch: session was saved from a different source"
                )
            }
        }
    }
}

impl std::error::Error for SessionError {}

impl From<std::io::Error> for SessionError {
    fn from(e: std::io::Error) -> Self {
        SessionError::Io(e.to_string())
    }
}

impl From<DeviceError> for SessionError {
    fn from(e: DeviceError) -> Self {
        SessionError::Io(e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum SessionFs {
    Fat32,
    ExFat,
    Ntfs,
    Carve,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct SessionEntry {
    pub fs: SessionFs,
    pub confidence: Confidence,
    pub size: u64,
    pub first_cluster: u64,
    pub carve_offset: u64,
    pub carve_kind: Option<CarveKind>,
    pub is_deleted: bool,
    pub path: String,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Session {
    pub source_size: u64,
    pub source_prefix_sha256: String,
    pub entries: Vec<SessionEntry>,
}

/// Identity of a source: (size, hex SHA-256 of its first 1 MiB).
pub fn source_identity(dev: &dyn ReadOnlyDevice) -> Result<(u64, String), SessionError> {
    let total = dev.size();
    let n = total.min(IDENTITY_BYTES) as usize;
    let mut buf = vec![0u8; n];
    if n > 0 {
        dev.read_at(0, &mut buf)?;
    }
    let mut h = Sha256::new();
    h.update(&buf);
    let mut hex = String::with_capacity(64);
    for b in h.finalize() {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok((total, hex))
}

/// Build a session from live scan results against `dev`'s identity.
pub fn session_from_scan(
    dev: &dyn ReadOnlyDevice,
    fs: SessionFs,
    results: &[ScanResult],
) -> Result<Session, SessionError> {
    let (source_size, source_prefix_sha256) = source_identity(dev)?;
    Ok(Session {
        source_size,
        source_prefix_sha256,
        entries: results
            .iter()
            .map(|r| SessionEntry {
                fs,
                confidence: r.confidence,
                size: r.size,
                first_cluster: r.first_cluster,
                carve_offset: 0,
                carve_kind: None,
                is_deleted: r.is_deleted,
                path: r.path.clone(),
            })
            .collect(),
    })
}

/// Build a session from carve hits (identity from `dev`).
pub fn session_from_carves(
    dev: &dyn ReadOnlyDevice,
    hits: &[crate::carve::CarveResult],
) -> Result<Session, SessionError> {
    let (source_size, source_prefix_sha256) = source_identity(dev)?;
    Ok(Session {
        source_size,
        source_prefix_sha256,
        entries: hits
            .iter()
            .map(|h| SessionEntry {
                fs: SessionFs::Carve,
                confidence: Confidence::Carved,
                size: h.size,
                first_cluster: 0,
                carve_offset: h.offset,
                carve_kind: Some(h.kind),
                is_deleted: false,
                path: format!("carve:{}:{}", h.kind.as_str(), h.offset),
            })
            .collect(),
    })
}

fn sanitize_path(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '_' } else { c })
        .collect()
}

fn fs_str(fs: SessionFs) -> &'static str {
    match fs {
        SessionFs::Fat32 => "fat32",
        SessionFs::ExFat => "exfat",
        SessionFs::Ntfs => "ntfs",
        SessionFs::Carve => "carve",
    }
}

fn conf_str(c: Confidence) -> &'static str {
    match c {
        Confidence::Live => "live",
        Confidence::BestEffortGuess => "best-effort",
        Confidence::Carved => "carved",
    }
}

pub fn session_to_text(session: &Session) -> String {
    let mut out = String::new();
    out.push_str(&format!("MDRS-SESSION {SESSION_VERSION}\n"));
    out.push_str(&format!("source-size {}\n", session.source_size));
    out.push_str(&format!("source-sha256 {}\n", session.source_prefix_sha256));
    out.push_str(&format!("entries {}\n", session.entries.len()));
    for e in &session.entries {
        let kind = e.carve_kind.map(|k| k.as_str()).unwrap_or("-");
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            fs_str(e.fs),
            conf_str(e.confidence),
            e.size,
            e.first_cluster,
            e.carve_offset,
            kind,
            if e.is_deleted { 1 } else { 0 },
            sanitize_path(&e.path)
        ));
    }
    out
}

/// Save atomically (temp file + rename), never partially.
pub fn save_session(path: &Path, session: &Session) -> Result<(), SessionError> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, session_to_text(session))?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn parse_u64(s: &str) -> Result<u64, SessionError> {
    s.parse::<u64>()
        .map_err(|_| SessionError::Invalid("bad integer in session"))
}

fn parse_entry(line: &str) -> Result<SessionEntry, SessionError> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() != 8 {
        return Err(SessionError::Invalid("entry field count"));
    }
    let fs = match f[0] {
        "fat32" => SessionFs::Fat32,
        "exfat" => SessionFs::ExFat,
        "ntfs" => SessionFs::Ntfs,
        "carve" => SessionFs::Carve,
        _ => return Err(SessionError::Invalid("entry filesystem")),
    };
    let confidence = match f[1] {
        "live" => Confidence::Live,
        "best-effort" => Confidence::BestEffortGuess,
        "carved" => Confidence::Carved,
        _ => return Err(SessionError::Invalid("entry confidence")),
    };
    // Carve entries are exactly the Carved ones (never Live, never FS files).
    if (fs == SessionFs::Carve) != (confidence == Confidence::Carved) {
        return Err(SessionError::Invalid("entry kind/confidence mismatch"));
    }
    let carve_kind = match f[5] {
        "-" => None,
        "png" => Some(CarveKind::Png),
        "jpeg" => Some(CarveKind::Jpeg),
        "pdf" => Some(CarveKind::Pdf),
        _ => return Err(SessionError::Invalid("entry carve kind")),
    };
    if (fs == SessionFs::Carve) != carve_kind.is_some() {
        return Err(SessionError::Invalid("entry carve kind mismatch"));
    }
    let is_deleted = match f[6] {
        "0" => false,
        "1" => true,
        _ => return Err(SessionError::Invalid("entry deleted flag")),
    };
    let path = f[7];
    if path.is_empty() || path.len() > MAX_PATH_BYTES || path.chars().any(|c| c.is_control()) {
        return Err(SessionError::Invalid("entry path"));
    }
    Ok(SessionEntry {
        fs,
        confidence,
        size: parse_u64(f[2])?,
        first_cluster: parse_u64(f[3])?,
        carve_offset: parse_u64(f[4])?,
        carve_kind,
        is_deleted,
        path: path.to_string(),
    })
}

/// Load and fully validate a session file. Oversized, truncated, or
/// malformed-hostile content is refused, never partially trusted.
pub fn load_session(path: &Path) -> Result<Session, SessionError> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > MAX_SESSION_BYTES {
        return Err(SessionError::Invalid("session file too large"));
    }
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|_| SessionError::Invalid("session is not valid UTF-8"))?;
    parse_session(&text)
}

pub fn parse_session(text: &str) -> Result<Session, SessionError> {
    let mut lines = text.lines();
    let header = lines.next().ok_or(SessionError::Invalid("empty session"))?;
    let version: u32 = header
        .strip_prefix("MDRS-SESSION ")
        .ok_or(SessionError::Invalid("session header"))?
        .parse()
        .map_err(|_| SessionError::Invalid("session header"))?;
    if version != SESSION_VERSION {
        return Err(SessionError::Invalid("unsupported session version"));
    }
    let size_line = lines
        .next()
        .ok_or(SessionError::Invalid("missing source-size"))?;
    let source_size = parse_u64(
        size_line
            .strip_prefix("source-size ")
            .ok_or(SessionError::Invalid("source-size line"))?,
    )?;
    let hash_line = lines
        .next()
        .ok_or(SessionError::Invalid("missing source-sha256"))?;
    let hash = hash_line
        .strip_prefix("source-sha256 ")
        .ok_or(SessionError::Invalid("source-sha256 line"))?;
    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(SessionError::Invalid("source-sha256 value"));
    }
    let count_line = lines
        .next()
        .ok_or(SessionError::Invalid("missing entries count"))?;
    let count = usize::try_from(parse_u64(
        count_line
            .strip_prefix("entries ")
            .ok_or(SessionError::Invalid("entries line"))?,
    )?)
    .map_err(|_| SessionError::Invalid("entries count"))?;
    if count > MAX_SESSION_ENTRIES {
        return Err(SessionError::Invalid("too many session entries"));
    }
    let mut entries = Vec::with_capacity(count);
    for line in lines {
        if line.is_empty() {
            continue;
        }
        entries.push(parse_entry(line)?);
    }
    if entries.len() != count {
        return Err(SessionError::Invalid("entry count mismatch"));
    }
    Ok(Session {
        source_size,
        source_prefix_sha256: hash.to_string(),
        entries,
    })
}

/// Refuse when the session was saved from a different source.
pub fn verify_source(dev: &dyn ReadOnlyDevice, session: &Session) -> Result<(), SessionError> {
    let (size, hash) = source_identity(dev)?;
    if size != session.source_size || hash != session.source_prefix_sha256 {
        return Err(SessionError::SourceMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan_types::ScanResult;
    use mdrs_ports::MemoryDevice;

    fn sample_dev() -> MemoryDevice {
        MemoryDevice::new((0..4096u32).map(|i| i as u8).collect())
    }

    #[test]
    fn session_round_trip() {
        let dev = sample_dev();
        let results = vec![
            ScanResult {
                path: "/LIVE.TXT".into(),
                size: 5,
                first_cluster: 200,
                is_deleted: false,
                confidence: Confidence::Live,
            },
            ScanResult {
                path: "/GONE.TXT".into(),
                size: 5,
                first_cluster: 201,
                is_deleted: true,
                confidence: Confidence::BestEffortGuess,
            },
        ];
        let s = session_from_scan(&dev, SessionFs::Ntfs, &results).unwrap();
        let text = session_to_text(&s);
        assert!(text.starts_with("MDRS-SESSION 1\n"));
        let back = parse_session(&text).unwrap();
        assert_eq!(back, s);
        verify_source(&dev, &back).unwrap();
    }

    #[test]
    fn session_from_carves_round_trip() {
        let dev = sample_dev();
        let hits = vec![crate::carve::CarveResult {
            offset: 512,
            size: 40,
            kind: CarveKind::Png,
        }];
        let s = session_from_carves(&dev, &hits).unwrap();
        let back = parse_session(&session_to_text(&s)).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.entries[0].confidence, Confidence::Carved);
        assert_eq!(back.entries[0].carve_offset, 512);
    }

    #[test]
    fn source_mismatch_refused() {
        let dev = sample_dev();
        let s = session_from_scan(&dev, SessionFs::Fat32, &[]).unwrap();
        let other = MemoryDevice::new(vec![0xAAu8; 4096]);
        assert_eq!(verify_source(&other, &s), Err(SessionError::SourceMismatch));
        let shorter = MemoryDevice::new(vec![0u8; 100]);
        assert_eq!(
            verify_source(&shorter, &s),
            Err(SessionError::SourceMismatch)
        );
    }

    #[test]
    fn corrupted_sessions_rejected() {
        let dev = sample_dev();
        let good = session_to_text(&session_from_scan(&dev, SessionFs::Fat32, &[]).unwrap());
        // Wrong version.
        assert!(parse_session(&good.replace("MDRS-SESSION 1", "MDRS-SESSION 99")).is_err());
        // Truncated (missing header lines).
        assert!(parse_session("MDRS-SESSION 1\n").is_err());
        assert!(parse_session("").is_err());
        // Entry count lying.
        let bad = good.replace("entries 0", "entries 3");
        assert!(parse_session(&bad).is_err());
        // Hostile entry: Live carve, unknown fs, control char in path, huge size.
        let mk = |entry: &str| {
            format!(
                "MDRS-SESSION 1\nsource-size 4096\nsource-sha256 {}\nentries 1\n{entry}\n",
                "a".repeat(64)
            )
        };
        assert!(parse_session(&mk("carve\tlive\t10\t0\t64\tpng\t0\t/carve:64")).is_err());
        assert!(parse_session(&mk("bogus\tlive\t10\t0\t0\t-\t0\t/x")).is_err());
        assert!(parse_session(&mk("fat32\tlive\t10\t0\t0\t-\t0\t/bad\u{0001}path")).is_err());
        assert!(
            parse_session(&mk("fat32\tlive\t99999999999999999999999\t0\t0\t-\t0\t/x")).is_err()
        );
        assert!(parse_session(&mk("fat32\tlive\t10\t0\t0\t-\t2\t/x")).is_err());
        assert!(parse_session(&mk("fat32\tcarved\t10\t0\t0\t-\t0\t/x")).is_err());
    }

    #[test]
    fn oversized_session_file_rejected() {
        let dev = MemoryDevice::new(vec![0u8; 16]);
        let s = session_from_scan(&dev, SessionFs::Fat32, &[]).unwrap();
        let path =
            std::env::temp_dir().join(format!("mdrs-session-big-{}.txt", std::process::id()));
        let mut text = session_to_text(&s);
        text.push_str(&"#".repeat(1024));
        std::fs::write(&path, text).unwrap();
        // Sparse-extend past the 64 MiB cap: load refuses by metadata size.
        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(MAX_SESSION_BYTES + 1).unwrap();
        assert!(matches!(
            load_session(&path),
            Err(SessionError::Invalid("session file too large"))
        ));
        let inflated = session_to_text(&s).replace("entries 0", "entries 100001");
        assert!(parse_session(&inflated).is_err());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn first_cluster_u64_round_trip() {
        let dev = MemoryDevice::new(vec![0u8; 16]);
        let big = (1u64 << 40) + 5;
        let s = session_from_scan(
            &dev,
            SessionFs::Fat32,
            &[ScanResult {
                path: "/x".into(),
                size: 1,
                first_cluster: big,
                is_deleted: false,
                confidence: Confidence::Live,
            }],
        )
        .unwrap();
        let back = parse_session(&session_to_text(&s)).unwrap();
        assert_eq!(back.entries[0].first_cluster, big);
    }

    #[test]
    fn save_and_load_via_file() {
        let dev = sample_dev();
        let s = session_from_scan(&dev, SessionFs::ExFat, &[]).unwrap();
        let path = std::env::temp_dir().join(format!("mdrs-session-{}.txt", std::process::id()));
        save_session(&path, &s).unwrap();
        let back = load_session(&path).unwrap();
        assert_eq!(back, s);
        std::fs::remove_file(&path).ok();
    }
}
