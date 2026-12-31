//! A single, private JSSE handshake. Observe the server's input to trust
//! validation *before* delegating to Android, keeping the original exception.
//! No process defaults are changed and no socket or TLS context is exported.
use super::*;
use net::{Certificate, TlsReport, Validation};
use std::time::{Duration, Instant};

const TCP: &CStr = c"java/net/Socket";
const SSL: &CStr = c"javax/net/ssl/SSLSocket";
const SESSION: &CStr = c"javax/net/ssl/SSLSession";
const FACTORY: &CStr = c"javax/net/ssl/TrustManagerFactory";
const TRUST: &CStr = c"javax/net/ssl/X509ExtendedTrustManager";
const CTX: &CStr = c"javax/net/ssl/SSLContext";
const X509: &CStr = c"java/security/cert/X509Certificate";
const CHAIN: &str = "[Ljava/security/cert/X509Certificate;";
const VERIFY: &CStr = c"([Ljava/security/cert/X509Certificate;Ljava/lang/String;)V";

impl<'a, 't> Jni<'a, 't> {
    fn object_array(&self, ty: &CStr, first: Option<Obj>) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let class = env.find_class(ty)?;
        let table = env.ready_table()?;
        // SAFETY: empty array or one instance implementing the element type.
        unsafe {
            let new = addr_of!((*table).new_object_array)
                .read()
                .ok_or(Error::MissingFunction("NewObjectArray"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let array = new(
                env.ptr.as_ptr(),
                i32::from(first.is_some()),
                class.0.ptr.as_ptr(),
                first.map_or(ptr::null_mut(), Obj::as_ptr),
            );
            env.owned_ref(array, delete, "TLS array")
        }
    }
    fn element(&self, array: Obj, i: usize) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: callers pass SDK object arrays with a bounded element count.
        unsafe {
            let get = addr_of!((*table).get_object_array_element)
                .read()
                .ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            env.owned_ref(
                get(env.ptr.as_ptr(), array.as_ptr(), i as i32),
                delete,
                "TLS array element",
            )
        }
    }
    fn trust_manager(&self) -> Result<OwnedRef<'a, 't>> {
        let alg = self.static_call(
            FACTORY,
            c"getDefaultAlgorithm",
            c"()Ljava/lang/String;",
            &[],
        )?;
        let factory = self.static_call(
            FACTORY,
            c"getInstance",
            c"(Ljava/lang/String;)Ljavax/net/ssl/TrustManagerFactory;",
            &[obj(alg.ptr)],
        )?;
        self.void(
            factory.ptr,
            FACTORY,
            c"init",
            c"(Ljava/security/KeyStore;)V",
            &[null()],
        )?;
        let managers = self.object(
            factory.ptr,
            FACTORY,
            c"getTrustManagers",
            c"()[Ljavax/net/ssl/TrustManager;",
        )?;
        let ty = self.0.find_class(TRUST)?;
        for i in 0..self.array_size(managers.ptr, 16)? {
            let m = self.element(managers.ptr, i)?;
            // SAFETY: manager is a live SDK TrustManager reference.
            if unsafe { ty.is_instance(m.ptr) }? {
                return Ok(m);
            }
        }
        // Never downgrade to a trust check that lacks the socket/host context.
        Err(Error::UnexpectedJavaType(
            "Android X509ExtendedTrustManager",
        ))
    }
    fn inspector(&self) -> Result<OwnedRef<'a, 't>> {
        let methods = [
            crate::Method {
                name: "checkServerTrusted",
                params: &[CHAIN, "Ljava/lang/String;"],
                ret: "V",
            },
            crate::Method {
                name: "checkClientTrusted",
                params: &[CHAIN, "Ljava/lang/String;"],
                ret: "V",
            },
            crate::Method {
                name: "getAcceptedIssuers",
                params: &[],
                ret: CHAIN,
            },
        ];
        let dex = crate::interface(
            "Ldev/lutinrs/PeerCheck;",
            "Ljavax/net/ssl/X509TrustManager;",
            &methods,
        )
        .map_err(|_| Error::InvalidClassName)?;
        // SAFETY: only platform classes are referenced. Each private context
        // has a separate generated stateless listener and no shared session cache.
        let loader = self.static_call(
            c"java/lang/ClassLoader",
            c"getSystemClassLoader",
            c"()Ljava/lang/ClassLoader;",
            &[],
        )?;
        let class = unsafe {
            let class =
                self.0
                    .load_embedded_dex_class(Some(loader.ptr), &dex, c"dev.lutinrs.PeerCheck")?;
            class.register_natives(&[
                NativeMethod::new(
                    c"checkServerTrusted",
                    VERIFY,
                    NonNull::new(verify_server as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
                NativeMethod::new(
                    c"checkClientTrusted",
                    VERIFY,
                    NonNull::new(reject_client as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
                NativeMethod::new(
                    c"getAcceptedIssuers",
                    c"()[Ljava/security/cert/X509Certificate;",
                    NonNull::new(issuers as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            ])?;
            class
        };
        // SAFETY: generated listener with no fields or constructor state.
        let observer = unsafe { class.alloc_instance() }?;
        let managers = self.object_array(c"javax/net/ssl/TrustManager", Some(observer.0.ptr))?;
        let algo = new_key(self.0, "TLS")?;
        let ctx = self.static_call(
            CTX,
            c"getInstance",
            c"(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;",
            &[obj(algo.ptr)],
        )?;
        self.void(ctx.ptr,CTX,c"init",c"([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V",&[null(),obj(managers.ptr),null()])?;
        self.object(
            ctx.ptr,
            CTX,
            c"getSocketFactory",
            c"()Ljavax/net/ssl/SSLSocketFactory;",
        )
    }
    fn session_fields(&self, ssl: Obj, name: &CStr) -> Result<(Option<String>, Option<String>)> {
        let Some(session) = optional(self.object(ssl, SSL, name, c"()Ljavax/net/ssl/SSLSession;"))?
        else {
            return Ok((None, None));
        };
        self.session_info(session.ptr)
    }
    fn session_info(&self, session: Obj) -> Result<(Option<String>, Option<String>)> {
        let field = |getter: &CStr| {
            string(self.object(session, SESSION, getter, c"()Ljava/lang/String;")?)
        };
        let version = field(c"getProtocol")?;
        let suite = field(c"getCipherSuite")?;
        Ok((
            (version != "NONE").then_some(version),
            (!suite.ends_with("_NULL_WITH_NULL_NULL")).then_some(suite),
        ))
    }
    fn presented_chain(&self, peer_chain: Obj) -> Result<Vec<Certificate>> {
        let count = self.array_size(peer_chain, 32)?;
        if count == 0 {
            return Err(Error::NullResult("empty peer chain"));
        }
        let x509 = self.0.find_class(X509)?;
        let mut chain = Vec::with_capacity(count);
        let mut remaining = 2 << 20;
        for i in 0..count {
            let cert = self.element(peer_chain, i)?;
            // SAFETY: SSLSession declares Certificate[], not X509Certificate[].
            // Check each live element before using any X.509-specific getters.
            if !unsafe { x509.is_instance(cert.ptr) }? {
                return Err(Error::UnexpectedJavaType("X509Certificate"));
            }
            chain.push(self.certificate(cert.ptr, &mut remaining)?);
        }
        Ok(chain)
    }
    fn certificate(&self, p: Obj, remaining: &mut usize) -> Result<Certificate> {
        let principal = |name: &CStr| {
            let who = self.object(p, X509, name, c"()Ljavax/security/auth/x500/X500Principal;")?;
            string(self.object(
                who.ptr,
                c"javax/security/auth/x500/X500Principal",
                c"getName",
                c"()Ljava/lang/String;",
            )?)
        };
        let date = |name: &CStr| -> Result<i64> {
            let date = self.object(p, X509, name, c"()Ljava/util/Date;")?;
            let env = self.0;
            let class = env.find_class(c"java/util/Date")?;
            let mid = method_id(env, &class, c"getTime", c"()J", "Date.getTime")?;
            let table = env.ready_table()?;
            // SAFETY: java.util.Date.getTime returns a long and takes no arguments.
            let ms = unsafe {
                let get = addr_of!((*table).call_long_method_a)
                    .read()
                    .ok_or(Error::MissingFunction("CallLongMethodA"))?;
                get(
                    env.ptr.as_ptr(),
                    date.ptr.as_ptr(),
                    mid.as_ptr(),
                    ptr::null(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            Ok(ms)
        };
        let bytes = self.object(p, X509, c"getEncoded", c"()[B")?;
        let der = self.bytes(bytes.ptr, (*remaining).min(512 << 10))?;
        *remaining -= der.len();
        let alg = new_key(self.0, "SHA-256")?;
        let md = c"java/security/MessageDigest";
        let hash = self.static_call(
            md,
            c"getInstance",
            c"(Ljava/lang/String;)Ljava/security/MessageDigest;",
            &[obj(alg.ptr)],
        )?;
        let digest = self.call(hash.ptr, md, c"digest", c"([B)[B", &[obj(bytes.ptr)])?;
        let sha256 = self
            .bytes(digest.ptr, 32)?
            .try_into()
            .map_err(|_| Error::UnexpectedJavaType("SHA-256 digest"))?;
        let mut san = Vec::new();
        if let Some(names) = optional(self.object(
            p,
            X509,
            c"getSubjectAlternativeNames",
            c"()Ljava/util/Collection;",
        ))? {
            let collection = c"java/util/Collection";
            if !(0..=2048).contains(&self.number(names.ptr, collection, c"size", c"()I", &[])?) {
                return Err(Error::ArrayTooLarge);
            }
            let entries =
                self.object(names.ptr, collection, c"toArray", c"()[Ljava/lang/Object;")?;
            for i in 0..self.array_size(entries.ptr, 2048)? {
                let pair = self.element(entries.ptr, i)?;
                let key = self.list_get(pair.ptr, 0)?;
                let val = self.list_get(pair.ptr, 1)?;
                let kind = self.number(key.ptr, c"java/lang/Integer", c"intValue", c"()I", &[])?;
                let label = match kind {
                    0 => "otherName",
                    1 => "email",
                    2 => "DNS",
                    3 => "X400",
                    4 => "directoryName",
                    5 => "ediPartyName",
                    6 => "URI",
                    7 => "IP",
                    8 => "OID",
                    _ => "unknown",
                };
                // SAFETY: Android returns a String or DER byte[] as the second SAN element.
                let value =
                    if unsafe { self.0.find_class(c"java/lang/String")?.is_instance(val.ptr) }? {
                        string(val)?
                    } else {
                        use std::fmt::Write;
                        let mut hex = String::new();
                        for b in self.bytes(val.ptr, 8192)? {
                            let _ = write!(hex, "{b:02x}");
                        }
                        hex
                    };
                *remaining = remaining
                    .checked_sub(value.len() + 32)
                    .ok_or(Error::ArrayTooLarge)?;
                san.push(format!("{label}:{value}"));
            }
        }
        Ok(Certificate {
            subject: principal(c"getSubjectX500Principal")?,
            issuer: principal(c"getIssuerX500Principal")?,
            not_before_ms: date(c"getNotBefore")?,
            not_after_ms: date(c"getNotAfter")?,
            san,
            sha256,
            der,
        })
    }
}

// Android runs SSLSocket trust checks synchronously on the handshake thread.
// Global handles, never borrowed JNI locals, bridge the nested native frame.
struct Check {
    socket: Global,
    verifier: Global,
    chain: Option<Global>,
    fields: (Option<String>, Option<String>),
    rejected: bool,
    verified: bool,
}
thread_local! {static CHECK:RefCell<Option<Check>>=const{RefCell::new(None)};}
struct Clear;
impl Drop for Clear {
    fn drop(&mut self) {
        CHECK.with(|s| {
            s.take();
        });
    }
}

fn check_peer(env: &Env<'_>, chain: Obj, auth: Obj) -> Result<()> {
    let j = Jni(env);
    CHECK.with(|cell| {
        let mut state = cell
            .try_borrow_mut()
            .map_err(|_| Error::InvalidServiceRequest)?;
        let check = state.as_mut().ok_or(Error::InvalidServiceRequest)?;
        let socket = check.socket.local(env)?;
        let verifier = check.verifier.local(env)?;
        check.chain = Some(j.keep(chain)?);
        if env.android_api_level()? >= 29 {
            // Some providers have no session metadata until the handshake
            // completes. Never let this optional read replace the trust check.
            match j.session_fields(socket.0.ptr, c"getHandshakeSession") {
                Ok(fields) => check.fields = fields,
                Err(_) => {
                    env.discard_pending_exception()?;
                }
            }
        }
        // The real Android manager receives the original chain and authType,
        // and the actual socket configured for HTTPS endpoint identification.
        // Never clear its exception here: Android must abort this handshake.
        let result = j.void(
            verifier.0.ptr,
            TRUST,
            c"checkServerTrusted",
            c"([Ljava/security/cert/X509Certificate;Ljava/lang/String;Ljava/net/Socket;)V",
            &[obj(chain), obj(auth), obj(socket.0.ptr)],
        );
        check.rejected = matches!(result, Err(Error::PendingException));
        check.verified = result.is_ok();
        result
    })
}
fn reject(env: &Env<'_>) -> Result<()> {
    if env.exception_pending()? {
        return Ok(());
    }
    let ex = Jni(env).construct(c"java/security/cert/CertificateException", c"()V", &[])?;
    let table = env.ready_table()?;
    // SAFETY: the local exception is a Throwable; JNI Throw preserves it for JSSE.
    unsafe {
        let throw = addr_of!((*table).throw)
            .read()
            .ok_or(Error::MissingFunction("Throw"))?;
        throw(env.ptr.as_ptr(), ex.ptr.as_ptr());
    }
    Ok(())
}
extern "system" fn verify_server(raw: Raw, _: Raw, chain: Raw, auth: Raw) {
    // SAFETY: only the registered X509TrustManager callbacks call this entry point.
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return;
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let chain = NonNull::new(chain).ok_or(Error::NullResult("peer certificates"))?;
        let auth = NonNull::new(auth).ok_or(Error::NullResult("authType"))?;
        check_peer(&env, chain, auth)
    }));
    if !matches!(result, Ok(Ok(()))) {
        let _ = reject(&env);
    }
}
extern "system" fn reject_client(raw: Raw, _: Raw, _: Raw, _: Raw) {
    // SAFETY: valid JNI callback. This is never a server-side trust manager.
    if let Ok(env) = unsafe { Env::from_raw(raw) } {
        // A panic must not unwind into Java; either way the client is refused.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reject(&env)));
    }
}
extern "system" fn issuers(raw: Raw, _: Raw) -> Raw {
    // SAFETY: valid JNI callback; no accepted client issuers are advertised.
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return ptr::null_mut();
    };
    // A panic must not unwind into Java; it gets the same null as any failure.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Jni(&env)
            .object_array(X509, None)
            .map(|a| LocalInstance(a).into_raw())
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

fn handshake(
    j: &Jni<'_, '_>,
    ssl: Obj,
    verifier: Obj,
    peer: Option<IpAddr>,
    resolve_time: Option<Duration>,
    connect_time: Duration,
) -> net::Result<TlsReport> {
    let parameters = j.object(
        ssl,
        SSL,
        c"getSSLParameters",
        c"()Ljavax/net/ssl/SSLParameters;",
    )?;
    let https = new_key(j.0, "HTTPS")?;
    j.void(
        parameters.ptr,
        c"javax/net/ssl/SSLParameters",
        c"setEndpointIdentificationAlgorithm",
        c"(Ljava/lang/String;)V",
        &[obj(https.ptr)],
    )?;
    j.void(
        ssl,
        SSL,
        c"setSSLParameters",
        c"(Ljavax/net/ssl/SSLParameters;)V",
        &[obj(parameters.ptr)],
    )?;
    j.void(ssl, TCP, c"setSoTimeout", c"(I)V", &[int(10000)])?;
    let state = Check {
        socket: j.keep(ssl)?,
        verifier: j.keep(verifier)?,
        chain: None,
        fields: (None, None),
        verified: false,
        rejected: false,
    };
    CHECK.with(|s| s.replace(Some(state)));
    let _guard = Clear;
    let started = Instant::now();
    let result = j.void(ssl, SSL, c"startHandshake", c"()V", &[]);
    let handshake_time = started.elapsed();
    let state = CHECK
        .with(|s| s.take())
        .ok_or(Error::InvalidServiceRequest)?;
    let (validation, (protocol, cipher_suite)) = match result {
        Ok(()) if state.verified => (Validation::Trusted, j.session_fields(ssl, c"getSession")?),
        Err(Error::PendingException) if state.rejected => {
            let reason = error_message(j.0)
                .unwrap_or_else(|| "Android rejected the peer certificate".into());
            (Validation::Rejected(reason), state.fields)
        }
        Err(e) => return Err(e.into()),
        Ok(()) => {
            return Err(net::Error::Platform(
                "TLS provider did not validate the server certificate".into(),
            ))
        }
    };
    let peer_chain = state
        .chain
        .ok_or(Error::NullResult("peer chain"))?
        .local(j.0)?;
    let chain = j.presented_chain(peer_chain.0.ptr)?;
    Ok(TlsReport {
        peer,
        resolve_time,
        connect_time,
        handshake_time,
        protocol,
        cipher_suite,
        chain,
        validation,
    })
}

// Obtain only raw address bytes. Optional metadata must not cause a reverse
// lookup, a second connection, or a failure of the main operation.
pub(super) fn peer_address(j: &Jni<'_, '_>, tcp: Obj) -> Option<IpAddr> {
    checked(
        j.0,
        j.object(tcp, TCP, c"getInetAddress", c"()Ljava/net/InetAddress;")
            .and_then(|address| j.ip(address.ptr))
            .map_err(Into::into),
    )
    .ok()
}

// Only called after a successful platform handshake with HTTPS identification.
// The live session belongs to that socket; no inspector or trust callback is used.
pub(super) fn verified_session(
    j: &Jni<'_, '_>,
    session: Obj,
    peer: Option<IpAddr>,
    resolve_time: Option<Duration>,
    connect_time: Duration,
    handshake_time: Duration,
) -> net::Result<TlsReport> {
    let (protocol, cipher_suite) = j.session_info(session)?;
    let certificates = j.object(
        session,
        SESSION,
        c"getPeerCertificates",
        c"()[Ljava/security/cert/Certificate;",
    )?;
    Ok(TlsReport {
        peer,
        resolve_time,
        connect_time,
        handshake_time,
        protocol,
        cipher_suite,
        chain: j.presented_chain(certificates.ptr)?,
        validation: Validation::Trusted,
    })
}

fn inspect(j: &Jni<'_, '_>, host: &str, port: u16, ip_literal: bool) -> net::Result<TlsReport> {
    if j.0.android_main_thread()?.is_some() {
        return Err(net::Error::WrongThread);
    }
    let factory = j.inspector()?;
    let verifier = j.trust_manager()?;
    let host = new_key(j.0, host)?;
    let port = i32::from(port);
    let resolving = (!ip_literal).then(Instant::now);
    let remote = j.construct(
        c"java/net/InetSocketAddress",
        c"(Ljava/lang/String;I)V",
        &[obj(host.ptr), int(port)],
    )?;
    let resolve_time = resolving.map(|start| start.elapsed());
    let tcp = j.construct(TCP, c"()V", &[])?;
    let run = || -> net::Result<TlsReport> {
        let connecting = Instant::now();
        j.void(
            tcp.ptr,
            TCP,
            c"connect",
            c"(Ljava/net/SocketAddress;I)V",
            &[obj(remote.ptr), int(10000)],
        )?;
        let connect_time = connecting.elapsed();
        let peer = peer_address(j, tcp.ptr);
        let socket = j.call(
            factory.ptr,
            c"javax/net/ssl/SSLSocketFactory",
            c"createSocket",
            c"(Ljava/net/Socket;Ljava/lang/String;IZ)Ljava/net/Socket;",
            &[obj(tcp.ptr), obj(host.ptr), int(port), flag(true)],
        )?;
        // SAFETY: the actual JSSE return type is checked before using SSL methods.
        if !unsafe { j.0.find_class(SSL)?.is_instance(socket.ptr) }? {
            return Err(Error::UnexpectedJavaType("SSLSocket").into());
        }
        let result = checked(
            j.0,
            handshake(j, socket.ptr, verifier.ptr, peer, resolve_time, connect_time),
        );
        let _ = checked(
            j.0,
            j.void(socket.ptr, TCP, c"close", c"()V", &[])
                .map_err(Into::into),
        );
        result
    };
    let result = checked(j.0, run());
    let _ = checked(
        j.0,
        j.void(tcp.ptr, TCP, c"close", c"()V", &[])
            .map_err(Into::into),
    );
    result
}
pub(crate) fn inspect_tls(host: &str, port: u16, ip_literal: bool) -> net::Result<TlsReport> {
    let vm = VM.get().ok_or(net::Error::Unsupported)?;
    vm.with_attached_env(|env| checked(env, inspect(&Jni(env), host, port, ip_literal)))?
}
