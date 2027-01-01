//! General HTTP client: any method, your headers, auth, JSON or any body,
//! redirects, cookies, gzip, HTTP/2, pooled connections, resumed and
//! streamed downloads. TLS is verified with Android's own trust and hostname
//! checks.
use super::{url_parts, CookieJar, Error, Result};
#[cfg(any(target_os = "android", test))]
use super::WEB_TIME_LIMIT;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// Default most body bytes [`HttpRequest::send`] keeps in memory (8 MiB).
/// Raise it with [`HttpRequest::max_response_bytes`]; [`HttpRequest::send_to`]
/// has no default limit.
/// ```
/// assert_eq!(lutin_android_bridge::network::HTTP_RESPONSE_LIMIT, 8 << 20);
/// ```
pub const HTTP_RESPONSE_LIMIT: u64 = 8 << 20;

const HEAD_LIMIT: usize = 64 << 10;

/// One HTTP request, like OkHttp or `fetch`. Call [`send`](Self::send),
/// [`send_from`](Self::send_from) (stream an upload),
/// [`send_to`](Self::send_to) (stream to a writer) or [`download_to_file`](Self::download_to_file)
/// on a worker thread. Needs `android.permission.INTERNET`.
///
/// Defaults:
/// - HTTP/2 when the server offers it over TLS (ALPN), otherwise HTTP/1.1
///   keep-alive; idle connections are reused per host for 60 s
///   ([`http2`](Self::http2), [`close_idle_connections`](super::close_idle_connections)).
/// - `Accept-Encoding: gzip, deflate` with the body decoded for you
///   ([`decompress`](Self::decompress)).
/// - 15 s total for `send` with an in-memory body; no total limit for
///   streamed uploads and downloads, which instead fail after 30 s without
///   progress ([`timeout`](Self::timeout), [`idle_timeout`](Self::idle_timeout)).
/// - A GET body cut off by the network is resumed with a `Range` request
///   when the server sent an `ETag` or `Last-Modified` ([`resume`](Self::resume)).
/// - Up to 5 redirects ([`redirects`](Self::redirects)); no cookies unless you
///   pass a [`CookieJar`]; no proxy.
/// - `http://` URLs are sent in clear text only where the app's network
///   security config allows it (`android:usesCleartextTraffic`).
///
/// Every status, including 4xx and 5xx, is a response, not an error.
///
/// ```no_run
/// use lutin_android_bridge::network::HttpRequest;
/// use std::sync::atomic::AtomicBool;
/// # fn run(token: &str, cancel: &AtomicBool) -> lutin_android_bridge::network::Result<()> {
/// let response = HttpRequest::post("https://api.example.com/v1/items")
///     .bearer(token)
///     .header("X-Client", "my-app")
///     .json(br#"{"name":"milk"}"#.to_vec())
///     .send(cancel)?;
/// if response.is_success() {
///     println!("{}", response.text().unwrap_or(""));
/// }
/// # Ok(()) }
/// ```
#[doc(alias = "fetch")]
#[doc(alias = "HttpClient")]
#[doc(alias = "HttpURLConnection")]
#[doc(alias = "OkHttp")]
#[doc(alias = "reqwest")]
#[derive(Clone)]
pub struct HttpRequest {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    /// `None`: 15 s for an in-memory exchange, no total limit for streams.
    pub(crate) timeout: Option<Duration>,
    pub(crate) idle: Duration,
    pub(crate) max_response_bytes: Option<u64>,
    pub(crate) redirects: u8,
    pub(crate) http2: bool,
    pub(crate) decompress: bool,
    pub(crate) resume: bool,
    pub(crate) jar: Option<CookieJar>,
}

/// Default [`HttpRequest::idle_timeout`].
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Header values and the query often hold keys; show neither.
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url.split('?').next().unwrap_or(""))
            .field("header_names", &names)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
