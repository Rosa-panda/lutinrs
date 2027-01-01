//! The engine behind [`HttpRequest`](super::HttpRequest): connection reuse,
//! HTTP/1.1 or HTTP/2 per connection, redirects, cookies, automatic gzip or
//! deflate decoding, and resuming a broken download. It only sees a
//! [`Connector`] and [`Wire`]s, so every rule here is tested on the host with
//! scripted servers; Android supplies real sockets in `android_client.rs`.
use super::{
    cookies::CookieJar,
    h2,
    http::{redirects_to_get, request_head, same_origin, HttpRequest, HttpResponse, Upload},
    inflate::Coding,
    response::{Budget, Framing, Response, Sink},
    url_parts, Error, Result,
};
use std::time::Duration;

/// A connected byte stream: TLS or plain TCP on Android, scripted in tests.
pub(crate) trait Wire {
    /// Read some bytes; `Ok(0)` is the end of the stream.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize>;
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    fn flush(&mut self) -> Result<()>;
}

/// Where a connection goes. Connections are shared only within one origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    pub(crate) secure: bool,
    /// Lowercase, without IPv6 brackets.
    pub(crate) host: String,
    pub(crate) port: u16,
}

/// The protocol a connection speaks, with its HTTP/2 state.
pub(crate) enum Session {
    H1,
    H2(Box<h2::Connection>),
}

pub(crate) struct Link<'a> {
    pub(crate) wire: &'a mut dyn Wire,
    pub(crate) session: &'a mut Session,
    /// Taken from the pool rather than opened for this request.
    pub(crate) reused: bool,
}

/// What a request accepts from the pool.
pub(crate) struct Want {
    /// Open a new connection even if one is idle.
    pub(crate) fresh: bool,
    /// Reuse only a connection idle at most this long.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) max_idle: Duration,
    /// Offer HTTP/2 with ALPN on a new TLS connection.
    pub(crate) h2: bool,
}

/// Pooled connections reused this long at most for a request that may
/// repeat; a POST only gets a connection idle for a moment, since a reply
/// lost to a stale connection cannot be replayed safely.
pub(crate) const IDLE_REUSE: Duration = Duration::from_secs(60);
pub(crate) const IDLE_REUSE_UNSAFE: Duration = Duration::from_secs(2);
/// Attempts to continue a broken download with a Range request. Each one
/// must follow new progress.
const RESUMES: u32 = 8;

pub(crate) trait Connector {
    /// Run one exchange on a pooled or new connection to `origin`. `run`
    /// returns whether the connection is clean for the next request; an
    /// error or `false` closes it. Connection setup errors are returned as is.
    fn hop(&mut self, origin: &Origin, want: &Want, budget: &Budget<'_>, run: &mut dyn FnMut(Link<'_>) -> Result<bool>) -> Result<()>;
}

const LIMIT_NAME: &str = "HTTP response body (HttpRequest::max_response_bytes)";

