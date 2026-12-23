//! Unnamed app-owned Unix channel for one descriptor per message.
//! No public address, foreign peer discovery, or implicit blocking.
use super::fence_wait::{read_or_terminal_once, wait_until_ready};
use core::{ffi::c_void, mem::size_of, ptr};
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    time::{Duration, Instant},
};

const AF_UNIX: i32 = 1;
const SOCK_SEQPACKET: i32 = 5;
const SOCK_CLOEXEC: i32 = 0x80000;
const SOCK_NONBLOCK: i32 = 0x800;
const SOL_SOCKET: i32 = 1;
const SCM_RIGHTS: i32 = 1;
const MSG_DONTWAIT: i32 = 0x40;
const MSG_NOSIGNAL: i32 = 0x4000;
const MSG_CMSG_CLOEXEC: i32 = 0x4000_0000;
const MSG_TRUNC: i32 = 0x20;
const MSG_CTRUNC: i32 = 0x08;
const MARKER: u8 = b'F';

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}
#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    name_len: u32,
    iov: *mut IoVec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CMsgHdr {
    len: usize,
    level: i32,
    kind: i32,
}
const fn align(len: usize) -> usize {
    let mask = size_of::<usize>() - 1;
    (len + mask) & !mask
}
const HEADER: usize = align(size_of::<CMsgHdr>());
const RIGHTS_LEN: usize = HEADER + size_of::<i32>();
const RIGHTS_SPACE: usize = align(RIGHTS_LEN);

#[link(name = "c")]
unsafe extern "C" {
    fn socketpair(domain: i32, kind: i32, protocol: i32, pair: *mut i32) -> i32;
    fn sendmsg(fd: i32, msg: *const MsgHdr, flags: i32) -> isize;
    fn recvmsg(fd: i32, msg: *mut MsgHdr, flags: i32) -> isize;
}
fn message(vector: &mut IoVec, control: &mut [usize], len: usize) -> MsgHdr {
    MsgHdr {
        name: ptr::null_mut(),
        name_len: 0,
        iov: vector,
        iov_len: 1,
        control: control.as_mut_ptr().cast(),
        control_len: len,
        flags: 0,
    }
}

/// Owning sender and receiver are created together and remain app-local.
pub struct AppFdSender(OwnedFd);
pub struct AppFdReceiver(OwnedFd);

#[derive(Debug)]
pub enum ReceivedAppFd {
    WouldBlock,
    Closed,
    Descriptor(OwnedFd),
}

/// Create a close-on-exec, nonblocking, unnamed Unix descriptor pair.
pub fn app_fd_channel() -> io::Result<(AppFdSender, AppFdReceiver)> {
    let (send, receive) = owned_packet_pair()?;
    Ok((AppFdSender(send), AppFdReceiver(receive)))
}

pub(super) fn owned_packet_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [-1_i32; 2];
    // SAFETY: two writable descriptor slots; success transfers both owners.
    if unsafe {
        socketpair(
            AF_UNIX,
            SOCK_SEQPACKET | SOCK_NONBLOCK | SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe {
        (
            OwnedFd::from_raw_fd(fds[0]),
            OwnedFd::from_raw_fd(fds[1]),
        )
    })
}

impl AppFdSender {
    /// Transfer a duplicate of one already-owned application capability.
    /// The sender's FD is not consumed; the peer receives the same open
    /// file description (including shared offsets/status). WouldBlock is
    /// returned as an ordinary io::Error without queuing a partial record.
    pub fn send(&self, fd: BorrowedFd<'_>) -> io::Result<()> {
        let mut byte = [MARKER];
        let mut iov = IoVec {
            base: byte.as_mut_ptr().cast(),
            len: 1,
        };
        let mut control = [0_usize; RIGHTS_SPACE / size_of::<usize>()];
        let msg = message(&mut iov, &mut control, RIGHTS_SPACE);
        // SAFETY: alignment matches CMSG_ALIGN and the exact header plus
        // single fd are fully contained in the stack control storage.
        unsafe {
            msg.control.cast::<CMsgHdr>().write(CMsgHdr {
                len: RIGHTS_LEN,
                level: SOL_SOCKET,
                kind: SCM_RIGHTS,
            });
            msg.control
                .cast::<u8>()
                .add(HEADER)
                .cast::<i32>()
                .write(fd.as_raw_fd());
        }
        // SAFETY: message/iov/control are live for the synchronous call.
        let sent = unsafe { sendmsg(self.0.as_raw_fd(), &msg, MSG_NOSIGNAL | MSG_DONTWAIT) };
        match sent {
            1 => Ok(()),
            n if n < 0 => Err(io::Error::last_os_error()),
            _ => Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "incomplete app fd record",
            )),
        }
    }
}