enum Destination<'a> {
    Memory,
    Writer(&'a mut dyn std::io::Write),
    File(&'a std::fs::File, &'a str),
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) enum Upload<'a> {
    Bytes(&'a [u8]),
    Stream(&'a mut dyn std::io::Read, Option<u64>),
}

impl Upload<'_> {
    pub(crate) fn length(&self) -> Option<u64> {
        match self {
            Self::Bytes(bytes) => Some(bytes.len() as u64),
            Self::Stream(_, length) => *length,
        }
    }

    /// Send the body through `send`. A stream of unknown length is framed
    /// as HTTP/1.1 chunks when `chunked`; HTTP/2 frames it itself.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn send(&mut self, budget: &super::response::Budget<'_>, chunked: bool, mut send: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        use std::io::{Error as IoError, ErrorKind};
        use super::response::BLOCK;
        let (input, mut left) = match self {
            Self::Bytes(bytes) => return send(bytes),
            Self::Stream(input, length) => (input, *length),
        };
        // Reserve room for a chunk line and CRLF in the same socket write.
        let mut buf = [0; BLOCK];
        while left != Some(0) {
            let want = left.unwrap_or(u64::MAX).min((BLOCK - 8) as u64) as usize;
            let n = match budget.local_io(|| input.read(&mut buf[6..6 + want]).map_err(Error::Input)) {
                Err(Error::Input(e)) if e.kind() == ErrorKind::Interrupted => continue,
                result => result?,
            };
            if n > want {
                return Err(Error::Input(IoError::new(ErrorKind::InvalidData, "invalid upload read count")));
            }
            if let Some(remaining) = &mut left {
                if n == 0 {
                    return Err(Error::Input(IoError::new(ErrorKind::UnexpectedEof, "short upload")));
                }
                send(&buf[6..6 + n])?;
                *remaining -= n as u64;
            } else if !chunked {
                if n == 0 {
                    return Ok(());
                }
                send(&buf[6..6 + n])?;
            } else if n == 0 {
                return send(b"0\r\n\r\n");
            } else {
                let line = format!("{n:x}\r\n");
                let start = 6 - line.len();
                buf[start..6].copy_from_slice(line.as_bytes());
                buf[6 + n..8 + n].copy_from_slice(b"\r\n");
                send(&buf[start..8 + n])?;
            }
        }
        Ok(())
    }
}

