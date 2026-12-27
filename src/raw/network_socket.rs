//! Per-socket routing through public Android NDK; no process binding.
use super::{
    super::{Env, Error},
    calls::method_id,
};
use core::{
    ffi::c_void,
    num::NonZeroU64,
    ptr::{addr_of, NonNull},
};
use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
};

#[link(name = "android")]
unsafe extern "C" {
    fn android_setsocknetwork(network: u64, fd: core::ffi::c_int) -> core::ffi::c_int;
}

/// Routing token obtained from the application's live Android Network.
/// This is not a connectivity guarantee. Android can reject the operation
/// if that network has disappeared or the app no longer has access.
pub struct AppSocketNetwork(NonZeroU64);

impl AppSocketNetwork {
    /// Select this network for an app-owned unconnected Internet socket.
    /// This does not close, duplicate, connect, or send from the descriptor.
    /// Set the route before starting any socket I/O; the caller serializes
    /// changes across all aliases of the same socket.
    pub fn bind_unconnected(&self, socket: BorrowedFd<'_>) -> io::Result<()> {
        set_network(self.0.get(), socket)
    }

    /// Open a fresh UDP path. Bind to this network before connect or any I/O.
    /// Supply an already resolved address (no process-default DNS lookup).
    pub fn connect_udp(&self, peer: std::net::SocketAddr) -> io::Result<std::net::UdpSocket> {
        use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
        use std::os::fd::AsFd;
        let socket = if peer.is_ipv4() {
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?
        } else {
            UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))?
        };
        self.bind_unconnected(socket.as_fd())?;
        socket.connect(peer)?;
        Ok(socket)
    }

    /// Create independent media and echo sockets on this exact Android network.
    #[cfg(feature = "socket-io")]
    pub fn udp_path(&self, media: std::net::SocketAddr, echo: std::net::SocketAddr) -> io::Result<crate::native::UdpPath> {
        crate::native::UdpPath::new(self.connect_udp(media)?, self.connect_udp(echo)?)
    }

    /// Clear an explicit per-socket binding; does not select or alter a
    /// process default route. Use only before connecting or performing I/O.
    pub fn clear_unconnected_binding(socket: BorrowedFd<'_>) -> io::Result<()> {
        set_network(0, socket)
    }
}

impl Env<'_> {
    /// Take the NDK routing token from an Android Network already delivered
    /// to this app. No ConnectivityManager lookup or network request.
    ///
    /// # Safety
    /// network must be a live strong JNI reference valid in this frame/VM.
    pub unsafe fn app_socket_network(
        &self,
        network: NonNull<c_void>,
    ) -> Result<AppSocketNetwork, Error> {
        let class = self.find_class(c"android/net/Network")?;
        if !unsafe { class.is_instance(network) }? {
            return Err(Error::UnexpectedJavaType("Network"));
        }
        let method = method_id(
            self,
            &class,
            c"getNetworkHandle",
            c"()J",
            "Network.getNetworkHandle",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI CallLongMethodA slot and checked Network receiver.
        let call = unsafe { addr_of!((*table).call_long_method_a).read() }
            .ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let bits = unsafe {
            call(
                self.ptr.as_ptr(),
                network.as_ptr(),
                method.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        // The NDK explicitly defines this signed JNI long -> unsigned token cast.
        NonZeroU64::new(bits as u64)
            .map(AppSocketNetwork)
            .ok_or(Error::NullResult("Network.getNetworkHandle"))
    }
}

fn set_network(network: u64, socket: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: BorrowedFd keeps the descriptor open, and libandroid checks the
    // socket/route and never consumes the descriptor.
    if unsafe { android_setsocknetwork(network, socket.as_raw_fd()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
