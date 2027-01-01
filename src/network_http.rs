//! General HTTPS client: any method, your headers, auth, JSON or any body,
//! redirects, and streamed downloads. One request per connection, verified
//! with Android's own TLS trust and hostname checks.
use super::{https_parts, Error, Result, WEB_TIME_LIMIT};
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

/// One HTTPS request. Build it, then call [`send`](Self::send) (body in
/// memory) or [`send_to`](Self::send_to) (body streamed to a writer, e.g. a
/// file) on a worker thread. Needs `android.permission.INTERNET`.
///
/// Defaults: 15 s for the whole exchange including redirects
/// ([`timeout`](Self::timeout)), up to 5 HTTPS redirects
/// ([`redirects`](Self::redirects)), `Accept-Encoding: identity` unless you
/// set it, no cookies kept between requests, no proxy. Every status,
/// including 4xx and 5xx, is a response, not an error.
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
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    timeout: Duration,
    max_response_bytes: Option<u64>,
    redirects: u8,
}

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
            timeout: WEB_TIME_LIMIT,
            max_response_bytes: None,
            redirects: 5,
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
    /// `Accept-Encoding` replace the library's defaults; `Content-Length`,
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

    /// Deadline for the whole exchange, redirects included (default 15 s).
    /// Raise it for large downloads; a slow peer cannot stretch it.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Most body bytes to accept. A larger body is an `Error::Limit`, never
    /// cut short silently. Default [`HTTP_RESPONSE_LIMIT`] for `send`, no
    /// limit for `send_to`.
    pub fn max_response_bytes(mut self, bytes: u64) -> Self {
        self.max_response_bytes = Some(bytes);
        self
    }

    /// Follow at most `count` HTTPS redirects (default 5). `0` returns the
    /// 3xx response itself. A redirect to a non-HTTPS URL is not followed:
    /// its response comes back with an empty body.
    pub fn redirects(mut self, count: u8) -> Self {
        self.redirects = count;
        self
    }

    /// Send on a worker thread and keep the body in memory. Set `cancel`
    /// (e.g. `TaskContext::cancel_flag`) to stop with `Error::Canceled`. The
    /// server may already have acted on a cancelled or timed-out request,
    /// so a retry may repeat it.
    pub fn send(&self, cancel: &AtomicBool) -> Result<HttpResponse> {
        let limit = self.max_response_bytes.unwrap_or(HTTP_RESPONSE_LIMIT);
        self.exchange(cancel, limit, None)
    }

    /// Like `send`, but write the body to `out` as it arrives (a file, a
    /// hasher, a decoder). The returned response has an empty `body`;
    /// `body_bytes` counts what was written. On an error `out` may hold a
    /// partial body, so write to a temporary file and keep it only on `Ok`
    /// (for example with `native::AtomicFile`).
    #[doc(alias = "download")]
    pub fn send_to(&self, out: &mut dyn std::io::Write, cancel: &AtomicBool) -> Result<HttpResponse> {
        let limit = self.max_response_bytes.unwrap_or(u64::MAX);
        self.exchange(cancel, limit, Some(out))
    }

    fn exchange(&self, cancel: &AtomicBool, limit: u64, out: Option<&mut dyn std::io::Write>) -> Result<HttpResponse> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Canceled);
        }
        if !token(&self.method) {
            return Err(Error::InvalidMethod);
        }
        let (_, _, authority, resource) = https_parts(&self.url)?;
        // Check everything the first hop sends before any connection.
        request_head(&self.method, authority, resource, &self.headers, &self.body)?;
        #[cfg(target_os = "android")]
        {
            self.run(cancel, limit, out)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (limit, out);
            Err(Error::Unsupported)
        }
    }

    #[cfg(target_os = "android")]
    fn run(&self, cancel: &AtomicBool, limit: u64, out: Option<&mut dyn std::io::Write>) -> Result<HttpResponse> {
        use super::{response::Sink, WebMethod, WebRequest};
        let start = std::time::Instant::now();
        let mut sink = match out {
            Some(out) => Sink::Write(out),
            None => Sink::Collect(Vec::new()),
        };
        let mut url = self.url.clone();
        let mut method = self.method.clone();
        let mut headers = self.headers.clone();
        let mut body: &[u8] = &self.body;
        let mut hop = 0;
        loop {
            let time_limit = self.timeout.saturating_sub(start.elapsed());
            if time_limit.is_zero() {
                return Err(Error::Timeout);
            }
            let (host, port, authority, resource) = https_parts(&url)?;
            let head = request_head(&method, authority, resource, &headers, body)?;
            let follow = hop < self.redirects;
            let request = WebRequest {
                url: &url,
                host,
                port,
                headers: head,
                method: WebMethod::Send { body, head: method.eq_ignore_ascii_case("HEAD"), limit, follow },
                time_limit,
            };
            let exchange = request.run(cancel, sink)?;
            let status = exchange.report.status;
            let next = exchange.report.location.as_deref()
                .filter(|_| follow && super::is_redirect(status))
                .and_then(|location| redirect_target(&url, location));
            let Some(next) = next else {
                let (body, body_bytes) = match exchange.sink {
                    Sink::Collect(bytes) => {
                        let n = bytes.len() as u64;
                        (bytes, n)
                    }
                    Sink::Write(_) | Sink::Discard => (Vec::new(), exchange.body_bytes),
                };
                return Ok(HttpResponse { status, url, headers: exchange.fields, body, body_bytes });
            };
            // The redirect's own body was never read, so the sink is unused.
            sink = exchange.sink;
            if !same_origin(&url, &next) {
                headers.retain(|(name, _)| {
                    !["Authorization", "Cookie", "Proxy-Authorization", "Host"]
                        .iter().any(|secret| name.eq_ignore_ascii_case(secret))
                });
            }
            let to_get = (status == 303 && !method.eq_ignore_ascii_case("HEAD"))
                || (matches!(status, 301 | 302) && method.eq_ignore_ascii_case("POST"));
            if to_get {
                method = "GET".into();
                body = &[];
                headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"));
            }
            url = next;
            hop += 1;
        }
    }
}