impl AppFdReceiver {
    /// A duplicate for readiness registration only. Use receive on the owner.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.as_fd().try_clone_to_owned()
    }

    /// Wait on this private channel for a single owned descriptor.
    /// The deadline uses monotonic time and is not extended by EINTR.
    /// A timeout is WouldBlock, and a drained peer closure is Closed
    /// even if POLLIN and POLLHUP arrived together for the last record.
    /// Use positive timeouts only on a worker, not on Android's main
    /// or real-time audio callback thread.
    pub fn receive_with_timeout(&mut self, timeout: Duration) -> io::Result<ReceivedAppFd> {
        let mut received = None;
        wait_until_ready(timeout, Instant::now, |timeout_ms| {
            if !read_or_terminal_once(self.0.as_fd(), timeout_ms)? {
                return Ok(false);
            }
            match self.receive()? {
                ReceivedAppFd::WouldBlock => Ok(false),
                event => {
                    received = Some(event);
                    Ok(true)
                }
            }
        })?;
        Ok(received.unwrap_or(ReceivedAppFd::WouldBlock))
    }

    /// Receive exactly one capability. Returned descriptors are atomically
    /// close-on-exec; malformed/truncated records never publish a descriptor.
    pub fn receive(&mut self) -> io::Result<ReceivedAppFd> {
        let mut byte = [0_u8];
        let mut iov = IoVec {
            base: byte.as_mut_ptr().cast(),
            len: 1,
        };
        // Bounded control storage. On truncation Linux closes the excess;
        // we still consume and close any descriptor that did fit.
        let mut control = [0_usize; 8];
        let cap = size_of::<[usize; 8]>();
        let mut msg = message(&mut iov, &mut control, cap);
        // SAFETY: writable message, one byte and aligned control storage
        // stay live for this synchronous, nonblocking receive.
        // The poll duplicate shares status flags. Request nonblocking for
        // this call even if those flags were changed through a duplicate.
        let len = unsafe {
            recvmsg(
                self.0.as_raw_fd(),
                &mut msg,
                MSG_CMSG_CLOEXEC | MSG_DONTWAIT,
            )
        };
        if len < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(ReceivedAppFd::WouldBlock)
            } else {
                Err(error)
            };
        }
        if len == 0 && msg.control_len == 0 && msg.flags & (MSG_CTRUNC | MSG_TRUNC) == 0 {
            return Ok(ReceivedAppFd::Closed);
        }

        let mut received = None;
        let mut valid = len == 1
            && byte == [MARKER]
            && msg.control_len <= cap
            && msg.flags & (MSG_CTRUNC | MSG_TRUNC) == 0;
        let limit = msg.control_len.min(cap);
        let mut i = 0;
        while limit - i >= HEADER {
            // SAFETY: offset is aligned and enough bytes remain. The kernel
            // produces these headers in the app's own ancillary buffer.
            let head = unsafe { msg.control.cast::<u8>().add(i).cast::<CMsgHdr>().read() };
            if head.len < HEADER || head.len > limit - i {
                valid = false;
                break;
            }
            if head.level == SOL_SOCKET && head.kind == SCM_RIGHTS {
                let payload = head.len - HEADER;
                valid &= payload == size_of::<i32>() && received.is_none();
                for j in (0..payload / size_of::<i32>()).map(|n| n * size_of::<i32>()) {
                    // SAFETY: kernel installed each delivered rights fd and
                    // transferred its ownership, within validated bounds.
                    let fd = unsafe {
                        msg.control
                            .cast::<u8>()
                            .add(i + HEADER + j)
                            .cast::<i32>()
                            .read()
                    };
                    if fd < 0 {
                        valid = false;
                        continue;
                    }
                    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
                    if received.is_none() {
                        received = Some(owned);
                    }
                }
            } else {
                valid = false;
            }
            let next = i + align(head.len);
            if next > limit {
                if i + head.len != limit {
                    valid = false;
                }
                break;
            }
            i = next;
        }
        if valid {
            if let Some(fd) = received {
                return Ok(ReceivedAppFd::Descriptor(fd));
            }
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid app fd record",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };

    #[test]
    fn bounded_receive_drains_one_record_before_reporting_peer_closure() {
        let (sender, mut receiver) = app_fd_channel().unwrap();
        assert!(matches!(
            receiver.receive_with_timeout(Duration::ZERO).unwrap(),
            ReceivedAppFd::WouldBlock
        ));
        // The sender stays live and cannot queue a record until this
        // call returns, so positive timeout is distinct from closed.
        assert!(matches!(
            receiver.receive_with_timeout(Duration::from_millis(15)).unwrap(),
            ReceivedAppFd::WouldBlock
        ));
        let (offered, mut peer) = UnixStream::pair().unwrap();
        sender.send(offered.as_fd()).unwrap();
        drop(offered);
        drop(sender);
        let ReceivedAppFd::Descriptor(fd) = receiver
            .receive_with_timeout(Duration::from_millis(200))
            .unwrap()
        else {
            panic!("queued fd was mistaken for EOF");
        };
        let mut imported = UnixStream::from(fd);
        imported.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        peer.write_all(b"ready").unwrap();
        let mut bytes = [0; 5];
        imported.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ready");
        assert!(matches!(
            receiver.receive_with_timeout(Duration::ZERO).unwrap(),
            ReceivedAppFd::Closed
        ));
    }

    #[test]
    fn wrong_marker_and_truncated_rights_release_every_received_descriptor() {
        let (sender, mut receiver) = app_fd_channel().unwrap();
        for (marker, rights) in [(b'X', 1), (MARKER, 24)] {
            let (offered, mut peer) = UnixStream::pair().unwrap();
            peer.set_nonblocking(true).unwrap();

            let mut byte = [marker];
            let mut iov = IoVec {
                base: byte.as_mut_ptr().cast(),
                len: 1,
            };
            let len = HEADER + rights * size_of::<i32>();
            let mut control = [0_usize; 32];
            let msg = message(&mut iov, &mut control, align(len));
            // SAFETY: aligned storage fits the complete header and all
            // rights entries, with a live source FD for every entry.
            let n = unsafe {
                msg.control.cast::<CMsgHdr>().write(CMsgHdr {
                    len,
                    level: SOL_SOCKET,
                    kind: SCM_RIGHTS,
                });
                let fds = msg.control.cast::<u8>().add(HEADER).cast::<i32>();
                for i in 0..rights {
                    fds.add(i).write(offered.as_raw_fd());
                }
                sendmsg(sender.0.as_raw_fd(), &msg, MSG_NOSIGNAL | MSG_DONTWAIT)
            };
            assert_eq!(n, 1);
            drop(offered);
            // The queued record itself keeps the offered endpoint alive.
            let mut byte = [0];
            assert_eq!(
                peer.read(&mut byte).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert_eq!(
                receiver.receive().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            // A concurrent host fixture can briefly inherit a CLOEXEC
            // descriptor between fork and exec. Require true EOF with a
            // bounded deadline rather than treating that transient alias as
            // a leak. An installed duplicate that survives still times out.
            peer.set_read_timeout(Some(std::time::Duration::from_secs(1)))
                .unwrap();
            peer.set_nonblocking(false).unwrap();
            assert_eq!(peer.read(&mut byte).unwrap(), 0);
        }
        let (offered, _) = UnixStream::pair().unwrap();
        sender.send(offered.as_fd()).unwrap();
        assert!(matches!(
            receiver.receive().unwrap(),
            ReceivedAppFd::Descriptor(_)
        ));
    }

    #[test]
    fn private_channel_delivers_independently_owned_fd_and_reports_close() {
        let (sender, mut receiver) = app_fd_channel().unwrap();
        assert!(matches!(
            receiver.receive().unwrap(),
            ReceivedAppFd::WouldBlock
        ));
        let (offered, mut peer) = UnixStream::pair().unwrap();
        sender.send(offered.as_fd()).unwrap();
        drop(offered);
        let ReceivedAppFd::Descriptor(fd) = receiver.receive().unwrap() else {
            panic!("missing native fd")
        };
        unsafe extern "C" {
            fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        }
        assert_eq!(unsafe { fcntl(fd.as_raw_fd(), 1) }, 1); // F_GETFD / FD_CLOEXEC
        peer.write_all(b"own").unwrap();
        let mut imported = UnixStream::from(fd);
        let mut bytes = [0; 3];
        imported.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"own");
        drop(sender);
        assert!(matches!(receiver.receive().unwrap(), ReceivedAppFd::Closed));
    }
}
