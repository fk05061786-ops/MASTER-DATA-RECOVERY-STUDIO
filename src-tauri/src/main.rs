//! Tauri application entry point for MDRS.
//! Built only in the Windows CI job; excluded from the Linux workspace gates.

fn main() {
    mdrs_tauri::run();
}
