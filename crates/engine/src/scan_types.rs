//! Shared directory-scan result types used by FAT32 and exFAT walkers.

pub const MAX_DEPTH: usize = 16;
pub const MAX_ENTRIES: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Entry is live; content follows the real FAT chain.
    Live,
    /// Entry was deleted; content is a contiguous-cluster guess, NOT verified.
    BestEffortGuess,
    /// Carved signature hit; content is unverified by construction, NOT verified.
    Carved,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ScanResult {
    pub path: String,
    /// u64 not u32: exFAT allows files >4 GiB; FAT32 sizes always fit in u32.
    pub size: u64,
    pub first_cluster: u32,
    pub is_deleted: bool,
    pub confidence: Confidence,
}
