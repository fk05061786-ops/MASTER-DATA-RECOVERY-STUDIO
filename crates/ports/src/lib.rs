//! Ports: the engine only talks to storage through these traits.
//! There is deliberately NO write method anywhere in this crate.

use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum DeviceError {
    OutOfRange { offset: u64, len: usize },
    Io(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::OutOfRange { offset, len } => {
                write!(f, "read out of range: offset {offset}, len {len}")
            }
            DeviceError::Io(m) => write!(f, "io error: {m}"),
        }
    }
}

impl std::error::Error for DeviceError {}

/// Read-only block source (disk, partition or image).
pub trait ReadOnlyDevice {
    fn size(&self) -> u64;
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError>;
}

/// In-memory device for synthetic test images.
pub struct MemoryDevice {
    data: Vec<u8>,
}

impl MemoryDevice {
    pub fn new(data: Vec<u8>) -> Self {
        Self { data }
    }
}

impl ReadOnlyDevice for MemoryDevice {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError> {
        let err = DeviceError::OutOfRange {
            offset,
            len: buf.len(),
        };
        let end = offset.checked_add(buf.len() as u64).ok_or(err)?;
        if end > self.size() {
            return Err(DeviceError::OutOfRange {
                offset,
                len: buf.len(),
            });
        }
        let start = offset as usize;
        buf.copy_from_slice(&self.data[start..start + buf.len()]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_in_range() {
        let d = MemoryDevice::new(vec![1, 2, 3, 4]);
        let mut b = [0u8; 2];
        d.read_at(1, &mut b).unwrap();
        assert_eq!(b, [2, 3]);
    }

    #[test]
    fn rejects_out_of_range() {
        let d = MemoryDevice::new(vec![0; 4]);
        let mut b = [0u8; 2];
        assert!(d.read_at(3, &mut b).is_err());
    }

    #[test]
    fn rejects_offset_overflow() {
        let d = MemoryDevice::new(vec![0; 4]);
        let mut b = [0u8; 2];
        assert!(d.read_at(u64::MAX, &mut b).is_err());
    }
}
