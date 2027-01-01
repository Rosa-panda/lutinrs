//! A single direct JSSE connection. Fixed HTTP/1.1 requests avoid URLConnection's
//! process-wide CookieHandler, Authenticator, proxy and redirect machinery.
use super::*;
use net::{
    is_redirect,
    response::{Framing, Response, Sink, BLOCK},
    DownloadSample, DownloadStop, Error as WebError, Exchange, Result as WebResult, WebMode,
    WebMethod, WebRequest, POST_BODY_LIMIT, WEB_BYTE_LIMIT,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const TCP: &CStr = c"java/net/Socket";
const SSL: &CStr = c"javax/net/ssl/SSLSocket";
const CTX: &CStr = c"javax/net/ssl/SSLContext";
const INPUT: &CStr = c"java/io/InputStream";
const OUTPUT: &CStr = c"java/io/OutputStream";

#[derive(Clone, Copy)]
struct Budget<'a> {
    start: Instant,
    limit: Duration,
    cancel: &'a AtomicBool,
}
impl Budget<'_> {
    /// The Java connect and read timeout: the whole budget, at least 1 ms
    /// (0 means "forever" to Java).
    fn timeout_ms(self) -> i32 {
        self.limit.as_millis().clamp(1, i32::MAX as u128) as i32
    }

    fn check(self) -> WebResult<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(WebError::Canceled)
        } else if self.start.elapsed() >= self.limit {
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
            let left = self.limit.saturating_sub(self.start.elapsed());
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

fn handshake(j: &Jni<'_, '_>, ssl: Obj, timeout_ms: i32) -> Result<Duration> {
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
    j.void(ssl, TCP, c"setSoTimeout", c"(I)V", &[int(timeout_ms)])?;
    let started = Instant::now();
    j.void(ssl, SSL, c"startHandshake", c"()V", &[])?;
    Ok(started.elapsed())
}

impl WebRequest<'_> {
    pub(crate) fn run<'w>(self, cancel: &AtomicBool, sink: Sink<'w>) -> WebResult<Exchange<'w>> {
        let budget = Budget { start: Instant::now(), limit: self.time_limit, cancel };
        let vm = VM.get().ok_or(WebError::Unsupported)?;
        vm.with_attached_env(|env| {
            let result = checked(env, self.connect(&Jni(env), budget, sink));
            // A cancel arriving during close must not obscure an already
            // complete response to a possibly non-idempotent operation.
            if result.is_err() {
                budget.check()?;
            } else if matches!(self.method, WebMethod::Get(_)) && cancel.load(Ordering::Acquire) {
                return Err(WebError::Canceled);
            }
            result
        })?
    }

    fn connect<'w>(&self, j: &Jni<'_, '_>, budget: Budget<'_>, sink: Sink<'w>) -> WebResult<Exchange<'w>> {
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
                    &[obj(remote.ptr), int(budget.timeout_ms())],
                )?;
                let connect_time = connecting.elapsed();
                budget.check()?;
                let checking = matches!(self.method, WebMethod::Get(_));
                let peer = if checking { tls::peer_address(j, tcp) } else { None };
                with_socket(j, wrap_tls(j, tcp, host.ptr, port)?, |ssl| {
                    let _ = send.send(j.keep(ssl)?);
                    budget.check()?;
                    let handshake_time = handshake(j, ssl, budget.timeout_ms())?;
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
                    let mut exchange = self.get_response(j, ssl, budget, sink)?;
                    if let Some(session) = session {
                        exchange.report.tls = checked(
                            j.0,
                            tls::verified_session(
                                j, session.ptr, peer, resolve_time, connect_time, handshake_time,
                            ),
                        ).ok();
                    }
                    Ok(exchange)
                })
            })
        })
    }

    fn get_response<'w>(
        &self,
        j: &Jni<'_, '_>,
        ssl: Obj,
        budget: Budget<'_>,
        sink: Sink<'w>,
    ) -> WebResult<Exchange<'w>> {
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
        let send = |bytes: &[u8]| -> WebResult<()> {
            for part in bytes.chunks(BLOCK) {
                budget.check()?;
                // SAFETY: the private array holds BLOCK bytes, and each
                // synchronous write finishes before the array is reused.
                unsafe { j.0.byte_array_region_from(array.ptr, 0, part) }?;
                write(part.len())?;
            }
            Ok(())
        };
        budget.check()?;
        let sent = Instant::now();
        send(self.headers.as_bytes())?;
        if let WebMethod::Post(body) | WebMethod::Send { body, .. } = self.method {
            // Write the caller's bytes exactly once. An exception may mean
            // partial delivery, so never reconnect or repeat a write.
            send(body)?;
            budget.check()?;
        }
        j.void(output.ptr, OUTPUT, c"flush", c"()V", &[])?;
        let read = |out: &mut [u8]| -> WebResult<usize> {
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
        };
        let mut response = match self.method {
            WebMethod::Get(_) => Response::new(read, sink, WEB_BYTE_LIMIT, "GET sample", Framing::Sample),
            WebMethod::Post(_) => {
                Response::new(read, sink, POST_BODY_LIMIT as u64, "POST response body (1 MiB)", Framing::Post)
            }
            WebMethod::Send { limit, .. } => Response::new(
                read,
                sink,
                limit,
                "HTTP response body (HttpRequest::max_response_bytes)",
                Framing::General,
            ),
        };
        let (mut report, chunked) = response.headers(self.url, budget.start)?;
        budget.check()?;
        match self.method {
            WebMethod::Post(_) => response.complete(&report, chunked, false)?,
            // A redirect that will be followed is never read: this
            // connection closes and its body cannot reach the caller's sink.
            WebMethod::Send { head, follow, .. } => {
                if !(follow && is_redirect(report.status) && report.location.is_some()) {
                    response.complete(&report, chunked, head)?;
                }
            }
            WebMethod::Get(WebMode::Download) if matches!(report.status, 200..=203 | 206..=299) => {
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
            WebMethod::Get(_) => {}
        }
        let body_bytes = response.bytes;
        let (sink, fields) = response.finish();
        Ok(Exchange { report, sink, fields, body_bytes })
    }
}
