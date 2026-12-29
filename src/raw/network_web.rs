//! A single direct JSSE connection. Fixed HTTP/1.1 requests avoid URLConnection's
//! process-wide CookieHandler, Authenticator, proxy and redirect machinery.
use super::*;
use net::{
    DownloadSample, DownloadStop, Error as WebError, Result as WebResult, WebMode, WebReport,
    WebMethod, WebRequest, POST_BODY_LIMIT, WEB_BYTE_LIMIT, WEB_TIME_LIMIT,
};
use std::{
    sync::{mpsc, TryLockError},
    thread,
    time::{Duration, Instant},
};

const TCP: &CStr = c"java/net/Socket";
const SSL: &CStr = c"javax/net/ssl/SSLSocket";
const CTX: &CStr = c"javax/net/ssl/SSLContext";
const INPUT: &CStr = c"java/io/InputStream";
const OUTPUT: &CStr = c"java/io/OutputStream";
const BLOCK: usize = 16 << 10;
const TIMEOUT_MS: i32 = WEB_TIME_LIMIT.as_millis() as i32;

#[derive(Clone, Copy)]
struct Budget<'a> {
    start: Instant,
    cancel: &'a AtomicBool,
}
impl Budget<'_> {
    fn check(self) -> WebResult<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(WebError::Canceled)
        } else if self.start.elapsed() >= WEB_TIME_LIMIT {
            Err(WebError::Timeout)
        } else {
            Ok(())
        }
    }

    // Socket timeouts alone cannot bound a peer that sends a trickle of data.
    // Close the current Java socket, never a borrowed fd. Only VM-owned globals
    // cross threads; dropping the sender ends this scoped waiter immediately.
    fn watch(self, mut current: Global, sockets: mpsc::Receiver<Global>) {
        while self.check().is_ok() {
            let left = WEB_TIME_LIMIT.saturating_sub(self.start.elapsed());
            match sockets.recv_timeout(left.min(Duration::from_millis(80))) {
                Ok(ssl) => current = ssl,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        if let Some(vm) = VM.get() {
            let _ = vm.with_attached_env(|env| {
                if let Ok(socket) = current.local(env) {
                    close(&Jni(env), socket.0.ptr);
                } else {
                    let _ = env.discard_pending_exception();
                }
            });
        }
    }
}

fn close(j: &Jni<'_, '_>, socket: Obj) {
    if j.void(socket, TCP, c"close", c"()V", &[]).is_err() {
        let _ = j.0.discard_pending_exception();
    }
}

fn with_socket<T>(
    j: &Jni<'_, '_>,
    socket: OwnedRef<'_, '_>,
    run: impl FnOnce(Obj) -> WebResult<T>,
) -> WebResult<T> {
    // Preserve a pending JSSE/I/O exception before calling close on either layer.
    let result = checked(j.0, run(socket.ptr));
    close(j, socket.ptr);
    result
}

fn direct_socket<'a, 't>(j: &Jni<'a, 't>) -> Result<OwnedRef<'a, 't>> {
    let env = j.0;
    let proxy = env.find_class(c"java/net/Proxy")?;
    let table = env.ready_table()?;
    // SAFETY: Proxy.NO_PROXY is a public static final java.net.Proxy.
    let direct = unsafe {
        let field = addr_of!((*table).get_static_field_id)
            .read()
            .ok_or(Error::MissingFunction("GetStaticFieldID"))?;
        let get = addr_of!((*table).get_static_object_field)
            .read()
            .ok_or(Error::MissingFunction("GetStaticObjectField"))?;
        let delete = addr_of!((*table).delete_local_ref)
            .read()
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let class = proxy.0.ptr.as_ptr();
        let id = env.checked_pointer(
            field(env.ptr.as_ptr(), class, c"NO_PROXY".as_ptr(), c"Ljava/net/Proxy;".as_ptr()),
            "Proxy.NO_PROXY",
        )?;
        env.owned_ref(get(env.ptr.as_ptr(), class, id.as_ptr()), delete, "Proxy.NO_PROXY")?
    };
    j.construct(TCP, c"(Ljava/net/Proxy;)V", &[obj(direct.ptr)])
}

fn wrap_tls<'a, 't>(j: &Jni<'a, 't>, tcp: Obj, host: Obj, port: i32) -> Result<OwnedRef<'a, 't>> {
    let algorithm = new_key(j.0, "TLS")?;
    let context = j.static_call(
        CTX,
        c"getInstance",
        c"(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;",
        &[obj(algorithm.ptr)],
    )?;
    // An empty KeyManager[] offers no client identity. Null TrustManager[]
    // selects the platform trust managers, including Android app trust policy.
    let key_type = j.0.find_class(c"javax/net/ssl/KeyManager")?;
    let keys = j.static_call(
        c"java/lang/reflect/Array",
        c"newInstance",
        c"(Ljava/lang/Class;I)Ljava/lang/Object;",
        &[obj(key_type.0.ptr), int(0)],
    )?;
    j.void(
        context.ptr,
        CTX,
        c"init",
        c"([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V",
        &[obj(keys.ptr), null(), null()],
    )?;
    let factory = j.object(
        context.ptr,
        CTX,
        c"getSocketFactory",
        c"()Ljavax/net/ssl/SSLSocketFactory;",
    )?;
    let ssl = j.call(
        factory.ptr,
        c"javax/net/ssl/SSLSocketFactory",
        c"createSocket",
        c"(Ljava/net/Socket;Ljava/lang/String;IZ)Ljava/net/Socket;",
        &[obj(tcp), obj(host), int(port), flag(true)],
    )?;
    // SAFETY: the factory declares Socket; check the subtype before SSL calls.
    if !unsafe { j.0.find_class(SSL)?.is_instance(ssl.ptr) }? {
        return Err(Error::UnexpectedJavaType("SSLSocket"));
    }
    Ok(ssl)
}

fn handshake(j: &Jni<'_, '_>, ssl: Obj) -> Result<Duration> {
    let parameters = j.object(ssl, SSL, c"getSSLParameters", c"()Ljavax/net/ssl/SSLParameters;")?;
    let https = new_key(j.0, "HTTPS")?;
    j.void(
        parameters.ptr,
        c"javax/net/ssl/SSLParameters",
        c"setEndpointIdentificationAlgorithm",
        c"(Ljava/lang/String;)V",
        &[obj(https.ptr)],
    )?;
    j.void(ssl, SSL, c"setSSLParameters", c"(Ljavax/net/ssl/SSLParameters;)V", &[obj(parameters.ptr)])?;
    j.void(ssl, TCP, c"setSoTimeout", c"(I)V", &[int(TIMEOUT_MS)])?;
    let started = Instant::now();
    j.void(ssl, SSL, c"startHandshake", c"()V", &[])?;
    Ok(started.elapsed())
}

type Exchange = (WebReport, Vec<u8>);

impl WebRequest<'_> {
    pub(crate) fn run(self, cancel: &AtomicBool) -> WebResult<Exchange> {
        static ACTIVE: Mutex<()> = Mutex::new(());
        let _permit = match ACTIVE.try_lock() {
            Ok(g) => g,
            Err(TryLockError::WouldBlock) => return Err(WebError::Busy),
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        let budget = Budget { start: Instant::now(), cancel };
        let vm = VM.get().ok_or(WebError::Unsupported)?;
        vm.with_attached_env(|env| {
            let result = checked(env, self.connect(&Jni(env), budget));
            // A cancel arriving during close must not obscure an already
            // complete POST response to a possibly non-idempotent operation.
            if result.is_err() {
                budget.check()?;
            } else if matches!(self.method, WebMethod::Get(_)) && cancel.load(Ordering::Acquire) {
                return Err(WebError::Canceled);
            }
            result
        })?
    }

    fn connect(&self, j: &Jni<'_, '_>, budget: Budget<'_>) -> WebResult<Exchange> {
        if j.0.android_main_thread()?.is_some() {
            return Err(WebError::WrongThread);
        }
        budget.check()?;
        let host = new_key(j.0, self.host)?;
        let port = i32::from(self.port);
        let resolving = self.host.parse::<IpAddr>().is_err().then(Instant::now);
        let remote = j.construct(
            c"java/net/InetSocketAddress",
            c"(Ljava/lang/String;I)V",
            &[obj(host.ptr), int(port)],
        )?;
        let resolve_time = resolving.map(|start| start.elapsed());
        budget.check()?;
        with_socket(j, direct_socket(j)?, |tcp| {
            thread::scope(|scope| {
                let (send, recv) = mpsc::channel();
                let current = j.keep(tcp)?;
                thread::Builder::new()
                    .name("https-stop".into())
                    .spawn_scoped(scope, move || budget.watch(current, recv))
                    .map_err(|e| WebError::Platform(format!("Cannot guard HTTPS request: {e}")))?;
                budget.check()?;
                let connecting = Instant::now();
                j.void(
                    tcp,
                    TCP,
                    c"connect",
                    c"(Ljava/net/SocketAddress;I)V",
                    &[obj(remote.ptr), int(TIMEOUT_MS)],
                )?;
                let connect_time = connecting.elapsed();
                budget.check()?;
                let checking = matches!(self.method, WebMethod::Get(_));
                let peer = if checking { tls::peer_address(j, tcp) } else { None };
                with_socket(j, wrap_tls(j, tcp, host.ptr, port)?, |ssl| {
                    let _ = send.send(j.keep(ssl)?);
                    budget.check()?;
                    let handshake_time = handshake(j, ssl)?;
                    // Only GET diagnostics need session metadata. Decode the
                    // certificates after both HTTP clocks stop.
                    let session = if checking {
                        checked(
                            j.0,
                            j.object(ssl, SSL, c"getSession", c"()Ljavax/net/ssl/SSLSession;")
                                .map_err(Into::into),
                        ).ok()
                    } else {
                        None
                    };
                    let (mut report, body) = self.get_response(j, ssl, budget)?;
                    if let Some(session) = session {
                        report.tls = checked(
                            j.0,
                            tls::verified_session(
                                j, session.ptr, peer, resolve_time, connect_time, handshake_time,
                            ),
                        ).ok();
                    }
                    Ok((report, body))
                })
            })
        })
    }

    fn get_response(&self, j: &Jni<'_, '_>, ssl: Obj, budget: Budget<'_>) -> WebResult<Exchange> {
        let input = j.object(ssl, TCP, c"getInputStream", c"()Ljava/io/InputStream;")?;
        let output = j.object(ssl, TCP, c"getOutputStream", c"()Ljava/io/OutputStream;")?;
        let block = j.static_call(
            c"java/nio/ByteBuffer",
            c"allocate",
            c"(I)Ljava/nio/ByteBuffer;",
            &[int(BLOCK as i32)],
        )?;
        let array = j.object(block.ptr, c"java/nio/ByteBuffer", c"array", c"()[B")?;
        let write = |len: usize| {
            j.void(
                output.ptr,
                OUTPUT,
                c"write",
                c"([BII)V",
                &[obj(array.ptr), int(0), int(len as i32)],
            )
        };
        // SAFETY: the validated URL plus fixed headers fit in this private
        // byte[]. Each synchronous write finishes before the array is reused.
        unsafe { j.0.byte_array_region_from(array.ptr, 0, self.headers.as_bytes()) }?;
        budget.check()?;
        let sent = Instant::now();
        write(self.headers.len())?;
        if let WebMethod::Post(body) = self.method {
            // Write the caller's bytes exactly once. An exception may mean
            // partial delivery, so never reconnect or repeat a write.
            for part in body.chunks(BLOCK) {
                budget.check()?;
                // SAFETY: the private array holds BLOCK bytes; no concurrent reader.
                unsafe { j.0.byte_array_region_from(array.ptr, 0, part) }?;
                write(part.len())?;
            }
            budget.check()?;
        }
        j.void(output.ptr, OUTPUT, c"flush", c"()V", &[])?;
        let mut response = Response {
            read: |out: &mut [u8]| -> WebResult<usize> {
                budget.check()?;
                let result = j.number(
                    input.ptr,
                    INPUT,
                    c"read",
                    c"([BII)I",
                    &[obj(array.ptr), int(0), int(out.len() as i32)],
                );
                let n = checked(j.0, result.map_err(Into::into));
                budget.check()?;
                let n = n?;
                if n == -1 {
                    return Ok(0);
                }
                if n <= 0 || n as usize > out.len() {
                    return Err(WebError::InvalidResponse("invalid stream read count"));
                }
                // SAFETY: read returned this many bytes in our private array.
                unsafe { j.0.byte_array_region_into(array.ptr, 0, &mut out[..n as usize]) }?;
                Ok(n as usize)
            },
            buf: [0; BLOCK],
            pos: 0,
            end: 0,
            metadata: 64 << 10,
            bytes: 0,
            collected: matches!(self.method, WebMethod::Post(_)).then(|| Vec::with_capacity(BLOCK)),
        };
        let (mut report, chunked) = response.headers(self.url, budget.start)?;
        budget.check()?;
        if matches!(self.method, WebMethod::Post(_)) {
            response.complete_post(&report, chunked)?;
        } else if matches!(self.method, WebMethod::Get(WebMode::Download))
            && matches!(report.status, 200..=203 | 206..=299)
        {
            let result = checked(j.0, response.body(report.content_length, chunked));
            let stop = match result {
                Ok(stop) => stop,
                Err(WebError::Canceled) => return Err(WebError::Canceled),
                Err(WebError::Timeout) => DownloadStop::TimeLimit,
                Err(e) => DownloadStop::Interrupted(e.to_string()),
            };
            report.download = Some(DownloadSample {
                bytes: response.bytes,
                elapsed: sent.elapsed(),
                stop,
            });
        }
        Ok((report, response.collected.unwrap_or_default()))
    }
}

// A single, non-reusable HTTP/1.x response. Never allocate from Content-Length
// or a chunk size. Bound both useful payload and non-payload work independently.
struct Response<F> {
    read: F,
    buf: [u8; BLOCK],
    pos: usize,
    end: usize,
    metadata: usize,
    bytes: u64,
    // Only POST collects payload. GET measurements continue to discard it.
    collected: Option<Vec<u8>>,
}
impl<F: FnMut(&mut [u8]) -> WebResult<usize>> Response<F> {
    fn room(&self) -> u64 {
        let limit = if self.collected.is_some() { POST_BODY_LIMIT as u64 } else { WEB_BYTE_LIMIT };
        limit.saturating_sub(self.bytes)
    }

    fn fill(&mut self, max: usize) -> WebResult<bool> {
        if self.pos == self.end {
            // At the POST ceiling, still allow framing reads or a one-byte
            // EOF probe. No extra payload byte can enter the returned body.
            let room = self.room().max(1) as usize;
            self.end = (self.read)(&mut self.buf[..max.min(BLOCK).min(room)])?;
            self.pos = 0;
        }
        Ok(self.pos < self.end)
    }

    fn line(&mut self) -> WebResult<String> {
        let mut bytes = Vec::new();
        loop {
            if self.metadata == 0 {
                return Err(WebError::Limit("HTTP headers or chunk framing"));
            }
            if !self.fill(self.metadata)? {
                return Err(WebError::InvalidResponse("EOF in HTTP framing"));
            }
            let buf = &self.buf[self.pos..self.end];
            let n = buf.iter().position(|&b| b == b'\n').map_or(buf.len(), |i| i + 1);
            if n > self.metadata || bytes.len() + n > BLOCK {
                return Err(WebError::Limit("HTTP line (16 KiB) or framing"));
            }
            self.metadata -= n;
            bytes.extend_from_slice(&buf[..n]);
            self.pos += n;
            if bytes.last() == Some(&b'\n') {
                break;
            }
        }
        let line = bytes.strip_suffix(b"\r\n").ok_or(WebError::InvalidResponse("missing CRLF"))?;
        if line.iter().any(|&b| b.is_ascii_control() && b != b'\t') {
            return Err(WebError::InvalidResponse("control character in HTTP line"));
        }
        Ok(String::from_utf8_lossy(line).into_owned())
    }

    fn field(line: &str) -> WebResult<(&str, &str)> {
        let (name, value) = line.split_once(':')
            .ok_or(WebError::InvalidResponse("malformed header field"))?;
        if name.is_empty() || !name.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
        }) {
            return Err(WebError::InvalidResponse("invalid field name"));
        }
        Ok((name, value.trim_matches([' ', '\t'])))
    }

    fn headers(&mut self, url: &str, start: Instant) -> WebResult<(WebReport, bool)> {
        loop {
            let line = self.line()?;
            let mut words = line.split_ascii_whitespace();
            if !matches!(words.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
                return Err(WebError::InvalidResponse("expected HTTP/1.0 or HTTP/1.1"));
            }
            let status = words.next()
                .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|s| (100..=599).contains(s))
                .ok_or(WebError::InvalidResponse("invalid status code"))?;
            let mut content_type = None;
            let mut content_length = None;
            let mut location = None;
            let mut chunked = false;
            let mut encoded = false;
            loop {
                let line = self.line()?;
                if line.is_empty() {
                    break;
                }
                let (name, value) = Self::field(&line)?;
                if name.eq_ignore_ascii_case("Content-Length") {
                    for item in value.split(',') {
                        let item = item.trim_matches([' ', '\t']);
                        let length = item.parse::<u64>().ok()
                            .filter(|_| item.bytes().all(|b| b.is_ascii_digit()))
                            .ok_or(WebError::InvalidResponse("invalid Content-Length"))?;
                        if content_length.replace(length).is_some_and(|old| old != length) {
                            return Err(WebError::InvalidResponse("conflicting Content-Lengths"));
                        }
                    }
                } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
                    if chunked || !value.eq_ignore_ascii_case("chunked") {
                        return Err(WebError::InvalidResponse("unsupported Transfer-Encoding"));
                    }
                    chunked = true;
                } else if name.eq_ignore_ascii_case("Content-Encoding") {
                    // A later identity field must not mask a previous coding.
                    encoded |= !value.eq_ignore_ascii_case("identity");
                } else if name.eq_ignore_ascii_case("Content-Type") && !value.is_empty() {
                    content_type = Some(value.to_owned());
                } else if name.eq_ignore_ascii_case("Location") && !value.is_empty() {
                    location = Some(value.to_owned());
                }
            }
            if chunked && content_length.is_some() {
                return Err(WebError::InvalidResponse("ambiguous message length"));
            }
            // Skip informational responses such as Early Hints. Never upgrade.
            if status < 200 && status != 101 {
                continue;
            }
            if self.collected.is_some() && encoded && !matches!(status, 204 | 205 | 304) {
                return Err(WebError::InvalidResponse("unsupported Content-Encoding; expected identity"));
            }
            let report = WebReport {
                url: url.to_owned(),
                status,
                elapsed: start.elapsed(),
                content_type,
                content_length,
                location,
                tls: None,
                download: None,
            };
            return Ok((report, chunked));
        }
    }

    fn complete_post(&mut self, report: &WebReport, chunked: bool) -> WebResult<()> {
        let status = report.status;
        if status == 101 {
            return Err(WebError::InvalidResponse("unsolicited protocol upgrade"));
        }
        // A 304 length describes a selected representation, not a body here.
        // A 205 may explicitly frame zero bytes with a terminating chunk.
        if (matches!(status, 204 | 205) && report.content_length.is_some_and(|n| n != 0))
            || (status == 204 && chunked)
        {
            return Err(WebError::InvalidResponse("body declared for a no-content status"));
        }
        let framed = !matches!(status, 204 | 205 | 304) || (status == 205 && chunked);
        if framed && self.body(report.content_length, chunked)? != DownloadStop::Complete {
            return Err(WebError::Limit("POST response body (1 MiB)"));
        }
        // This connection has only one request. Surplus buffered data cannot
        // belong to a second response or to an upgraded protocol.
        if self.pos != self.end || (status == 205 && self.bytes != 0) {
            return Err(WebError::InvalidResponse("unexpected data after HTTP response"));
        }
        Ok(())
    }

    fn body(&mut self, length: Option<u64>, chunked: bool) -> WebResult<DownloadStop> {
        if !chunked {
            return self.payload(length);
        }
        self.metadata = 256 << 10;
        loop {
            let line = self.line()?;
            let size = line.split_once(';').map_or(line.as_str(), |(s, _)| s).trim_end_matches([' ', '\t']);
            let count = u64::from_str_radix(size, 16).ok()
                .filter(|_| size.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(WebError::InvalidResponse("invalid chunk size"))?;
            if count == 0 {
                loop {
                    let trailer = self.line()?;
                    if trailer.is_empty() {
                        return Ok(DownloadStop::Complete);
                    }
                    if self.collected.is_some() {
                        let (name, _) = Self::field(&trailer)?;
                        if ["Content-Length", "Transfer-Encoding", "Content-Encoding", "Content-Type"]
                            .iter().any(|field| name.eq_ignore_ascii_case(field))
                        {
                            return Err(WebError::InvalidResponse("framing or content metadata in trailer"));
                        }
                    }
                }
            }
            self.payload(Some(count))?;
            if self.collected.is_none() && self.bytes == WEB_BYTE_LIMIT {
                return Ok(DownloadStop::ByteLimit);
            }
            if !self.line()?.is_empty() {
                return Err(WebError::InvalidResponse("missing CRLF after chunk"));
            }
        }
    }

    fn payload(&mut self, mut left: Option<u64>) -> WebResult<DownloadStop> {
        if self.collected.is_some() && left.is_some_and(|n| n > self.room()) {
            return Err(WebError::Limit("POST response body (1 MiB)"));
        }
        while left != Some(0) {
            let room = self.room();
            if room == 0 {
                if self.collected.is_none() {
                    return Ok(DownloadStop::ByteLimit);
                }
                // Only an EOF-delimited POST can reach this point. A payload
                // exactly at the limit is complete only if EOF actually follows.
                return if self.fill(1)? {
                    Err(WebError::Limit("POST response body (1 MiB)"))
                } else {
                    Ok(DownloadStop::Complete)
                };
            }
            let want = room.min(left.unwrap_or(room)) as usize;
            if !self.fill(want)? {
                return if left.is_none() {
                    Ok(DownloadStop::Complete)
                } else {
                    Err(WebError::InvalidResponse("body ended before its declared length"))
                };
            }
            let n = want.min(self.end - self.pos);
            if let Some(body) = &mut self.collected {
                body.extend_from_slice(&self.buf[self.pos..self.pos + n]);
            }
            self.pos += n;
            self.bytes += n as u64;
            if let Some(remaining) = &mut left {
                *remaining -= n as u64;
            }
        }
        Ok(DownloadStop::Complete)
    }
}
