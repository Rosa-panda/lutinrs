//! Hold one ordinary app descriptor as a positive destination for rare fd-0
//! fence normalization. Touch only newly owned descriptors; never change process-global flags.
use std::{
    fs::File,
    io,
    os::fd::{AsRawFd, OwnedFd},
};

const O_CLOEXEC: i32 = 0x80000;
#[link(name = "c")]
unsafe extern "C" {
    fn dup3(source: i32, target: i32, flags: i32) -> i32;
}

pub(super) fn reserve_positive() -> io::Result<OwnedFd> {
    let fd: OwnedFd = File::open("/dev/null")?.into();
    if fd.as_raw_fd() == 0 {
        fd.try_clone()
    } else {
        Ok(fd)
    }
}

pub(super) fn normalize(fd: OwnedFd, spare: &mut Option<OwnedFd>) -> io::Result<OwnedFd> {
    if fd.as_raw_fd() != 0 {
        return Ok(fd);
    }
    let target = spare
        .as_ref()
        .filter(|target| target.as_raw_fd() > 0)
        .ok_or_else(|| io::Error::other("missing positive fence descriptor reserve"))?;
    // SAFETY: both descriptors are distinctly owned here. On success the
    // existing target descriptor number stays open, now representing the
    // same sync file. Its OwnedFd remains the unique Rust owner.
    loop {
        if unsafe { dup3(fd.as_raw_fd(), target.as_raw_fd(), O_CLOEXEC) } >= 0 {
            return spare
                .take()
                .ok_or_else(|| io::Error::other("missing normalized fence"));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
