//! One HTTP/1.x response read over a read callback. Pure parsing, so it is
//! tested on the host. Never allocate from Content-Length or a chunk size.
//! Payload and non-payload work are bounded independently. Also the shared
//! time budget and the payload sinks used by the HTTP/2 client.
use super::{DownloadStop, Error as WebError, Result as WebResult, WebReport};
use std::{
    sync::{atomic::{AtomicBool, Ordering}, Mutex},
    time::{Duration, Instant},
};

/// One clock across all hops, plus an optional idle limit that progress
/// resets. The socket watcher sees the same paused clock as the worker, but
/// can still close the socket on cancellation during I/O.
pub(crate) struct Budget<'a> {
    pub(crate) cancel: &'a AtomicBool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) start: Instant,
    clock: Mutex<Clock>,
    idle: Duration,
}

struct Clock {
    left: Duration,
    /// When the clock last started, or `None` while local work pauses it.
    since: Option<Instant>,
    /// When network data last moved (the idle clock), paused with the other.
    progress: Instant,
}

impl<'a> Budget<'a> {
    /// A total limit only: `Duration::MAX` means none.
    pub(crate) fn new(limit: Duration, cancel: &'a AtomicBool) -> Self {
        Self::with_idle(limit, Duration::MAX, cancel)
    }

    pub(crate) fn with_idle(limit: Duration, idle: Duration, cancel: &'a AtomicBool) -> Self {
        let start = Instant::now();
        Self { cancel, start, clock: Mutex::new(Clock { left: limit, since: Some(start), progress: start }), idle }
    }

    /// Time until either the total or the idle limit runs out.
    pub(crate) fn remaining(&self) -> Duration {
        let clock = self.clock.lock().unwrap();
        // While local work pauses the clocks, the idle limit is untouched.
        let Some(since) = clock.since else {
            return clock.left.min(self.idle);
        };
        let total = clock.left.saturating_sub(since.elapsed());
        total.min(self.idle.saturating_sub(clock.progress.elapsed()))
    }

    /// Only the total part, to tell an idle stall (resumable) from the end of
    /// the caller's whole budget.
    pub(crate) fn total_left(&self) -> Duration {
        let clock = self.clock.lock().unwrap();
        clock.left.saturating_sub(clock.since.map_or(Duration::ZERO, |t| t.elapsed()))
    }

    /// The idle limit alone, for a socket read timeout.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn idle(&self) -> Duration {
        self.idle
    }

    /// Data moved: restart the idle clock.
    pub(crate) fn progress(&self) {
        self.clock.lock().unwrap().progress = Instant::now();
    }

    pub(crate) fn check(&self) -> WebResult<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(WebError::Canceled)
        } else if self.remaining().is_zero() {
            Err(WebError::Timeout)
        } else {
            Ok(())
        }
    }

    // Only the worker pauses the clock. Never hold the lock over user code.
    pub(crate) fn local_io<T>(&self, run: impl FnOnce() -> WebResult<T>) -> WebResult<T> {
        {
            let mut clock = self.clock.lock().unwrap();
            let since = clock.since.take().unwrap();
            clock.left = clock.left.saturating_sub(since.elapsed());
        }
        let result = self.check().and_then(|()| run());
        {
            // Local work is not network silence: resume both clocks fresh.
            let mut clock = self.clock.lock().unwrap();
            let now = Instant::now();
            clock.since = Some(now);
            clock.progress = now;
        }
        self.check()?;
        result
    }
}


/// Read block and the longest request or response line piece handled at once.
pub(crate) const BLOCK: usize = 16 << 10;
/// One chunk-size line with its extensions, or the CRLF after a chunk.
const CHUNK_LINE: usize = 4 << 10;

