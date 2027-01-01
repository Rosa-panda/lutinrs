//! TLS over any connected stream, and a private certificate authority for
//! debugging proxies and local test servers. Built on Android's own TLS provider
//! (`SSLEngine`), so protocol versions, ciphers and trust follow the device.
//!
//! Client with ALPN over a socket you opened yourself, for example one that was
//! protected from a VPN:
//!
//! ```no_run
//! use lutin_android_bridge::tls::{self, ClientOptions};
//! use std::{io, net::TcpStream};
//! // On a worker thread.
//! fn get() -> io::Result<Vec<u8>> {
//!     let tcp = TcpStream::connect(("example.com", 443))?;
//!     let tls = tls::connect(tcp, "example.com", ClientOptions::default())?;
//!     tls.write_all(b"GET / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n")?;
//!     let (mut page, mut part) = (Vec::new(), [0; 8192]);
//!     loop {
//!         // A server that hangs up without TLS's closing record makes this an
//!         // `UnexpectedEof` error, since the page may be cut short.
//!         match tls.read(&mut part)? { 0 => return Ok(page), n => page.extend(&part[..n]) }
//!     }
//! }
//! ```
//!
//! Server for one host, for clients on which the user installed the authority:
//!
//! ```no_run
//! # use lutin_android_bridge::tls::{self, Authority};
//! # fn serve(stream: std::net::TcpStream) -> std::io::Result<()> {
//! let authority = Authority::create("My debugging CA")?; // keep both parts, see `from_parts`
//! let identity = authority.identity("api.example.com")?; // cache one per host
//! let tls = tls::accept(stream, &identity, &["h2", "http/1.1"])?;
//! println!("client chose {:?}", tls.alpn());
//! # Ok(()) }
//! ```
//!
//! Reading and writing take `&self`: share the stream with `Arc` and use one
//! thread per direction. Everything here blocks and needs an initialized
//! `ui_app!` process; elsewhere calls return `Unsupported`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) mod x509;
#[cfg(target_os = "android")]
use crate::raw::android::tls_engine as platform;
use std::{
    io::{self, ErrorKind, Read, Write},
    ops::Range,
    sync::{Mutex, MutexGuard},
};

