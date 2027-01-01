//! JSSE behind `crate::tls`. No default context, factory or trust setting of the
//! process is changed, and no Java object leaves this module.
use super::*;
use crate::tls::{x509, Handshake, Status, Step};
use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};

const CTX: &CStr = c"javax/net/ssl/SSLContext";
const ENGINE: &CStr = c"javax/net/ssl/SSLEngine";
const PARAMETERS: &CStr = c"javax/net/ssl/SSLParameters";
const RESULT: &CStr = c"javax/net/ssl/SSLEngineResult";
const STORE: &CStr = c"java/security/KeyStore";
const BUFFER: &CStr = c"java/nio/Buffer";
const KEY: &CStr = c"java/security/Key";
/// Larger than any record a provider emits or accepts.
const CAPACITY: usize = 32 * 1024;

fn failed(e: net::Error) -> io::Error {
    match e {
        net::Error::NoActivity => io::Error::new(io::ErrorKind::Unsupported, e.to_string()),
        // Provider errors: a broken handshake, an alert, an untrusted chain.
        net::Error::Platform(text) => io::Error::new(io::ErrorKind::InvalidData, text),
        e => io::Error::other(e.to_string()),
    }
}
fn run<T>(work: impl FnOnce(&Jni<'_, '_>) -> net::Result<T>) -> io::Result<T> {
    let vm = VM.get().ok_or(net::Error::NoActivity).map_err(failed)?;
    vm.with_attached_env(|env| checked(env, work(&Jni(env))))
        .map_err(|e| io::Error::other(e.to_string()))?
        .map_err(failed)
}
pub(crate) fn attached<T>(work: impl FnOnce() -> T) -> T {
    let mut work = Some(work);
    let mut done = None;
    if let Some(vm) = VM.get() {
        // An error here is a failed attach (the work has not run), or one that
        // came after the work: an exception it left behind (already cleared) or
        // a failed detach. Neither changes what the work returned.
        let _ = vm.with_attached_env(|_| {
            if let Some(work) = work.take() {
                done = Some(work());
            }
        });
    }
    match (done, work) {
        (Some(done), _) => done,
        // Not attached: every call in this module attaches for itself.
        (None, Some(work)) => work(),
        // `work` is taken only right before `done` is set, and a panic in it
        // unwinds out of this function.
        (None, None) => unreachable!("attached work ran without a result"),
    }
}

