//! Unnamed app-owned Unix channel for one descriptor or one bounded batch.
//! No public address, foreign peer discovery, or implicit blocking.
use super::{
    event_counter::NativeEventCounter,
    fence_wait::{
        read_or_cancel_once, read_or_terminal_once, wait_until_ready, write_or_cancel_once, CancellableReadiness,
    },
};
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
const BATCH_MARKER: u8 = b'B';
/// Maximum number of app-owned descriptors in one atomic record.
pub const MAX_APP_FD_BATCH: usize = 8;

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
const RIGHTS_SPACE: usize = align(HEADER + MAX_APP_FD_BATCH * size_of::<i32>());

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

/// Outcome of an explicitly cancellable single-descriptor wait.
#[derive(Debug)]
pub enum AppFdWait {
    TimedOut,
    Closed,
    Cancelled,
    Descriptor(OwnedFd),
}

/// Outcome of one send through an unnamed app descriptor channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppFdSendWait {
    Sent,
    TimedOut,
    Cancelled,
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
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

#[derive(Clone, Copy)]
enum Wire {
    Single,
    Batch,
}

impl Wire {
    fn payload(self, count: u8) -> ([u8; 2], usize) {
        match self {
            Self::Single => ([MARKER, 0], 1),
            Self::Batch => ([BATCH_MARKER, count], 2),
        }
    }

    fn expected_count(self, bytes: [u8; 2], len: isize) -> Option<usize> {
        match (self, bytes, len) {
            (Self::Single, [MARKER, _], 1) => Some(1),
            (Self::Batch, [BATCH_MARKER, n], 2)
                if (1..=MAX_APP_FD_BATCH).contains(&usize::from(n)) =>
            {
                Some(usize::from(n))
            }
            _ => None,
        }
    }
}

/// One nonempty batch of owned descriptors in sender order.
#[derive(Debug)]
pub struct AppFdBatch {
    fds: [Option<OwnedFd>; MAX_APP_FD_BATCH],
    len: usize,
}

impl AppFdBatch {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Moving one item out transfers its ownership to the caller. Any
    /// descriptors left in the iterator are closed when it is dropped.
    pub fn into_descriptors(self) -> impl ExactSizeIterator<Item = OwnedFd> {
        self.fds.into_iter().take(self.len).map(Option::unwrap)
    }
}

pub struct AppFdBatchSender(OwnedFd);
pub struct AppFdBatchReceiver(OwnedFd);

#[derive(Debug)]
pub enum ReceivedAppFdBatch {
    WouldBlock,
    Closed,
    Batch(AppFdBatch),
}

/// Outcome of an explicitly cancellable worker wait.
#[derive(Debug)]
pub enum AppFdBatchWait {
    TimedOut,
    Closed,
    Cancelled,
    Batch(AppFdBatch),
}

/// Create a separate app-private, nonblocking, close-on-exec batch pair.
/// No pathname is bound and no peers can be discovered or accepted.
pub fn app_fd_batch_channel() -> io::Result<(AppFdBatchSender, AppFdBatchReceiver)> {
    let (send, receive) = owned_packet_pair()?;
    Ok((AppFdBatchSender(send), AppFdBatchReceiver(receive)))
}

impl AppFdSender {
    /// Send one duplicate; the original descriptor is not consumed.
    pub fn send(&self, fd: BorrowedFd<'_>) -> io::Result<()> {
        send_rights(self.0.as_fd(), Wire::Single, &[fd])
    }

    /// Wait for a whole-record send on a worker. A simultaneous readiness
    /// observation favors app cancellation; no signal is consumed. The
    /// original descriptor stays borrowed and peer failure is an I/O error.
    /// Zero checks readiness once; it does not wait for buffer space.
    pub fn send_cancellable(
        &self, fd: BorrowedFd<'_>, timeout: Duration, cancellation: &NativeEventCounter,
    ) -> io::Result<AppFdSendWait> {
        send_rights_cancellable(self.0.as_fd(), Wire::Single, &[fd], timeout, cancellation)
    }
}

