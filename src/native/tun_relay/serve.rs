//! Terminate a TCP connection inside this process: the app talks to a socket
//! pair instead of the network. The basis for debugging proxies, TLS inspection
//! and local mock servers. The relay keeps doing all packet and window work.
use super::{Route, Shaper};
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
    shaper: Option<Shaper>,
}
impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Endpoint")
    }
}
impl Endpoint {
    pub(super) fn open(self, protocol: u8) -> io::Result<(OwnedFd, Option<Shaper>)> {
        if protocol != 6 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "只有 TCP 连接能在本机处理"));
        }
        let socket = self.socket.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut socket = socket.ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "每次 Route::serve 只能用于一条连接")
        })?;
        socket.write_all(&[1])?;
        Ok((socket.into(), self.shaper))
    }
}

/// The other end of a connection routed with [`Route::serve`]. Dropping it
/// refuses the connection, or closes it once accepted.
pub struct ServedConnection {
    socket: UnixStream,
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
    pub fn accept(mut self) -> io::Result<UnixStream> {
        self.admitted()?;
        self.socket.write_all(&[1])?;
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
        let (relay, host) = UnixStream::pair()?;
        relay.set_nonblocking(true)?;
        let endpoint = Endpoint { socket: Arc::new(Mutex::new(Some(relay))), shaper };
        Ok((Self::Serve(endpoint), ServedConnection { socket: host, admitted: false }))
    }
}