impl<'a, 't> Jni<'a, 't> {
    fn java_bytes(&self, data: &[u8]) -> Result<OwnedRef<'a, 't>> {
        let holder = self.static_call(
            c"java/nio/ByteBuffer",
            c"allocate",
            c"(I)Ljava/nio/ByteBuffer;",
            &[int(i32::try_from(data.len()).map_err(|_| Error::ArrayTooLarge)?)],
        )?;
        let array = self.object(holder.ptr, c"java/nio/ByteBuffer", c"array", c"()[B")?;
        // SAFETY: a fresh private array of exactly this length.
        unsafe { self.0.byte_array_region_from(array.ptr, 0, data) }?;
        Ok(array)
    }
    /// A static factory taking one name, such as `KeyStore.getInstance`.
    fn named(&self, class: &CStr, sig: &CStr, name: &str) -> Result<OwnedRef<'a, 't>> {
        let name = new_key(self.0, name)?;
        self.static_call(class, c"getInstance", sig, &[obj(name.ptr)])
    }
    fn key_store(&self, kind: &str) -> Result<OwnedRef<'a, 't>> {
        let store = self.named(STORE, c"(Ljava/lang/String;)Ljava/security/KeyStore;", kind)?;
        self.void(store.ptr, STORE, c"load", c"(Ljava/io/InputStream;[C)V", &[null(), null()])?;
        Ok(store)
    }
    fn parse_certificate(&self, der: &[u8]) -> Result<OwnedRef<'a, 't>> {
        let factory = self.named(
            c"java/security/cert/CertificateFactory",
            c"(Ljava/lang/String;)Ljava/security/cert/CertificateFactory;",
            "X.509",
        )?;
        let bytes = self.java_bytes(der)?;
        let input = self.construct(c"java/io/ByteArrayInputStream", c"([B)V", &[obj(bytes.ptr)])?;
        self.call(
            factory.ptr,
            c"java/security/cert/CertificateFactory",
            c"generateCertificate",
            c"(Ljava/io/InputStream;)Ljava/security/cert/Certificate;",
            &[obj(input.ptr)],
        )
    }
    /// A P-256 pair: private key object, PKCS#8 and SubjectPublicKeyInfo.
    fn key_pair(&self) -> Result<(OwnedRef<'a, 't>, Vec<u8>, Vec<u8>)> {
        let class = c"java/security/KeyPairGenerator";
        let maker = self.named(class, c"(Ljava/lang/String;)Ljava/security/KeyPairGenerator;", "EC")?;
        self.void(maker.ptr, class, c"initialize", c"(I)V", &[int(256)])?;
        let pair = self.object(maker.ptr, class, c"generateKeyPair", c"()Ljava/security/KeyPair;")?;
        let class = c"java/security/KeyPair";
        let private = self.object(pair.ptr, class, c"getPrivate", c"()Ljava/security/PrivateKey;")?;
        let public = self.object(pair.ptr, class, c"getPublic", c"()Ljava/security/PublicKey;")?;
        let encoded = |key: Obj| -> Result<Vec<u8>> {
            let bytes = self.object(key, KEY, c"getEncoded", c"()[B")?;
            self.bytes(bytes.ptr, 4096)
        };
        let (secret, spki) = (encoded(private.ptr)?, encoded(public.ptr)?);
        Ok((private, secret, spki))
    }
    fn sign(&self, private: Obj, data: &[u8]) -> Result<Vec<u8>> {
        let class = c"java/security/Signature";
        let signer = self.named(class, c"(Ljava/lang/String;)Ljava/security/Signature;", "SHA256withECDSA")?;
        self.void(signer.ptr, class, c"initSign", c"(Ljava/security/PrivateKey;)V", &[obj(private)])?;
        let bytes = self.java_bytes(data)?;
        self.void(signer.ptr, class, c"update", c"([B)V", &[obj(bytes.ptr)])?;
        let signature = self.object(signer.ptr, class, c"sign", c"()[B")?;
        self.bytes(signature.ptr, 512)
    }
    fn serial(&self) -> Result<[u8; 16]> {
        let class = c"java/security/SecureRandom";
        let random = self.construct(class, c"()V", &[])?;
        let bytes = self.call(random.ptr, class, c"generateSeed", c"(I)[B", &[int(16)])?;
        self.bytes(bytes.ptr, 16)?.try_into().map_err(|_| Error::ArrayTooLarge)
    }
    fn context(&self, keys: Option<Obj>, trust: Option<Obj>) -> Result<OwnedRef<'a, 't>> {
        let context = self.named(CTX, c"(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;", "TLS")?;
        let arg = |p: Option<Obj>| p.map_or_else(null, obj);
        self.void(
            context.ptr,
            CTX,
            c"init",
            c"([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V",
            &[arg(keys), arg(trust), null()],
        )?;
        Ok(context)
    }
    /// The certificates as Java objects, parsed at once.
    fn chain(&self, chain: &[Vec<u8>]) -> Result<OwnedRef<'a, 't>> {
        const LIST: &CStr = c"java/util/Collection";
        let class = c"java/security/cert/CertificateFactory";
        let factory = self.named(class, c"(Ljava/lang/String;)Ljava/security/cert/CertificateFactory;", "X.509")?;
        let bytes = self.java_bytes(&chain.concat())?;
        let input = self.construct(c"java/io/ByteArrayInputStream", c"([B)V", &[obj(bytes.ptr)])?;
        let list = self.call(
            factory.ptr,
            class,
            c"generateCertificates",
            c"(Ljava/io/InputStream;)Ljava/util/Collection;",
            &[obj(input.ptr)],
        )?;
        // `toArray` takes the element type from the array it is given.
        let first = self.parse_certificate(&chain[0])?;
        let kind = self.0.find_class(c"java/security/cert/X509Certificate")?;
        let sample = self.single(&kind, first.ptr)?;
        self.call(list.ptr, LIST, c"toArray", c"([Ljava/lang/Object;)[Ljava/lang/Object;", &[obj(sample.ptr)])
    }
    /// Throws unless the chain leads to a CA that is trusted for servers of
    /// `host`. The host-aware check applies the app's network security
    /// config for that host (its `<domain-config>` anchors and pins); the
    /// plain check throws whenever the app has any domain-config.
    fn check_chain(&self, chain: Obj, host: &str, user: bool) -> Result<()> {
        let managers = self.trust_managers(user)?;
        let list = self.static_call(
            c"java/util/Arrays",
            c"asList",
            c"([Ljava/lang/Object;)Ljava/util/List;",
            &[obj(managers.ptr)],
        )?;
        let manager = self.list_get(list.ptr, 0)?;
        let kind = new_key(self.0, "GENERIC")?;
        let host = new_key(self.0, host)?;
        let extensions = self.construct(
            c"android/net/http/X509TrustManagerExtensions",
            c"(Ljavax/net/ssl/X509TrustManager;)V",
            &[obj(manager.ptr)],
        )?;
        self.call(
            extensions.ptr,
            c"android/net/http/X509TrustManagerExtensions",
            c"checkServerTrusted",
            c"([Ljava/security/cert/X509Certificate;Ljava/lang/String;Ljava/lang/String;)Ljava/util/List;",
            &[obj(chain), obj(kind.ptr), obj(host.ptr)],
        )
        .map(drop)
    }
    fn check_signature(&self, certificate: &[u8], algorithm: &str, data: &[u8], signature: &[u8]) -> Result<bool> {
        let certificate = self.parse_certificate(certificate)?;
        let key = self.object(
            certificate.ptr,
            c"java/security/cert/Certificate",
            c"getPublicKey",
            c"()Ljava/security/PublicKey;",
        )?;
        let class = c"java/security/Signature";
        let checker = self.named(class, c"(Ljava/lang/String;)Ljava/security/Signature;", algorithm)?;
        self.void(checker.ptr, class, c"initVerify", c"(Ljava/security/PublicKey;)V", &[obj(key.ptr)])?;
        let bytes = self.java_bytes(data)?;
        self.void(checker.ptr, class, c"update", c"([B)V", &[obj(bytes.ptr)])?;
        let bytes = self.java_bytes(signature)?;
        Ok(self.number(checker.ptr, class, c"verify", c"([B)Z", &[obj(bytes.ptr)])? != 0)
    }
    /// Over the CAs of the system and the user, or as the app's own network
    /// security configuration says.
    fn trust_managers(&self, user: bool) -> Result<OwnedRef<'a, 't>> {
        let class = c"javax/net/ssl/TrustManagerFactory";
        let algorithm = self.static_call(class, c"getDefaultAlgorithm", c"()Ljava/lang/String;", &[])?;
        let factory = self.static_call(
            class,
            c"getInstance",
            c"(Ljava/lang/String;)Ljavax/net/ssl/TrustManagerFactory;",
            &[obj(algorithm.ptr)],
        )?;
        let store = if user { Some(self.key_store("AndroidCAStore")?) } else { None };
        let store = store.as_ref().map_or_else(null, |s| obj(s.ptr));
        self.void(factory.ptr, class, c"init", c"(Ljava/security/KeyStore;)V", &[store])?;
        self.object(factory.ptr, class, c"getTrustManagers", c"()[Ljavax/net/ssl/TrustManager;")
    }
    /// Context, private key and certificate.
    #[allow(clippy::type_complexity)]
    fn server_context(&self, authority: &[u8], secret: &[u8], host: &str) -> Result<(OwnedRef<'a, 't>, OwnedRef<'a, 't>, Vec<u8>)> {
        let issuer = x509::Issuer::read(authority).ok_or(Error::NullResult("authority certificate"))?;
        let class = c"java/security/KeyFactory";
        let factory = self.named(class, c"(Ljava/lang/String;)Ljava/security/KeyFactory;", "EC")?;
        let bytes = self.java_bytes(secret)?;
        let spec = self.construct(c"java/security/spec/PKCS8EncodedKeySpec", c"([B)V", &[obj(bytes.ptr)])?;
        let signer = self.call(
            factory.ptr,
            class,
            c"generatePrivate",
            c"(Ljava/security/spec/KeySpec;)Ljava/security/PrivateKey;",
            &[obj(spec.ptr)],
        )?;
        let (private, _, spki) = self.key_pair()?;
        let body = x509::server(&issuer, host, &spki, self.serial()?, now());
        let der = x509::signed(&body, &self.sign(signer.ptr, &body)?);
        let certificate = self.parse_certificate(&der)?;
        let kind = self.0.find_class(c"java/security/cert/Certificate")?;
        let chain = self.single(&kind, certificate.ptr)?;
        let empty = new_key(self.0, "")?;
        let password = self.object(empty.ptr, c"java/lang/String", c"toCharArray", c"()[C")?;
        let store = self.key_store("PKCS12")?;
        let alias = new_key(self.0, "server")?;
        self.void(
            store.ptr,
            STORE,
            c"setKeyEntry",
            c"(Ljava/lang/String;Ljava/security/Key;[C[Ljava/security/cert/Certificate;)V",
            &[obj(alias.ptr), obj(private.ptr), obj(password.ptr), obj(chain.ptr)],
        )?;
        let class = c"javax/net/ssl/KeyManagerFactory";
        let algorithm = self.static_call(class, c"getDefaultAlgorithm", c"()Ljava/lang/String;", &[])?;
        let factory = self.static_call(
            class,
            c"getInstance",
            c"(Ljava/lang/String;)Ljavax/net/ssl/KeyManagerFactory;",
            &[obj(algorithm.ptr)],
        )?;
        self.void(
            factory.ptr,
            class,
            c"init",
            c"(Ljava/security/KeyStore;[C)V",
            &[obj(store.ptr), obj(password.ptr)],
        )?;
        let keys = self.object(factory.ptr, class, c"getKeyManagers", c"()[Ljavax/net/ssl/KeyManager;")?;
        Ok((self.context(Some(keys.ptr), None)?, private, der))
    }
    /// A Java array holding one element.
    fn single(&self, kind: &LocalClass<'_, '_>, item: Obj) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: the element is an instance of `kind`; the array has length one.
        unsafe {
            let new = addr_of!((*table).new_object_array)
                .read()
                .ok_or(Error::MissingFunction("NewObjectArray"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let array = new(env.ptr.as_ptr(), 1, kind.0.ptr.as_ptr(), item.as_ptr());
            env.owned_ref(array, delete, "TLS array")
        }
    }
    fn configure(&self, engine: Obj, client: Option<&str>, alpn: &[&str]) -> Result<()> {
        self.void(engine, ENGINE, c"setUseClientMode", c"(Z)V", &[flag(client.is_some())])?;
        let p = self.object(engine, ENGINE, c"getSSLParameters", c"()Ljavax/net/ssl/SSLParameters;")?;
        if let Some(host) = client {
            let https = new_key(self.0, "HTTPS")?;
            self.void(
                p.ptr,
                PARAMETERS,
                c"setEndpointIdentificationAlgorithm",
                c"(Ljava/lang/String;)V",
                &[obj(https.ptr)],
            )?;
            if host.parse::<IpAddr>().is_err() {
                let host = new_key(self.0, host)?;
                let name = self.construct(
                    c"javax/net/ssl/SNIHostName",
                    c"(Ljava/lang/String;)V",
                    &[obj(host.ptr)],
                )?;
                let names = self.static_call(
                    c"java/util/Collections",
                    c"singletonList",
                    c"(Ljava/lang/Object;)Ljava/util/List;",
                    &[obj(name.ptr)],
                )?;
                self.void(p.ptr, PARAMETERS, c"setServerNames", c"(Ljava/util/List;)V", &[obj(names.ptr)])?;
            }
        }
        if !alpn.is_empty() {
            // String.split builds the String[] without a loop of JNI stores.
            let (list, comma) = (new_key(self.0, &alpn.join(","))?, new_key(self.0, ",")?);
            let list = self.call(
                list.ptr,
                c"java/lang/String",
                c"split",
                c"(Ljava/lang/String;)[Ljava/lang/String;",
                &[obj(comma.ptr)],
            )?;
            self.void(
                p.ptr,
                PARAMETERS,
                c"setApplicationProtocols",
                c"([Ljava/lang/String;)V",
                &[obj(list.ptr)],
            )?;
        }
        self.void(engine, ENGINE, c"setSSLParameters", c"(Ljavax/net/ssl/SSLParameters;)V", &[obj(p.ptr)])
    }
    fn ordinal(&self, value: Obj) -> Result<i32> {
        self.number(value, c"java/lang/Enum", c"ordinal", c"()I", &[])
    }
    fn stage(&self, value: Obj) -> Result<Handshake> {
        Ok(match self.ordinal(value)? {
            2 => Handshake::Task,
            3 => Handshake::Wrap,
            4 | 5 => Handshake::Unwrap,
            _ => Handshake::Done,
        })
    }
    fn engine_stage(&self, engine: Obj) -> Result<Handshake> {
        let value = self.object(
            engine,
            ENGINE,
            c"getHandshakeStatus",
            c"()Ljavax/net/ssl/SSLEngineResult$HandshakeStatus;",
        )?;
        self.stage(value.ptr)
    }
}
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

pub(crate) fn create(name: &str) -> io::Result<(Vec<u8>, Vec<u8>)> {
    run(|j| {
        let (private, secret, spki) = j.key_pair()?;
        let body = x509::authority(name, &spki, j.serial()?, now());
        let certificate = x509::signed(&body, &j.sign(private.ptr, &body)?);
        Ok((certificate, secret))
    })
}
pub(crate) fn trusted(der: &[u8]) -> io::Result<bool> {
    run(|j| {
        let store = j.key_store("AndroidCAStore")?;
        let certificate = j.parse_certificate(der)?;
        let alias = optional(j.call(
            store.ptr,
            STORE,
            c"getCertificateAlias",
            c"(Ljava/security/cert/Certificate;)Ljava/lang/String;",
            &[obj(certificate.ptr)],
        ))?;
        Ok(alias.is_some())
    })
}

/// Checks the chain, then whether the first certificate made the signature.
pub(crate) fn verify(chain: &[Vec<u8>], host: &str, algorithm: &str, data: &[u8], signature: &[u8], user: bool) -> io::Result<bool> {
    run(|j| {
        j.check_chain(j.chain(chain)?.ptr, host, user)?;
        Ok(j.check_signature(&chain[0], algorithm, data, signature)?)
    })
}

pub(crate) struct Context {
    context: Global,
    key: Global,
    certificate: Vec<u8>,
}
impl Context {
    pub fn server(authority: &[u8], secret: &[u8], host: &str) -> io::Result<Self> {
        run(|j| {
            let (context, key, certificate) = j.server_context(authority, secret, host)?;
            Ok(Self { context: j.keep(context.ptr)?, key: j.keep(key.ptr)?, certificate })
        })
    }
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }
    pub fn sign(&self, message: &[u8]) -> io::Result<Vec<u8>> {
        run(|j| Ok(j.sign(self.key.local(j.0)?.0.ptr, message)?))
    }
}

