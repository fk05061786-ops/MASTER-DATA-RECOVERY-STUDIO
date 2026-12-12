//! Cooperative cancellation + progress hooks shared by scan, recover,
//! imaging, and carving. Standard library only: a cloneable token wrapping
//! an `Arc<AtomicBool>`, checked between blocks/entries/clusters by the
//! long-running loops. No thread is ever killed; a cancelled operation
//! returns its typed `Cancelled` error with consistent on-disk state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// Cloneable cancellation token. Clones share one flag: cancelling any
/// clone (or the original) is observed by every holder.
#[derive(Debug, Clone)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        CancelToken(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// One progress observation from a long-running operation.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Progress {
    /// Operation stage, e.g. `"imaging"`, `"scan"`, `"recover"`, `"carve"`.
    pub stage: &'static str,
    pub done: u64,
    pub total: u64,
    pub bad_bytes: u64,
}

/// Receiver for progress observations. Closures `FnMut(Progress)` qualify
/// via the blanket impl below.
pub trait ProgressSink {
    fn on_progress(&mut self, progress: Progress);
}

impl<F: FnMut(Progress)> ProgressSink for F {
    fn on_progress(&mut self, progress: Progress) {
        self(progress)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopSink;

impl ProgressSink for NoopSink {
    fn on_progress(&mut self, _progress: Progress) {}
}

/// Bundled cancellation + progress handles for long-running operations.
pub struct Control<'a> {
    pub token: &'a CancelToken,
    pub sink: &'a mut (dyn ProgressSink + 'a),
}

impl<'a> Control<'a> {
    pub fn new(token: &'a CancelToken, sink: &'a mut (dyn ProgressSink + 'a)) -> Self {
        Control { token, sink }
    }
    pub fn cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
    pub fn progress(&mut self, p: Progress) {
        self.sink.on_progress(p);
    }
}

static SIGNAL_TOKEN: OnceLock<CancelToken> = OnceLock::new();

#[cfg(unix)]
extern "C" fn sigint_handler(_sig: i32) {
    if let Some(token) = SIGNAL_TOKEN.get() {
        token.cancel();
    }
}

#[cfg(unix)]
extern "C" {
    fn signal(signum: i32, handler: extern "C" fn(i32)) -> usize;
}

#[cfg(windows)]
extern "system" fn console_ctrl_handler(kind: u32) -> i32 {
    // CTRL_C_EVENT = 0, CTRL_BREAK_EVENT = 1: cancel and claim handled.
    if kind == 0 || kind == 1 {
        if let Some(token) = SIGNAL_TOKEN.get() {
            token.cancel();
        }
        1
    } else {
        0
    }
}

#[cfg(windows)]
extern "system" {
    fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
}

/// Route process Ctrl-C/SIGINT to `token`. No new dependency: Unix via
/// `signal(2)` FFI, Windows via `SetConsoleCtrlHandler` FFI. Other
/// platforms: token still works, handler is a no-op. Idempotent.
pub fn install_ctrlc_handler(token: CancelToken) {
    if SIGNAL_TOKEN.set(token).is_err() {
        return;
    }
    #[cfg(unix)]
    unsafe {
        signal(2, sigint_handler);
    }
    #[cfg(windows)]
    unsafe {
        SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_clone_semantics() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        let clone = token.clone();
        clone.cancel();
        assert!(token.is_cancelled());
        assert!(clone.is_cancelled());
        // A fresh token is independent.
        assert!(!CancelToken::new().is_cancelled());
    }
}