/// Where payload bytes go.
pub(crate) enum Sink<'w> {
    /// Count and drop them (the `check_https` download sample).
    Discard,
    /// Keep them in memory.
    Collect(Vec<u8>),
    /// Stream them to the caller, block by block.
    Write(&'w mut dyn std::io::Write, &'w Budget<'w>),
    /// Wait for a final 200 before creating a stage, even for empty files.
    #[cfg(target_os = "android")]
    File(&'w std::fs::File, &'w str, &'w Budget<'w>),
    /// The stage, with the directory and name to start it again.
    #[cfg(target_os = "android")]
    Staged(crate::native::AtomicFile<'w>, &'w std::fs::File, &'w str, &'w Budget<'w>),
    /// Inflate a gzip or deflate body into the inner sink. `bytes` counts
    /// decoded output, which `limit` bounds, so a small compressed body
    /// cannot expand past the caller's limit.
    Decode(Box<Decode<'w>>),
}

pub(crate) struct Decode<'w> {
    pub(crate) decoder: super::inflate::Decoder,
    pub(crate) inner: Sink<'w>,
    pub(crate) bytes: u64,
    pub(crate) limit: u64,
    pub(crate) limit_name: &'static str,
}

impl<'w> Sink<'w> {
    /// Deliver payload bytes (after transfer framing) to their destination.
    pub(crate) fn put(&mut self, bytes: &[u8]) -> WebResult<()> {
        match self {
            Self::Discard => {}
            Self::Collect(body) => body.extend_from_slice(bytes),
            Self::Write(out, budget) => budget.local_io(|| out.write_all(bytes).map_err(WebError::Output))?,
            #[cfg(target_os = "android")]
            Self::Staged(file, _, _, budget) => {
                use std::io::Write;
                budget.local_io(|| file.write_all(bytes).map_err(WebError::Output))?;
            }
            #[cfg(target_os = "android")]
            Self::File(..) => unreachable!("file destination prepared before payload"),
            Self::Decode(decode) => {
                let Decode { decoder, inner, bytes: count, limit, limit_name } = &mut **decode;
                decoder.push(bytes, &mut |out| {
                    if out.len() as u64 > *limit - *count {
                        return Err(WebError::Limit(limit_name));
                    }
                    *count += out.len() as u64;
                    inner.put(out)
                })?;
            }
        }
        Ok(())
    }

    /// Start decoding into the current sink.
    pub(crate) fn decode(&mut self, coding: super::inflate::Coding, limit: u64, limit_name: &'static str) {
        let inner = std::mem::replace(self, Self::Discard);
        *self = Self::Decode(Box::new(Decode { decoder: super::inflate::Decoder::new(coding), inner, bytes: 0, limit, limit_name }));
    }

    /// End of the body: the compressed stream must be complete. Returns the
    /// plain sink and the decoded byte count, if it was decoding.
    pub(crate) fn finish_decode(self) -> WebResult<(Self, Option<u64>)> {
        match self {
            Self::Decode(decode) => {
                let mut decode = *decode;
                decode.decoder.finish()?;
                Ok((decode.inner, Some(decode.bytes)))
            }
            other => Ok((other, None)),
        }
    }

    /// Forget what was delivered so a full body can be received again.
    /// False when it cannot be taken back (bytes already given to a writer).
    pub(crate) fn restart(&mut self) -> bool {
        match self {
            Self::Discard => true,
            Self::Collect(body) => {
                body.clear();
                true
            }
            Self::Write(..) => false,
            // Dropping the stage removes it; `prepare` starts a new one.
            #[cfg(target_os = "android")]
            Self::Staged(_, directory, name, budget) => {
                let (directory, name, budget) = (*directory, *name, *budget);
                *self = Self::File(directory, name, budget);
                true
            }
            #[cfg(target_os = "android")]
            Self::File(..) => true,
            Self::Decode(decode) => {
                let mut inner = std::mem::replace(&mut decode.inner, Self::Discard);
                let ok = inner.restart();
                *self = inner;
                ok
            }
        }
    }

    /// Stage a file only for a final 200 that carries a body; discard others.
    pub(crate) fn prepare(&mut self, status: u16, head: bool) -> WebResult<()> {
        match self {
            #[cfg(target_os = "android")]
            Self::File(directory, name, budget) => {
                let (directory, name, budget) = (*directory, *name, *budget);
                *self = if status == 200 && !head {
                    let file = budget.local_io(|| {
                        crate::native::AtomicFile::begin(directory, name.as_ref()).map_err(WebError::Output)
                    })?;
                    Self::Staged(file, directory, name, budget)
                } else {
                    Self::Discard
                };
            }
            Self::Decode(decode) => decode.inner.prepare(status, head)?,
            _ => {}
        }
        let _ = (status, head);
        Ok(())
    }
}

type Fields = Vec<(String, String)>;

/// How strictly to read the message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    /// A lenient GET sample: stop at the byte limit, no trailer checks.
    Sample,
    /// `post_https`: the whole body or an error, identity encoding only.
    Post,
    /// `HttpRequest`: the whole body or an error, any content coding passed
    /// through untouched, and every header field kept.
    General,
}