/// `SSLEngine` may be used for reading and writing by two threads at once, but
/// one lock costs little and does not rely on every provider honoring that.
pub(crate) struct Engine(Mutex<Global>);
impl Engine {
    fn with<T>(&self, work: impl FnOnce(&Jni<'_, '_>, Obj) -> net::Result<T>) -> io::Result<T> {
        let engine = self.0.lock().unwrap_or_else(|e| e.into_inner());
        run(|j| {
            let engine = engine.local(j.0)?;
            work(j, engine.0.ptr)
        })
    }
    pub fn client(host: &str, alpn: &[&str], user: bool) -> io::Result<Self> {
        run(|j| {
            let trust = if user { Some(j.trust_managers(true)?) } else { None };
            let context = j.context(None, trust.as_ref().map(|t| t.ptr))?;
            let name = new_key(j.0, host)?;
            let engine = j.call(
                context.ptr,
                CTX,
                c"createSSLEngine",
                c"(Ljava/lang/String;I)Ljavax/net/ssl/SSLEngine;",
                &[obj(name.ptr), int(443)],
            )?;
            j.configure(engine.ptr, Some(host), alpn)?;
            Ok(Self(Mutex::new(j.keep(engine.ptr)?)))
        })
    }
    pub fn server(context: &Context, alpn: &[&str]) -> io::Result<Self> {
        run(|j| {
            let context = context.context.local(j.0)?;
            let engine = j.object(context.0.ptr, CTX, c"createSSLEngine", c"()Ljavax/net/ssl/SSLEngine;")?;
            j.configure(engine.ptr, None, alpn)?;
            Ok(Self(Mutex::new(j.keep(engine.ptr)?)))
        })
    }
    pub fn begin(&self) -> io::Result<Handshake> {
        self.with(|j, engine| {
            j.void(engine, ENGINE, c"beginHandshake", c"()V", &[])?;
            Ok(j.engine_stage(engine)?)
        })
    }
    pub fn tasks(&self) -> io::Result<Handshake> {
        self.with(|j, engine| {
            while let Some(task) = optional(j.object(
                engine,
                ENGINE,
                c"getDelegatedTask",
                c"()Ljava/lang/Runnable;",
            ))? {
                j.void(task.ptr, c"java/lang/Runnable", c"run", c"()V", &[])?;
            }
            Ok(j.engine_stage(engine)?)
        })
    }
    /// Encrypt (`wrap`) or decrypt the first `size` bytes of `from` into `to`.
    pub fn step(&self, wrap: bool, from: &Buffer, size: usize, to: &Buffer) -> io::Result<Step> {
        self.with(|j, engine| {
            let (from, to) = (from.java.local(j.0)?, to.java.local(j.0)?);
            for buffer in [from.0.ptr, to.0.ptr] {
                j.object(buffer, BUFFER, c"clear", c"()Ljava/nio/Buffer;")?;
            }
            j.call(from.0.ptr, BUFFER, c"limit", c"(I)Ljava/nio/Buffer;", &[int(size as i32)])?;
            let result = j.call(
                engine,
                ENGINE,
                if wrap { c"wrap" } else { c"unwrap" },
                c"(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)Ljavax/net/ssl/SSLEngineResult;",
                &[obj(from.0.ptr), obj(to.0.ptr)],
            )?;
            let status = j.object(
                result.ptr,
                RESULT,
                c"getStatus",
                c"()Ljavax/net/ssl/SSLEngineResult$Status;",
            )?;
            let stage = j.object(
                result.ptr,
                RESULT,
                c"getHandshakeStatus",
                c"()Ljavax/net/ssl/SSLEngineResult$HandshakeStatus;",
            )?;
            let count = |name: &CStr| -> Result<usize> {
                Ok(j.number(result.ptr, RESULT, name, c"()I", &[])?.clamp(0, CAPACITY as i32) as usize)
            };
            Ok(Step {
                status: match j.ordinal(status.ptr)? {
                    0 => Status::Underflow,
                    1 => Status::Overflow,
                    2 => Status::Ok,
                    _ => Status::Closed,
                },
                handshake: j.stage(stage.ptr)?,
                consumed: count(c"bytesConsumed")?.min(size),
                produced: count(c"bytesProduced")?,
            })
        })
    }
    pub fn close_outbound(&self) {
        let _ = self.with(|j, engine| Ok(j.void(engine, ENGINE, c"closeOutbound", c"()V", &[])?));
    }
    /// Protocol, cipher suite and ALPN result.
    pub fn session(&self) -> (String, String, Option<String>) {
        self.with(|j, engine| {
            let class = c"javax/net/ssl/SSLSession";
            let session = j.object(engine, ENGINE, c"getSession", c"()Ljavax/net/ssl/SSLSession;")?;
            let text = |name: &CStr| string(j.object(session.ptr, class, name, c"()Ljava/lang/String;")?);
            let alpn = optional(j.object(engine, ENGINE, c"getApplicationProtocol", c"()Ljava/lang/String;"))?
                .map(string)
                .transpose()?
                .filter(|s| !s.is_empty());
            Ok((text(c"getProtocol")?, text(c"getCipherSuite")?, alpn))
        })
        .unwrap_or_default()
    }
}

