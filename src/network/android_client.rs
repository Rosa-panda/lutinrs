//! Real connections for [`HttpRequest`](crate::network::HttpRequest): JSSE
//! TLS or plain TCP sockets opened directly (no proxy), ALPN for HTTP/2, and
//! a small process-wide pool of idle connections. Every protocol rule lives
//! in `client.rs`; this file only moves bytes and keeps sockets.
use super::*;
use super::web::{close, direct_socket, wrap_tls};
use net::{
    client::{Connector, Link, Origin, Session, Want, Wire},
    h2,
    response::{Budget, BLOCK},
    Error as WebError, Result as WebResult,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const TCP: &CStr = c"java/net/Socket";
const SSL: &CStr = c"javax/net/ssl/SSLSocket";
const PARAMETERS: &CStr = c"javax/net/ssl/SSLParameters";
const INPUT: &CStr = c"java/io/InputStream";
const OUTPUT: &CStr = c"java/io/OutputStream";
const THROWABLE: &CStr = c"java/lang/Throwable";

/// Idle connections kept per origin and in all, and how long one may idle.
const PER_ORIGIN: usize = 4;
const TOTAL: usize = 16;
const POOL_IDLE: Duration = Duration::from_secs(60);

struct Idle {
    origin: Origin,
    socket: Global,
    session: Session,
    since: Instant,
}

static POOL: Mutex<Vec<Idle>> = Mutex::new(Vec::new());

/// Close every pooled connection, for example after the network changed.
/// A TLS close sends a close_notify, so this runs on its own thread and may
/// be called from the UI thread.
pub(crate) fn close_idle() {
    let idle = std::mem::take(&mut *POOL.lock().unwrap_or_else(|e| e.into_inner()));
    if !idle.is_empty() {
        let _ = thread::Builder::new().name("http-close".into()).spawn(move || discard(idle));
    }
}

fn discard(idle: Vec<Idle>) {
    if idle.is_empty() {
        return;
    }
    let Some(vm) = VM.get() else { return };
    let _ = vm.with_attached_env(|env| {
        for conn in idle {
            match conn.socket.local(env) {
                Ok(socket) => close(&Jni(env), socket.0.ptr),
                Err(_) => {
                    let _ = env.discard_pending_exception();
                }
            }
        }
    });
}

fn sweep(pool: &mut Vec<Idle>) -> Vec<Idle> {
    let mut expired = Vec::new();
    let mut i = 0;
    while i < pool.len() {
        let stale = pool[i].since.elapsed() > POOL_IDLE
            || matches!(&pool[i].session, Session::H2(c) if !c.usable());
        if stale {
            expired.push(pool.remove(i));
        } else {
            i += 1;
        }
    }
    expired
}

/// A pooled connection for `origin`, newest first, and the expired ones to close.
fn take(origin: &Origin, want: &Want) -> (Option<Idle>, Vec<Idle>) {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let expired = sweep(&mut pool);
    let found = pool.iter().rposition(|c| {
        c.origin == *origin
            && c.since.elapsed() <= want.max_idle
            && (want.h2 || matches!(c.session, Session::H1))
    });
    (found.map(|i| pool.remove(i)), expired)
}

/// Keep a clean connection, evicting the oldest past the limits.
fn put(conn: Idle) -> Vec<Idle> {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let origin = conn.origin.clone();
    pool.push(conn);
    let mut evicted = sweep(&mut pool);
    while pool.iter().filter(|c| c.origin == origin).count() > PER_ORIGIN {
        let oldest = pool.iter().position(|c| c.origin == origin).unwrap();
        evicted.push(pool.remove(oldest));
    }
    while pool.len() > TOTAL {
        evicted.push(pool.remove(0));
    }
    evicted
}

pub(crate) struct Android {
    http2: bool,
}

impl Android {
    pub(crate) fn new(http2: bool) -> Self {
        Self { http2 }
    }
}

/// What a Java exception on a live connection means. A budget that ran out
/// is reported as such, since the watcher closed the socket for it.
fn lost(env: &Env<'_>, budget: &Budget<'_>, setup: bool) -> WebError {
    let classify = || -> Result<(bool, bool, String)> {
        let thrown = env.take_pending_exception()?.ok_or(Error::NullResult("network exception"))?;
        let j = Jni(env);
        let is = |name: &CStr, p: Obj| -> Result<bool> {
            // SAFETY: p is a live Throwable local in this frame.
            unsafe { env.find_class(name)?.is_instance(p) }
        };
        let timeout = is(c"java/net/SocketTimeoutException", thrown.0.ptr)?;
        // A refused certificate or name is final, unlike a broken link.
        let mut refused = false;
        let mut cause = Some(j.keep(thrown.0.ptr)?);
        for _ in 0..6 {
            let Some(current) = cause.take() else { break };
            let local = current.local(env)?;
            if is(c"java/security/cert/CertificateException", local.0.ptr)?
                || is(c"javax/net/ssl/SSLPeerUnverifiedException", local.0.ptr)?
            {
                refused = true;
                break;
            }
            cause = optional(j.object(local.0.ptr, THROWABLE, c"getCause", c"()Ljava/lang/Throwable;"))?
                .map(|next| j.keep(next.ptr))
                .transpose()?;
        }
        let text = string(j.object(thrown.0.ptr, THROWABLE, c"toString", c"()Ljava/lang/String;")?)?;
        Ok((timeout, refused, text))
    };
    let result = classify();
    let _ = env.discard_pending_exception();
    if let Err(error) = budget.check() {
        return error;
    }
    match result {
        Ok((true, ..)) => WebError::Timeout,
        Ok((_, true, text)) => WebError::Platform(text),
        Ok((_, _, text)) if setup => WebError::Connection(format!("cannot connect: {text}")),
        Ok((_, _, text)) => WebError::Connection(text),
        Err(error) => WebError::Connection(format!("Android socket call failed: {error}")),
    }
}

/// Turn a JNI result on a socket into the engine's error.
fn io<T>(env: &Env<'_>, budget: &Budget<'_>, setup: bool, result: Result<T>) -> WebResult<T> {
    match result {
        Ok(value) => Ok(value),
        Err(Error::PendingException) => Err(lost(env, budget, setup)),
        Err(error) => {
            let _ = env.discard_pending_exception();
            Err(error.into())
        }
    }
}

struct JavaWire<'j, 'a, 't, 'b> {
    j: &'j Jni<'a, 't>,
    input: OwnedRef<'a, 't>,
    output: OwnedRef<'a, 't>,
    array: OwnedRef<'a, 't>,
    budget: &'b Budget<'b>,
}

impl Wire for JavaWire<'_, '_, '_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> WebResult<usize> {
        self.budget.check()?;
        let want = buf.len().min(BLOCK);
        if want == 0 {
            return Ok(0);
        }
        let n = self.j.number(
            self.input.ptr,
            INPUT,
            c"read",
            c"([BII)I",
            &[obj(self.array.ptr), int(0), int(want as i32)],
        );
        let n = io(self.j.0, self.budget, false, n)?;
        if n == -1 {
            return Ok(0);
        }
        if n <= 0 || n as usize > want {
            return Err(WebError::InvalidResponse("invalid stream read count"));
        }
        // SAFETY: read returned this many bytes in our private array.
        unsafe { self.j.0.byte_array_region_into(self.array.ptr, 0, &mut buf[..n as usize]) }?;
        self.budget.progress();
        Ok(n as usize)
    }

    fn write(&mut self, bytes: &[u8]) -> WebResult<()> {
        for part in bytes.chunks(BLOCK) {
            self.budget.check()?;
            // SAFETY: the private array holds BLOCK bytes, and each
            // synchronous write finishes before the array is reused.
            unsafe { self.j.0.byte_array_region_from(self.array.ptr, 0, part) }?;
            let sent = self.j.void(
                self.output.ptr,
                OUTPUT,
                c"write",
                c"([BII)V",
                &[obj(self.array.ptr), int(0), int(part.len() as i32)],
            );
            io(self.j.0, self.budget, false, sent)?;
            self.budget.progress();
        }
        Ok(())
    }

    fn flush(&mut self) -> WebResult<()> {
        let flushed = self.j.void(self.output.ptr, OUTPUT, c"flush", c"()V", &[]);
        io(self.j.0, self.budget, false, flushed)
    }
}

