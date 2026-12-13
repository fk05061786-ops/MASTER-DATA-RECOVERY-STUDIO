//! Tauri 2 bridge for MASTER DATA RECOVERY STUDIO.
//!
//! Step M5.3: only `list_devices` exists. It calls the read-only
//! `mdrs_ports::discovery::discover()` and never opens a device.

use mdrs_ports::discovery::{self, Discovery};
use serde::Serialize;

/// One disk or partition, with untrusted OS strings sanitized.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub size_bytes: Option<u64>,
    pub kind: String,
    pub parent_id: Option<String>,
    pub removable: Option<bool>,
}

fn sanitize(s: &str, max_len: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

fn to_device_infos(disc: &Discovery) -> Vec<DeviceInfo> {
    let mut out = Vec::with_capacity(disc.physical_disks.len() + disc.partitions.len());
    for d in &disc.physical_disks {
        let id = sanitize(&d.id, 128);
        let name = match &d.model {
            Some(m) if !m.trim().is_empty() => format!("{id} ({})", sanitize(m, 128)),
            _ => id.clone(),
        };
        out.push(DeviceInfo {
            id,
            name,
            size_bytes: d.capacity_bytes,
            kind: "disk".to_string(),
            parent_id: None,
            removable: d.removable,
        });
    }
    for p in &disc.partitions {
        let name = match &p.label {
            Some(l) if !l.trim().is_empty() => {
                format!("{} ({})", sanitize(&p.id, 128), sanitize(l, 128))
            }
            _ => sanitize(&p.id, 128),
        };
        out.push(DeviceInfo {
            id: sanitize(&p.id, 128),
            name,
            size_bytes: p.capacity_bytes,
            kind: "partition".to_string(),
            parent_id: Some(sanitize(&p.parent_id, 128)),
            removable: None,
        });
    }
    out
}

/// List physical disks and partitions (read-only discovery, no device opened).
// Private on purpose: a `pub` command at crate root makes tauri-macros emit
// both `#[macro_export] macro_rules! __tauri_command_name_list_devices` and a
// `pub use` of it here, colliding as E0255. `run()` registers the handler.
#[tauri::command]
fn list_devices() -> Result<Vec<DeviceInfo>, String> {
    discovery::discover()
        .map(|disc| to_device_infos(&disc))
        .map_err(|e| format!("discovery failed: {e}"))
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_devices])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdrs_ports::discovery::{Partition, PhysicalDisk};

    #[test]
    fn maps_disks_and_partitions_with_sanitized_names() {
        let disc = Discovery {
            physical_disks: vec![PhysicalDisk {
                id: "sda".into(),
                model: Some("Good\x01Model".into()),
                serial: None,
                capacity_bytes: Some(1000),
                removable: Some(false),
                read_only: None,
            }],
            partitions: vec![Partition {
                id: "sda1".into(),
                parent_id: "sda".into(),
                capacity_bytes: None,
                start_offset_bytes: Some(0),
                partition_number: Some(1),
                partition_type: None,
                label: Some("Data\x07".into()),
            }],
        };
        let v = to_device_infos(&disc);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].kind, "disk");
        assert_eq!(v[0].name, "sda (GoodModel)");
        assert_eq!(v[1].kind, "partition");
        assert_eq!(v[1].name, "sda1 (Data)");
        assert_eq!(v[1].parent_id.as_deref(), Some("sda"));
    }
}