/// A direct buffer owned by the Java heap and used from Rust between calls.
pub(crate) struct Buffer {
    java: Global,
    base: NonNull<u8>,
}
// SAFETY: plain memory kept alive by the global reference; `bytes` needs `&mut`
// and `Engine::step` runs while the caller holds the lock around the buffer.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}
impl Buffer {
    pub fn new() -> io::Result<Self> {
        run(|j| {
            let buffer = j.static_call(
                c"java/nio/ByteBuffer",
                c"allocateDirect",
                c"(I)Ljava/nio/ByteBuffer;",
                &[int(CAPACITY as i32)],
            )?;
            let table = j.0.ready_table()?;
            // SAFETY: a live direct buffer of this module.
            let base = unsafe {
                let address = addr_of!((*table).get_direct_buffer_address)
                    .read()
                    .ok_or(Error::MissingFunction("GetDirectBufferAddress"))?;
                address(j.0.ptr.as_ptr(), buffer.ptr.as_ptr())
            };
            let base = NonNull::new(base.cast()).ok_or(Error::NullResult("direct buffer address"))?;
            Ok(Self { java: j.keep(buffer.ptr)?, base })
        })
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: zero-initialized by allocateDirect, CAPACITY bytes long, alive as
        // long as the global reference; no Java code touches it between calls.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), CAPACITY) }
    }
}
