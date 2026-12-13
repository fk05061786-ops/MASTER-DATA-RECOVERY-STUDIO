//! Tauri application entry point for MDRS.
//! Built only in the Windows CI job; excluded from the Linux workspace gates.

use mdrs_tauri::list_devices;

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_devices])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