impl AppFdBatchSender {
    /// Send 1 through MAX_APP_FD_BATCH live capabilities as one record.
    /// Originals are not consumed; open-file offsets/status may be shared.
    /// WouldBlock means no partial record was queued.
    pub fn send(&self, fds: &[BorrowedFd<'_>]) -> io::Result<()> {
        send_rights(self.0.as_fd(), Wire::Batch, fds)
    }

    /// Bounded wait for one atomic descriptor batch with the same
    /// cancellation and non-consuming ownership contract as the single sender.
    pub fn send_cancellable(
        &self, fds: &[BorrowedFd<'_>], timeout: Duration, cancellation: &NativeEventCounter,
    ) -> io::Result<AppFdSendWait> {
        send_rights_cancellable(self.0.as_fd(), Wire::Batch, fds, timeout, cancellation)
    }
}

impl AppFdReceiver {
    /// A duplicate for readiness registration only. Use receive on the owner.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.as_fd().try_clone_to_owned()
    }

    /// Wait for one descriptor with an EINTR-safe monotonic deadline.
    /// A live timeout is WouldBlock. Queued data wins over peer closure.
    /// Use positive timeouts on a worker, not a main or real-time thread.
    pub fn receive_with_timeout(&mut self, timeout: Duration) -> io::Result<ReceivedAppFd> {
        receive_rights_with_timeout(self.0.as_fd(), Wire::Single, timeout).map(single_result)
    }

    /// Wait for one descriptor or an app-owned cancellation counter. If
    /// both are ready together, cancellation wins without consuming
    /// either. After the caller drains cancellation, queued data is
    /// received before orderly peer closure. Zero only checks readiness.
    /// Positive waits belong on workers, never main or real-time threads.
    pub fn receive_cancellable(
        &mut self,
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<AppFdWait> {
        let received = receive_rights_cancellable(self.0.as_fd(), Wire::Single, timeout, cancellation)?;
        Ok(match received {
            AppFdBatchWait::TimedOut => AppFdWait::TimedOut,
            AppFdBatchWait::Closed => AppFdWait::Closed,
            AppFdBatchWait::Cancelled => AppFdWait::Cancelled,
            AppFdBatchWait::Batch(batch) => AppFdWait::Descriptor(single_descriptor(batch)),
        })
    }

    /// Receive one close-on-exec descriptor. Invalid records publish none.
    pub fn receive(&mut self) -> io::Result<ReceivedAppFd> {
        receive_rights(self.0.as_fd(), Wire::Single).map(single_result)
    }
}

impl AppFdBatchReceiver {
    /// A duplicate for readiness registration only. Use receive on the owner.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.as_fd().try_clone_to_owned()
    }

    /// Wait for one batch, with the same timeout and close semantics as
    /// the single-descriptor channel. Positive timeouts are for workers.
    pub fn receive_with_timeout(&mut self, timeout: Duration) -> io::Result<ReceivedAppFdBatch> {
        receive_rights_with_timeout(self.0.as_fd(), Wire::Batch, timeout)
    }

    /// Wait on an app-owned cancellation counter and the channel together.
    /// If both are ready in the same poll, cancellation wins without
    /// dequeueing the batch. The caller owns clearing the counter. A signal
    /// arriving after that poll cannot recall an already admitted receive.
    /// Use positive timeouts on workers, not main or real-time threads.
    pub fn receive_cancellable(
        &mut self,
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<AppFdBatchWait> {
        receive_rights_cancellable(self.0.as_fd(), Wire::Batch, timeout, cancellation)
    }

    /// Receive an entire record or none. Each received descriptor is
    /// installed close-on-exec by the kernel, not patched after receipt.
    pub fn receive(&mut self) -> io::Result<ReceivedAppFdBatch> {
        receive_rights(self.0.as_fd(), Wire::Batch)
    }
}

fn single_result(result: ReceivedAppFdBatch) -> ReceivedAppFd {
    match result {
        ReceivedAppFdBatch::WouldBlock => ReceivedAppFd::WouldBlock,
        ReceivedAppFdBatch::Closed => ReceivedAppFd::Closed,
        ReceivedAppFdBatch::Batch(batch) => ReceivedAppFd::Descriptor(single_descriptor(batch)),
    }
}

fn single_descriptor(batch: AppFdBatch) -> OwnedFd {
    batch.into_descriptors().next().expect("validated single record")
}

fn receive_rights_cancellable(
    fd: BorrowedFd<'_>,
    wire: Wire,
    timeout: Duration,
    cancellation: &NativeEventCounter,
) -> io::Result<AppFdBatchWait> {
    let cancel = cancellation.borrowed_poll_fd();
    let mut received = None;
    wait_until_ready(timeout, Instant::now, |millis| {
        received = match read_or_cancel_once(fd, cancel, millis)? {
            CancellableReadiness::Pending => None,
            CancellableReadiness::Cancelled => Some(AppFdBatchWait::Cancelled),
            CancellableReadiness::Ready => match receive_rights(fd, wire)? {
                ReceivedAppFdBatch::WouldBlock => None,
                ReceivedAppFdBatch::Closed => Some(AppFdBatchWait::Closed),
                ReceivedAppFdBatch::Batch(batch) => Some(AppFdBatchWait::Batch(batch)),
            },
        };
        Ok(received.is_some())
    })?;
    Ok(received.unwrap_or(AppFdBatchWait::TimedOut))
}

fn validate_send_count(fds: &[BorrowedFd<'_>]) -> io::Result<()> {
    if !(1..=MAX_APP_FD_BATCH).contains(&fds.len()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid app fd batch count"));
    }
    Ok(())
}

fn send_rights_cancellable(
    socket: BorrowedFd<'_>, wire: Wire, fds: &[BorrowedFd<'_>], timeout: Duration,
    cancellation: &NativeEventCounter,
) -> io::Result<AppFdSendWait> {
    validate_send_count(fds)?;
    let cancel = cancellation.borrowed_poll_fd();
    let mut result = AppFdSendWait::TimedOut;
    wait_until_ready(timeout, Instant::now, |millis| {
        let (ready, terminal) = write_or_cancel_once(socket, cancel, millis)?;
        match ready {
            CancellableReadiness::Cancelled => {
                result = AppFdSendWait::Cancelled;
                Ok(true)
            }
            CancellableReadiness::Pending => Ok(false),
            CancellableReadiness::Ready => match send_rights(socket, wire, fds) {
                Ok(()) => {
                    result = AppFdSendWait::Sent;
                    Ok(true)
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if terminal { Err(io::ErrorKind::BrokenPipe.into()) } else { Ok(false) }
                }
                Err(error) => Err(error),
            },
        }
    })?;
    Ok(result)
}

fn send_rights(socket: BorrowedFd<'_>, wire: Wire, fds: &[BorrowedFd<'_>]) -> io::Result<()> {
    validate_send_count(fds)?;
    let (mut bytes, n) = wire.payload(fds.len() as u8);
    let mut iov = IoVec {
        base: bytes.as_mut_ptr().cast(),
        len: n,
    };
    let mut control = [0_usize; RIGHTS_SPACE / size_of::<usize>()];
    let length = HEADER + size_of::<i32>() * fds.len();
    let msg = message(&mut iov, &mut control, align(length));
    // SAFETY: the aligned header and n descriptors fit the stack storage.
    // Borrowed handles remain live throughout the synchronous send.
    unsafe {
        msg.control.cast::<CMsgHdr>().write(CMsgHdr {
            len: length,
            level: SOL_SOCKET,
            kind: SCM_RIGHTS,
        });
        let payload = msg.control.cast::<u8>().add(HEADER).cast::<i32>();
        for (index, fd) in fds.iter().enumerate() {
            payload.add(index).write(fd.as_raw_fd());
        }
    }
    let sent = unsafe { sendmsg(socket.as_raw_fd(), &msg, MSG_NOSIGNAL | MSG_DONTWAIT) };
    if sent == n as isize {
        Ok(())
    } else if sent < 0 {
        Err(io::Error::last_os_error())
    } else {
        Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "incomplete app fd record",
        ))
    }
}

