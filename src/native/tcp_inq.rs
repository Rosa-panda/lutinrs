//! TCP_INQ on an app-owned connected stream; ancillary data shares the UDP ABI decoder.
use super::{recvmsg, setsockopt, take_control_record, Iovec, Message, MSG_CTRUNC, MSG_DONTWAIT};
use core::{mem::size_of, num::NonZeroUsize, ptr};
use std::{io, net::TcpStream, os::fd::AsRawFd};

const IPPROTO_TCP: i32 = 6;
const TCP_INQ: i32 = 36;
const CONTROL_WORDS: usize = 16;
/// Maximum number of caller slices accepted by one TCP INQ read.
pub const MAX_TCP_INQ_READ_VECTORS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TcpReceiveQueueHint {
    /// The TCP_INQ control value after this read. It may include one unit
    /// for FIN, can change immediately, and must not be used to infer EOF.
    Kernel(u32),
    Absent,
    TruncatedControl,
    InvalidControl,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TcpInqRead {
    WouldBlock,
    /// A nonempty destination received zero bytes from the stream.
    EndOfStream,
    Data {
        copied: NonZeroUsize,
        hint: TcpReceiveQueueHint,
    },
}

pub struct TcpInqReader(TcpStream);

impl TcpInqReader {
    /// Opt in on a connected app socket. No fallback hides a kernel refusal.
    /// The option applies to descriptor aliases; do not concurrently read
    /// or change ancillary options on an alias if you rely on these hints.
    pub fn new(socket: TcpStream) -> Result<Self, (TcpStream, io::Error)> {
        if let Err(error) = socket.peer_addr() {
            return Err((socket, error));
        }
        let enabled = 1_i32;
        // SAFETY: exact TCP integer option and live app-owned descriptor.
        let status = unsafe {
            setsockopt(socket.as_raw_fd(), IPPROTO_TCP, TCP_INQ, ptr::from_ref(&enabled).cast(), size_of::<i32>() as u32)
        };
        if status != 0 {
            return Err((socket, io::Error::last_os_error()));
        }
        Ok(Self(socket))
    }

    /// Use one per-call nonblocking native read, without changing descriptor mode.
    /// A control error never hides bytes already delivered to the caller.
    pub fn try_read(&mut self, dest: &mut [u8]) -> io::Result<TcpInqRead> {
        self.try_read_vectored(&mut [io::IoSliceMut::new(dest)])
    }

    /// Read directly into up to eight caller slices in order. Use the
    /// returned byte count to identify the written prefix across them.
    /// Empty slices are skipped; an entirely empty destination is invalid.
    /// No Rust allocation, intermediate copy or separate ioctl is needed.
    pub fn try_read_vectored(&mut self, dest: &mut [io::IoSliceMut<'_>]) -> io::Result<TcpInqRead> {
        if dest.len() > MAX_TCP_INQ_READ_VECTORS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many TCP INQ destination slices"));
        }
        let mut vectors = [Iovec { base: ptr::null_mut(), len: 0 }; MAX_TCP_INQ_READ_VECTORS];
        let mut vector_count = 0;
        let mut capacity = 0_usize;
        for slice in dest.iter_mut().filter(|slice| !slice.is_empty()) {
            capacity = capacity.checked_add(slice.len())
                .filter(|&n| n <= isize::MAX as usize)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "TCP INQ destination too large"))?;
            vectors[vector_count] = Iovec { base: slice.as_mut_ptr().cast(), len: slice.len() };
            vector_count += 1;
        }
        if vector_count == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "TCP INQ needs a nonempty destination"));
        }
        let mut control = [0_usize; CONTROL_WORDS];
        let mut message = Message {
            iov: vectors.as_mut_ptr(),
            iov_len: vector_count,
            ancillary: control.as_mut_ptr().cast(),
            ancillary_len: size_of_val(&control),
            ..Message::EMPTY
        };
        // SAFETY: the bounded native iov entries borrow distinct live mutable
        // slices for this call; the separately initialized control is aligned.
        let count = unsafe { recvmsg(self.0.as_raw_fd(), &mut message, MSG_DONTWAIT) };
        if count < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(TcpInqRead::WouldBlock)
            } else {
                Err(error)
            };
        }
        let Some(copied) = NonZeroUsize::new(count as usize) else {
            return Ok(TcpInqRead::EndOfStream);
        };
        if copied.get() > capacity {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "native TCP payload exceeded destination"));
        }
        let hint = if message.flags & MSG_CTRUNC != 0 {
            TcpReceiveQueueHint::TruncatedControl
        } else if message.ancillary_len > size_of_val(&control) {
            TcpReceiveQueueHint::InvalidControl
        } else {
            // SAFETY: initialized native control array and validated byte length.
            let bytes = unsafe { core::slice::from_raw_parts(control.as_ptr().cast(), message.ancillary_len) };
            parse_inq(bytes)
        };
        Ok(TcpInqRead::Data { copied, hint })
    }

    /// Return the connected socket. The opted-in TCP_INQ state is retained.
    pub fn into_inner(self) -> TcpStream {
        self.0
    }
}

fn parse_inq(mut bytes: &[u8]) -> TcpReceiveQueueHint {
    let mut hint = None;
    while !bytes.is_empty() {
        let Some((level, kind, value)) = take_control_record(&mut bytes) else {
            return TcpReceiveQueueHint::InvalidControl;
        };
        if (level, kind) == (IPPROTO_TCP, TCP_INQ) {
            let Ok(value) = value.try_into() else {
                return TcpReceiveQueueHint::InvalidControl;
            };
            let Ok(value) = u32::try_from(i32::from_ne_bytes(value)) else {
                return TcpReceiveQueueHint::InvalidControl;
            };
            if hint.replace(value).is_some() {
                return TcpReceiveQueueHint::InvalidControl;
            }
        }
    }
    hint.map_or(TcpReceiveQueueHint::Absent, TcpReceiveQueueHint::Kernel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(hint: i32) -> Vec<u8> {
        let mut buf = Vec::new();
        let size = size_of::<usize>() + 12;
        buf.extend_from_slice(&size.to_ne_bytes());
        buf.extend_from_slice(&IPPROTO_TCP.to_ne_bytes());
        buf.extend_from_slice(&TCP_INQ.to_ne_bytes());
        buf.extend_from_slice(&hint.to_ne_bytes());
        buf.resize(size.next_multiple_of(size_of::<usize>()), 0);
        buf
    }

    #[test]
    fn parses_exact_native_hint_and_refuses_malformed_or_duplicate_records() {
        assert_eq!(parse_inq(&[]), TcpReceiveQueueHint::Absent);
        assert_eq!(parse_inq(&record(0)), TcpReceiveQueueHint::Kernel(0));
        assert_eq!(parse_inq(&record(4)), TcpReceiveQueueHint::Kernel(4));
        assert_eq!(parse_inq(&record(-1)), TcpReceiveQueueHint::InvalidControl);
        let mut duplicate = record(4);
        duplicate.extend(record(0));
        assert_eq!(parse_inq(&duplicate), TcpReceiveQueueHint::InvalidControl);
        assert_eq!(parse_inq(&record(4)[..size_of::<usize>() + 10]), TcpReceiveQueueHint::InvalidControl);
    }
}
