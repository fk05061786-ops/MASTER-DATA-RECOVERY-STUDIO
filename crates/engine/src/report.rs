//! Recovery report: one plain-text line per recovered file.
//!
//! Format v1 (LF lines, tab-separated, never any file contents):
//! ```text
//! MDRS-REPORT 1
//! <source path>\t<output path>\t<size>\t<sha256-of-output|->\t<label>\t<error|->
//! ```
//! Labels are `LIVE`, `BEST-EFFORT UNVERIFIED`, or `CARVED UNVERIFIED` —
//! deleted and carved results are never labelled verified. Names and error
//! strings are sanitized (control characters become `_`) before writing.

use crate::imaging::Sha256;
use crate::scan_types::Confidence;
use std::fmt;
use std::io::Read;
use std::path::Path;

const MAX_REPORT_BYTES: u64 = 16 << 20;
const MAX_REPORT_ENTRIES: usize = 100_000;
const MAX_FIELD_BYTES: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum ReportError {
    Io(String),
    Invalid(&'static str),
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReportError::Io(m) => write!(f, "io: {m}"),
            ReportError::Invalid(w) => write!(f, "invalid report: {w}"),
        }
    }
}

impl std::error::Error for ReportError {}

impl From<std::io::Error> for ReportError {
    fn from(e: std::io::Error) -> Self {
        ReportError::Io(e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ReportEntry {
    pub source_path: String,
    pub output_path: String,
    pub size: u64,
    /// Hex SHA-256 of the output file, or "-" when no output was produced.
    pub sha256: String,
    /// `LIVE`, `BEST-EFFORT UNVERIFIED`, or `CARVED UNVERIFIED`.
    pub label: &'static str,
    pub error: Option<String>,
}

pub fn confidence_label(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Live => "LIVE",
        Confidence::BestEffortGuess => "BEST-EFFORT UNVERIFIED",
        Confidence::Carved => "CARVED UNVERIFIED",
    }
}

pub fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '_' } else { c })
        .collect()
}

/// Streaming SHA-256 of a file's contents (hex).
pub fn sha256_of_file(path: &Path) -> Result<String, ReportError> {
    let mut file = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let mut hex = String::with_capacity(64);
    for b in h.finalize() {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

fn entry_line(e: &ReportEntry) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}",
        sanitize(&e.source_path),
        sanitize(&e.output_path),
        e.size,
        if e.sha256.is_empty() {
            "-".to_string()
        } else {
            e.sha256.clone()
        },
        e.label,
        e.error
            .as_deref()
            .map(sanitize)
            .unwrap_or_else(|| "-".into())
    )
}

/// Append one entry to the report at `path` (creating it), atomically
/// rewriting via temp+rename. A malformed existing report is refused
/// rather than overwritten.
pub fn append_report(path: &Path, entry: &ReportEntry) -> Result<(), ReportError> {
    let mut entries: Vec<ReportEntry> = Vec::new();
    if path.exists() {
        let len = std::fs::metadata(path)?.len();
        if len > MAX_REPORT_BYTES {
            return Err(ReportError::Invalid("report too large"));
        }
        let text = std::fs::read_to_string(path)
            .map_err(|_| ReportError::Invalid("report is not valid UTF-8"))?;
        entries = parse_report(&text)?;
    }
    if entries.len() >= MAX_REPORT_ENTRIES {
        return Err(ReportError::Invalid("too many report entries"));
    }
    entries.push(entry.clone());
    save_report(path, &entries)
}

