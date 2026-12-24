//! Fixed scratch helpers for small, app-owned Linux procfs records.
use std::io::{self, Read};

/// The caller leaves one byte beyond its record budget to detect overflow.
pub(super) fn read_record(mut source: impl Read, buffer: &mut [u8]) -> io::Result<&[u8]> {
    let mut size = 0;
    while size < buffer.len() {
        match source.read(&mut buffer[size..]) {
            Ok(0) => return Ok(&buffer[..size]),
            Ok(count) => size += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "small procfs record exceeded budget"))
}

pub(super) fn decimal(field: &[u8]) -> Option<u64> {
    field.iter().try_fold(0_u64, |current, &byte| {
        if !byte.is_ascii_digit() { return None; }
        current.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
    })
}

#[cfg(test)]
#[test]
fn rejects_overflowing_small_record_without_reading_past_buffer() {
    let mut scratch = [0; 8];
    assert_eq!(read_record(&b"12 34\n"[..], &mut scratch).unwrap(), b"12 34\n");
    assert_eq!(read_record(&b"12345678"[..], &mut scratch).unwrap_err().kind(), io::ErrorKind::InvalidData);
}