impl HttpRequest {
    /// A request with any method token (`GET`, `POST`, `PROPFIND`, ...).
    /// The URL follows [`https_endpoint`](super::https_endpoint): absolute
    /// `https://`, percent-encoded path and query, no credentials or fragment.
    /// Pass a non-ASCII host through [`ascii_https_url`](super::ascii_https_url)
    /// first. Nothing is checked until `send`.
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: None,
            idle: IDLE_TIMEOUT,
            max_response_bytes: None,
            redirects: 5,
            http2: true,
            decompress: true,
            resume: true,
            jar: None,
        }
    }
    /// `GET url`.
    pub fn get(url: impl Into<String>) -> Self { Self::new("GET", url) }
    /// `POST url`.
    pub fn post(url: impl Into<String>) -> Self { Self::new("POST", url) }
    /// `PUT url`.
    pub fn put(url: impl Into<String>) -> Self { Self::new("PUT", url) }
    /// `PATCH url`.
    pub fn patch(url: impl Into<String>) -> Self { Self::new("PATCH", url) }
    /// `DELETE url`.
    pub fn delete(url: impl Into<String>) -> Self { Self::new("DELETE", url) }
    /// `HEAD url`: the response has headers and no body.
    pub fn head(url: impl Into<String>) -> Self { Self::new("HEAD", url) }

    /// Add one header. Repeat the call to send a name twice. `Host` and
    /// `Accept-Encoding` replace the library's defaults (your own
    /// `Accept-Encoding` turns off [`decompress`](Self::decompress), and your
    /// own `Range` or `If-Range` turns off [`resume`](Self::resume)); `Content-Length`,
    /// `Transfer-Encoding` and `Connection` are refused at `send` because
    /// the library frames the request itself.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// `Authorization: Bearer <token>`. Dropped when a redirect leaves this
    /// host and port, like `Cookie` and `Proxy-Authorization`.
    #[doc(alias = "authorization")]
    pub fn bearer(self, token: &str) -> Self {
        self.header("Authorization", format!("Bearer {token}"))
    }

    /// `Authorization: Basic base64(user:password)`.
    pub fn basic_auth(self, user: &str, password: &str) -> Self {
        let encoded = base64(format!("{user}:{password}").as_bytes());
        self.header("Authorization", format!("Basic {encoded}"))
    }

    /// Send `bytes` as the body with this `Content-Type` (replacing an
    /// earlier one). The bytes go out exactly as given.
    pub fn body(mut self, content_type: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"));
        self.headers.push(("Content-Type".into(), content_type.into()));
        self.body = bytes.into();
        self
    }

    /// Send already-serialized JSON, with `Content-Type: application/json`.
    pub fn json(self, bytes: impl Into<Vec<u8>>) -> Self {
        self.body("application/json", bytes)
    }

    /// Send `application/x-www-form-urlencoded` fields, percent-encoding
    /// each name and value.
    pub fn form(self, fields: &[(&str, &str)]) -> Self {
        let encoded = fields.iter()
            .map(|(name, value)| format!("{}={}", form_encode(name), form_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        self.body("application/x-www-form-urlencoded", encoded)
    }

    /// One total time budget across all hops, redirects and resumes, not
    /// reset by progress. Default: 15 s for [`send`](Self::send) with an
    /// in-memory body; none for [`send_from`](Self::send_from),
    /// [`send_to`](Self::send_to) and [`download_to_file`](Self::download_to_file),
    /// which rely on [`idle_timeout`](Self::idle_timeout) so a large transfer
    /// on a slow link is not cut off. Paused for local upload reads, writer
    /// calls and file staging; file commit is outside it. A blocking local
    /// call or platform DNS lookup cannot be interrupted: timeout and
    /// cancellation are checked when it returns.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Fail with `Error::Timeout` when no byte moves for this long (default
    /// 30 s): connecting, waiting for the server, or mid-body. Every byte sent
    /// or received starts it again. A stalled GET download is first resumed
    /// as [`resume`](Self::resume) describes.
    #[doc(alias = "read timeout")]
    #[doc(alias = "setSoTimeout")]
    pub fn idle_timeout(mut self, timeout: Duration) -> Self {
        self.idle = timeout;
        self
    }

    /// Offer HTTP/2 to TLS servers through ALPN (default `true`). `false`
    /// always speaks HTTP/1.1. `HttpResponse::http_version` says which was used.
    pub fn http2(mut self, enabled: bool) -> Self {
        self.http2 = enabled;
        self
    }

    /// Ask for `gzip, deflate` and decode the body (default `true`). The
    /// response then has no `Content-Encoding` or `Content-Length` field,
    /// `decoded` names the coding, and `body_bytes` and
    /// [`max_response_bytes`](Self::max_response_bytes) count decoded bytes.
    /// Other codings (such as `br`) are passed through untouched. `false`
    /// sends `Accept-Encoding: identity`.
    #[doc(alias = "gzip")]
    #[doc(alias = "Accept-Encoding")]
    pub fn decompress(mut self, enabled: bool) -> Self {
        self.decompress = enabled;
        self
    }

    /// Resume a GET body that the network cut off (default `true`). When the
    /// 200 response carried a strong `ETag` or a `Last-Modified`, the library
    /// reconnects and asks for the rest with `Range` and `If-Range`, up to 8
    /// times, each after new bytes arrived, waiting out a network change for
    /// up to the idle timeout. If the file changed on the server, a memory
    /// body or `download_to_file` starts again from the first byte;
    /// `send_to` fails instead, since bytes already written cannot be taken
    /// back. `HttpResponse::resumed` counts the resumes.
    #[doc(alias = "Range")]
    #[doc(alias = "retry")]
    pub fn resume(mut self, enabled: bool) -> Self {
        self.resume = enabled;
        self
    }

    /// Send and keep cookies in `jar`, shared by every request given the same
    /// jar. `Set-Cookie` from redirects is stored too. Cookies you add with
    /// [`header`](Self::header) are sent as well.
    #[doc(alias = "cookies")]
    pub fn cookie_jar(mut self, jar: &CookieJar) -> Self {
        self.jar = Some(jar.clone());
        self
    }

    /// Most body bytes to accept. A larger body is an `Error::Limit`, never
    /// cut short silently. Default [`HTTP_RESPONSE_LIMIT`] for `send` and
    /// `send_from`, no limit for `send_to` or `download_to_file`.
    pub fn max_response_bytes(mut self, bytes: u64) -> Self {
        self.max_response_bytes = Some(bytes);
        self
    }

    /// Follow at most `count` redirects (default 5). `0` returns the 3xx
    /// response itself. A redirect to a scheme other than `http` or `https`
    /// is not followed; its response is read normally. `Authorization`,
    /// `Cookie` and `Proxy-Authorization` you set are dropped when the
    /// scheme, host or port changes. A 303 (except HEAD) or POST 301/302
    /// switches to GET. See [`send_from`](Self::send_from) for one-shot uploads.
    pub fn redirects(mut self, count: u8) -> Self {
        self.redirects = count;
        self
    }

    /// Send on a worker thread and keep the body in memory. Set `cancel`
    /// (e.g. `TaskContext::cancel_flag`) to stop with `Error::Canceled`. The
    /// server may already have acted on a cancelled or timed-out request,
    /// so a retry may repeat it.
    pub fn send(&self, cancel: &AtomicBool) -> Result<HttpResponse> {
        self.exchange(cancel, Upload::Bytes(&self.body), Destination::Memory)
    }

    /// Upload from a reader on a worker thread and collect the reply as in `send`.
    /// Requires `INTERNET`. Replaces any buffered body, retaining the headers.
    /// `Some(n)` sends exactly the next n bytes (early EOF is `Error::Input`);
    /// `None` sends HTTP/1.1 chunks until EOF. Never rewinds or replays the
    /// reader: a redirect requiring that body is returned instead of followed.
    /// ```no_run
    /// use lutin_android_bridge::network::HttpRequest;
    /// # fn run(file: &mut std::fs::File, cancel: &std::sync::atomic::AtomicBool) -> lutin_android_bridge::network::Result<()> {
    /// let reply = HttpRequest::put("https://example.com/data")
    ///     .header("Content-Type", "application/octet-stream")
    ///     .send_from(file, None, cancel)?;
    /// # Ok(()) }
    /// ```
    #[doc(alias = "upload")]
    pub fn send_from(&self, input: &mut dyn std::io::Read, length: Option<u64>, cancel: &AtomicBool) -> Result<HttpResponse> {
        self.exchange(cancel, Upload::Stream(input, length), Destination::Memory)
    }

    /// Like `send`, but write the body to `out` as it arrives (a file, a
    /// hasher, a decoder). The returned response has an empty `body`;
    /// `body_bytes` counts what was written. On an error `out` may hold a
    /// partial body. Every final status can write data, including 4xx/5xx;
    /// `out` is not flushed or rolled back. For atomic replacement use
    /// [`download_to_file`](Self::download_to_file).
    #[doc(alias = "download")]
    pub fn send_to(&self, out: &mut dyn std::io::Write, cancel: &AtomicBool) -> Result<HttpResponse> {
        self.exchange(cancel, Upload::Bytes(&self.body), Destination::Writer(out))
    }

    /// Atomically replace one app file with a complete HTTP 200 body on a
    /// worker thread (`INTERNET`). Pass an open app directory and a single
    /// file name. HEAD and all other statuses (including 206) leave it alone.
    /// The response has an empty `body`. Cancellation is checked before
    /// committing with `native::AtomicFile`; once commit starts it runs to
    /// completion. Only `Error::PublishedButUnsynced` means an error after rename.
    /// ```no_run
    /// use lutin_android_bridge::network::HttpRequest;
    /// # fn run(dir: &std::fs::File, cancel: &std::sync::atomic::AtomicBool) -> lutin_android_bridge::network::Result<()> {
    /// let reply = HttpRequest::get("https://example.com/data")
    ///     .max_response_bytes(64 << 20)
    ///     .download_to_file(dir, "data.bin", cancel)?;
    /// if reply.status == 200 { println!("Saved {} bytes", reply.body_bytes); }
    /// # Ok(()) }
    /// ```
    #[doc(alias = "AtomicFile")]
    pub fn download_to_file(&self, directory: &std::fs::File, name: &str, cancel: &AtomicBool) -> Result<HttpResponse> {
        self.exchange(cancel, Upload::Bytes(&self.body), Destination::File(directory, name))
    }

    fn exchange(&self, cancel: &AtomicBool, body: Upload<'_>, out: Destination<'_>) -> Result<HttpResponse> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Canceled);
        }
        if !token(&self.method) {
            return Err(Error::InvalidMethod);
        }
        let (_, _, _, authority, resource) = url_parts(&self.url)?;
        // Check everything the first hop sends before any connection.
        request_head(&self.method, authority, resource, &self.headers, body.length())?;
        #[cfg(target_os = "android")]
        {
            self.run(cancel, body, out)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = out;
            Err(Error::NoActivity)
        }
    }

    #[cfg(target_os = "android")]
    fn run(&self, cancel: &AtomicBool, body: Upload<'_>, out: Destination<'_>) -> Result<HttpResponse> {
        use super::response::{Budget, Sink};
        use crate::native::AtomicFileCommitError;
        let in_memory = matches!((&body, &out), (Upload::Bytes(_), Destination::Memory));
        let total = self.timeout.unwrap_or(if in_memory { WEB_TIME_LIMIT } else { Duration::MAX });
        let budget = Budget::with_idle(total, self.idle, cancel);
        let limit = self.max_response_bytes.unwrap_or(match out {
            Destination::Memory => HTTP_RESPONSE_LIMIT,
            _ => u64::MAX,
        });
        let sink = match out {
            Destination::Memory => Sink::Collect(Vec::new()),
            Destination::Writer(out) => Sink::Write(out, &budget),
            Destination::File(dir, name) => Sink::File(dir, name, &budget),
        };
        let mut connector = super::android_client::Android::new(self.http2);
        let (response, sink) = super::client::run(self, &mut connector, &budget, body, sink, limit)?;
        if let Sink::Staged(file, ..) = sink {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Canceled);
            }
            file.commit().map_err(|e| match e {
                AtomicFileCommitError::BeforePublish(e) => Error::Output(e),
                AtomicFileCommitError::PublishedButUnsynced(e) => Error::PublishedButUnsynced(e),
            })?;
        }
        Ok(response)
    }
}