pub(crate) struct Response<'s, 'w, F> {
    read: F,
    buf: [u8; BLOCK],
    pos: usize,
    end: usize,
    metadata: usize,
    pub(crate) bytes: u64,
    limit: u64,
    limit_name: &'static str,
    framing: Framing,
    sink: &'s mut Sink<'w>,
    fields: Fields,
    trailers: Fields,
    /// 10 or 11, from the final status line.
    pub(crate) version: u8,
}

impl<'s, 'w, F: FnMut(&mut [u8]) -> WebResult<usize>> Response<'s, 'w, F> {
    pub(crate) fn new(read: F, sink: &'s mut Sink<'w>, limit: u64, limit_name: &'static str, framing: Framing) -> Self {
        Self {
            read,
            buf: [0; BLOCK],
            pos: 0,
            end: 0,
            metadata: 64 << 10,
            bytes: 0,
            limit,
            limit_name,
            framing,
            sink,
            fields: Vec::new(),
            trailers: Vec::new(),
            version: 11,
        }
    }

    /// Keep trailer fields separate: they cannot redefine the response head.
    pub(crate) fn finish(self) -> (Fields, Fields) {
        (self.fields, self.trailers)
    }

    /// Decode the rest of the body into the sink.
    #[cfg(test)]
    pub(crate) fn decode(&mut self, coding: super::inflate::Coding, limit: u64, limit_name: &'static str) {
        self.sink.decode(coding, limit, limit_name);
    }

    /// The final response's header fields (general framing), in order.
    pub(crate) fn fields(&self) -> &[(String, String)] {
        &self.fields
    }