/// Run `request` to its final response through `connector`. Also returns
/// the sink, so a staged file can be committed.
pub(crate) fn run<'w>(
    request: &HttpRequest,
    connector: &mut dyn Connector,
    budget: &'w Budget<'w>,
    mut upload: Upload<'_>,
    mut sink: Sink<'w>,
    limit: u64,
) -> Result<(HttpResponse, Sink<'w>)> {
    let mut url = request.url.clone();
    let mut method = request.method.clone();
    let mut headers = request.headers.clone();
    let mut replay: &[u8] = match &upload {
        Upload::Bytes(bytes) => bytes,
        Upload::Stream(..) => &[],
    };
    let user_range = has(&headers, "Range") || has(&headers, "If-Range");
    let decompress = request.decompress && !user_range && !has(&headers, "Accept-Encoding");
    let mut hop = 0u8;
    // Body bytes of the final response delivered so far, as sent on the wire.
    let mut received = 0u64;
    let mut resume: Option<Resume> = None;
    // Connections that delivered body bytes.
    let mut attempts = 1u32;
    let mut resumes = 0u32;
    let mut backoff = Duration::from_millis(250);
    loop {
        budget.check().map_err(|error| lost(error, resume.is_some(), received, budget, attempts))?;
        let (secure, host, port, authority, resource) = url_parts(&url)?;
        let origin = Origin { secure, host: host.to_ascii_lowercase(), port };
        let mut sent = headers.clone();
        if let Some(cookie) = request.jar.as_ref().and_then(|jar| jar.header(&url)) {
            match sent.iter_mut().find(|(name, _)| name.eq_ignore_ascii_case("Cookie")) {
                Some((_, value)) => *value = format!("{value}; {cookie}"),
                None => sent.push(("Cookie".into(), cookie)),
            }
        }
        if let Some(resume) = &resume {
            sent.push(("Range".into(), format!("bytes={received}-")));
            sent.push(("If-Range".into(), resume.validator.clone()));
        }
        if !has(&sent, "Accept-Encoding") {
            // The same on a resume: Range offsets count the encoded bytes.
            sent.push(("Accept-Encoding".into(), if decompress { "gzip, deflate" } else { "identity" }.into()));
        }
        let length = upload.length();
        let h1 = request_head(&method, authority, resource, &sent, length)?;
        let fields = h2::request_fields(&method, if secure { "https" } else { "http" }, authority, resource, &sent, length);
        let idempotent = ["GET", "HEAD", "OPTIONS", "TRACE", "PUT", "DELETE"].iter().any(|m| method.eq_ignore_ascii_case(m));
        let replayable = matches!(upload, Upload::Bytes(_));
        let mut want = Want {
            fresh: false,
            // A stale connection is retried only when the body can be sent
            // again, so anything else gets only a freshly used connection.
            max_idle: if idempotent && replayable { IDLE_REUSE } else { IDLE_REUSE_UNSAFE },
            h2: request.http2,
        };
        let mut state;
        loop {
            state = Hop::default();
            let plan = Plan {
                url: &url,
                method: &method,
                h1: &h1,
                fields: &fields,
                follow: hop < request.redirects,
                limit,
                received,
                resume: resume.as_ref(),
                decompress,
                jar: request.jar.as_ref(),
            };
            let result = connector.hop(&origin, &want, budget, &mut |link| exchange(link, &plan, budget, &mut upload, &mut sink, &mut state));
            if state.restarted {
                received = 0;
                resume = None;
            }
            received += state.bytes;
            match result {
                Ok(()) => break,
                Err(_) if !want.fresh && state.reused && replayable && (state.refused || (!state.head && idempotent)) => {
                    // A pooled connection the server had already closed, or
                    // an HTTP/2 stream it never processed: one fresh try.
                    want.fresh = true;
                    upload = Upload::Bytes(replay);
                }
                Err(error) => {
                    let resumable = request.resume
                        && !user_range
                        && method.eq_ignore_ascii_case("GET")
                        && broken_body(&error, budget);
                    if resumable && state.bytes > 0 && attempts <= RESUMES {
                        if let Some(validator) = state.validator.take() {
                            if resume.is_none() {
                                resume = Some(Resume { validator, status: state.status, fields: std::mem::take(&mut state.fields), coding: state.coding });
                            }
                            attempts += 1;
                            resumes += 1;
                            backoff = Duration::from_millis(250);
                            // A new connection gets a fresh idle period.
                            budget.progress();
                            break;
                        }
                    }
                    if resumable && state.bytes == 0 && !state.head && resume.is_some() {
                        // The network is not back yet: wait, within the idle
                        // limit, and try again.
                        wait(budget, backoff).map_err(|error| lost(error, true, received, budget, attempts))?;
                        backoff = (backoff * 2).min(Duration::from_secs(4));
                        break;
                    }
                    return Err(lost(error, resume.is_some(), received, budget, attempts));
                }
            }
        }
        let Some(done) = state.done.take() else {
            if let Some(next) = state.redirect.take() {
                if !same_origin(&url, &next) {
                    headers.retain(|(name, _)| {
                        !["Authorization", "Cookie", "Proxy-Authorization", "Host"].iter().any(|secret| name.eq_ignore_ascii_case(secret))
                    });
                }
                if redirects_to_get(state.status, &method) {
                    method = "GET".into();
                    replay = &[];
                    headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"));
                }
                upload = Upload::Bytes(replay);
                url = next;
                hop += 1;
                received = 0;
                resume = None;
            }
            // Otherwise resume, or reconnect, on the same URL.
            continue;
        };
        let (plain, decoded) = sink.finish_decode()?;
        sink = plain;
        let (status, mut fields, coding) = match resume {
            Some(resume) => (resume.status, resume.fields, resume.coding),
            None => (state.status, done.fields, state.coding),
        };
        let coding = decoded.and(coding);
        if coding.is_some() {
            // The body is no longer in that coding or of that length.
            fields.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Encoding") && !name.eq_ignore_ascii_case("Content-Length"));
        }
        let body = match &mut sink {
            Sink::Collect(bytes) => std::mem::take(bytes),
            _ => Vec::new(),
        };
        let response = HttpResponse {
            status,
            url,
            headers: fields,
            trailers: done.trailers,
            body,
            body_bytes: decoded.unwrap_or(received),
            http_version: done.version,
            connection_reused: done.reused,
            decoded: coding.map(Coding::name),
            resumed: resumes,
        };
        return Ok((response, sink));
    }
}

/// Sleep up to `time` in short steps, stopping for cancellation or the
/// end of the budget.
fn wait(budget: &Budget<'_>, time: Duration) -> Result<()> {
    let end = std::time::Instant::now() + time;
    loop {
        budget.check()?;
        let now = std::time::Instant::now();
        if now >= end {
            return Ok(());
        }
        std::thread::sleep((end - now).min(Duration::from_millis(100)).min(budget.remaining()));
    }
}