/// A response to [`HttpRequest`], whatever its status. Header values are
/// the server's text; `Debug` shows only the status, header names and size.
/// ```
/// use lutin_android_bridge::network::HttpResponse;
/// fn etag(r: &HttpResponse) -> Option<&str> { r.header("ETag") }
/// ```
#[derive(Clone)]
#[non_exhaustive]
pub struct HttpResponse {
    pub status: u16,
    /// The URL that answered, after any redirects.
    pub url: String,
    /// Final header fields in order, including repeats. Values here and in
    /// `trailers` are trimmed of outer spaces/tabs and decoded as lossy UTF-8.
    pub headers: Vec<(String, String)>,
    /// Chunked trailer fields in order, never merged into `headers` or used
    /// for framing, redirects or content metadata.
    pub trailers: Vec<(String, String)>,
    /// Payload after removing transfer framing, decoded when `decoded` is set.
    /// Empty for `send_to`, `download_to_file`, HEAD, 204, 205 and 304.
    pub body: Vec<u8>,
    /// Body bytes delivered (decoded when `decoded` is set), including
    /// streamed or discarded data and every resumed part.
    pub body_bytes: u64,
    /// `"HTTP/2"`, `"HTTP/1.1"` or `"HTTP/1.0"`, as the final response used.
    pub http_version: &'static str,
    /// The final response came over a connection an earlier request had used.
    pub connection_reused: bool,
    /// The content coding the library decoded (`"gzip"` or `"deflate"`), or
    /// `None` when `body` is exactly what the server sent.
    pub decoded: Option<&'static str>,
    /// How many times the body was resumed after the network cut it off. The
    /// status and headers are those of the first, complete 200 response.
    pub resumed: u32,
}

