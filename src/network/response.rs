//! One HTTP/1.x response read from a single, non-reusable connection. Pure
//! parsing over a read callback, so it is tested on the host. Never allocate
//! from Content-Length or a chunk size. Payload and non-payload work are
//! bounded independently.
use super::{DownloadStop, Error as WebError, Result as WebResult, WebReport};
use std::{
    sync::{atomic::{AtomicBool, Ordering}, Mutex},
    time::{Duration, Instant},
};

/// One clock across all hops. The socket watcher sees the same paused clock
/// as the worker, but can still close the socket on cancellation during I/O.
pub(crate) struct Budget<'a> {
    pub(crate) cancel: &'a AtomicBool,
    #[cfg(target_os = "android")]
    pub(crate) start: Instant,
    clock: Mutex<(Duration, Option<Instant>)>,
}

impl<'a> Budget<'a> {
    pub(crate) fn new(limit: Duration, cancel: &'a AtomicBool) -> Self {
        let start = Instant::now();
        Self {
            cancel,
            #[cfg(target_os = "android")]
            start,
            clock: Mutex::new((limit, Some(start))),
        }
    }

    pub(crate) fn remaining(&self) -> Duration {
        let clock = self.clock.lock().unwrap();
        clock.0.saturating_sub(clock.1.map_or(Duration::ZERO, |t| t.elapsed()))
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
            clock.0 = clock.0.saturating_sub(clock.1.take().unwrap().elapsed());
        }
        let result = self.check().and_then(|()| run());
        self.clock.lock().unwrap().1 = Some(Instant::now());
        self.check()?;
        result
    }
}

/// Read block and the longest request or response line piece handled at once.
pub(crate) const BLOCK: usize = 16 << 10;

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
    #[cfg(target_os = "android")]
    Staged(crate::native::AtomicFile<'w>, &'w Budget<'w>),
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

pub(crate) struct Response<'w, F> {
    read: F,
    buf: [u8; BLOCK],
    pos: usize,
    end: usize,
    metadata: usize,
    pub(crate) bytes: u64,
    limit: u64,
    limit_name: &'static str,
    framing: Framing,
    sink: Sink<'w>,
    fields: Fields,
    trailers: Fields,
}

impl<'w, F: FnMut(&mut [u8]) -> WebResult<usize>> Response<'w, F> {
    pub(crate) fn new(read: F, sink: Sink<'w>, limit: u64, limit_name: &'static str, framing: Framing) -> Self {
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
        }
    }

    /// Keep trailer fields separate: they cannot redefine the response head.
    pub(crate) fn finish(self) -> (Sink<'w>, Fields, Fields) {
        (self.sink, self.fields, self.trailers)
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
        #[cfg(target_os = "android")]
        if let Sink::File(directory, name, budget) = self.sink {
            self.sink = if status == 200 && !head {
                let file = budget.local_io(|| {
                    crate::native::AtomicFile::begin(directory, name.as_ref()).map_err(WebError::Output)
                })?;
                Sink::Staged(file, budget)
            } else {
                Sink::Discard
            };
        }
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
            let bytes = &self.buf[self.pos..self.pos + n];
            match &mut self.sink {
                Sink::Discard => {}
                Sink::Collect(body) => body.extend_from_slice(bytes),
                Sink::Write(out, budget) => budget.local_io(|| out.write_all(bytes).map_err(WebError::Output))?,
                #[cfg(target_os = "android")]
                Sink::Staged(file, budget) => {
                    use std::io::Write;
                    budget.local_io(|| file.write_all(bytes).map_err(WebError::Output))?;
                }
                #[cfg(target_os = "android")]
                Sink::File(..) => unreachable!("file destination prepared before payload"),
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
            let mut response = Response::new(reader(wire, piece), Sink::Collect(Vec::new()), limit, "test body", Framing::General);
            let (report, chunked) = response.headers("https://example.com/", Instant::now())?;
            response.complete(&report, chunked, head)?;
            let (Sink::Collect(body), fields, _) = response.finish() else { unreachable!() };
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
        let mut post = Response::new(reader(wire, 3), Sink::Collect(Vec::new()), 9, "POST", Framing::Post);
        assert!(matches!(post.headers("u", Instant::now()), Err(WebError::InvalidResponse(_))));
        let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
        let mut sample = Response::new(reader(wire, 4), Sink::Discard, 4, "GET", Framing::Sample);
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
            let mut response = Response::new(
                reader(&wire[..start + end], BLOCK - 3), Sink::Write(&mut out, &budget),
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
            assert!(out == wire[start..start + end]);
        }
    }

    #[test]
    fn streams_the_body_to_a_writer_and_reports_its_failure() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(10), &cancel);
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwxyz\r\n0\r\nX-End: a\r\nx-end: b\r\n\r\n";
        let mut out = Vec::new();
        let mut response = Response::new(reader(wire, 5), Sink::Write(&mut out, &budget), u64::MAX, "download", Framing::General);
        let (report, chunked) = response.headers("u", Instant::now()).unwrap();
        response.complete(&report, chunked, false).unwrap();
        let (_, headers, trailers) = response.finish();
        assert_eq!(headers.len(), 1);
        assert_eq!(trailers, [("X-End".into(), "a".into()), ("x-end".into(), "b".into())]);
        assert_eq!(out, b"wxyz");
        struct Full;
        impl std::io::Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { Err(std::io::ErrorKind::StorageFull.into()) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let mut full = Full;
        let mut response = Response::new(reader(wire, 5), Sink::Write(&mut full, &budget), u64::MAX, "download", Framing::General);
        let (report, chunked) = response.headers("u", Instant::now()).unwrap();
        assert!(matches!(response.complete(&report, chunked, false), Err(WebError::Output(_))));
    }
}