fn save_report(path: &Path, entries: &[ReportEntry]) -> Result<(), ReportError> {
    let mut text = String::from("MDRS-REPORT 1\n");
    for e in entries {
        text.push_str(&entry_line(e));
        text.push('\n');
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn parse_report(text: &str) -> Result<Vec<ReportEntry>, ReportError> {
    let mut lines = text.lines();
    let header = lines.next().ok_or(ReportError::Invalid("empty report"))?;
    if header != "MDRS-REPORT 1" {
        return Err(ReportError::Invalid("report header"));
    }
    let mut out = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 6 {
            return Err(ReportError::Invalid("report entry fields"));
        }
        for field in &f {
            if field.len() > MAX_FIELD_BYTES || field.chars().any(|c| c.is_control()) {
                return Err(ReportError::Invalid("report field"));
            }
        }
        let label = match f[4] {
            "LIVE" => "LIVE",
            "BEST-EFFORT UNVERIFIED" => "BEST-EFFORT UNVERIFIED",
            "CARVED UNVERIFIED" => "CARVED UNVERIFIED",
            _ => return Err(ReportError::Invalid("report label")),
        };
        let size: u64 = f[2]
            .parse()
            .map_err(|_| ReportError::Invalid("report size"))?;
        if f[3] != "-" && (f[3].len() != 64 || !f[3].chars().all(|c| c.is_ascii_hexdigit())) {
            return Err(ReportError::Invalid("report sha256"));
        }
        out.push(ReportEntry {
            source_path: f[0].to_string(),
            output_path: f[1].to_string(),
            size,
            sha256: if f[3] == "-" {
                String::new()
            } else {
                f[3].to_string()
            },
            label,
            error: if f[5] == "-" {
                None
            } else {
                Some(f[5].to_string())
            },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mdrs-report-{tag}-{}.txt", std::process::id()))
    }

    #[test]
    fn sha256_of_file_matches_known_vector() {
        let path = tmp("sha");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_of_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn sha256_of_file_crosscheck_generated_fixtures() {
        // Generated fixture on disk (1,000,000 x 'a') must hash, via the
        // streaming file path, to the known NIST vector — and agree with
        // the in-memory implementation.
        let path = tmp("sha-million");
        std::fs::write(&path, vec![b'a'; 1_000_000]).unwrap();
        let digest = sha256_of_file(&path).unwrap();
        assert_eq!(
            digest,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert_eq!(digest, crate::imaging::sha256_hex(&vec![b'a'; 1_000_000]));
        std::fs::remove_file(&path).ok();

        // Small generated fixture with a known hash ("hello").
        let path = tmp("sha-hello");
        std::fs::write(&path, b"hello").unwrap();
        assert_eq!(
            sha256_of_file(&path).unwrap(),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn append_and_labels_and_sanitize() {
        let path = tmp("append");
        let _ = std::fs::remove_file(&path);
        append_report(
            &path,
            &ReportEntry {
                source_path: "/LIVE.TXT".into(),
                output_path: "/out/live.bin".into(),
                size: 5,
                sha256: "a".repeat(64),
                label: confidence_label(Confidence::Live),
                error: None,
            },
        )
        .unwrap();
        append_report(
            &path,
            &ReportEntry {
                source_path: "/bad\tpath\nname".into(),
                output_path: "/out/gone.bin".into(),
                size: 0,
                sha256: String::new(),
                label: confidence_label(Confidence::BestEffortGuess),
                error: Some("boom\tat\nme".into()),
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("MDRS-REPORT 1\n"));
        assert!(text.contains("LIVE"), "{text}");
        assert!(text.contains("BEST-EFFORT UNVERIFIED"), "{text}");
        assert!(text.contains("/bad_path_name"), "{text}");
        // Tabs are field separators (5 per entry line); control chars inside
        // fields must have been sanitized away.
        for line in text.lines().skip(1) {
            assert_eq!(line.split('\t').count(), 6, "{line:?}");
            assert!(!line.contains('\r'), "{line:?}");
        }
        let parsed = parse_report(&text).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].label, "LIVE");
        assert_eq!(parsed[1].label, "BEST-EFFORT UNVERIFIED");
        assert_eq!(parsed[1].error.as_deref(), Some("boom_at_me"));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn malformed_existing_report_refused() {
        let path = tmp("bad");
        std::fs::write(&path, "not a report\n").unwrap();
        let e = ReportEntry {
            source_path: "/x".into(),
            output_path: "/y".into(),
            size: 0,
            sha256: String::new(),
            label: "LIVE",
            error: None,
        };
        assert!(append_report(&path, &e).is_err());
        // File untouched.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not a report\n");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn small_stack_thread_survives_hash_and_append() {
        // Regression guard for the Windows 1 MiB stack overflow: both
        // operations must fit a 512 KiB thread stack (all large buffers
        // heap-allocated). A stack-resident 1 MiB buffer aborts here.
        let data_path = tmp("smallstack-data");
        let report_path = tmp("smallstack-report");
        let payload = vec![0x5Au8; (2 << 20) + 123];
        std::fs::write(&data_path, &payload).unwrap();
        let _ = std::fs::remove_file(&report_path);
        let data_path2 = data_path.clone();
        let report_path2 = report_path.clone();
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || -> Result<String, String> {
                let digest = sha256_of_file(&data_path2).map_err(|e| e.to_string())?;
                append_report(
                    &report_path2,
                    &ReportEntry {
                        source_path: "/BIG.BIN".into(),
                        output_path: "/out/big.bin".into(),
                        size: payload.len() as u64,
                        sha256: digest.clone(),
                        label: confidence_label(Confidence::Live),
                        error: None,
                    },
                )
                .map_err(|e| e.to_string())?;
                Ok(digest)
            })
            .expect("spawn small-stack thread");
        let digest = handle.join().expect("small-stack thread panicked").unwrap();
        assert_eq!(digest.len(), 64);
        let text = std::fs::read_to_string(&report_path).unwrap();
        assert!(text.contains(&digest), "{text}");
        assert!(text.contains("\tLIVE\t"), "{text}");
        std::fs::remove_file(&data_path).ok();
        std::fs::remove_file(&report_path).ok();
    }

    #[test]
    fn carved_label_never_verified_wording() {
        assert_eq!(confidence_label(Confidence::Carved), "CARVED UNVERIFIED");
        assert_eq!(
            confidence_label(Confidence::BestEffortGuess),
            "BEST-EFFORT UNVERIFIED"
        );
    }
}
