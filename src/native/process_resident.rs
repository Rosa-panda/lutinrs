//! Low-overhead own-process memory estimate; not smaps accuracy.
use super::{small_proc::{decimal, read_record}, NativePageSize};
use std::{fs::File, io};

/// Linux statm's approximate resident bytes and complete virtual size.
/// Resident is neither PSS, private heap usage, nor a leak diagnosis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessResidentEstimate {
    pub resident_bytes: u64,
    pub virtual_bytes: u64,
}

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid own-process statm record")
}

fn decode_statm(bytes: &[u8], page_bytes: u64) -> io::Result<ProcessResidentEstimate> {
    let mut fields = bytes.split(u8::is_ascii_whitespace).filter(|field| !field.is_empty());
    let mut next = || fields.next().and_then(decimal).ok_or_else(malformed);
    let virtual_pages = next()?;
    let resident_pages = next()?;
    // The stable Linux record has seven columns. Validate the remaining
    // shape without reporting its deprecated or approximate statistics.
    for _ in 0..5 { next()?; }
    if fields.next().is_some() || !page_bytes.is_power_of_two() { return Err(malformed()); }
    Ok(ProcessResidentEstimate {
        resident_bytes: resident_pages.checked_mul(page_bytes).ok_or_else(malformed)?,
        virtual_bytes: virtual_pages.checked_mul(page_bytes).ok_or_else(malformed)?,
    })
}

impl ProcessResidentEstimate {
    /// Read only this process's statm and scale by its current libc page
    /// size. No arbitrary PID, file name, memory walk, or configuration
    /// change. Use `ProcessMemorySnapshot` when smaps detail is needed.
    pub fn snapshot() -> io::Result<Self> {
        let size = NativePageSize::current()?.bytes() as u64;
        let mut buffer = [0_u8; 161];
        let data = read_record(File::open("/proc/self/statm")?, &mut buffer)?;
        decode_statm(data, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statm_scales_current_pages_and_rejects_shape_overflow() {
        assert_eq!(decode_statm(b"5 3 1 0 0 2 0\n", 16 * 1024).unwrap(), ProcessResidentEstimate {
            resident_bytes: 49152, virtual_bytes: 81920,
        });
        for invalid in [b"5 3".as_slice(), b"5 3 1 0 0 2 0 9", b"5 -3 1 0 0 2 0", b"18446744073709551615 3 0 0 0 0 0"] {
            assert_eq!(decode_statm(invalid, 4096).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn reads_live_own_process_statm_without_requesting_smaps() {
        let estimate = ProcessResidentEstimate::snapshot().unwrap();
        assert!(estimate.resident_bytes > 0);
        assert!(estimate.virtual_bytes >= estimate.resident_bytes);
    }
}