impl HttpResponse {
    /// True for 2xx.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// The first value of a header, matched case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
    /// Every value of a header, such as each `Set-Cookie`.
    pub fn headers_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers.iter()
            .filter(move |(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
    /// `Content-Type`, if sent.
    pub fn content_type(&self) -> Option<&str> {
        self.header("Content-Type")
    }
    /// The body as UTF-8 text.
    pub fn text(&self) -> std::result::Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(&self.body)
    }
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("header_names", &names)
            .field("body_bytes", &self.body_bytes)
            .field("http_version", &self.http_version)
            .field("decoded", &self.decoded)
            .finish_non_exhaustive()
    }
}

pub(crate) fn token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The HTTP/1.1 request line and header block, validated. The client adds
/// `Accept-Encoding` to `headers` itself. Pure, so tested on the host.
pub(crate) fn request_head(
    method: &str,
    authority: &str,
    resource: &str,
    headers: &[(String, String)],
    length: Option<u64>,
) -> Result<String> {
    let slash = if resource.starts_with('/') { "" } else { "/" };
    let mut head = format!("{method} {slash}{resource} HTTP/1.1\r\n");
    let count = |wanted: &str| headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case(wanted)).count();
    let has = |wanted: &str| count(wanted) > 0;
    if count("Host") > 1 {
        return Err(Error::InvalidHeader("Host".into()));
    }
    if !has("Host") {
        head.push_str(&format!("Host: {authority}\r\n"));
    }
    for (name, value) in headers {
        let framing = ["Content-Length", "Transfer-Encoding", "Connection"]
            .iter().any(|owned| name.eq_ignore_ascii_case(owned));
        let value_ok = value.bytes().all(|b| b == b'\t' || !b.is_ascii_control());
        if !token(name) || framing || !value_ok {
            return Err(Error::InvalidHeader(name.clone()));
        }
        head.push_str(&format!("{name}: {}\r\n", value.trim_matches([' ', '\t'])));
    }
    let expects_body = ["POST", "PUT", "PATCH"].iter().any(|m| method.eq_ignore_ascii_case(m));
    match length {
        Some(0) if !expects_body => {}
        Some(n) => head.push_str(&format!("Content-Length: {n}\r\n")),
        None => head.push_str("Transfer-Encoding: chunked\r\n"),
    }
    head.push_str("\r\n");
    if head.len() > HEAD_LIMIT {
        return Err(Error::Limit("HTTP request headers (64 KiB)"));
    }
    Ok(head)
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn redirects_to_get(status: u16, method: &str) -> bool {
    (status == 303 && !method.eq_ignore_ascii_case("HEAD"))
        || (matches!(status, 301 | 302) && method.eq_ignore_ascii_case("POST"))
}

