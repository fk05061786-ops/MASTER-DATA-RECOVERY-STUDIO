//! Ports: the engine only talks to storage through these traits.
//! There is deliberately NO write method anywhere in this crate.

pub mod discovery;
pub mod space;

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

/// Read-only file/image-backed device. The file is opened with read access only.
pub struct FileDevice {
    file: std::fs::File,
    size: u64,
}

impl FileDevice {
    pub fn open(path: &std::path::Path) -> Result<Self, DeviceError> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .open(path)
            .map_err(|e| DeviceError::Io(e.to_string()))?;
        let mut size = file
            .metadata()
            .map_err(|e| DeviceError::Io(e.to_string()))?
            .len();
        if size == 0 {
            // Block devices report st_size=0; seek to end for the real capacity.
            use std::io::{Seek, SeekFrom};
            size = file
                .seek(SeekFrom::End(0))
                .map_err(|e| DeviceError::Io(e.to_string()))?;
        }
        Ok(Self { file, size })
    }
}

impl ReadOnlyDevice for FileDevice {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError> {
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or(DeviceError::OutOfRange {
                offset,
                len: buf.len(),
            })?;
        if end > self.size {
            return Err(DeviceError::OutOfRange {
                offset,
                len: buf.len(),
            });
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file
                .read_exact_at(buf, offset)
                .map_err(|e| DeviceError::Io(e.to_string()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            // seek_read may return fewer bytes than requested; loop until filled.
            let mut done = 0usize;
            while done < buf.len() {
                let n = self
                    .file
                    .seek_read(&mut buf[done..], offset + done as u64)
                    .map_err(|e| DeviceError::Io(e.to_string()))?;
                if n == 0 {
                    return Err(DeviceError::Io("unexpected end of file".into()));
                }
                done += n;
            }
            Ok(())
        }
    }
}

/// Read-only view into `[offset, offset+len)` of another device (one partition on a disk).
pub struct WindowDevice {
    inner: Box<dyn ReadOnlyDevice>,
    offset: u64,
    len: u64,
}

impl WindowDevice {
    pub fn new(inner: Box<dyn ReadOnlyDevice>, offset: u64, len: u64) -> Result<Self, DeviceError> {
        let end = offset
            .checked_add(len)
            .ok_or(DeviceError::OutOfRange { offset, len: 0 })?;
        if end > inner.size() {
            return Err(DeviceError::Io(format!(
                "partition window {offset}..{end} exceeds device size {}",
                inner.size()
            )));
        }
        Ok(Self { inner, offset, len })
    }
}

impl ReadOnlyDevice for WindowDevice {
    fn size(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError> {
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or(DeviceError::OutOfRange {
                offset,
                len: buf.len(),
            })?;
        if end > self.len {
            return Err(DeviceError::OutOfRange {
                offset,
                len: buf.len(),
            });
        }
        self.inner.read_at(self.offset + offset, buf)
    }
}

#[cfg(test)]
mod file_tests {
    use super::*;

    #[test]
    fn file_device_reads_and_bounds() {
        let p = std::env::temp_dir().join("mdrs_filedev_test.img");
        std::fs::write(&p, [10u8, 20, 30, 40]).unwrap();
        let d = FileDevice::open(&p).unwrap();
        assert_eq!(d.size(), 4);
        let mut b = [0u8; 2];
        d.read_at(2, &mut b).unwrap();
        assert_eq!(b, [30, 40]);
        assert!(d.read_at(3, &mut b).is_err());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn window_device_reads_slice_and_bounds() {
        let inner = MemoryDevice::new(vec![0, 1, 2, 3, 4, 5, 6, 7]);
        let w = WindowDevice::new(Box::new(inner), 2, 4).unwrap();
        assert_eq!(w.size(), 4);
        let mut b = [0u8; 2];
        w.read_at(0, &mut b).unwrap();
        assert_eq!(b, [2, 3]);
        w.read_at(2, &mut b).unwrap();
        assert_eq!(b, [4, 5]);
        assert!(w.read_at(3, &mut b).is_err());
    }

    #[test]
    fn window_rejects_beyond_inner() {
        let inner = MemoryDevice::new(vec![0; 4]);
        assert!(WindowDevice::new(Box::new(inner), 2, 4).is_err());
    }
}
