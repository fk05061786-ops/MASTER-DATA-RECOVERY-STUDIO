//! Read-only destination free-space queries (no filesystem writes).
//!
//! Returns `None` when the platform query fails or is unsupported; callers
//! must treat that as "unknown" and not block the operation.

use std::path::Path;

/// Bytes available to an unprivileged user in `dir`, if queryable.
pub fn available_space_bytes(dir: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        available_space_windows(dir)
    }
    #[cfg(unix)]
    {
        available_space_unix(dir)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = dir;
        None
    }
}

#[cfg(windows)]
fn available_space_windows(dir: &Path) -> Option<u64> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn GetDiskFreeSpaceExW(
            dir_name: *const u16,
            free_bytes_available: *mut u64,
            total_bytes: *mut u64,
            total_free_bytes: *mut u64,
        ) -> i32;
    }

    let mut wide: Vec<u16> = OsStr::new(dir.as_os_str()).encode_wide().collect();
    wide.push(0);
    // Empty string means "current directory" to GetDiskFreeSpaceExW.
    let ptr = if wide.len() == 1 {
        std::ptr::null()
    } else {
        wide.as_ptr()
    };
    let mut free_available: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            ptr,
            &mut free_available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free_available)
}

#[cfg(unix)]
fn available_space_unix(dir: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_dir = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::statvfs(c_dir.as_ptr(), &mut stats) };
    if ok != 0 {
        return None;
    }
    (stats.f_bavail as u64).checked_mul(stats.f_frsize as u64)
}
