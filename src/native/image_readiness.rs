//! App-private nonblocking readiness channel. Bytes are hints, never a frame count.
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageReadinessEvent {
    Idle,
    Ready,
    Closed,
}
/// Read side of the app-owned image-reader readiness channel. A ready event
/// advises the app to try acquiring; it is not a transfer of image ownership.
pub struct ImageReadiness(UnixStream);
pub(super) struct ImageReadyPublisher(UnixStream);

pub(super) fn channel() -> io::Result<(ImageReadyPublisher, ImageReadiness)> {
    let (sender, receiver) = UnixStream::pair()?;
    sender.set_nonblocking(true)?;
    receiver.set_nonblocking(true)?;
    Ok((ImageReadyPublisher(sender), ImageReadiness(receiver)))
}
impl ImageReadyPublisher {
    pub(super) fn notify(&self) {
        let mut stream = &self.0;
        // A full channel is already readable. A stopped receiver or a late
        // callback does not require a retry. No blocking writes or app code.
        for _ in 0..2 {
            match stream.write(&[1]) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                _ => break,
            }
        }
    }
    pub(super) fn close(&self) {
        let _ = self.0.shutdown(Shutdown::Write);
    }
}
impl ImageReadiness {
    /// Duplicate the receive FD for a Looper. Keep this typed owner to
    /// drain readiness; the duplicate has the same queue of wake bytes.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.try_clone().map(Into::into)
    }

    /// Consume one bounded group of events. If more are queued the FD
    /// remains readable. Try acquiring after Ready even if notifications
    /// correspond to earlier frames; the native queue is authoritative.
    pub fn drain(&mut self) -> io::Result<ImageReadinessEvent> {
        let mut buffer = [0u8; 64];
        match self.0.read(&mut buffer) {
            Ok(0) => Ok(ImageReadinessEvent::Closed),
            Ok(_) => Ok(ImageReadinessEvent::Ready),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                Ok(ImageReadinessEvent::Idle)
            }
            Err(error) => Err(error),
        }
    }
}
impl AsFd for ImageReadiness {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_bytes_coalesce_and_shutdown_remains_closed() {
        let (sender, mut ready) = channel().unwrap();
        let _duplicated = ready.try_clone_poll_fd().unwrap();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.notify();
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.close();
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Closed);
    }

    #[test]
    fn publishing_is_bounded_with_no_consumer() {
        let (sender, mut ready) = channel().unwrap();
        for _ in 0..10_000 {
            sender.notify();
        }
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        drop(ready);
        sender.notify();
        sender.close();
    }
}