/// The final error, with what was achieved when a connection broke.
fn lost(error: Error, resuming: bool, received: u64, budget: &Budget<'_>, attempts: u32) -> Error {
    let detail = || format!("{received} body bytes received in {:.1?} over {attempts} connection(s)", budget.start.elapsed());
    match error {
        Error::Connection(text) => Error::Connection(format!("{text}; {}", detail())),
        Error::Timeout if resuming && !budget.total_left().is_zero() => {
            Error::Connection(format!("the network did not come back within the idle timeout; {}", detail()))
        }
        other => other,
    }
}

fn has(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(field, _)| field.eq_ignore_ascii_case(name))
}

/// A failure in the middle of a body that a Range request can pick up.
fn broken_body(error: &Error, budget: &Budget<'_>) -> bool {
    match error {
        Error::Connection(_) => true,
        // An idle stall, not the end of the caller's total time.
        Error::Timeout => !budget.cancel.load(std::sync::atomic::Ordering::Acquire) && !budget.total_left().is_zero(),
        Error::InvalidResponse(reason) => {
            ["EOF in HTTP framing", "body ended before its declared length", "HTTP/2 body shorter than its content-length"].contains(reason)
        }
        _ => false,
    }
}

/// The broken 200 response being resumed.
struct Resume {
    validator: String,
    status: u16,
    fields: Vec<(String, String)>,
    coding: Option<Coding>,
}

struct Plan<'a> {
    url: &'a str,
    method: &'a str,
    h1: &'a str,
    fields: &'a [(String, String)],
    follow: bool,
    limit: u64,
    received: u64,
    resume: Option<&'a Resume>,
    decompress: bool,
    jar: Option<&'a CookieJar>,
}

/// What one exchange learned, kept even when it fails.
#[derive(Default)]
struct Hop {
    reused: bool,
    /// The final response head arrived.
    head: bool,
    /// The server never processed the request (HTTP/2 refusal).
    refused: bool,
    status: u16,
    /// The final response's fields, kept in case the body is resumed.
    fields: Vec<(String, String)>,
    bytes: u64,
    validator: Option<String>,
    coding: Option<Coding>,
    /// A resume was answered with the whole body again.
    restarted: bool,
    redirect: Option<String>,
    done: Option<Done>,
}

struct Done {
    fields: Vec<(String, String)>,
    trailers: Vec<(String, String)>,
    version: &'static str,
    reused: bool,
}

/// The parts of a response head every protocol shares.
struct Meta<'f> {
    status: u16,
    fields: &'f [(String, String)],
}

impl Meta<'_> {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields.iter().find(|(field, _)| field.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

enum Verdict {
    /// Use the response as it is.
    Take,
    /// Follow this redirect without reading the body.
    Redirect(String),
}

/// Decide what to do with a final response head, before its body.
fn judge(plan: &Plan<'_>, meta: &Meta<'_>, upload: &Upload<'_>, sink: &mut Sink<'_>, state: &mut Hop) -> Result<Verdict> {
    state.head = true;
    state.status = meta.status;
    if let Some(jar) = plan.jar {
        for (_, value) in meta.fields.iter().filter(|(name, _)| name.eq_ignore_ascii_case("Set-Cookie")) {
            jar.store(plan.url, value);
        }
    }
    if plan.follow {
        if let Some(next) = meta.field("Location").filter(|l| !l.is_empty()).and_then(|location| upload.redirect(plan.url, plan.method, meta.status, location)) {
            return Ok(Verdict::Redirect(next));
        }
    }
    let head = plan.method.eq_ignore_ascii_case("HEAD");
    if let Some(resume) = plan.resume {
        let range = meta.field("Content-Range").and_then(content_range);
        match meta.status {
            206 if range.is_some_and(|(start, end, total)| start == plan.received && total.is_none_or(|t| end < t)) => {}
            200 => {
                // The file changed, or the server ignores ranges: start over
                // if the destination can be rewound.
                if !sink.restart() {
                    return Err(Error::Connection(format!(
                        "the server sent the whole body again instead of resuming at byte {} (If-Range {})",
                        plan.received,
                        if resume.validator.starts_with('"') { "ETag" } else { "Last-Modified" },
                    )));
                }
                state.restarted = true;
                return start_body(plan, meta, sink, state, head);
            }
            status => {
                return Err(Error::Connection(format!("the server refused to resume the download at byte {} (HTTP {status})", plan.received)));
            }
        }
        // A resumed 206 continues the same decoder and stage.
        state.validator = Some(resume.validator.clone());
        return Ok(Verdict::Take);
    }
    start_body(plan, meta, sink, state, head)
}