impl Connector for Android {
    fn hop(
        &mut self,
        origin: &Origin,
        want: &Want,
        budget: &Budget<'_>,
        run: &mut dyn FnMut(Link<'_>) -> WebResult<bool>,
    ) -> WebResult<()> {
        let vm = VM.get().ok_or(WebError::NoActivity)?;
        let want = Want { fresh: want.fresh, max_idle: want.max_idle, h2: want.h2 && self.http2 };
        vm.with_attached_env(|env| {
            let j = Jni(env);
            if env.android_main_thread()?.is_some() {
                return Err(WebError::WrongThread);
            }
            let clean = thread::scope(|scope| -> WebResult<Option<Idle>> {
                let (watch, sockets) = mpsc::channel::<Global>();
                // The watcher closes whatever socket is current when the
                // budget runs out or the caller cancels, even mid-read.
                let mut sockets = Some(sockets);
                let mut watcher = None;
                let mut guard = |socket: &Global| -> WebResult<()> {
                    let socket = socket.local(env)?;
                    let kept = j.keep(socket.0.ptr)?;
                    match sockets.take() {
                        Some(sockets) => {
                            let started = thread::Builder::new()
                                .name("http-stop".into())
                                .spawn_scoped(scope, move || budget.watch(kept, sockets))
                                .map_err(|e| WebError::Platform(format!("Cannot guard HTTP request: {e}")))?;
                            watcher = Some(started);
                        }
                        None => {
                            let _ = watch.send(kept);
                        }
                    }
                    Ok(())
                };
                let (pooled, expired) = if want.fresh { (None, Vec::new()) } else { take(origin, &want) };
                discard(expired);
                let mut conn = None;
                if let Some(idle) = pooled {
                    if let Err(error) = guard(&idle.socket) {
                        discard(vec![idle]);
                        return Err(error);
                    }
                    // A pooled socket the server closed, or one holding an
                    // unasked-for reply, is closed here; a new one follows.
                    match healthy(&j, &idle, budget).and_then(|()| prepare(&j, &idle.socket, budget)) {
                        Ok(()) => conn = Some((idle, true, false)),
                        Err(_) => discard(vec![idle]),
                    }
                }
                let (mut conn, reused, negotiated) = match conn {
                    Some(conn) => conn,
                    None => {
                        let (conn, h2) = open(&j, origin, &want, budget, &mut guard)?;
                        (conn, false, h2)
                    }
                };
                let result = (|| {
                    let socket = conn.socket.local(env)?;
                    let mut wire = streams(&j, socket.0.ptr, budget)?;
                    if negotiated {
                        conn.session = Session::H2(Box::new(h2::Connection::start(&mut wire)?));
                    }
                    run(Link { wire: &mut wire, session: &mut conn.session, reused })
                })();
                drop(watch);
                // Join before pooling: a watcher that fired at the very end
                // may have closed this socket.
                let closed = watcher.is_some_and(|w| w.join().unwrap_or(true));
                match result {
                    Ok(true) if !closed => {
                        conn.since = Instant::now();
                        Ok(Some(conn))
                    }
                    Ok(_) => {
                        discard(vec![conn]);
                        Ok(None)
                    }
                    Err(error) => {
                        discard(vec![conn]);
                        Err(error)
                    }
                }
            })?;
            if let Some(conn) = clean {
                discard(put(conn));
            }
            Ok(())
        })?
    }
}

/// An idle HTTP/1.1 connection must have nothing to read: an end of stream
/// means the server closed it, and data would be a reply nobody asked for.
/// HTTP/2 frames may arrive at any time and are handled by the session.
fn healthy(j: &Jni<'_, '_>, idle: &Idle, budget: &Budget<'_>) -> WebResult<()> {
    if matches!(idle.session, Session::H2(_)) {
        return Ok(());
    }
    let env = j.0;
    let socket = idle.socket.local(env)?;
    io(env, budget, true, j.void(socket.0.ptr, TCP, c"setSoTimeout", c"(I)V", &[int(1)]))?;
    let input = io(env, budget, true, j.object(socket.0.ptr, TCP, c"getInputStream", c"()Ljava/io/InputStream;"))?;
    match j.number(input.ptr, INPUT, c"read", c"()I", &[]) {
        Ok(_) => Err(WebError::Connection("stale pooled connection".into())),
        Err(Error::PendingException) => match lost(env, budget, true) {
            WebError::Timeout => Ok(()),
            error => Err(error),
        },
        Err(error) => Err(error.into()),
    }
}

/// Bound every read on a pooled or new socket by what is left of the budget.
fn prepare(j: &Jni<'_, '_>, socket: &Global, budget: &Budget<'_>) -> WebResult<()> {
    budget.check()?;
    let socket = socket.local(j.0)?;
    // The watcher enforces the exact limits; a read waits at most the idle
    // limit, whatever was left of it when this connection was taken.
    let wait = budget.total_left().min(budget.idle());
    let set = j.void(socket.0.ptr, TCP, c"setSoTimeout", c"(I)V", &[int(wait.as_millis().clamp(1, i32::MAX as u128) as i32)]);
    io(j.0, budget, true, set)
}

fn streams<'j, 'a, 't, 'b>(j: &'j Jni<'a, 't>, socket: Obj, budget: &'b Budget<'b>) -> WebResult<JavaWire<'j, 'a, 't, 'b>> {
    let input = io(j.0, budget, false, j.object(socket, TCP, c"getInputStream", c"()Ljava/io/InputStream;"))?;
    let output = io(j.0, budget, false, j.object(socket, TCP, c"getOutputStream", c"()Ljava/io/OutputStream;"))?;
    let block = io(j.0, budget, false, j.static_call(c"java/nio/ByteBuffer", c"allocate", c"(I)Ljava/nio/ByteBuffer;", &[int(BLOCK as i32)]))?;
    let array = io(j.0, budget, false, j.object(block.ptr, c"java/nio/ByteBuffer", c"array", c"()[B"))?;
    Ok(JavaWire { j, input, output, array, budget })
}

/// Android's own cleartext rule for this app (manifest and network
/// security config), as URLConnection applies it.
fn cleartext_allowed(j: &Jni<'_, '_>, host: &str) -> WebResult<bool> {
    let policy = j.static_call(
        c"android/security/NetworkSecurityPolicy",
        c"getInstance",
        c"()Landroid/security/NetworkSecurityPolicy;",
        &[],
    )?;
    let host = new_key(j.0, host)?;
    let allowed = j.number(
        policy.ptr,
        c"android/security/NetworkSecurityPolicy",
        c"isCleartextTrafficPermitted",
        c"(Ljava/lang/String;)Z",
        &[obj(host.ptr)],
    );
    Ok(checked(j.0, allowed.map_err(Into::into))? != 0)
}

fn open(
    j: &Jni<'_, '_>,
    origin: &Origin,
    want: &Want,
    budget: &Budget<'_>,
    guard: &mut dyn FnMut(&Global) -> WebResult<()>,
) -> WebResult<(Idle, bool)> {
    let env = j.0;
    budget.check()?;
    if !origin.secure && !cleartext_allowed(j, &origin.host)? {
        return Err(WebError::Platform(format!(
            "This app's network security config does not permit cleartext HTTP to {}. Use https://, or allow it with uses_cleartext_traffic = true in the APK manifest settings (android:usesCleartextTraffic) or a domain-config in network_security_config.xml",
            origin.host
        )));
    }
    let host = new_key(env, &origin.host)?;
    let port = i32::from(origin.port);
    let remote = io(
        env,
        budget,
        true,
        j.construct(c"java/net/InetSocketAddress", c"(Ljava/lang/String;I)V", &[obj(host.ptr), int(port)]),
    )?;
    let tcp = direct_socket(j)?;
    let tcp_kept = j.keep(tcp.ptr)?;
    guard(&tcp_kept)?;
    let setup = (|| -> WebResult<(Idle, bool)> {
        let connect = j.void(
            tcp.ptr,
            TCP,
            c"connect",
            c"(Ljava/net/SocketAddress;I)V",
            &[obj(remote.ptr), int(budget.timeout_ms())],
        );
        io(env, budget, true, connect)?;
        budget.progress();
        // Small HTTP/2 frames and request heads go out at once.
        io(env, budget, true, j.void(tcp.ptr, TCP, c"setTcpNoDelay", c"(Z)V", &[flag(true)]))?;
        if !origin.secure {
            prepare(j, &tcp_kept, budget)?;
            let idle = Idle { origin: origin.clone(), socket: tcp_kept, session: Session::H1, since: Instant::now() };
            return Ok((idle, false));
        }
        let ssl = io(env, budget, true, wrap_tls(j, tcp.ptr, host.ptr, port))?;
        let result = (|| -> WebResult<(Global, bool)> {
            let java = |result: Result<()>| io(env, budget, true, result);
            let ssl_kept = io(env, budget, true, j.keep(ssl.ptr))?;
            guard(&ssl_kept)?;
            let parameters = io(env, budget, true, j.object(ssl.ptr, SSL, c"getSSLParameters", c"()Ljavax/net/ssl/SSLParameters;"))?;
            let https = new_key(env, "HTTPS")?;
            java(j.void(parameters.ptr, PARAMETERS, c"setEndpointIdentificationAlgorithm", c"(Ljava/lang/String;)V", &[obj(https.ptr)]))?;
            let offer = new_key(env, if want.h2 { "h2,http/1.1" } else { "http/1.1" })?;
            let comma = new_key(env, ",")?;
            let protocols = io(env, budget, true, j.call(offer.ptr, c"java/lang/String", c"split", c"(Ljava/lang/String;)[Ljava/lang/String;", &[obj(comma.ptr)]))?;
            java(j.void(parameters.ptr, PARAMETERS, c"setApplicationProtocols", c"([Ljava/lang/String;)V", &[obj(protocols.ptr)]))?;
            java(j.void(ssl.ptr, SSL, c"setSSLParameters", c"(Ljavax/net/ssl/SSLParameters;)V", &[obj(parameters.ptr)]))?;
            prepare(j, &ssl_kept, budget)?;
            let handshake = j.void(ssl.ptr, SSL, c"startHandshake", c"()V", &[]);
            io(env, budget, true, handshake)?;
            budget.progress();
            let chosen = optional(j.object(ssl.ptr, SSL, c"getApplicationProtocol", c"()Ljava/lang/String;"));
            let chosen = match io(env, budget, true, chosen)? {
                Some(name) => string(name)?,
                None => String::new(),
            };
            Ok((ssl_kept, want.h2 && chosen == "h2"))
        })();
        match result {
            Ok((socket, h2)) => Ok((Idle { origin: origin.clone(), socket, session: Session::H1, since: Instant::now() }, h2)),
            Err(error) => {
                close(j, ssl.ptr);
                Err(error)
            }
        }
    })();
    if setup.is_err() {
        close(j, tcp.ptr);
    }
    setup
}
