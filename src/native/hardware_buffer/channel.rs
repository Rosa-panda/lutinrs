//! Application-only, unnamed pair for public NDK hardware buffer flattening.
use super::{
    super::descriptor_channel::owned_packet_pair, status, AHardwareBuffer_describe,
    AHardwareBuffer_release, Buffer, BufferLayout, Description, HardwareBuffer,
    HardwareBufferError, PixelFormat,
};
use super::super::fence_wait::wait_until_ready;
use core::{
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::{
    io,
    os::fd::{AsRawFd, OwnedFd},
    sync::Arc,
    time::{Duration, Instant},
};

#[link(name = "android")]
unsafe extern "C" {
    fn AHardwareBuffer_sendHandleToUnixSocket(buffer: *const Buffer, socket: i32) -> i32;
    fn AHardwareBuffer_recvHandleFromUnixSocket(socket: i32, out: *mut *mut Buffer) -> i32;
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[link(name = "c")]
unsafe extern "C" {
    fn poll(descriptors: *mut PollFd, count: u32, timeout_ms: i32) -> i32;
}

const POLLIN: i16 = 1;
const POLLERR: i16 = 8;
const POLLHUP: i16 = 16;
const POLLNVAL: i16 = 32;

/// Sending endpoint for one app-owned handle per packet. No public address
/// or raw socket is exposed. Transfer does not synchronize CPU/GPU work.
pub struct AppHardwareBufferSender {
    socket: OwnedFd,
    // Keep the actual peer descriptor open across each NDK call.
    // The platform sendmsg uses no per-call signal suppression.
    receiver: Arc<OwnedFd>,
}

/// Receiving endpoint for the paired sender, never a foreign socket.
pub struct AppHardwareBufferReceiver(Arc<OwnedFd>);

/// Create a nonblocking same-application channel using an unnamed
/// close-on-exec Unix packet pair. Android serializes the handle; it does
/// not copy pixels. The endpoints may be moved to different threads.
pub fn app_hardware_buffer_channel(
) -> io::Result<(AppHardwareBufferSender, AppHardwareBufferReceiver)> {
    let (sender, receiver) = owned_packet_pair()?;
    let receiver = Arc::new(receiver);
    Ok((
        AppHardwareBufferSender {
            socket: sender,
            receiver: Arc::clone(&receiver),
        },
        AppHardwareBufferReceiver(receiver),
    ))
}

impl AppHardwareBufferSender {
    /// Queue a new reference to this allocation. The original remains
    /// owned by the sender; no CPU-locked or poisoned buffer is exported.
    /// Native errors, including a full nonblocking queue, are preserved.
    /// Success only queues a packet; it is not delivery acknowledgement.
    pub fn send(&mut self, buffer: &HardwareBuffer) -> Result<(), HardwareBufferError> {
        if buffer.poisoned {
            return Err(HardwareBufferError::Poisoned);
        }
        if buffer.cpu_locked {
            return Err(HardwareBufferError::LockOutstanding);
        }
        if Arc::strong_count(&self.receiver) == 1 {
            return Err(HardwareBufferError::Native {
                operation: "app hardware-buffer receiver closed",
                code: -32, // EPIPE without allowing sendmsg to raise SIGPIPE.
            });
        }
        // SAFETY: both source and peer FD stay live across the native call.
        // If the peer owner drops concurrently, it can no longer consume
        // the packet, but the actual socket stays open until our call ends.
        status("AHardwareBuffer_sendHandleToUnixSocket", unsafe {
            AHardwareBuffer_sendHandleToUnixSocket(buffer.ptr.as_ptr(), self.socket.as_raw_fd())
        })
    }
}

impl AppHardwareBufferReceiver {
    /// Wait for a packet or a terminal socket event without exposing a raw
    /// socket and without busy-polling the native receive function. A
    /// timeout returns false. True means try_receive can make progress,
    /// not that the next handle is valid or that GPU work is complete.
    /// Run blocking waits on a Rust worker, never a UI or audio thread.
    pub fn wait_for_packet(&self, timeout: Duration) -> io::Result<bool> {
        wait_until_ready(timeout, Instant::now, |timeout_ms| {
            let mut descriptor = PollFd {
                fd: self.0.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            };
            // SAFETY: one live owned socket and one writable pollfd.
            let result = unsafe { poll(&mut descriptor, 1, timeout_ms) };
            if result < 0 {
                return Err(io::Error::last_os_error());
            }
            if result == 0 {
                return Ok(false);
            }
            if descriptor.revents & POLLNVAL != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid app hardware-buffer socket",
                ));
            }
            if descriptor.revents & (POLLIN | POLLERR | POLLHUP) != 0 {
                return Ok(true);
            }
            Err(io::Error::other("unexpected app hardware-buffer socket readiness"))
        })
    }


    /// Poll once for an allocation. None means the nonblocking socket
    /// has no packet yet; transport and validation errors are distinct.
    /// The resulting owner is scoped to the receiving Rust thread.
    pub fn try_receive(&mut self) -> Result<Option<HardwareBuffer>, HardwareBufferError> {
        const NEG_EAGAIN: i32 = -11;
        let mut out = ptr::null_mut();
        // SAFETY: live paired socket and exact writable native out slot.
        let result =
            unsafe { AHardwareBuffer_recvHandleFromUnixSocket(self.0.as_raw_fd(), &mut out) };
        if result == NEG_EAGAIN {
            return Ok(None);
        }
        status("AHardwareBuffer_recvHandleFromUnixSocket", result)?;
        let ptr = NonNull::new(out).ok_or(HardwareBufferError::NullBuffer)?;
        struct Acquired(Option<NonNull<Buffer>>);
        impl Drop for Acquired {
            fn drop(&mut self) {
                if let Some(ptr) = self.0.take() {
                    // SAFETY: successful receive transferred one strong reference.
                    unsafe { AHardwareBuffer_release(ptr.as_ptr()) };
                }
            }
        }
        let mut acquired = Acquired(Some(ptr));
        let mut descriptor = MaybeUninit::<Description>::zeroed();
        unsafe { AHardwareBuffer_describe(ptr.as_ptr(), descriptor.as_mut_ptr()) };
        let descriptor = unsafe { descriptor.assume_init() };
        if descriptor.layers != 1 {
            return Err(HardwareBufferError::InvalidGeometry);
        }
        let width =
            i32::try_from(descriptor.width).map_err(|_| HardwareBufferError::InvalidGeometry)?;
        let height =
            i32::try_from(descriptor.height).map_err(|_| HardwareBufferError::InvalidGeometry)?;
        let stride =
            i32::try_from(descriptor.stride).map_err(|_| HardwareBufferError::InvalidGeometry)?;
        let format = PixelFormat::from(descriptor.format as i32);
        let layout = BufferLayout::new(width, height, stride, format)?;
        acquired.0.take();
        Ok(Some(HardwareBuffer {
            ptr,
            layout,
            usage: descriptor.usage,
            poisoned: false,
            cpu_locked: false,
            _owner: PhantomData,
        }))
    }
}