fn start_body(plan: &Plan<'_>, meta: &Meta<'_>, sink: &mut Sink<'_>, state: &mut Hop, head: bool) -> Result<Verdict> {
    let has_body = !head && !matches!(meta.status, 204 | 205 | 304);
    if meta.status == 200 && has_body {
        // Strong validators only: a weak ETag cannot guard a byte range.
        state.validator = meta.field("ETag").filter(|tag| tag.starts_with('"')).or_else(|| meta.field("Last-Modified")).map(str::to_owned);
        if meta.field("Accept-Ranges").is_some_and(|v| v.eq_ignore_ascii_case("none")) {
            state.validator = None;
        }
        if state.validator.is_some() {
            state.fields = meta.fields.to_vec();
        }
    }
    if plan.decompress && has_body && matches!(meta.status, 200..=299) && meta.status != 206 {
        if let Some(coding) = meta.field("Content-Encoding").and_then(Coding::parse) {
            state.coding = Some(coding);
            sink.decode(coding, plan.limit, LIMIT_NAME);
        }
    }
    Ok(Verdict::Take)
}

/// `bytes first-last/total` with `total` possibly `*`.
fn content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let number = |s: &str| s.trim().parse::<u64>().ok().filter(|_| !s.trim().is_empty() && s.trim().bytes().all(|b| b.is_ascii_digit()));
    let (first, last) = (number(first)?, number(last)?);
    let total = if total.trim() == "*" { None } else { Some(number(total)?) };
    (first <= last).then_some((first, last, total))
}

