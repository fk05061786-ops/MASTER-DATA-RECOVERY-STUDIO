//! Windows discovery via CreateFileW + DeviceIoControl (read-only IOCTLs).
//! Opens each `\\.\PhysicalDriveN` with GENERIC_READ only — never GENERIC_WRITE.
//! When that open is denied (ERROR_ACCESS_DENIED for a non-elevated user),
//! discovery retries with a zero-access query-only handle: it cannot read or
//! write sectors (so scanning a physical drive still needs elevation), but
//! the descriptor/layout IOCTLs below work on it, so the drive still lists.

use super::{Discovery, DiscoveryError, Partition, PhysicalDisk};
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, DRIVE_LAYOUT_INFORMATION_EX,
    GET_LENGTH_INFORMATION, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_GET_LENGTH_INFO,
    IOCTL_STORAGE_QUERY_PROPERTY, PARTITION_INFORMATION_EX, PARTITION_STYLE_GPT,
    PARTITION_STYLE_MBR, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::IO::DeviceIoControl;

const GENERIC_READ: u32 = 0x8000_0000;
const MAX_PROBE_DRIVES: u32 = 32;
const DESCRIPTOR_BUF: usize = 4096;
const LAYOUT_BUF: usize = 64 * 1024;

pub(crate) fn discover() -> Result<Discovery, DiscoveryError> {
    let mut disks = Vec::new();
    let mut partitions = Vec::new();

    for n in 0..MAX_PROBE_DRIVES {
        let id = format!("PhysicalDrive{n}");
        // Prefer a GENERIC_READ handle; fall back to a zero-access handle so
        // drives still enumerate for non-elevated users (see module docs).
        // Absent drives fail both opens (ERROR_FILE_NOT_FOUND) and are skipped.
        let Some(handle) =\r\n            (unsafe { open_drive(&id, GENERIC_READ) }).or_else(|| unsafe { open_drive(&id, 0) })
        else {
            continue;
        };
        let _guard = Handle(handle);

        let capacity_bytes = unsafe { query_length(handle) };
        let (model, serial, removable) = unsafe { query_descriptor(handle) };
        disks.push(PhysicalDisk {
            id: id.clone(),
            model,
            serial,
            capacity_bytes,
            removable,
            read_only: None,
        });

        if let Some(parts) = unsafe { query_layout(handle, &id) } {
            partitions.extend(parts);
        }
    }

    Ok(Discovery {
        physical_disks: disks,
        partitions,
    })
}

unsafe fn open_drive(id: &str, access: u32) -> Option<HANDLE> {
    let path: Vec<u16> = format!(r"\\.\{id}").encode_utf16().chain(Some(0)).collect();
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

unsafe fn query_length(h: HANDLE) -> Option<u64> {
    let mut info: GET_LENGTH_INFORMATION = std::mem::zeroed();
    let mut returned = 0u32;
    DeviceIoControl(
        h,
        IOCTL_DISK_GET_LENGTH_INFO,
        None,
        0,
        Some(&mut info as *mut _ as *mut c_void),
        std::mem::size_of::<GET_LENGTH_INFORMATION>() as u32,
        Some(&mut returned),
        None,
    )
    .ok()?;
    Some(info.Length as u64)
}

unsafe fn query_descriptor(h: HANDLE) -> (Option<String>, Option<String>, Option<bool>) {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..std::mem::zeroed()
    };
    let mut buf = vec![0u8; DESCRIPTOR_BUF];
    let mut returned = 0u32;
    if DeviceIoControl(
        h,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query as *const _ as *const c_void),
        std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
        Some(buf.as_mut_ptr() as *mut c_void),
        buf.len() as u32,
        Some(&mut returned),
        None,
    )
    .is_err()
    {
        return (None, None, None);
    }
    let buf = &buf[..returned as usize];
    if buf.len() < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return (None, None, None);
    }
    let desc = &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
    (
        descriptor_string(buf, desc.ProductIdOffset),
        descriptor_string(buf, desc.SerialNumberOffset),
        Some(desc.RemovableMedia != 0),
    )
}

fn descriptor_string(buf: &[u8], offset: u32) -> Option<String> {
    if offset == 0 {
        return None;
    }
    let start = offset as usize;
    let rest = buf.get(start..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let s = String::from_utf8_lossy(&rest[..end]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

unsafe fn query_layout(h: HANDLE, disk_id: &str) -> Option<Vec<Partition>> {
    let mut buf = vec![0u8; LAYOUT_BUF];
    let mut returned = 0u32;
    DeviceIoControl(
        h,
        IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
        None,
        0,
        Some(buf.as_mut_ptr() as *mut c_void),
        buf.len() as u32,
        Some(&mut returned),
        None,
    )
    .ok()?;
    if (returned as usize) < std::mem::size_of::<DRIVE_LAYOUT_INFORMATION_EX>() {
        return None;
    }
    let base = buf.as_ptr() as *const DRIVE_LAYOUT_INFORMATION_EX;
    let count = (*base).PartitionCount as usize;
    let entry_ptr = std::ptr::addr_of!((*base).PartitionEntry) as *const PARTITION_INFORMATION_EX;
    let mut out = Vec::new();
    for i in 0..count {
        let e = *entry_ptr.add(i);
        // Style 0 = MBR, 1 = GPT (PARTITION_STYLE_* constants).
        let (ptype, label) = if e.PartitionStyle == PARTITION_STYLE_GPT {
            let gpt = e.Anonymous.Gpt;
            let name: String = gpt
                .Name
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| char::from_u32(c as u32))
                .flatten()
                .collect();
            (
                Some(format_guid(&gpt.PartitionType)),
                (!name.is_empty()).then_some(name),
            )
        } else if e.PartitionStyle == PARTITION_STYLE_MBR {
            (
                Some(format!("0x{:02X}", e.Anonymous.Mbr.PartitionType)),
                None,
            )
        } else {
            (None, None)
        };
        out.push(Partition {
            id: format!("{disk_id}:{}", e.PartitionNumber),
            parent_id: disk_id.to_string(),
            capacity_bytes: Some(e.PartitionLength as u64),
            start_offset_bytes: Some(e.StartingOffset as u64),
            partition_number: Some(e.PartitionNumber),
            partition_type: ptype,
            label,
        });
    }
    Some(out)
}

// windows-core 0.101 GUID has no Display; format the standard 8-4-4-4-12 form.
fn format_guid(g: &windows::core::GUID) -> String {
    let d = g.data4;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

// Cross-check-only: no runtime tests on non-Windows hosts; compile gate is
// `cargo check --target x86_64-pc-windows-msvc`.
