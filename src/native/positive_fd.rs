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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
        process::{Command, Stdio},
    };

    unsafe extern "C" {
        fn close(fd: i32) -> i32;
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }

    #[test]
    fn moves_private_descriptor_zero_to_positive_cloexec_owner() {
        const CHILD: &str = "LUTINRS_POSITIVE_FD_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "native::positive_fd::tests::moves_private_descriptor_zero_to_positive_cloexec_owner",
                    "--test-threads=1",
                ])
                .env(CHILD, "1")
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        let mut spare = Some(reserve_positive().unwrap());
        let expected = spare.as_ref().unwrap().as_raw_fd();
        // SAFETY: only the spawned single-test child closes its own disposable
        // /dev/null stdin. The test runner and every other process keep theirs.
        assert_eq!(unsafe { close(0) }, 0);
        let (source, mut peer) = UnixStream::pair().unwrap();
        assert_eq!(source.as_raw_fd(), 0);
        let moved = normalize(source.into(), &mut spare).unwrap();
        assert_eq!(moved.as_raw_fd(), expected);
        assert!(moved.as_raw_fd() > 0 && spare.is_none());
        // SAFETY: F_GETFD (1) takes no variadic arguments; the descriptor lives.
        assert_eq!(unsafe { fcntl(moved.as_raw_fd(), 1) }, 1);
        let mut recovered: UnixStream = moved.into();
        recovered
            .set_read_timeout(Some(std::time::Duration::from_secs(1)))
            .unwrap();
        peer.write_all(b"fd").unwrap();
        let mut data = [0_u8; 2];
        recovered.read_exact(&mut data).unwrap();
        assert_eq!(&data, b"fd");
        // SAFETY: checking, not mutating, the old descriptor number.
        assert_eq!(unsafe { fcntl(0, 1) }, -1);
    }
}
