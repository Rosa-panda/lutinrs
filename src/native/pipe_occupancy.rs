//! Advisory observations for application-owned Linux/Bionic pipes.
use core::num::NonZeroUsize;
use std::{
    io::{self, PipeReader, PipeWriter},
    os::fd::AsRawFd,
};

const F_GETPIPE_SZ: i32 = 1032;
const F_SETPIPE_SZ: i32 = 1031;

/// Maximum request accepted by this per-pipe API. The kernel decides
/// the final rounded capacity and may apply a smaller system limit.
pub const MAX_APP_PIPE_CAPACITY_REQUEST: usize = 1024 * 1024;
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

/// Request capacity for this app-owned pipe, returning the exact bytes
/// selected by the kernel. This applies to both endpoints and aliases;
/// serialize capacity changes across aliases. It does not write, drain,
/// change blocking flags, or set a system-wide limit. Native refusal
/// (including EPERM or EBUSY) is returned without fallback.
pub fn request_pipe_capacity(
    writer: &mut PipeWriter,
    requested_bytes: NonZeroUsize,
) -> io::Result<NonZeroUsize> {
    if requested_bytes.get() > MAX_APP_PIPE_CAPACITY_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "app pipe capacity request exceeds one MiB",
        ));
    }
    // SAFETY: live owned endpoint, exact command and promoted C int.
    let actual = unsafe {
        fcntl(
            writer.as_raw_fd(),
            F_SETPIPE_SZ,
            requested_bytes.get() as i32,
        )
    };
    if actual < 0 {
        return Err(io::Error::last_os_error());
    }
    let actual = usize::try_from(actual)
        .ok()
        .and_then(NonZeroUsize::new)
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "invalid native pipe capacity")
        })?;
    if actual < requested_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native pipe capacity below request",
        ));
    }
    Ok(actual)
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
    fn bounded_capacity_request_preserves_an_already_queued_record() {
        let (mut reader, mut writer) = io::pipe().unwrap();
        let before = PipeOccupancy::from_writer(&writer).unwrap();
        let oversized = NonZeroUsize::new(MAX_APP_PIPE_CAPACITY_REQUEST + 1).unwrap();
        assert_eq!(
            request_pipe_capacity(&mut writer, oversized)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(PipeOccupancy::from_writer(&writer).unwrap(), before);
        writer.write_all(b"keep").unwrap();
        let actual = request_pipe_capacity(&mut writer, NonZeroUsize::MIN).unwrap();
        assert!(actual <= before.capacity_bytes);
        let observed = PipeOccupancy::from_reader(&reader).unwrap();
        assert_eq!(observed.capacity_bytes, actual);
        assert_eq!(observed.queued_bytes, 4);
        let mut payload = [0_u8; 4];
        reader.read_exact(&mut payload).unwrap();
        assert_eq!(&payload, b"keep");
    }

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