fn exchange<'w>(
    link: Link<'_>,
    plan: &Plan<'_>,
    budget: &Budget<'_>,
    upload: &mut Upload<'_>,
    sink: &mut Sink<'w>,
    state: &mut Hop,
) -> Result<bool> {
    state.reused = link.reused;
    let reused = link.reused;
    let wire = link.wire;
    let wire_limit = |state: &Hop| {
        let decoding = state.coding.is_some() || plan.resume.is_some_and(|r| r.coding.is_some() && !state.restarted);
        if decoding {
            // The sink bounds decoded bytes; this only stops a stream that
            // never ends. Allow for deflate's stored-block overhead.
            plan.limit.saturating_add(plan.limit / 64).saturating_add(4096)
        } else if state.restarted {
            plan.limit
        } else {
            plan.limit.saturating_sub(plan.received)
        }
    };
    match link.session {
        Session::H1 => {
            wire.write(plan.h1.as_bytes())?;
            let chunked = upload.length().is_none();
            upload.send(budget, chunked, |bytes| wire.write(bytes))?;
            wire.flush()?;
            let mut response = Response::new(|buf: &mut [u8]| wire.read(buf), sink, u64::MAX, LIMIT_NAME, Framing::General);
            let (report, chunked) = response.headers(plan.url, budget.start)?;
            let fields = response.fields().to_vec();
            let meta = Meta { status: report.status, fields: &fields };
            let verdict = judge(plan, &meta, upload, response.sink(), state)?;
            if let Verdict::Redirect(next) = verdict {
                // The redirect's body is left unread, so the connection closes.
                state.redirect = Some(next);
                return Ok(false);
            }
            response.set_limit(wire_limit(state));
            let head = plan.method.eq_ignore_ascii_case("HEAD");
            let result = response.complete(&report, chunked, head);
            state.bytes = response.bytes;
            result?;
            let close = response.fields().iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("Connection") && value.split(',').any(|token| token.trim().eq_ignore_ascii_case("close"))
            });
            let framed = head || chunked || report.content_length.is_some() || matches!(report.status, 204 | 304);
            let keep = response.version == 11 && !close && framed;
            let version = if response.version == 11 { "HTTP/1.1" } else { "HTTP/1.0" };
            let (fields, trailers) = response.finish();
            state.done = Some(Done { fields, trailers, version, reused });
            Ok(keep)
        }
        Session::H2(conn) => {
            let result = (|| {
                let body = upload.length() != Some(0);
                let mut stream = conn.open(wire, plan.fields, body)?;
                if body {
                    conn.upload(wire, &mut stream, upload, budget)?;
                }
                let head = conn.head(wire, &mut stream)?;
                let fields: Vec<(String, String)> = head.fields.clone();
                let length = head.fields.iter().find(|(n, _)| n == "content-length").map(|(_, v)| {
                    v.parse::<u64>().ok().filter(|_| v.bytes().all(|b| b.is_ascii_digit())).ok_or(Error::InvalidResponse("invalid Content-Length"))
                }).transpose()?;
                let meta = Meta { status: head.status, fields: &fields };
                if let Verdict::Redirect(next) = judge(plan, &meta, upload, sink, state)? {
                    state.redirect = Some(next);
                    conn.cancel(wire, &stream)?;
                    return Ok(conn.usable());
                }
                let is_head = plan.method.eq_ignore_ascii_case("HEAD");
                if !is_head && matches!(head.status, 204 | 205) && length.is_some_and(|n| n != 0) {
                    return Err(Error::InvalidResponse("body declared for a no-content status"));
                }
                sink.prepare(head.status, is_head)?;
                let empty = is_head || matches!(head.status, 204 | 205 | 304);
                let limit = wire_limit(state);
                let mut count = 0u64;
                let trailers = conn.body(wire, &mut stream, &head, if empty { None } else { length }, &mut |bytes| {
                    if empty && !bytes.is_empty() {
                        return Err(Error::InvalidResponse("HTTP/2 body on a response without one"));
                    }
                    if bytes.len() as u64 > limit - count {
                        return Err(Error::Limit(LIMIT_NAME));
                    }
                    count += bytes.len() as u64;
                    state.bytes = count;
                    sink.put(bytes)
                });
                let trailers = trailers?;
                state.done = Some(Done { fields, trailers, version: "HTTP/2", reused });
                Ok(conn.usable())
            })();
            state.refused = conn.refused;
            result
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::h2::tests::{headers_block, server_frame};
    use super::super::{hpack, inflate::tests_support::GZIP_HELLO};
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicBool;

    /// A scripted server connection. HTTP/1.1 replies are released one per
    /// request (after the client flushes), as a real server would; HTTP/2
    /// frames are all readable from the start.
    pub(crate) struct Script {
        replies: VecDeque<Vec<u8>>,
        out: Vec<u8>,
        at: usize,
        pub(crate) inbound: Vec<u8>,
        gated: bool,
        /// After the replies: an error instead of EOF.
        reset: bool,
    }

    impl Wire for Script {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
            let n = buf.len().min(7).min(self.out.len() - self.at);
            if n == 0 && self.reset {
                return Err(Error::Connection("reset by peer".into()));
            }
            buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            self.inbound.extend_from_slice(bytes);
            Ok(())
        }
        fn flush(&mut self) -> Result<()> {
            if self.gated && self.at == self.out.len() {
                if let Some(next) = self.replies.pop_front() {
                    self.out = next;
                    self.at = 0;
                }
            }
            Ok(())
        }
    }

    /// One scripted connection: its origin, whether it speaks HTTP/2, and
    /// its replies.
    pub(crate) struct Conn {
        origin: Origin,
        h2: bool,
        replies: Vec<Vec<u8>>,
        reset: bool,
    }

    pub(crate) fn h1(host: &str, replies: &[&[u8]]) -> Conn {
        Conn { origin: origin(host), h2: false, replies: replies.iter().map(|r| r.to_vec()).collect(), reset: false }
    }

    /// Scripted connections, handed out in order as the engine opens them.
    pub(crate) struct Fake {
        script: VecDeque<Conn>,
        idle: Vec<(Origin, Session, Script)>,
        /// Every hop's client bytes, in order.
        pub(crate) sent: Vec<Vec<u8>>,
        pub(crate) opened: usize,
        pub(crate) h2_offered: Vec<bool>,
    }

    impl Fake {
        pub(crate) fn new(script: Vec<Conn>) -> Self {
            Self { script: script.into(), idle: Vec::new(), sent: Vec::new(), opened: 0, h2_offered: Vec::new() }
        }
    }

    impl Connector for Fake {
        fn hop(&mut self, origin: &Origin, want: &Want, _: &Budget<'_>, run: &mut dyn FnMut(Link<'_>) -> Result<bool>) -> Result<()> {
            let pooled = if want.fresh { None } else { self.idle.iter().position(|(o, ..)| o == origin) };
            let (reused, (_, mut session, mut wire)) = match pooled {
                Some(i) => (true, self.idle.remove(i)),
                None => {
                    let Some(conn) = self.script.pop_front() else {
                        return Err(Error::Connection("network unreachable".into()));
                    };
                    assert_eq!(&conn.origin, origin);
                    self.h2_offered.push(want.h2);
                    self.opened += 1;
                    let gated = !conn.h2;
                    let mut replies: VecDeque<Vec<u8>> = conn.replies.into();
                    let out = if gated { Vec::new() } else { replies.drain(..).flatten().collect() };
                    let mut wire = Script { replies, out, at: 0, inbound: Vec::new(), gated, reset: conn.reset };
                    let session = if conn.h2 && want.h2 { Session::H2(Box::new(h2::Connection::start(&mut wire)?)) } else { Session::H1 };
                    (false, (origin.clone(), session, wire))
                }
            };
            let result = run(Link { wire: &mut wire, session: &mut session, reused });
            self.sent.push(std::mem::take(&mut wire.inbound));
            if let Ok(true) = result {
                self.idle.push((origin.clone(), session, wire));
            }
            result.map(|_| ())
        }
    }

    pub(crate) fn origin(host: &str) -> Origin {
        Origin { secure: true, host: host.into(), port: 443 }
    }

    fn send(request: &HttpRequest, fake: &mut Fake) -> Result<HttpResponse> {
        let cancel = AtomicBool::new(false);
        let budget = Budget::with_idle(Duration::from_secs(30), Duration::from_secs(2), &cancel);
        let limit = request.max_response_bytes.unwrap_or(u64::MAX);
        run(request, fake, &budget, Upload::Bytes(&request.body), Sink::Collect(Vec::new()), limit).map(|(r, _)| r)
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// HTTP/2 frames the client sent, skipping the connection preface.
    fn frames(bytes: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
        let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
        let mut at = if bytes.starts_with(preface) { preface.len() } else { 0 };
        let mut out = Vec::new();
        while at < bytes.len() {
            let len = usize::from(bytes[at]) << 16 | usize::from(bytes[at + 1]) << 8 | usize::from(bytes[at + 2]);
            let id = u32::from_be_bytes(bytes[at + 5..at + 9].try_into().unwrap());
            out.push((bytes[at + 3], bytes[at + 4], id, bytes[at + 9..at + 9 + len].to_vec()));
            at += 9 + len;
        }
        out
    }

    #[test]
    fn keeps_http11_connections_alive_and_retries_a_stale_one_once() {
        let mut fake = Fake::new(vec![
            h1("a.example", &[b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n"]),
            // The third request finds the pooled connection closed (EOF)
            // and goes again on a fresh one.
            h1("a.example", &[b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n!"]),
        ]);
        let request = HttpRequest::get("https://a.example/x");
        let first = send(&request, &mut fake).unwrap();
        assert_eq!((first.body.as_slice(), first.connection_reused, first.http_version), (&b"ok"[..], false, "HTTP/1.1"));
        let second = send(&request, &mut fake).unwrap();
        assert_eq!((second.body.as_slice(), second.connection_reused), (&b"hi"[..], true));
        let third = send(&request, &mut fake).unwrap();
        assert_eq!((third.body.as_slice(), third.connection_reused), (&b"!"[..], false));
        assert_eq!(fake.opened, 2);
        assert!(fake.idle.is_empty(), "Connection: close is not pooled");
        let head = text(&fake.sent[0]);
        assert_eq!(head, "GET /x HTTP/1.1\r\nHost: a.example\r\nAccept-Encoding: gzip, deflate\r\n\r\n");
    }

    #[test]
    fn http10_and_unframed_bodies_close_the_connection() {
        let mut fake = Fake::new(vec![
            h1("a.example", &[b"HTTP/1.0 200 OK\r\nContent-Length: 1\r\n\r\na"]),
            h1("a.example", &[b"HTTP/1.1 200 OK\r\n\r\nuntil-eof"]),
            h1("a.example", &[b"HTTP/1.1 204 No Content\r\n\r\n"]),
        ]);
        let request = HttpRequest::get("https://a.example/");
        assert_eq!(send(&request, &mut fake).unwrap().http_version, "HTTP/1.0");
        assert_eq!(send(&request, &mut fake).unwrap().body, b"until-eof");
        assert_eq!(send(&request, &mut fake).unwrap().status, 204);
        assert_eq!((fake.opened, fake.idle.len()), (3, 1), "only the 204 keeps its connection");
    }

    #[test]
    fn does_not_replay_a_post_on_a_stale_connection() {
        let mut fake = Fake::new(vec![h1("a.example", &[b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"])]);
        send(&HttpRequest::get("https://a.example/"), &mut fake).unwrap();
        let error = send(&HttpRequest::post("https://a.example/").json(b"{}".to_vec()), &mut fake).unwrap_err();
        assert!(matches!(error, Error::InvalidResponse("EOF in HTTP framing")), "{error:?}");
        assert_eq!(fake.opened, 1);
    }

    #[test]
    fn speaks_http2_when_negotiated_and_reuses_it_for_the_next_request() {
        let mut out = vec![server_frame(4, 0, 0, &[])];
        for id in [1u32, 3] {
            let cookie = if id == 1 { "s=1; Path=/" } else { "t=2" };
            out.push(server_frame(1, 4, id, &headers_block(&[(":status", "200"), ("content-length", "2"), ("set-cookie", cookie)])));
            out.push(server_frame(0, 1, id, b"h2"));
        }
        let replies: Vec<&[u8]> = out.iter().map(Vec::as_slice).collect();
        let mut fake = Fake::new(vec![Conn { origin: origin("a.example"), h2: true, replies: replies.iter().map(|r| r.to_vec()).collect(), reset: false }]);
        let jar = CookieJar::new();
        let request = HttpRequest::get("https://a.example/p").header("Accept", "*/*").cookie_jar(&jar);
        let first = send(&request, &mut fake).unwrap();
        assert_eq!((first.http_version, first.body.as_slice(), first.connection_reused), ("HTTP/2", &b"h2"[..], false));
        let second = send(&request, &mut fake).unwrap();
        assert!(second.connection_reused);
        let block = |bytes: &[u8]| {
            let headers = frames(bytes).into_iter().find(|f| f.0 == 1).unwrap();
            hpack::Decoder::new().decode(&headers.3, 1 << 16).unwrap()
        };
        let one = block(&fake.sent[0]);
        assert!(one.contains(&(":authority".into(), "a.example".into())) && one.contains(&("accept-encoding".into(), "gzip, deflate".into())), "{one:?}");
        assert!(!one.iter().any(|(n, _)| n == "cookie"));
        let two = block(&fake.sent[1]);
        assert!(two.contains(&("cookie".into(), "s=1".into())), "{two:?}");
        assert_eq!(jar.header("https://a.example/").as_deref(), Some("s=1; t=2"));
        assert_eq!(fake.h2_offered, [true]);
        assert_eq!(fake.opened, 1);
    }

    #[test]
    fn follows_redirects_across_origins_and_drops_credentials() {
        let mut fake = Fake::new(vec![
            h1("a.example", &[b"HTTP/1.1 302 Found\r\nLocation: https://b.example/final\r\nContent-Length: 4\r\nSet-Cookie: r=1\r\n\r\nskip"]),
            h1("b.example", &[b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nz"]),
        ]);
        let jar = CookieJar::new();
        let request = HttpRequest::post("https://a.example/start").bearer("t").json(b"{}".to_vec()).cookie_jar(&jar);
        let response = send(&request, &mut fake).unwrap();
        assert_eq!((response.status, response.url.as_str(), response.body.as_slice()), (200, "https://b.example/final", &b"z"[..]));
        let second = text(&fake.sent[1]);
        assert!(second.starts_with("GET /final HTTP/1.1\r\n") && !second.contains("Authorization") && !second.contains("Content-Type"), "{second}");
        assert!(fake.idle.iter().all(|(o, ..)| o.host == "b.example"), "an unread redirect body closes its connection");
        assert_eq!(jar.header("https://a.example/").as_deref(), Some("r=1"), "cookies from a redirect are kept");
    }

    #[test]
    fn decodes_gzip_and_reports_the_decoded_size() {
        let gz = GZIP_HELLO;
        let wire = [format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n", gz.len()).into_bytes(), gz.to_vec()].concat();
        let mut fake = Fake::new(vec![h1("a.example", &[&wire, &wire, &wire, &wire])]);
        let response = send(&HttpRequest::get("https://a.example/"), &mut fake).unwrap();
        assert_eq!((response.body.as_slice(), response.body_bytes, response.decoded), (&b"hello hello hello hello"[..], 23, Some("gzip")));
        assert!(response.header("Content-Encoding").is_none() && response.header("Content-Length").is_none());
        // Off, or the caller's own Accept-Encoding: the body passes through.
        let response = send(&HttpRequest::get("https://a.example/").decompress(false), &mut fake).unwrap();
        assert_eq!((response.body.as_slice(), response.decoded), (gz, None));
        assert!(text(&fake.sent[1]).contains("Accept-Encoding: identity\r\n"));
        let response = send(&HttpRequest::get("https://a.example/").header("Accept-Encoding", "gzip"), &mut fake).unwrap();
        assert_eq!((response.body.as_slice(), response.header("Content-Encoding")), (gz, Some("gzip")));
        let limited = send(&HttpRequest::get("https://a.example/").max_response_bytes(22), &mut fake);
        assert!(matches!(limited, Err(Error::Limit(_))), "the limit bounds decoded bytes");
    }

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    /// A connection that sends `head` and `body` and then breaks.
    fn broken(head: &str, body: &[u8]) -> Conn {
        Conn { origin: origin("a.example"), h2: false, replies: vec![[head.as_bytes(), body].concat()], reset: true }
    }

    #[test]
    fn resumes_a_broken_download_with_if_range() {
        let data = data(100_000);
        let mut fake = Fake::new(vec![
            broken("HTTP/1.1 200 OK\r\nContent-Length: 100000\r\nETag: \"e1\"\r\nX-First: 1\r\n\r\n", &data[..30_000]),
            broken("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 30000-99999/100000\r\nContent-Length: 70000\r\n\r\n", &data[30_000..60_000]),
            h1("a.example", &[&[b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 60000-99999/100000\r\nContent-Length: 40000\r\n\r\n".as_slice(), &data[60_000..]].concat()]),
        ]);
        let response = send(&HttpRequest::get("https://a.example/f"), &mut fake).unwrap();
        assert!(response.body == data);
        assert_eq!((response.status, response.body_bytes, response.resumed, response.header("X-First")), (200, 100_000, 2, Some("1")));
        let second = text(&fake.sent[1]);
        assert!(second.contains("Range: bytes=30000-\r\nIf-Range: \"e1\"\r\nAccept-Encoding: gzip, deflate\r\n"), "{second}");
        assert!(text(&fake.sent[2]).contains("Range: bytes=60000-\r\n"));
    }

    #[test]
    fn resumes_inside_a_gzip_stream() {
        let gz = GZIP_HELLO;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nLast-Modified: Fri, 01 Jan 2027 00:00:00 GMT\r\n\r\n", gz.len());
        let rest = format!("HTTP/1.1 206 Partial Content\r\nContent-Encoding: gzip\r\nContent-Range: bytes 10-{}/{}\r\nContent-Length: {}\r\n\r\n", gz.len() - 1, gz.len(), gz.len() - 10);
        let mut fake = Fake::new(vec![broken(&head, &gz[..10]), h1("a.example", &[&[rest.as_bytes(), &gz[10..]].concat()])]);
        let response = send(&HttpRequest::get("https://a.example/f"), &mut fake).unwrap();
        assert_eq!((response.body.as_slice(), response.decoded, response.resumed), (&b"hello hello hello hello"[..], Some("gzip"), 1));
        assert!(text(&fake.sent[1]).contains("If-Range: Fri, 01 Jan 2027 00:00:00 GMT\r\n"));
    }

    #[test]
    fn a_changed_file_restarts_a_memory_download_but_not_a_stream() {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\nLast-Modified: Fri, 01 Jan 2027 00:00:00 GMT\r\n\r\n";
        let again: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nnew!";
        let mut fake = Fake::new(vec![broken(head, b"abc"), h1("a.example", &[again])]);
        let response = send(&HttpRequest::get("https://a.example/f"), &mut fake).unwrap();
        assert_eq!((response.body.as_slice(), response.body_bytes, response.resumed), (&b"new!"[..], 4, 1));
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(9), &cancel);
        let mut out = Vec::new();
        let mut fake = Fake::new(vec![broken(head, b"abc"), h1("a.example", &[again])]);
        let request = HttpRequest::get("https://a.example/f");
        let error = run(&request, &mut fake, &budget, Upload::Bytes(&[]), Sink::Write(&mut out, &budget), u64::MAX).map(|_| ()).unwrap_err();
        assert!(matches!(&error, Error::Connection(text) if text.contains("instead of resuming at byte 3") && text.contains("3 body bytes")), "{error}");
    }

    #[test]
    fn no_resume_without_a_strong_validator_progress_or_for_a_post() {
        for head in ["HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: W/\"weak\"\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: \"e\"\r\nAccept-Ranges: none\r\n\r\n"] {
            let mut fake = Fake::new(vec![broken(head, b"abc")]);
            let error = send(&HttpRequest::get("https://a.example/"), &mut fake).unwrap_err();
            assert!(matches!(&error, Error::Connection(text) if text.contains("3 body bytes")), "{head}: {error:?}");
            assert_eq!(fake.opened, 1);
        }
        let mut fake = Fake::new(vec![broken("HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: \"e\"\r\n\r\n", b"")]);
        assert!(send(&HttpRequest::get("https://a.example/"), &mut fake).is_err(), "no progress, no resume");
        let mut fake = Fake::new(vec![broken("HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: \"e\"\r\n\r\n", b"abc")]);
        assert!(send(&HttpRequest::post("https://a.example/"), &mut fake).is_err());
        let mut fake = Fake::new(vec![broken("HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: \"e\"\r\n\r\n", b"abc")]);
        assert!(send(&HttpRequest::get("https://a.example/").resume(false), &mut fake).is_err());
        assert_eq!(fake.opened, 1);
    }

    #[test]
    fn waits_for_the_network_within_the_idle_limit_then_reports_what_arrived() {
        let mut fake = Fake::new(vec![broken("HTTP/1.1 200 OK\r\nContent-Length: 9\r\nETag: \"e\"\r\n\r\n", b"abcd")]);
        let started = std::time::Instant::now();
        let error = send(&HttpRequest::get("https://a.example/"), &mut fake).unwrap_err();
        assert!(matches!(&error, Error::Connection(text) if text.contains("did not come back") && text.contains("4 body bytes")), "{error}");
        assert!(started.elapsed() >= Duration::from_millis(1900), "waited for the 2 s idle limit");
    }

    #[test]
    fn parses_content_range() {
        assert_eq!(content_range("bytes 5-9/10"), Some((5, 9, Some(10))));
        assert_eq!(content_range("bytes 5-9/*"), Some((5, 9, None)));
        for bad in ["bytes 9-5/10", "bytes -9/10", "items 1-2/3", "bytes 1-2", "bytes 1-2/x", "bytes +1-2/3"] {
            assert_eq!(content_range(bad), None, "{bad}");
        }
    }
}