fn receive_rights_with_timeout(
    socket: BorrowedFd<'_>,
    wire: Wire,
    timeout: Duration,
) -> io::Result<ReceivedAppFdBatch> {
    let mut received = None;
    wait_until_ready(timeout, Instant::now, |timeout_ms| {
        if !read_or_terminal_once(socket, timeout_ms)? {
            return Ok(false);
        }
        match receive_rights(socket, wire)? {
            ReceivedAppFdBatch::WouldBlock => Ok(false),
            event => {
                received = Some(event);
                Ok(true)
            }
        }
    })?;
    Ok(received.unwrap_or(ReceivedAppFdBatch::WouldBlock))
}

fn receive_rights(socket: BorrowedFd<'_>, wire: Wire) -> io::Result<ReceivedAppFdBatch> {
    let mut bytes = [0_u8; 2];
    let mut iov = IoVec {
        base: bytes.as_mut_ptr().cast(),
        len: wire.payload(0).1,
    };
    // On truncation Linux closes excess FDs; we own and close every one
    // that fit, before returning the invalid-record error.
    let mut control = [0_usize; RIGHTS_SPACE / size_of::<usize>()];
    let mut msg = message(&mut iov, &mut control, RIGHTS_SPACE);
    // SAFETY: all buffers remain live. MSG_DONTWAIT is independent of
    // status flags potentially changed via the polling duplicate.
    let len = unsafe {
        recvmsg(
            socket.as_raw_fd(),
            &mut msg,
            MSG_CMSG_CLOEXEC | MSG_DONTWAIT,
        )
    };
    if len < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::WouldBlock {
            Ok(ReceivedAppFdBatch::WouldBlock)
        } else {
            Err(error)
        };
    }
    let truncated = msg.flags & (MSG_CTRUNC | MSG_TRUNC) != 0;
    if len == 0 && msg.control_len == 0 && !truncated {
        return Ok(ReceivedAppFdBatch::Closed);
    }

    let expected = wire.expected_count(bytes, len);
    let mut batch = AppFdBatch {
        fds: core::array::from_fn(|_| None),
        len: 0,
    };
    let mut valid = expected.is_some() && msg.control_len <= RIGHTS_SPACE && !truncated;
    let limit = msg.control_len.min(RIGHTS_SPACE);
    let mut position = 0;
    let mut headers = 0;
    while limit - position >= HEADER {
        // SAFETY: CMSG_ALIGN determines position. A complete kernel
        // header fits in the remaining initialized control buffer.
        let head = unsafe {
            msg.control
                .cast::<u8>()
                .add(position)
                .cast::<CMsgHdr>()
                .read()
        };
        if head.len < HEADER || head.len > limit - position {
            valid = false;
            break;
        }
        headers += 1;
        if head.level == SOL_SOCKET && head.kind == SCM_RIGHTS {
            let payload = head.len - HEADER;
            let count = payload / size_of::<i32>();
            valid &= payload.is_multiple_of(size_of::<i32>()) && expected == Some(count);
            for index in 0..count {
                // SAFETY: the checked payload contains this complete
                // kernel-installed FD at its native CMSG alignment.
                let fd = unsafe {
                    msg.control
                        .cast::<u8>()
                        .add(position + HEADER)
                        .cast::<i32>()
                        .add(index)
                        .read()
                };
                if fd < 0 {
                    valid = false;
                    continue;
                }
                let owner = unsafe { OwnedFd::from_raw_fd(fd) };
                if batch.len < MAX_APP_FD_BATCH {
                    batch.fds[batch.len] = Some(owner);
                    batch.len += 1;
                } else {
                    valid = false;
                }
            }
        } else {
            valid = false;
        }
        let next = position + align(head.len);
        if next > limit {
            valid &= position + head.len == limit;
            position = limit;
            break;
        }
        position = next;
    }
    if valid && headers == 1 && position == limit && expected == Some(batch.len) {
        return Ok(ReceivedAppFdBatch::Batch(batch));
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid app fd record",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };

    unsafe extern "C" {
        fn fcntl(fd: i32, command: i32, ...) -> i32;
    }

    #[test]
    fn cancellation_preserves_single_record_even_if_peer_already_closed() {
        use core::num::NonZeroU64;
        let (sender, mut receiver) = app_fd_channel().unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        assert!(matches!(
            receiver.receive_cancellable(Duration::ZERO, &cancel).unwrap(),
            AppFdWait::TimedOut
        ));
        let (offer, mut peer) = UnixStream::pair().unwrap();
        sender.send(offer.as_fd()).unwrap();
        drop(offer);
        drop(sender);
        cancel.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        for _ in 0..2 {
            assert!(matches!(
                receiver.receive_cancellable(Duration::ZERO, &cancel).unwrap(),
                AppFdWait::Cancelled
            ));
        }
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        let AppFdWait::Descriptor(received) = receiver.receive_cancellable(Duration::ZERO, &cancel).unwrap() else {
            panic!("cancellation consumed the queued descriptor");
        };
        const F_GETFD: i32 = 1;
        const FD_CLOEXEC: i32 = 1;
        // SAFETY: F_GETFD does not mutate this live owned descriptor.
        let flags = unsafe { fcntl(received.as_raw_fd(), F_GETFD) };
        assert!(flags >= 0 && flags & FD_CLOEXEC != 0);
        peer.write_all(b"c").unwrap();
        let mut read = UnixStream::from(received);
        read.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let mut byte = [0];
        read.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"c");
        assert!(matches!(
            receiver.receive_cancellable(Duration::ZERO, &cancel).unwrap(),
            AppFdWait::Closed
        ));
    }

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
            receiver
                .receive_with_timeout(Duration::from_millis(15))
                .unwrap(),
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
        imported
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        peer.write_all(b"ready").unwrap();
        let mut bytes = [0; 5];
        imported.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ready");
        assert!(matches!(
            receiver
                .receive_with_timeout(Duration::from_millis(200))
                .unwrap(),
            ReceivedAppFd::Closed
        ));
    }

    #[test]
    fn batch_is_in_sender_order_and_queued_data_survives_sender_drop() {
        let (sender, mut receiver) = app_fd_batch_channel().unwrap();
        assert_eq!(
            sender.send(&[]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(matches!(
            receiver.receive().unwrap(),
            ReceivedAppFdBatch::WouldBlock
        ));
        let sockets: Vec<_> = (0..MAX_APP_FD_BATCH)
            .map(|_| UnixStream::pair().unwrap())
            .collect();
        let offered: Vec<_> = sockets.iter().map(|(fd, _)| fd.as_fd()).collect();
        let mut oversized = offered.clone();
        oversized.push(offered[0]);
        assert_eq!(
            sender.send(&oversized).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        sender.send(&offered).unwrap();
        drop(sender);
        let ReceivedAppFdBatch::Batch(batch) = receiver
            .receive_with_timeout(Duration::from_millis(200))
            .unwrap()
        else {
            panic!("queued batch lost");
        };
        assert_eq!(batch.len(), MAX_APP_FD_BATCH);
        for (i, ((offered, mut peer), received)) in sockets
            .into_iter()
            .zip(batch.into_descriptors())
            .enumerate()
        {
            drop(offered);
            // F_GETFD takes no variadic payload; the receiver requests
            // atomic installation using MSG_CMSG_CLOEXEC.
            let flags = unsafe { fcntl(received.as_raw_fd(), 1) };
            assert!(
                flags >= 0 && flags & 1 != 0,
                "received fd is not close-on-exec"
            );
            let mut received = UnixStream::from(received);
            received
                .set_read_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            peer.write_all(&[i as u8]).unwrap();
            let mut label = [0_u8];
            received.read_exact(&mut label).unwrap();
            assert_eq!(label, [i as u8]);
        }
        assert!(matches!(
            receiver
                .receive_with_timeout(Duration::from_millis(200))
                .unwrap(),
            ReceivedAppFdBatch::Closed
        ));
    }

    #[test]
    fn cancellable_sender_leaves_backpressured_batch_unmodified() {
        use std::{fs::File, num::NonZeroU64};
        unsafe extern "C" {
            fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, len: u32) -> i32;
        }
        const SO_SNDBUF: i32 = 7;
        let (sender, mut receiver) = app_fd_batch_channel().unwrap();
        let small: i32 = 4096;
        assert_eq!(unsafe {
            setsockopt(sender.0.as_raw_fd(), SOL_SOCKET, SO_SNDBUF,
                (&raw const small).cast(), size_of::<i32>() as u32)
        }, 0);
        let file = File::open("/dev/null").unwrap();
        let pair = [file.as_fd(), file.as_fd()];
        let mut accepted = 0;
        for _ in 0..64 {
            match sender.send(&pair) {
                Ok(()) => accepted += 1,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => panic!("app socket fill: {error}"),
            }
        }
        assert!((1..64).contains(&accepted));
        let mut cancel = NativeEventCounter::new().unwrap();
        assert_eq!(sender.send_cancellable(&pair, Duration::ZERO, &cancel).unwrap(), AppFdSendWait::TimedOut);
        let signal = NonZeroU64::MIN;
        cancel.sender().unwrap().notify(signal).unwrap();
        assert_eq!(sender.send_cancellable(&pair, Duration::ZERO, &cancel).unwrap(), AppFdSendWait::Cancelled);
        assert_eq!(cancel.try_take().unwrap(), Some(signal));
        for _ in 0..accepted {
            let ReceivedAppFdBatch::Batch(batch) = receiver.receive().unwrap() else { panic!("lost queued batch") };
            assert_eq!(batch.len(), 2);
        }
        assert!(matches!(receiver.receive().unwrap(), ReceivedAppFdBatch::WouldBlock));
        assert_eq!(sender.send_cancellable(&pair, Duration::ZERO, &cancel).unwrap(), AppFdSendWait::Sent);
        let ReceivedAppFdBatch::Batch(batch) = receiver.receive().unwrap() else { panic!("lost resumed batch") };
        assert_eq!(batch.len(), 2);
        drop(receiver);
        let closed = sender.send(&pair).unwrap_err().kind();
        assert!(matches!(closed, io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::NotConnected));
        assert_eq!(sender.send_cancellable(&pair, Duration::ZERO, &cancel).unwrap_err().kind(), closed);
        assert!(file.metadata().is_ok());
    }

    #[test]
    fn pending_batch_is_not_dequeued_by_cancellation() {
        use core::num::NonZeroU64;
        let (sender, mut receiver) = app_fd_batch_channel().unwrap();
        let mut cancellation = NativeEventCounter::new().unwrap();
        let notify = cancellation.sender().unwrap();
        assert!(matches!(
            receiver
                .receive_cancellable(Duration::ZERO, &cancellation)
                .unwrap(),
            AppFdBatchWait::TimedOut
        ));
        let (fd, _peer) = UnixStream::pair().unwrap();
        sender.send(&[fd.as_fd()]).unwrap();
        drop(sender);
        notify.notify(NonZeroU64::MIN).unwrap();
        for _ in 0..2 {
            assert!(matches!(
                receiver
                    .receive_cancellable(Duration::ZERO, &cancellation)
                    .unwrap(),
                AppFdBatchWait::Cancelled
            ));
        }
        assert_eq!(cancellation.try_take().unwrap(), Some(NonZeroU64::MIN));
        let AppFdBatchWait::Batch(delivered) = receiver
            .receive_cancellable(Duration::ZERO, &cancellation)
            .unwrap()
        else {
            panic!("cancellation consumed the queued batch");
        };
        assert_eq!(delivered.len(), 1);
        assert!(matches!(
            receiver
                .receive_cancellable(Duration::from_millis(200), &cancellation)
                .unwrap(),
            AppFdBatchWait::Closed
        ));
    }

    #[test]
    fn cancellation_from_worker_wakes_live_empty_channel() {
        use core::num::NonZeroU64;
        let (_sender, mut receiver) = app_fd_batch_channel().unwrap();
        let mut cancellation = NativeEventCounter::new().unwrap();
        let notify = cancellation.sender().unwrap();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            notify.notify(NonZeroU64::MIN).unwrap();
        });
        assert!(matches!(
            receiver
                .receive_cancellable(Duration::from_secs(1), &cancellation)
                .unwrap(),
            AppFdBatchWait::Cancelled
        ));
        worker.join().unwrap();
        assert_eq!(cancellation.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert!(matches!(
            receiver
                .receive_cancellable(Duration::ZERO, &cancellation)
                .unwrap(),
            AppFdBatchWait::TimedOut
        ));
    }

    #[test]
    fn batch_wrong_count_or_excess_rights_never_retain_a_partial_batch() {
        let (sender, mut receiver) = app_fd_batch_channel().unwrap();
        for (declared, sent) in [(2, 1), (MAX_APP_FD_BATCH as u8, MAX_APP_FD_BATCH + 1)] {
            let (offered, mut peer) = UnixStream::pair().unwrap();
            peer.set_nonblocking(true).unwrap();
            let mut bytes = [BATCH_MARKER, declared];
            let mut iov = IoVec {
                base: bytes.as_mut_ptr().cast(),
                len: bytes.len(),
            };
            let mut control = [0_usize; 24];
            let len = HEADER + sent * size_of::<i32>();
            let msg = message(&mut iov, &mut control, align(len));
            // SAFETY: bounded aligned test message, repeating a live
            // descriptor to verify every received duplicate is closed.
            let wrote = unsafe {
                msg.control.cast::<CMsgHdr>().write(CMsgHdr {
                    len,
                    level: SOL_SOCKET,
                    kind: SCM_RIGHTS,
                });
                let rights = msg.control.cast::<u8>().add(HEADER).cast::<i32>();
                for i in 0..sent {
                    rights.add(i).write(offered.as_raw_fd());
                }
                sendmsg(sender.0.as_raw_fd(), &msg, MSG_DONTWAIT | MSG_NOSIGNAL)
            };
            assert_eq!(wrote, 2);
            drop(offered);
            let mut byte = [0_u8];
            assert_eq!(
                peer.read(&mut byte).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert_eq!(
                receiver.receive().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(
                peer.read(&mut byte).unwrap(),
                0,
                "partial batch descriptor leaked"
            );
        }
        assert!(matches!(
            receiver.receive().unwrap(),
            ReceivedAppFdBatch::WouldBlock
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
        assert!(matches!(
            receiver
                .receive_with_timeout(Duration::from_millis(200))
                .unwrap(),
            ReceivedAppFd::Closed
        ));
    }
}