#[cfg(any(target_os = "android", test))]
impl Upload<'_> {
    /// Decide before skipping a response body. A stream cannot be replayed.
    pub(crate) fn redirect(&self, current: &str, method: &str, status: u16, location: &str) -> Option<String> {
        if !matches!(status, 301 | 302 | 303 | 307 | 308)
            || (matches!(self, Self::Stream(..)) && !redirects_to_get(status, method))
        {
            return None;
        }
        redirect_target(current, location)
    }
}

#[cfg(any(target_os = "android", test))]
/// Resolve a `Location` against the current URL. Only `http` and `https`
/// targets that pass the URL rules are returned. Pure, so tested on the host.
pub(crate) fn redirect_target(current: &str, location: &str) -> Option<String> {
    let location = location.split('#').next().unwrap_or("");
    let (secure, _, _, authority, resource) = url_parts(current).ok()?;
    let scheme = if secure { "https" } else { "http" };
    let origin = format!("{scheme}://{authority}");
    let path = resource.split('?').next().unwrap_or("");
    let path = if path.is_empty() { "/" } else { path };
    let absolute = ["https://", "http://"].iter().any(|s| location.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
    let target = if absolute {
        location.to_owned()
    } else if let Some(rest) = location.strip_prefix("//") {
        format!("{scheme}://{rest}")
    } else if location.split(['/', '?']).next().is_some_and(|first| first.contains(':')) {
        return None; // another scheme, such as intent: or javascript:, not a URL in the query
    } else if location.starts_with('?') {
        format!("{origin}{path}{location}")
    } else {
        let (reference, query) = location.find('?').map_or((location, ""), |i| location.split_at(i));
        let merged = if reference.starts_with('/') {
            reference.to_owned()
        } else {
            format!("{}{reference}", &path[..=path.rfind('/').unwrap_or(0)])
        };
        format!("{origin}{}{query}", remove_dot_segments(&merged))
    };
    url_parts(&target).ok()?;
    Some(target)
}

/// RFC 3986 section 5.2.4 for a path that starts with `/`.
#[cfg(any(target_os = "android", test))]
fn remove_dot_segments(path: &str) -> String {
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let mut out: Vec<&str> = Vec::with_capacity(segments.len());
    for (i, segment) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        match *segment {
            "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
        if last && matches!(*segment, "." | "..") {
            out.push("");
        }
    }
    format!("/{}", out.join("/"))
}

/// Same scheme, host and port: where credentials may follow a redirect.
#[cfg(any(target_os = "android", test))]
pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    match (url_parts(a), url_parts(b)) {
        (Ok((secure_a, host_a, port_a, ..)), Ok((secure_b, host_b, port_b, ..))) => {
            secure_a == secure_b && port_a == port_b && host_a.eq_ignore_ascii_case(host_b)
        }
        _ => false,
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() { TABLE[(n >> shift & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn form_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head_of(request: &HttpRequest) -> Result<String> {
        let (_, _, _, authority, resource) = url_parts(&request.url)?;
        request_head(&request.method, authority, resource, &request.headers, Some(request.body.len() as u64))
    }

    #[test]
    fn builds_the_request_head_with_the_callers_headers() {
        let request = HttpRequest::put("https://api.example.com:8443/v1/items/7?x=1")
            .bearer("t0k")
            .header("X-Trace", " a b ")
            .json(b"{}".to_vec());
        assert_eq!(
            head_of(&request).unwrap(),
            "PUT /v1/items/7?x=1 HTTP/1.1\r\nHost: api.example.com:8443\r\nAuthorization: Bearer t0k\r\nX-Trace: a b\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n",
        );
        let get = HttpRequest::get("https://example.com").header("Host", "cdn.example").header("Accept-Encoding", "gzip");
        assert_eq!(head_of(&get).unwrap(), "GET / HTTP/1.1\r\nHost: cdn.example\r\nAccept-Encoding: gzip\r\n\r\n");
        let plain = HttpRequest::get("http://example.com:8080/x");
        assert_eq!(head_of(&plain).unwrap(), "GET /x HTTP/1.1\r\nHost: example.com:8080\r\n\r\n");
        assert!(head_of(&HttpRequest::post("https://example.com/")).unwrap().contains("Content-Length: 0\r\n"));
        assert!(!head_of(&HttpRequest::delete("https://example.com/")).unwrap().contains("Content-Length"));
    }

    #[test]
    fn refuses_header_injection_framing_headers_bad_methods_and_urls_before_connecting() {
        let cancel = AtomicBool::new(false);
        for (name, value) in [("X-A", "1\r\nX-B: 2"), ("X A", "1"), ("", "1"), ("Content-Length", "9"), ("connection", "keep-alive"), ("Transfer-Encoding", "chunked"), ("X-Nul", "a\0")] {
            let error = HttpRequest::get("https://example.com/").header(name, value).send(&cancel).unwrap_err();
            assert!(matches!(error, Error::InvalidHeader(ref n) if n == name), "{name}: {error:?}");
        }
        assert!(matches!(HttpRequest::new("GE T", "https://example.com/").send(&cancel), Err(Error::InvalidMethod)));
        let twice = HttpRequest::get("https://example.com/").header("Host", "a").header("host", "b");
        assert!(matches!(twice.send(&cancel), Err(Error::InvalidHeader(ref n)) if n == "Host"));
        assert!(matches!(HttpRequest::get("ftp://example.com/").send(&cancel), Err(Error::InvalidUrl)));
        assert!(matches!(HttpRequest::get("http://example.com/").send(&cancel), Err(Error::NoActivity)));
        assert!(matches!(HttpRequest::get("https://example.com/a b").send(&cancel), Err(Error::InvalidUrl)));
        let big = "x".repeat(HEAD_LIMIT);
        assert!(matches!(HttpRequest::get("https://example.com/").header("X-Big", big).send(&cancel), Err(Error::Limit(_))));
        // Valid requests reach the platform, which the host does not have.
        assert!(matches!(HttpRequest::new("PROPFIND", "https://example.com/").send(&cancel), Err(Error::NoActivity)));
        cancel.store(true, Ordering::Release);
        assert!(matches!(HttpRequest::get("https://example.com/").send(&cancel), Err(Error::Canceled)));
    }

    #[test]
    fn streams_exact_or_chunked_without_replaying_a_reader() {
        use super::super::response::{Budget, BLOCK};
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(WEB_TIME_LIMIT, &cancel);
        let mut wire = Vec::new();
        let source = vec![b'a'; BLOCK + 2];
        let mut input = source.as_slice();
        let mut upload = Upload::Stream(&mut input, Some(BLOCK as u64));
        upload.send(&budget, true, |chunk| { wire.extend_from_slice(chunk); Ok(()) }).unwrap();
        assert_eq!(wire, &source[..BLOCK]);
        assert_eq!(input, b"aa");
        assert!(matches!(Upload::Stream(&mut input, Some(3)).send(&budget, true, |_| Ok(())),
            Err(Error::Input(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof));

        wire.clear();
        let mut input = &b"abc"[..];
        let mut upload = Upload::Stream(&mut input, None);
        let head = request_head("PUT", "example.com", "/", &[], upload.length()).unwrap();
        assert!(head.contains("Transfer-Encoding: chunked\r\n") && !head.contains("Content-Length"));
        upload.send(&budget, true, |chunk| { wire.extend_from_slice(chunk); Ok(()) }).unwrap();
        assert_eq!(wire, b"3\r\nabc\r\n0\r\n\r\n");
        // HTTP/2 frames a stream of unknown length itself: raw bytes only.
        let mut raw = Vec::new();
        let mut input = &b"abc"[..];
        Upload::Stream(&mut input, None).send(&budget, false, |chunk| { raw.extend_from_slice(chunk); Ok(()) }).unwrap();
        assert_eq!(raw, b"abc");
        let url = "https://example.com/";
        for code in [301, 302, 307, 308] {
            assert_eq!(upload.redirect(url, "PUT", code, "/next"), None);
        }
        assert!(upload.redirect(url, "PUT", 303, "/next").is_some());
        assert!(upload.redirect(url, "POST", 302, "/next").is_some());
        assert!(Upload::Bytes(b"a").redirect(url, "PUT", 307, "/next").is_some());
        assert!(upload.redirect(url, "POST", 302, "intent://example.com").is_none());
    }

    #[test]
    fn resolves_redirects_to_http_and_https_only() {
        let base = "https://example.com:8443/a/b/c?q=1";
        assert_eq!(redirect_target(base, "https://other.example/x").as_deref(), Some("https://other.example/x"));
        assert_eq!(redirect_target(base, "HTTPS://other.example/x#frag").as_deref(), Some("HTTPS://other.example/x"));
        assert_eq!(redirect_target(base, "//cdn.example/y").as_deref(), Some("https://cdn.example/y"));
        assert_eq!(redirect_target(base, "/root?z=2").as_deref(), Some("https://example.com:8443/root?z=2"));
        assert_eq!(redirect_target(base, "?page=2").as_deref(), Some("https://example.com:8443/a/b/c?page=2"));
        assert_eq!(redirect_target(base, "d").as_deref(), Some("https://example.com:8443/a/b/d"));
        assert_eq!(redirect_target("https://example.com", "d").as_deref(), Some("https://example.com/d"));
        assert_eq!(redirect_target(base, "../x?y=1").as_deref(), Some("https://example.com:8443/a/x?y=1"));
        assert_eq!(redirect_target(base, "./x").as_deref(), Some("https://example.com:8443/a/b/x"));
        assert_eq!(redirect_target(base, "/a/./b/../c/..").as_deref(), Some("https://example.com:8443/a/"));
        assert_eq!(redirect_target(base, "../../../../x").as_deref(), Some("https://example.com:8443/x"));
        assert_eq!(redirect_target(base, "/p?next=../q").as_deref(), Some("https://example.com:8443/p?next=../q"));
        assert_eq!(redirect_target(base, "/p?next=https://a.example/").as_deref(), Some("https://example.com:8443/p?next=https://a.example/"));
        // A non-ASCII Location must not panic; it is not a valid URL here.
        assert_eq!(redirect_target(base, "hé://x"), None);
        assert_eq!(redirect_target(base, "é"), None);
        for refused in ["ftp://example.com/", "intent://x", "javascript:alert(1)", "/has space", "mailto:a@b"] {
            assert_eq!(redirect_target(base, refused), None, "{refused}");
        }
        assert_eq!(redirect_target(base, "http://example.com/").as_deref(), Some("http://example.com/"));
        assert_eq!(redirect_target("http://example.com/a", "//cdn.example/y").as_deref(), Some("http://cdn.example/y"));
        assert_eq!(redirect_target("http://example.com:8080/a/b", "c").as_deref(), Some("http://example.com:8080/a/c"));
        assert!(same_origin("https://Example.com/a", "https://example.com:443/b"));
        assert!(!same_origin("https://example.com/", "http://example.com:443/"));
        assert!(!same_origin("https://example.com/", "https://example.com:8443/"));
        assert!(!same_origin("https://example.com/", "https://api.example.com/"));
    }

    #[test]
    fn encodes_basic_auth_and_forms() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"Aladdin:open sesame"), "QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
        let request = HttpRequest::post("https://example.com/").form(&[("a b", "1&2"), ("名", "~")]);
        assert_eq!(request.body, b"a+b=1%262&%E5%90%8D=%7E");
        let debug = format!("{:?}", HttpRequest::get("https://example.com/p?key=secret").bearer("secret"));
        assert!(!debug.contains("secret"), "{debug}");
    }
}
