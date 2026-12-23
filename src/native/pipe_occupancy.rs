//! Advisory observations for application-owned Linux/Bionic pipes.
use core::num::NonZeroUsize;
use std::{
    io::{self, PipeReader, PipeWriter},
    os::fd::AsRawFd,
};

const F_GETPIPE_SZ: i32 = 1032;
#[cfg(target_os = "android")]
type IoctlCommand = i32;
#[cfg(target_os = "linux")]
type IoctlCommand = core::ffi::c_ulong;
const FIONREAD: IoctlCommand = 0x541b;

#[link(name = "c")]
unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn ioctl(fd: i32, command: IoctlCommand, ...) -> i32;
}

/// Two read-only samples of an app pipe. Capacity and queued bytes are
/// not an atomic pair. Their difference does not guarantee that a write
/// will fit; buffering granularity and other owners may affect progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipeOccupancy {
    pub capacity_bytes: NonZeroUsize,
    pub queued_bytes: usize,
}

impl PipeOccupancy {
    /// Sample without consuming pipe content or changing endpoint flags.
    pub fn from_reader(reader: &PipeReader) -> io::Result<Self> {
        measure(reader)
    }

    /// A producer can observe its queue without owning the read endpoint.
    pub fn from_writer(writer: &PipeWriter) -> io::Result<Self> {
        measure(writer)
    }
}

fn measure(endpoint: &impl AsRawFd) -> io::Result<PipeOccupancy> {
    let fd = endpoint.as_raw_fd();
    // SAFETY: live borrowed descriptor and exact zero-argument fcntl command.
    let capacity = unsafe { fcntl(fd, F_GETPIPE_SZ) };
    if capacity < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut queued = 0_i32;
    // SAFETY: FIONREAD writes a C int to this aligned local slot.
    if unsafe { ioctl(fd, FIONREAD, &mut queued as *mut i32) } != 0 {
        return Err(io::Error::last_os_error());
    }
    decode(capacity, queued)
}

fn decode(capacity: i32, queued: i32) -> io::Result<PipeOccupancy> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "inconsistent native pipe occupancy",
        )
    };
    let capacity_bytes = usize::try_from(capacity)
        .ok()
        .and_then(NonZeroUsize::new)
        .ok_or_else(bad)?;
    let queued_bytes = usize::try_from(queued).map_err(|_| bad())?;
    if queued_bytes > capacity_bytes.get() {
        return Err(bad());
    }
    Ok(PipeOccupancy {
        capacity_bytes,
        queued_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn capacity_and_queued_bytes_are_distinct_and_do_not_consume() {
        let (mut reader, mut writer) = io::pipe().unwrap();
        let blank = PipeOccupancy::from_writer(&writer).unwrap();
        assert_eq!(blank.queued_bytes, 0);
        assert_eq!(PipeOccupancy::from_reader(&reader).unwrap(), blank);
        writer.write_all(b"queue").unwrap();
        let filled = PipeOccupancy::from_reader(&reader).unwrap();
        assert_eq!(filled.queued_bytes, 5);
        assert_eq!(filled.capacity_bytes, blank.capacity_bytes);
        assert_eq!(PipeOccupancy::from_writer(&writer).unwrap(), filled);
        let mut first = [0_u8; 2];
        reader.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"qu");
        assert_eq!(PipeOccupancy::from_writer(&writer).unwrap().queued_bytes, 3);
        let mut rest = [0_u8; 3];
        reader.read_exact(&mut rest).unwrap();
        assert_eq!(&rest, b"eue");
        assert_eq!(PipeOccupancy::from_reader(&reader).unwrap(), blank);
    }

    #[test]
    fn rejects_zero_negative_and_inconsistent_samples() {
        assert_eq!(decode(64, 64).unwrap().queued_bytes, 64);
        for (capacity, queued) in [(0, 0), (-1, 0), (8, -1), (8, 9)] {
            assert_eq!(
                decode(capacity, queued).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