#[cfg(not(target_os = "android"))]
mod platform {
    use super::{Handshake, Step};
    use std::io;
    fn no<T>() -> io::Result<T> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "TLS needs an Android ui_app! process"))
    }
    pub struct Context(std::convert::Infallible);
    pub struct Engine(std::convert::Infallible);
    pub struct Buffer(std::convert::Infallible);
    pub fn attached<T>(run: impl FnOnce() -> T) -> T {
        run()
    }
    pub fn create(_: &str) -> io::Result<(Vec<u8>, Vec<u8>)> {
        no()
    }
    pub fn trusted(_: &[u8]) -> io::Result<bool> {
        no()
    }
    pub fn verify(_: &[Vec<u8>], _: &str, _: &str, _: &[u8], _: &[u8], _: bool) -> io::Result<bool> {
        no()
    }
    impl Context {
        pub fn server(_: &[u8], _: &[u8], _: &str) -> io::Result<Self> {
            no()
        }
        pub fn certificate(&self) -> &[u8] {
            match self.0 {}
        }
        pub fn sign(&self, _: &[u8]) -> io::Result<Vec<u8>> {
            match self.0 {}
        }
    }
    impl Engine {
        pub fn client(_: &str, _: &[&str], _: bool) -> io::Result<Self> {
            no()
        }
        pub fn server(context: &Context, _: &[&str]) -> io::Result<Self> {
            match context.0 {}
        }
        pub fn begin(&self) -> io::Result<Handshake> {
            match self.0 {}
        }
        pub fn tasks(&self) -> io::Result<Handshake> {
            match self.0 {}
        }
        pub fn step(&self, _: bool, _: &Buffer, _: usize, _: &Buffer) -> io::Result<Step> {
            match self.0 {}
        }
        pub fn close_outbound(&self) {
            match self.0 {}
        }
        pub fn session(&self) -> (String, String, Option<String>) {
            match self.0 {}
        }
    }
    impl Buffer {
        pub fn new() -> io::Result<Self> {
            no()
        }
        pub fn bytes(&mut self) -> &mut [u8] {
            match self.0 {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Status {
    Underflow,
    Overflow,
    Ok,
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Handshake {
    Done,
    Task,
    Wrap,
    Unwrap,
}
pub(crate) struct Step {
    pub status: Status,
    pub handshake: Handshake,
    pub consumed: usize,
    pub produced: usize,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Run a whole connection with the thread attached to the Java VM once, instead
/// of once per call. Only an optimization for threads that read or write a lot.
pub fn attached<T>(run: impl FnOnce() -> T) -> T {
    platform::attached(run)
}

/// A certificate authority of your own, for servers on devices you control.
/// Clients accept its certificates only after the user installed
/// [`certificate`](Self::certificate) in the Android settings, and only if their
/// network security configuration trusts user certificates.
#[doc(alias = "self-signed certificate")]
#[doc(alias = "root certificate")]
#[derive(Clone)]
pub struct Authority {
    certificate: Vec<u8>,
    private_key: Vec<u8>,
}
impl Authority {
    /// Generate a P-256 key and a certificate valid for ten years.
    pub fn create(name: &str) -> io::Result<Self> {
        let (certificate, private_key) = platform::create(name)?;
        Ok(Self { certificate, private_key })
    }
    /// Restore what [`certificate`](Self::certificate) and
    /// [`private_key`](Self::private_key) returned earlier.
    pub fn from_parts(certificate: Vec<u8>, private_key: Vec<u8>) -> io::Result<Self> {
        if x509::Issuer::read(&certificate).is_none() {
            return Err(io::Error::new(ErrorKind::InvalidData, "Not a DER certificate"));
        }
        Ok(Self { certificate, private_key })
    }
    /// DER. Save it as `name.crt` for the user to install.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }
    /// PKCS#8 DER. Anyone holding it can impersonate servers towards devices that
    /// trust this authority: keep it in the app's private directory only.
    pub fn private_key(&self) -> &[u8] {
        &self.private_key
    }
    /// Whether the device's user or system store contains this certificate.
    pub fn is_installed(&self) -> io::Result<bool> {
        platform::trusted(&self.certificate)
    }
    /// Issue a certificate for one DNS name or IP address, valid for a year.
    /// Takes some milliseconds: keep the result for further connections.
    pub fn identity(&self, host: &str) -> io::Result<Identity> {
        platform::Context::server(&self.certificate, &self.private_key, host).map(Identity)
    }
}
/// A server certificate with its key, from [`Authority::identity`].
pub struct Identity(platform::Context);
impl Identity {
    /// The certificate as DER, for a protocol that does its own handshake, such
    /// as QUIC or DTLS. Clients know the issuer already.
    pub fn certificate(&self) -> &[u8] {
        self.0.certificate()
    }
    /// Sign `message` with the certificate's P-256 key and SHA-256: the TLS scheme
    /// `ecdsa_secp256r1_sha256` (0x0403), a DER signature.
    pub fn sign(&self, message: &[u8]) -> io::Result<Vec<u8>> {
        self.0.sign(message)
    }
}

/// What a server showed in a TLS 1.3 handshake that you ran yourself, for
/// example over QUIC. [`connect`] checks all this on its own.
#[derive(Clone, Copy, Debug)]
pub struct ServerProof<'a> {
    /// DER certificates in the order sent, the server's own first.
    pub chain: &'a [Vec<u8>],
    /// The signature scheme number from CertificateVerify.
    pub scheme: u16,
    /// The bytes that were signed: 64 spaces, the context string, a zero byte
    /// and the transcript hash.
    pub signed: &'a [u8],
    pub signature: &'a [u8],
}
impl ServerProof<'_> {
    /// Check the signature, the host name and the chain up to a CA that the
    /// device trusts. `Err(InvalidData)` tells why the server is not genuine.
    /// `trust_user_certificates` as in [`ClientOptions`].
    #[doc(alias = "certificate verification")]
    #[doc(alias = "X509TrustManager")]
    pub fn verify(&self, host: &str, trust_user_certificates: bool) -> io::Result<()> {
        let wrong = |why: &str| Err(io::Error::new(ErrorKind::InvalidData, why));
        if host.is_empty() || host.contains('*') {
            // A literal "*" would match a wildcard name in the certificate.
            return Err(io::Error::new(ErrorKind::InvalidInput, "Pass the server's own host name, not a pattern"));
        }
        let Some(own) = self.chain.first() else { return wrong("The server sent no certificate") };
        if !x509::matches(own, host) {
            return wrong("The certificate is for another host");
        }
        // RSA PKCS#1 v1.5 and SHA-1 are not allowed here in TLS 1.3.
        let algorithm = match self.scheme {
            0x0403 => "SHA256withECDSA",
            0x0503 => "SHA384withECDSA",
            0x0603 => "SHA512withECDSA",
            0x0804 => "SHA256withRSA/PSS",
            0x0805 => "SHA384withRSA/PSS",
            0x0806 => "SHA512withRSA/PSS",
            _ => return wrong("Unsupported signature scheme"),
        };
        if !platform::verify(self.chain, host, algorithm, self.signed, self.signature, trust_user_certificates)? {
            return wrong("The server does not own its certificate");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ClientOptions<'a> {
    /// Protocols to offer, best first.
    pub alpn: &'a [&'a str],
    /// Also trust certificates the user installed, not just the system's.
    /// The app's own network security configuration does not apply then.
    pub trust_user_certificates: bool,
}
impl Default for ClientOptions<'_> {
    fn default() -> Self {
        Self { alpn: &["http/1.1"], trust_user_certificates: false }
    }
}

struct Input {
    net: platform::Buffer,
    filled: usize,
    plain: platform::Buffer,
    ready: Range<usize>,
    closed: bool,
}
struct Output {
    plain: platform::Buffer,
    net: platform::Buffer,
}
/// An established TLS connection over `S`, such as a `TcpStream` or `UnixStream`.
pub struct TlsStream<S> {
    socket: S,
    engine: platform::Engine,
    input: Mutex<Input>,
    output: Mutex<Output>,
    protocol: String,
    cipher: String,
    alpn: Option<String>,
}

/// Connect as a client. Verifies the certificate chain and the host name like
/// any Android HTTPS client; an untrusted server is an `InvalidData` error.
/// `host` is the ASCII DNS name (also sent as SNI) or an IP address.
pub fn connect<S>(socket: S, host: &str, options: ClientOptions<'_>) -> io::Result<TlsStream<S>>
where
    for<'a> &'a S: Read + Write,
{
    let engine = platform::Engine::client(host, options.alpn, options.trust_user_certificates)?;
    TlsStream::new(socket, engine)
}
/// Answer a client with `identity`. `alpn` lists supported protocols, best first.
/// A client that does not trust the issuer makes this fail.
pub fn accept<S>(socket: S, identity: &Identity, alpn: &[&str]) -> io::Result<TlsStream<S>>
where
    for<'a> &'a S: Read + Write,
{
    TlsStream::new(socket, platform::Engine::server(&identity.0, alpn)?)
}

/// The transport ended before the peer's closing record; `partial` bytes of a
/// record were left undecrypted. Never the clean end of the data.
fn truncated(partial: usize) -> io::Error {
    io::Error::new(
        ErrorKind::UnexpectedEof,
        if partial > 0 {
            "TLS connection ended in the middle of a record"
        } else {
            "TLS connection ended without close_notify; the data may be cut short"
        },
    )
}

/// One TLS record holds at most this much.
const RECORD: usize = 16 * 1024;
impl<S> TlsStream<S>
where
    for<'a> &'a S: Read + Write,
{
    fn new(socket: S, engine: platform::Engine) -> io::Result<Self> {
        let buffer = platform::Buffer::new;
        let mut stream = Self {
            socket,
            engine,
            input: Mutex::new(Input { net: buffer()?, filled: 0, plain: buffer()?, ready: 0..0, closed: false }),
            output: Mutex::new(Output { plain: buffer()?, net: buffer()? }),
            protocol: String::new(),
            cipher: String::new(),
            alpn: None,
        };
        stream.handshake()?;
        (stream.protocol, stream.cipher, stream.alpn) = stream.engine.session();
        Ok(stream)
    }
    fn handshake(&self) -> io::Result<()> {
        let mut input = lock(&self.input);
        let mut output = lock(&self.output);
        let mut state = self.engine.begin()?;
        loop {
            state = match state {
                Handshake::Done => return Ok(()),
                Handshake::Task => self.engine.tasks()?,
                Handshake::Wrap => self.wrap(&mut output, 0)?.handshake,
                Handshake::Unwrap => match self.unwrap(&mut input) {
                    Ok(step) if step.status == Status::Closed => {
                        return Err(ErrorKind::ConnectionAborted.into())
                    }
                    Ok(step) => step.handshake,
                    Err(e) => {
                        // Tell the peer why, if the provider has an alert ready.
                        if e.kind() == ErrorKind::InvalidData {
                            let _ = self.wrap(&mut output, 0);
                        }
                        return Err(e);
                    }
                },
            };
        }
    }
    /// Encrypt `size` bytes of `output.plain`, or handshake data, and send it.
    fn wrap(&self, output: &mut Output, size: usize) -> io::Result<Step> {
        let step = self.engine.step(true, &output.plain, size, &output.net)?;
        if step.status == Status::Overflow {
            return Err(io::Error::other("The TLS provider needs a larger record buffer"));
        }
        if step.produced > 0 {
            (&self.socket).write_all(&output.net.bytes()[..step.produced])?;
        }
        Ok(step)
    }
    /// Decrypt one record, reading as needed. Plain text goes to `input.ready`.
    fn unwrap(&self, input: &mut Input) -> io::Result<Step> {
        loop {
            if input.filled > 0 {
                let step = self.engine.step(false, &input.net, input.filled, &input.plain)?;
                input.net.bytes().copy_within(step.consumed..input.filled, 0);
                input.filled -= step.consumed;
                input.ready = 0..step.produced;
                match step.status {
                    Status::Underflow => {}
                    Status::Overflow => return Err(io::Error::other("The TLS provider needs a larger data buffer")),
                    _ => return Ok(step),
                }
            }
            let filled = input.filled;
            let room = &mut input.net.bytes()[filled..];
            if room.is_empty() {
                return Err(io::Error::new(ErrorKind::InvalidData, "TLS record too long"));
            }
            match (&self.socket).read(room) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => input.filled += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
    /// Decrypted bytes; 0 only after the peer's closing record (`close_notify`).
    /// A connection that ends without one, or in the middle of a record, is an
    /// `UnexpectedEof` error: anyone on the path can cut a connection, so the
    /// data may be incomplete. A protocol that frames its own messages, such as
    /// HTTP with `Content-Length` or chunks, may still accept a complete message.
    /// A read timeout set on the socket surfaces as `WouldBlock` or `TimedOut`,
    /// after which reading can go on.
    pub fn read(&self, out: &mut [u8]) -> io::Result<usize> {
        let mut input = lock(&self.input);
        loop {
            if !input.ready.is_empty() {
                let n = input.ready.len().min(out.len());
                let from = input.ready.start;
                out[..n].copy_from_slice(&input.plain.bytes()[from..from + n]);
                input.ready.start += n;
                return Ok(n);
            }
            if input.closed || out.is_empty() {
                return Ok(0);
            }
            let step = match self.unwrap(&mut input) {
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Err(truncated(input.filled)),
                other => other?,
            };
            input.closed |= step.status == Status::Closed;
            match step.handshake {
                Handshake::Wrap => {
                    self.wrap(&mut lock(&self.output), 0)?;
                }
                Handshake::Task => {
                    self.engine.tasks()?;
                }
                _ => {}
            }
        }
    }
    /// Encrypt and send everything.
    pub fn write_all(&self, data: &[u8]) -> io::Result<()> {
        let mut output = lock(&self.output);
        for part in data.chunks(RECORD) {
            output.plain.bytes()[..part.len()].copy_from_slice(part);
            let mut left = part.len();
            while left > 0 {
                let step = self.wrap(&mut output, left)?;
                if step.status == Status::Closed {
                    return Err(ErrorKind::BrokenPipe.into());
                }
                if step.consumed == 0 && step.produced == 0 {
                    return Err(io::Error::other("The TLS provider made no progress"));
                }
                output.plain.bytes().copy_within(step.consumed..left, 0);
                left -= step.consumed;
            }
        }
        Ok(())
    }
    /// Announce the end of this side's data. Shut the socket down yourself.
    pub fn close(&self) -> io::Result<()> {
        let mut output = lock(&self.output);
        self.engine.close_outbound();
        while self.wrap(&mut output, 0)?.produced > 0 {}
        Ok(())
    }
}
impl<S> TlsStream<S> {
    pub fn socket(&self) -> &S {
        &self.socket
    }
    /// Such as `TLSv1.3`.
    pub fn protocol(&self) -> &str {
        &self.protocol
    }
    pub fn cipher_suite(&self) -> &str {
        &self.cipher
    }
    /// The negotiated protocol, if both sides use ALPN.
    pub fn alpn(&self) -> Option<&str> {
        self.alpn.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_without_close_notify_is_an_error() {
        for partial in [0, 1, 5000] {
            let e = truncated(partial);
            assert_eq!(e.kind(), ErrorKind::UnexpectedEof);
            assert_eq!(e.to_string().contains("middle of a record"), partial > 0);
        }
    }
}