    /// Where the body goes, to decide on it after the head arrived.
    pub(crate) fn sink(&mut self) -> &mut Sink<'w> {
        self.sink
    }

    /// Change the body limit after the head arrived.
    pub(crate) fn set_limit(&mut self, limit: u64) {
        self.limit = limit;
    }

    fn strict(&self) -> bool {
        self.framing != Framing::Sample
    }

    fn room(&self) -> u64 {
        self.limit.saturating_sub(self.bytes)
    }

    fn fill(&mut self, max: usize) -> WebResult<bool> {
        if self.pos == self.end {
            // A sample or POST never reads past its ceiling, except for
            // framing or a one-byte EOF probe. A general request may set a
            // tiny limit, so it reads whole blocks; `payload` still stops at
            // the limit and surplus bytes are an error, never body data.
            let room = if self.framing == Framing::General {
                BLOCK
            } else {
                self.room().clamp(1, BLOCK as u64) as usize
            };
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

    /// Read the status line and fields of the final (non-1xx) response.
    pub(crate) fn headers(&mut self, url: &str, start: Instant) -> WebResult<(WebReport, bool)> {
        loop {
            let line = self.line()?;
            let mut words = line.split_ascii_whitespace();
            self.version = match words.next() {
                Some("HTTP/1.1") => 11,
                Some("HTTP/1.0") => 10,
                _ => return Err(WebError::InvalidResponse("expected HTTP/1.0 or HTTP/1.1")),
            };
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
            self.fields.clear();
            loop {
                let line = self.line()?;
                if line.is_empty() {
                    break;
                }
                let (name, value) = Self::field(&line)?;
                if self.framing == Framing::General {
                    self.fields.push((name.to_owned(), value.to_owned()));
                }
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
            if self.framing == Framing::Post && encoded && !matches!(status, 204 | 205 | 304) {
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

    /// Read the whole body of a strict response, or fail. `head` means the
    /// request was HEAD, so no body follows whatever the fields say.
    pub(crate) fn complete(&mut self, report: &WebReport, chunked: bool, head: bool) -> WebResult<()> {
        let status = report.status;
        if status == 101 {
            return Err(WebError::InvalidResponse("unsolicited protocol upgrade"));
        }
        // A 304 length describes a selected representation, not a body here.
        // A 205 may explicitly frame zero bytes with a terminating chunk.
        if !head
            && ((matches!(status, 204 | 205) && report.content_length.is_some_and(|n| n != 0))
                || (status == 204 && chunked))
        {
            return Err(WebError::InvalidResponse("body declared for a no-content status"));
        }
        self.sink.prepare(status, head)?;
        let framed = !head && (!matches!(status, 204 | 205 | 304) || (status == 205 && chunked));
        if framed && self.body(report.content_length, chunked)? != DownloadStop::Complete {
            return Err(WebError::Limit(self.limit_name));
        }
        // This connection has only one request. Surplus buffered data cannot
        // belong to a second response or to an upgraded protocol.
        if self.pos != self.end || (status == 205 && self.bytes != 0) {
            return Err(WebError::InvalidResponse("unexpected data after HTTP response"));
        }
        Ok(())
    }

    pub(crate) fn body(&mut self, length: Option<u64>, chunked: bool) -> WebResult<DownloadStop> {
        if !chunked {
            return self.payload(length);
        }
        loop {
            // Framing is charged per chunk, so a long body of small chunks
            // is not cut short; the payload limit bounds the chunk count.
            self.metadata = CHUNK_LINE;
            let line = self.line()?;
            let size = line.split_once(';').map_or(line.as_str(), |(s, _)| s).trim_end_matches([' ', '\t']);
            let count = u64::from_str_radix(size, 16).ok()
                .filter(|_| size.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(WebError::InvalidResponse("invalid chunk size"))?;
            if count == 0 {
                self.metadata = 256 << 10;
                loop {
                    let trailer = self.line()?;
                    if trailer.is_empty() {
                        return Ok(DownloadStop::Complete);
                    }
                    if self.strict() {
                        let (name, value) = Self::field(&trailer)?;
                        if ["Content-Length", "Transfer-Encoding", "Content-Encoding", "Content-Type"]
                            .iter().any(|field| name.eq_ignore_ascii_case(field))
                        {
                            return Err(WebError::InvalidResponse("framing or content metadata in trailer"));
                        }
                        if self.framing == Framing::General {
                            self.trailers.push((name.to_owned(), value.to_owned()));
                        }
                    }
                }
            }
            self.payload(Some(count))?;
            if !self.strict() && self.bytes == self.limit {
                return Ok(DownloadStop::ByteLimit);
            }
            self.metadata = CHUNK_LINE;
            if !self.line()?.is_empty() {
                return Err(WebError::InvalidResponse("missing CRLF after chunk"));
            }
        }
    }

    fn payload(&mut self, mut left: Option<u64>) -> WebResult<DownloadStop> {
        if self.strict() && left.is_some_and(|n| n > self.room()) {
            return Err(WebError::Limit(self.limit_name));
        }
        while left != Some(0) {
            let room = self.room();
            if room == 0 {
                if !self.strict() {
                    return Ok(DownloadStop::ByteLimit);
                }
                // Only an EOF-delimited body can reach this point. A payload
                // exactly at the limit is complete only if EOF actually follows.
                return if self.fill(1)? {
                    Err(WebError::Limit(self.limit_name))
                } else {
                    Ok(DownloadStop::Complete)
                };
            }
            let want = room.min(left.unwrap_or(room)).min(BLOCK as u64) as usize;
            if !self.fill(want)? {
                return if left.is_none() {
                    Ok(DownloadStop::Complete)
                } else {
                    Err(WebError::InvalidResponse("body ended before its declared length"))
                };
            }
            let n = want.min(self.end - self.pos);
            self.sink.put(&self.buf[self.pos..self.pos + n])?;
            self.pos += n;
            self.bytes += n as u64;
            if let Some(remaining) = &mut left {
                *remaining -= n as u64;
            }
        }
        Ok(DownloadStop::Complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(wire: &[u8], piece: usize) -> impl FnMut(&mut [u8]) -> WebResult<usize> + '_ {
        let mut at = 0;
        move |out: &mut [u8]| {
            let n = out.len().min(piece).min(wire.len() - at);
            out[..n].copy_from_slice(&wire[at..at + n]);
            at += n;
            Ok(n)
        }
    }

    type Parsed = (u16, Vec<u8>, Vec<(String, String)>);

    fn general(wire: &[u8], limit: u64, head: bool) -> WebResult<Parsed> {
        for piece in [1, 7, BLOCK] {
            let mut sink = Sink::Collect(Vec::new());
            let mut response = Response::new(reader(wire, piece), &mut sink, limit, "test body", Framing::General);
            let (report, chunked) = response.headers("https://example.com/", Instant::now())?;
            response.complete(&report, chunked, head)?;
            let (fields, _) = response.finish();
            let Sink::Collect(body) = sink else { unreachable!() };
            if piece == BLOCK {
                return Ok((report.status, body, fields));
            }
        }
        unreachable!()
    }

    #[test]
    fn reads_fixed_chunked_and_eof_bodies_and_keeps_every_field() {
        let (status, body, fields) = general(
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 5\r\nSet-Cookie: a=1\r\nset-cookie: b=2\r\n\r\nhello",
            5, false,
        ).unwrap();
        assert_eq!((status, body.as_slice()), (201, &b"hello"[..]));
        assert_eq!(fields.iter().filter(|(n, _)| n.eq_ignore_ascii_case("set-cookie")).count(), 2);
        let (_, body, _) = general(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nabc\r\n2\r\nde\r\n0\r\nX-Sum: 1\r\n\r\n", 5, false).unwrap();
        assert_eq!(body, b"abcde");
        let (_, body, _) = general(b"HTTP/1.0 200 OK\r\n\r\nuntil eof", 9, false).unwrap();
        assert_eq!(body, b"until eof");
        // A compressed body is passed through untouched for the caller.
        let (_, body, fields) = general(b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 2\r\n\r\n\x1f\x8b", 2, false).unwrap();
        assert_eq!((body.as_slice(), fields[0].1.as_str()), (&b"\x1f\x8b"[..], "gzip"));
    }

    #[test]
    fn a_long_body_of_tiny_chunks_is_not_cut_short() {
        // 100k one-byte chunks carry 600 KB of framing, more than any single
        // allowance; only the payload limit counts.
        let mut wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for _ in 0..100_000 {
            wire.extend_from_slice(b"1\r\nx\r\n");
        }
        wire.extend_from_slice(b"0\r\n\r\n");
        let (_, body, _) = general(&wire, 100_000, false).unwrap();
        assert_eq!(body.len(), 100_000);
        let mut long = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;".to_vec();
        long.extend(std::iter::repeat_n(b'x', 5000));
        long.extend_from_slice(b"\r\nx\r\n0\r\n\r\n");
        assert!(matches!(general(&long, 9, false), Err(WebError::Limit(_))));
    }

    #[test]
    fn head_and_no_content_statuses_have_no_body() {
        let (status, body, _) = general(b"HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n", 1, true).unwrap();
        assert_eq!((status, body.len()), (200, 0));
        assert_eq!(general(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n", 0, false).unwrap().1, b"");
        assert!(matches!(general(b"HTTP/1.1 204 No Content\r\nContent-Length: 3\r\n\r\nabc", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/1.1 101 Switching\r\n\r\n", 9, false), Err(WebError::InvalidResponse(_))));
    }

    #[test]
    fn strict_limits_short_bodies_and_surplus_are_errors_not_partial_data() {
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nhello!", 5, false), Err(WebError::Limit("test body"))));
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\n\r\nhello!", 5, false), Err(WebError::Limit("test body"))));
        assert_eq!(general(b"HTTP/1.1 200 OK\r\n\r\nhello", 5, false).unwrap().1, b"hello");
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nhello", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhello", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n0\r\nContent-Length: 1\r\n\r\n", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/1.1 200 OK\r\nBad\nField: x\r\n\r\n", 9, false), Err(WebError::InvalidResponse(_))));
        assert!(matches!(general(b"HTTP/2 200\r\n\r\n", 9, false), Err(WebError::InvalidResponse(_))));
    }

    #[test]
    fn post_framing_still_refuses_encoded_bodies_and_sample_stops_at_the_limit() {
        let wire = b"HTTP/1.1 200 OK\r\nContent-Encoding: br\r\nContent-Length: 1\r\n\r\nx";
        let mut sink = Sink::Collect(Vec::new());
        let mut post = Response::new(reader(wire, 3), &mut sink, 9, "POST", Framing::Post);
        assert!(matches!(post.headers("u", Instant::now()), Err(WebError::InvalidResponse(_))));
        let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
        let mut discard = Sink::Discard;
        let mut sample = Response::new(reader(wire, 4), &mut discard, 4, "GET", Framing::Sample);
        let (report, chunked) = sample.headers("u", Instant::now()).unwrap();
        assert_eq!(sample.body(report.content_length, chunked).unwrap(), DownloadStop::ByteLimit);
        assert_eq!(sample.bytes, 4);
    }

    #[test]
    fn local_io_pauses_the_shared_clock_but_not_cancellation() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(10), &cancel);
        let result = budget.local_io(|| {
            let paused = budget.remaining();
            std::thread::scope(|scope| {
                scope.spawn(|| assert_eq!(budget.remaining(), paused));
            });
            cancel.store(true, Ordering::Release);
            Ok(())
        });
        assert!(matches!(result, Err(WebError::Canceled)));
        cancel.store(false, Ordering::Release);
        let expired = Budget::new(Duration::ZERO, &cancel);
        assert!(matches!(expired.local_io::<()>(|| panic!()), Err(WebError::Timeout)));
    }

    #[test]
    fn streams_past_eight_mib_and_requires_the_final_short_read() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(15), &cancel);
        let mut wire = b"HTTP/1.1 200 OK\r\nContent-Length: 8500000\r\n\r\n".to_vec();
        let start = wire.len();
        wire.extend((0..8_500_000).map(|i| (i % 251) as u8));
        for end in [8_404_992, 8_500_000] {
            let mut out = Vec::new();
            let mut sink = Sink::Write(&mut out, &budget);
            let mut response = Response::new(
                reader(&wire[..start + end], BLOCK - 3), &mut sink,
                u64::MAX, "download", Framing::General,
            );
            let (report, chunked) = response.headers("u", Instant::now()).unwrap();
            let result = response.complete(&report, chunked, false);
            if end == 8_500_000 {
                result.unwrap();
            } else {
                assert!(matches!(result, Err(WebError::InvalidResponse(_))));
            }
            assert_eq!(response.bytes, end as u64);
            drop(sink);
            assert!(out == wire[start..start + end]);
        }
    }

    #[test]
    fn streams_the_body_to_a_writer_and_reports_its_failure() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(10), &cancel);
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwxyz\r\n0\r\nX-End: a\r\nx-end: b\r\n\r\n";
        let mut out = Vec::new();
        let mut sink = Sink::Write(&mut out, &budget);
        let mut response = Response::new(reader(wire, 5), &mut sink, u64::MAX, "download", Framing::General);
        let (report, chunked) = response.headers("u", Instant::now()).unwrap();
        response.complete(&report, chunked, false).unwrap();
        let (headers, trailers) = response.finish();
        drop(sink);
        assert_eq!(headers.len(), 1);
        assert_eq!(trailers, [("X-End".into(), "a".into()), ("x-end".into(), "b".into())]);
        assert_eq!(out, b"wxyz");
        struct Full;
        impl std::io::Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { Err(std::io::ErrorKind::StorageFull.into()) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let mut full = Full;
        let mut sink = Sink::Write(&mut full, &budget);
        let mut response = Response::new(reader(wire, 5), &mut sink, u64::MAX, "download", Framing::General);
        let (report, chunked) = response.headers("u", Instant::now()).unwrap();
        assert!(matches!(response.complete(&report, chunked, false), Err(WebError::Output(_))));
    }

    #[test]
    fn progress_restarts_only_the_idle_clock() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::with_idle(Duration::from_secs(60), Duration::from_millis(40), &cancel);
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(15));
            budget.progress();
            assert!(budget.check().is_ok());
        }
        // A long local write is not network silence.
        budget.local_io(|| { std::thread::sleep(Duration::from_millis(60)); Ok(()) }).unwrap();
        assert!(budget.check().is_ok());
        std::thread::sleep(Duration::from_millis(60));
        assert!(matches!(budget.check(), Err(WebError::Timeout)));
        assert!(budget.total_left() > Duration::from_secs(50), "the total clock still has time, so this stall can resume");
        assert!(Budget::new(Duration::MAX, &cancel).remaining() > Duration::from_secs(1 << 40));
    }

    #[test]
    fn decodes_a_gzip_body_and_bounds_the_decoded_size() {
        // gzip of b"hello hello hello hello" (python zlib, wbits 31).
        let gz = super::super::inflate::tests_support::GZIP_HELLO;
        let mut wire = format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n", gz.len()).into_bytes();
        wire.extend_from_slice(gz);
        for (limit, ok) in [(23, true), (22, false)] {
            let mut sink = Sink::Collect(Vec::new());
            let mut response = Response::new(reader(&wire, 3), &mut sink, u64::MAX, "test body", Framing::General);
            let (report, chunked) = response.headers("u", Instant::now()).unwrap();
            response.decode(super::super::inflate::Coding::Gzip, limit, "decoded body");
            let result = response.complete(&report, chunked, false);
            if !ok {
                assert!(matches!(result, Err(WebError::Limit("decoded body"))));
                continue;
            }
            result.unwrap();
            let (plain, decoded) = sink.finish_decode().unwrap();
            let Sink::Collect(body) = plain else { unreachable!() };
            assert_eq!((body.as_slice(), decoded), (&b"hello hello hello hello"[..], Some(23)));
        }
    }
}
