//! Terminate a TCP connection or UDP flow inside this process: the app talks to
//! a socket pair instead of the network. The basis for debugging proxies, TLS
//! inspection and local mock servers. The relay keeps doing all packet and
//! window work.
use super::{super::packet_pair::owned_packet_pair, Route, Shaper};
use std::{
    fmt,
    io::{self, ErrorKind, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{Arc, Mutex},
};

/// The relay's end, inside [`Route::Serve`]. Used by one connection only.
#[derive(Clone)]
pub struct Endpoint {
    socket: Arc<Mutex<Option<UnixStream>>>,
    protocol: u8,
    shaper: Option<Shaper>,
}
impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Endpoint")
    }
}
impl Endpoint {
    pub(super) fn open(self, protocol: u8) -> io::Result<(OwnedFd, Option<Shaper>)> {
        if protocol != self.protocol {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "use Route::serve for TCP and Route::serve_datagrams for UDP",
            ));
        }
        let socket = self.socket.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut socket = socket.ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "each Route::serve can be used for one connection only")
        })?;
        socket.write_all(&[1])?;
        Ok((socket.into(), self.shaper))
    }
}

/// The other end of a connection routed with [`Route::serve`] or
/// [`Route::serve_datagrams`]. Dropping it refuses the connection, or closes it
/// once accepted.
pub struct ServedConnection {
    socket: UnixStream,
    datagrams: bool,
    admitted: bool,
}
impl ServedConnection {
    /// Wait until the relay takes up the connection. Immediate, unless the route
    /// was the answer offered by [`Route::ask_with`]. `Err` means it was refused
    /// or the app gave up: do not contact the server then.
    pub fn admitted(&mut self) -> io::Result<()> {
        if !self.admitted {
            self.socket.read_exact(&mut [0])?;
            self.admitted = true;
        }
        Ok(())
    }
    /// Complete the app's TCP handshake, at most about 90 seconds after it
    /// began. Read what the app sends, write what it shall receive; shut down
    /// the write half to end the response. Call this after connecting to the
    /// server, so that the app sees an unreachable server as such.
    ///
    /// For [`Route::serve_datagrams`] there is no handshake. Each `read` returns
    /// one whole datagram, cut off if the buffer is too small, and each `write`
    /// sends one. `Ok(0)` means that the flow has ended; empty datagrams are not
    /// delivered.
    pub fn accept(mut self) -> io::Result<UnixStream> {
        self.admitted()?;
        if !self.datagrams {
            self.socket.write_all(&[1])?;
        }
        Ok(self.socket)
    }
}

impl Route {
    /// Handle this TCP connection yourself instead of forwarding it: a debugging
    /// proxy, TLS inspection with [`crate::tls`], or a mock server. Return the
    /// route from [`RelayHost::route`](super::RelayHost::route) and move the
    /// [`ServedConnection`] to a thread of your own. The relay opens no socket;
    /// one you open must be protected with `RelayHost::protect` before connecting.
    ///
    /// `RelayHost::packet` still observes the app's side. An optional `shaper`
    /// slows the app's side down.
    ///
    /// ```no_run
    /// # use lutin_android_bridge::native::tun_relay::*;
    /// # use std::io::{Read, Write};
    /// // Inside RelayHost::route: answer port 80 without any network.
    /// fn mock(flow: FlowInfo) -> Route {
    ///     if flow.protocol != 6 || flow.remote.port() != 80 { return Route::Forward; }
    ///     let Ok((route, connection)) = Route::serve(None) else { return Route::Reject };
    ///     std::thread::spawn(move || -> std::io::Result<()> {
    ///         let mut app = connection.accept()?;
    ///         let _ = app.read(&mut [0; 4096])?;
    ///         app.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
    ///     });
    ///     route
    /// }
    /// ```
    #[doc(alias = "mitm")]
    #[doc(alias = "transparent proxy")]
    #[doc(alias = "terminate connection")]
    pub fn serve(shaper: Option<Shaper>) -> io::Result<(Self, ServedConnection)> {
        Self::pair(6, UnixStream::pair()?, shaper)
    }
    /// Handle this UDP flow yourself: a local DNS or QUIC server, or a proxy that
    /// decides after the first datagram. As [`Route::serve`], but `read` and
    /// `write` on the accepted socket transfer whole datagrams. Closing it tells
    /// the app that the port is unreachable, so a QUIC client falls back to TCP
    /// at once. A flow ends after three minutes without traffic.
    ///
    /// ```no_run
    /// # use lutin_android_bridge::native::tun_relay::*;
    /// # use std::io::{Read, Write};
    /// // Inside RelayHost::route: echo everything sent to port 7.
    /// fn echo(flow: FlowInfo) -> Route {
    ///     if flow.protocol != 17 || flow.remote.port() != 7 { return Route::Forward; }
    ///     let Ok((route, flow)) = Route::serve_datagrams(None) else { return Route::Reject };
    ///     std::thread::spawn(move || -> std::io::Result<()> {
    ///         let (mut app, mut buf) = (flow.accept()?, [0; 65535]);
    ///         loop {
    ///             match app.read(&mut buf)? { 0 => return Ok(()), n => app.write_all(&buf[..n])? }
    ///         }
    ///     });
    ///     route
    /// }
    /// ```
    #[doc(alias = "udp proxy")]
    #[doc(alias = "quic")]
    pub fn serve_datagrams(shaper: Option<Shaper>) -> io::Result<(Self, ServedConnection)> {
        // Keeps message boundaries and, unlike datagram sockets, reports the end.
        // `UnixStream` only issues plain socket calls, which suit it as well.
        let (relay, host) = owned_packet_pair()?;
        let host = UnixStream::from(host);
        host.set_nonblocking(false)?;
        Self::pair(17, (relay.into(), host), shaper)
    }
    fn pair(
        protocol: u8,
        (relay, host): (UnixStream, UnixStream),
        shaper: Option<Shaper>,
    ) -> io::Result<(Self, ServedConnection)> {
        relay.set_nonblocking(true)?;
        let endpoint = Endpoint { socket: Arc::new(Mutex::new(Some(relay))), protocol, shaper };
        let served = ServedConnection { socket: host, datagrams: protocol == 17, admitted: false };
        Ok((Self::Serve(endpoint), served))
    }
}