/// A response to [`HttpRequest`], whatever its status. Header values are
/// the server's text; `Debug` shows only the status, header names and size.
/// ```
/// use lutin_android_bridge::network::HttpResponse;
/// fn etag(r: &HttpResponse) -> Option<&str> { r.header("ETag") }
/// ```
#[derive(Clone)]
pub struct HttpResponse {
    pub status: u16,
    /// The URL that answered, after any redirects.
    pub url: String,
    /// Every header field of the final response, in order, as sent.
    pub headers: Vec<(String, String)>,
    /// The body exactly as received (still compressed if you asked for a
    /// `Content-Encoding`). Empty for `send_to`, HEAD, 204 and 304.
    pub body: Vec<u8>,
    /// Body bytes received, also for `send_to`.
    pub body_bytes: u64,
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
            .finish_non_exhaustive()
    }
}

fn token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The request line and header block, validated. Pure, so tested on the host.
fn request_head(
    method: &str,
    authority: &str,
    resource: &str,
    headers: &[(String, String)],
    body: &[u8],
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
    if !body.is_empty() || expects_body {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    if !has("Accept-Encoding") {
        head.push_str("Accept-Encoding: identity\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    if head.len() > HEAD_LIMIT {
        return Err(Error::Limit("HTTP request headers (64 KiB)"));
    }
    Ok(head)
}

#[cfg(any(target_os = "android", test))]
/// Resolve a `Location` against the current URL. Only HTTPS targets that
/// pass the URL rules are returned. Pure, so tested on the host.
fn redirect_target(current: &str, location: &str) -> Option<String> {
    let location = location.split('#').next().unwrap_or("");
    let (authority, resource) = super::https_authority(current).ok()?;
    let origin = format!("https://{authority}");
    let path = resource.split('?').next().unwrap_or("");
    let path = if path.is_empty() { "/" } else { path };
    let target = if location.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://")) {
        location.to_owned()
    } else if let Some(rest) = location.strip_prefix("//") {
        format!("https://{rest}")
    } else if location.contains("://") || location.split(['/', '?']).next().is_some_and(|first| first.contains(':')) {
        return None; // another scheme, such as http: or intent:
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
    https_parts(&target).ok()?;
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

#[cfg(any(target_os = "android", test))]
fn same_origin(a: &str, b: &str) -> bool {
    match (super::https_endpoint(a), super::https_endpoint(b)) {
        (Ok((host_a, port_a)), Ok((host_b, port_b))) => port_a == port_b && host_a.eq_ignore_ascii_case(host_b),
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
        let (_, _, authority, resource) = https_parts(&request.url)?;
        request_head(&request.method, authority, resource, &request.headers, &request.body)
    }

    #[test]
    fn builds_the_request_head_with_the_callers_headers() {
        let request = HttpRequest::put("https://api.example.com:8443/v1/items/7?x=1")
            .bearer("t0k")
            .header("X-Trace", " a b ")
            .json(b"{}".to_vec());
        assert_eq!(
            head_of(&request).unwrap(),
            "PUT /v1/items/7?x=1 HTTP/1.1\r\nHost: api.example.com:8443\r\nAuthorization: Bearer t0k\r\nX-Trace: a b\r\nContent-Type: application/json\r\nContent-Length: 2\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        );
        let get = HttpRequest::get("https://example.com").header("Host", "cdn.example").header("Accept-Encoding", "gzip");
        assert_eq!(head_of(&get).unwrap(), "GET / HTTP/1.1\r\nHost: cdn.example\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n");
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
        assert!(matches!(HttpRequest::get("http://example.com/").send(&cancel), Err(Error::InvalidUrl)));
        assert!(matches!(HttpRequest::get("https://example.com/a b").send(&cancel), Err(Error::InvalidUrl)));
        let big = "x".repeat(HEAD_LIMIT);
        assert!(matches!(HttpRequest::get("https://example.com/").header("X-Big", big).send(&cancel), Err(Error::Limit(_))));
        // Valid requests reach the platform, which the host does not have.
        assert!(matches!(HttpRequest::new("PROPFIND", "https://example.com/").send(&cancel), Err(Error::Unsupported)));
        cancel.store(true, Ordering::Release);
        assert!(matches!(HttpRequest::get("https://example.com/").send(&cancel), Err(Error::Canceled)));
    }

    #[test]
    fn resolves_redirects_to_https_only() {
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
        // A non-ASCII Location must not panic; it is not a valid URL here.
        assert_eq!(redirect_target(base, "hé://x"), None);
        assert_eq!(redirect_target(base, "é"), None);
        for refused in ["http://example.com/", "intent://x", "javascript:alert(1)", "/has space", "mailto:a@b"] {
            assert_eq!(redirect_target(base, refused), None, "{refused}");
        }
        assert!(same_origin("https://Example.com/a", "https://example.com:443/b"));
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
