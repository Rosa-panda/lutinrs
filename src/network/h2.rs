//! HTTP/2 (RFC 9113) over one TLS connection negotiated with ALPN `h2`.
//! One request at a time per connection: the pool hands a connection to one
//! worker, which opens a stream, uploads, reads the response and returns the
//! connection for the next request. No server push, no priorities. Pure
//! framing over a [`Wire`], so it is tested on the host.
use super::{client::Wire, hpack, http::Upload, response::Budget, Error as WebError, Result as WebResult};
use std::collections::VecDeque;

const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
const DATA: u8 = 0;
const HEADERS: u8 = 1;
const RST_STREAM: u8 = 3;
const SETTINGS: u8 = 4;
const PUSH_PROMISE: u8 = 5;
const PING: u8 = 6;
const GOAWAY: u8 = 7;
const WINDOW_UPDATE: u8 = 8;
const CONTINUATION: u8 = 9;
const END_STREAM: u8 = 0x1;
const ACK: u8 = 0x1;
const END_HEADERS: u8 = 0x4;
const PADDED: u8 = 0x8;
const PRIORITY: u8 = 0x20;
/// `SETTINGS_MAX_FRAME_SIZE` this client accepts: the protocol default.
const MAX_FRAME: usize = 16 << 10;
/// Receive windows, large enough that a fast link is never waiting on us.
const STREAM_WINDOW: u32 = 4 << 20;
const CONNECTION_WINDOW: u32 = 16 << 20;
const HEADER_LIST: usize = 64 << 10;
const WINDOW_MAX: i64 = (1 << 31) - 1;
#[cfg(test)]
const NO_ERROR: u32 = 0;
const REFUSED_STREAM: u32 = 7;
const CANCEL: u32 = 8;

fn malformed(reason: &'static str) -> WebError {
    WebError::InvalidResponse(reason)
}

/// One HTTP/2 connection's state, kept in the pool with its socket.
pub(crate) struct Connection {
    decoder: hpack::Decoder,
    buf: Vec<u8>,
    at: usize,
    peer_frame: usize,
    peer_window: i64,
    send_window: i64,
    recv_window: i64,
    recv_unacked: u32,
    next_id: u32,
    goaway: Option<u32>,
    broken: bool,
    /// The last stream was never processed by the server (refused, or above
    /// its GOAWAY), so any request, even a POST, can be sent again.
    pub(crate) refused: bool,
}

pub(crate) struct Stream {
    id: u32,
    send_window: i64,
    recv_window: i64,
    recv_unacked: u32,
    /// The server ended its side (END_STREAM or RST_STREAM).
    closed: bool,
    /// Stop uploading: the server reset the stream or already answered.
    stop_upload: bool,
    pending: VecDeque<Event>,
}

enum Event {
    Headers(Vec<(String, String)>, bool),
    Data(Vec<u8>, bool),
    Reset(u32),
    /// A flow-control window or the peer's settings changed, so a blocked
    /// upload may go on.
    Window,
}

/// The final response head: `:status` and regular fields (names lowercase).
pub(crate) struct Head {
    pub(crate) status: u16,
    pub(crate) fields: Vec<(String, String)>,
    /// The HEADERS frame ended the stream: no body follows.
    pub(crate) end: bool,
}

impl Connection {
    /// Send the connection preface and this client's settings. The server's
    /// settings are read with the first response.
    pub(crate) fn start(wire: &mut dyn Wire) -> WebResult<Self> {
        let mut out = PREFACE.to_vec();
        let mut settings = Vec::new();
        for (id, value) in [(2u16, 0u32), (4, STREAM_WINDOW), (6, HEADER_LIST as u32)] {
            settings.extend_from_slice(&id.to_be_bytes());
            settings.extend_from_slice(&value.to_be_bytes());
        }
        frame(&mut out, SETTINGS, 0, 0, &settings);
        frame(&mut out, WINDOW_UPDATE, 0, 0, &(CONNECTION_WINDOW - 65_535).to_be_bytes());
        wire.write(&out)?;
        wire.flush()?;
        Ok(Self {
            decoder: hpack::Decoder::new(),
            buf: Vec::new(),
            at: 0,
            peer_frame: MAX_FRAME,
            peer_window: 65_535,
            send_window: 65_535,
            recv_window: i64::from(CONNECTION_WINDOW),
            recv_unacked: 0,
            next_id: 1,
            goaway: None,
            broken: false,
            refused: false,
        })
    }

    /// Whether another request may use this connection.
    pub(crate) fn usable(&self) -> bool {
        !self.broken && self.goaway.is_none() && self.next_id < (1 << 31) - 2
    }

    /// Open a stream with these fields (pseudo-headers first, lowercase
    /// names). `body` leaves the stream open for [`upload`](Self::upload).
    pub(crate) fn open(&mut self, wire: &mut dyn Wire, fields: &[(String, String)], body: bool) -> WebResult<Stream> {
        self.refused = false;
        if !self.usable() {
            self.refused = true;
            return Err(WebError::Connection("the HTTP/2 connection no longer accepts requests".into()));
        }
        let id = self.next_id;
        self.next_id += 2;
        let block = hpack::encode(fields.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        let mut out = Vec::with_capacity(block.len() + 32);
        let mut parts = block.chunks(self.peer_frame).peekable();
        let mut kind = HEADERS;
        let end = if body { 0 } else { END_STREAM };
        if block.is_empty() {
            frame(&mut out, HEADERS, END_HEADERS | end, id, &[]);
        }
        while let Some(part) = parts.next() {
            let last = if parts.peek().is_none() { END_HEADERS } else { 0 };
            let flags = last | if kind == HEADERS { end } else { 0 };
            frame(&mut out, kind, flags, id, part);
            kind = CONTINUATION;
        }
        self.guard(|_| {
            wire.write(&out)?;
            if !body {
                wire.flush()?;
            }
            Ok(())
        })?;
        Ok(Stream {
            id,
            send_window: self.peer_window,
            recv_window: i64::from(STREAM_WINDOW),
            recv_unacked: 0,
            closed: false,
            stop_upload: false,
            pending: VecDeque::new(),
        })
    }

    /// Send the request body in DATA frames within the server's flow-control
    /// windows, then END_STREAM. Frames the server sends meanwhile, such as an
    /// early error response, are kept for [`head`](Self::head).
    pub(crate) fn upload(&mut self, wire: &mut dyn Wire, stream: &mut Stream, upload: &mut Upload<'_>, budget: &Budget<'_>) -> WebResult<()> {
        upload.send(budget, false, |mut bytes| {
            while !bytes.is_empty() && !stream.stop_upload {
                let room = self.send_window.min(stream.send_window).min(self.peer_frame as i64);
                if room <= 0 {
                    wire.flush()?;
                    let event = self.event(wire, stream)?;
                    if !matches!(event, Event::Window) {
                        self.hold(stream, event);
                    }
                    continue;
                }
                let n = bytes.len().min(room as usize);
                let mut out = Vec::with_capacity(n + 9);
                frame(&mut out, DATA, 0, stream.id, &bytes[..n]);
                self.guard(|_| wire.write(&out))?;
                self.send_window -= n as i64;
                stream.send_window -= n as i64;
                bytes = &bytes[n..];
            }
            Ok(())
        })?;
        let mut out = Vec::new();
        if !stream.stop_upload {
            frame(&mut out, DATA, END_STREAM, stream.id, &[]);
        }
        self.guard(|_| {
            wire.write(&out)?;
            wire.flush()
        })
    }

    fn hold(&mut self, stream: &mut Stream, event: Event) {
        match &event {
            Event::Reset(_) => stream.stop_upload = true,
            // A complete answer ends the upload; RFC 9113 8.1 lets the
            // server respond early and reset the rest with NO_ERROR.
            Event::Headers(_, true) | Event::Data(_, true) => stream.stop_upload = true,
            _ => {}
        }
        stream.pending.push_back(event);
    }

    /// Read to the final (non-1xx) response head.
    pub(crate) fn head(&mut self, wire: &mut dyn Wire, stream: &mut Stream) -> WebResult<Head> {
        loop {
            match self.take(wire, stream)? {
                Event::Headers(fields, end) => {
                    let mut status = None;
                    let mut regular = Vec::with_capacity(fields.len());
                    for (name, value) in fields {
                        if let Some(pseudo) = name.strip_prefix(':') {
                            if pseudo != "status" || status.is_some() || !regular.is_empty() {
                                return self.fail(malformed("invalid HTTP/2 pseudo-header"));
                            }
                            status = Some(value);
                        } else if connection_specific(&name, &value) {
                            return self.fail(malformed("connection-specific field in HTTP/2 response"));
                        } else {
                            regular.push((name, value));
                        }
                    }
                    let status = status
                        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|s| (100..=599).contains(s));
                    let Some(status) = status else {
                        return self.fail(malformed("invalid HTTP/2 :status"));
                    };
                    if status < 200 {
                        if end || status == 101 {
                            return self.fail(malformed("invalid HTTP/2 informational response"));
                        }
                        continue;
                    }
                    return Ok(Head { status, fields: regular, end });
                }
                Event::Data(..) => return self.fail(malformed("HTTP/2 DATA before response headers")),
                Event::Reset(code) => return Err(self.reset(code)),
                Event::Window => {}
            }
        }
    }

    /// Stream the body to `sink` and return the trailers. `length` is the
    /// declared content-length to check, if it describes this body.
    pub(crate) fn body(
        &mut self,
        wire: &mut dyn Wire,
        stream: &mut Stream,
        head: &Head,
        length: Option<u64>,
        sink: &mut dyn FnMut(&[u8]) -> WebResult<()>,
    ) -> WebResult<Vec<(String, String)>> {
        let mut received = 0u64;
        let mut trailers = Vec::new();
        let mut end = head.end;
        while !end {
            match self.take(wire, stream)? {
                Event::Data(bytes, last) => {
                    received += bytes.len() as u64;
                    if length.is_some_and(|n| received > n) {
                        return self.fail(malformed("HTTP/2 body longer than its content-length"));
                    }
                    sink(&bytes)?;
                    end = last;
                }
                Event::Headers(fields, last) => {
                    if !last || fields.iter().any(|(name, _)| name.starts_with(':')) {
                        return self.fail(malformed("invalid HTTP/2 trailers"));
                    }
                    trailers = fields;
                    end = true;
                }
                Event::Reset(code) => return Err(self.reset(code)),
                Event::Window => {}
            }
        }
        if length.is_some_and(|n| received != n) {
            return self.fail(malformed("HTTP/2 body shorter than its content-length"));
        }
        Ok(trailers)
    }

    /// Stop reading a stream whose body is not wanted (a followed redirect).
    /// The connection stays usable.
    pub(crate) fn cancel(&mut self, wire: &mut dyn Wire, stream: &Stream) -> WebResult<()> {
        if stream.closed {
            return Ok(());
        }
        let mut out = Vec::new();
        frame(&mut out, RST_STREAM, 0, stream.id, &CANCEL.to_be_bytes());
        self.guard(|_| {
            wire.write(&out)?;
            wire.flush()
        })
    }

    fn reset(&mut self, code: u32) -> WebError {
        if code == REFUSED_STREAM {
            self.refused = true;
        }
        WebError::Connection(format!("the server reset the HTTP/2 stream (error code {code})"))
    }

    fn fail<T>(&mut self, error: WebError) -> WebResult<T> {
        self.broken = true;
        Err(error)
    }

    /// Any failure leaves the connection in an unknown state.
    fn guard<T>(&mut self, run: impl FnOnce(&mut Self) -> WebResult<T>) -> WebResult<T> {
        let result = run(self);
        if result.is_err() {
            self.broken = true;
        }
        result
    }

    fn take(&mut self, wire: &mut dyn Wire, stream: &mut Stream) -> WebResult<Event> {
        if let Some(event) = stream.pending.pop_front() {
            return Ok(event);
        }
        self.event(wire, stream)
    }

    /// The next event for `stream`. Handles every connection-level frame and
    /// frames for streams that already ended.
    fn event(&mut self, wire: &mut dyn Wire, stream: &mut Stream) -> WebResult<Event> {
        let result = self.next_event(wire, stream);
        if result.is_err() {
            self.broken = true;
        }
        if let Ok(Event::Headers(_, true) | Event::Data(_, true) | Event::Reset(_)) = &result {
            stream.closed = true;
        }
        result
    }

    fn next_event(&mut self, wire: &mut dyn Wire, stream: &mut Stream) -> WebResult<Event> {
        loop {
            if stream.closed && stream.pending.is_empty() {
                return Err(malformed("HTTP/2 stream already ended"));
            }
            let (kind, flags, id, payload) = self.frame(wire)?;
            let ours = id == stream.id;
            match kind {
                DATA => {
                    if id == 0 {
                        return Err(malformed("HTTP/2 DATA on stream 0"));
                    }
                    let len = payload.len() as u32;
                    self.recv_window -= i64::from(len);
                    self.recv_unacked += len;
                    if self.recv_window < 0 {
                        return Err(malformed("HTTP/2 connection flow-control window exceeded"));
                    }
                    let mut out = Vec::new();
                    if self.recv_unacked >= CONNECTION_WINDOW / 2 {
                        frame(&mut out, WINDOW_UPDATE, 0, 0, &self.recv_unacked.to_be_bytes());
                        self.recv_window += i64::from(self.recv_unacked);
                        self.recv_unacked = 0;
                    }
                    if !ours {
                        self.send(wire, &out)?;
                        continue;
                    }
                    stream.recv_window -= i64::from(len);
                    if stream.recv_window < 0 {
                        return Err(malformed("HTTP/2 stream flow-control window exceeded"));
                    }
                    let end = flags & END_STREAM != 0;
                    stream.recv_unacked += len;
                    if !end && stream.recv_unacked >= STREAM_WINDOW / 2 {
                        frame(&mut out, WINDOW_UPDATE, 0, id, &stream.recv_unacked.to_be_bytes());
                        stream.recv_window += i64::from(stream.recv_unacked);
                        stream.recv_unacked = 0;
                    }
                    self.send(wire, &out)?;
                    return Ok(Event::Data(unpad(flags, payload)?, end));
                }
                HEADERS => {
                    if id == 0 {
                        return Err(malformed("HTTP/2 HEADERS on stream 0"));
                    }
                    let mut block = unpad(flags, payload)?;
                    if flags & PRIORITY != 0 {
                        if block.len() < 5 {
                            return Err(malformed("short HTTP/2 HEADERS priority"));
                        }
                        block.drain(..5);
                    }
                    let mut done = flags & END_HEADERS != 0;
                    while !done {
                        let (kind, more, next, part) = self.frame(wire)?;
                        if kind != CONTINUATION || next != id {
                            return Err(malformed("HTTP/2 header block interrupted"));
                        }
                        if block.len() + part.len() > HEADER_LIST {
                            return Err(WebError::Limit("HTTP/2 response headers"));
                        }
                        block.extend_from_slice(&part);
                        done = more & END_HEADERS != 0;
                    }
                    // Decode every block, even for an ended stream, to keep
                    // the shared compression table in step.
                    let fields = self.decoder.decode(&block, HEADER_LIST)?;
                    if ours {
                        return Ok(Event::Headers(fields, flags & END_STREAM != 0));
                    }
                }
                RST_STREAM => {
                    if id == 0 || payload.len() != 4 {
                        return Err(malformed("invalid HTTP/2 RST_STREAM"));
                    }
                    if ours {
                        return Ok(Event::Reset(u32::from_be_bytes(payload[..4].try_into().unwrap())));
                    }
                }
                SETTINGS => {
                    if id != 0 || (flags & ACK != 0 && !payload.is_empty()) || payload.len() % 6 != 0 {
                        return Err(malformed("invalid HTTP/2 SETTINGS"));
                    }
                    if flags & ACK != 0 {
                        continue;
                    }
                    for setting in payload.chunks(6) {
                        let key = u16::from_be_bytes([setting[0], setting[1]]);
                        let value = u32::from_be_bytes(setting[2..6].try_into().unwrap());
                        match key {
                            2 if value > 1 => return Err(malformed("invalid HTTP/2 ENABLE_PUSH")),
                            4 => {
                                if i64::from(value) > WINDOW_MAX {
                                    return Err(malformed("HTTP/2 initial window too large"));
                                }
                                let delta = i64::from(value) - self.peer_window;
                                self.peer_window = i64::from(value);
                                stream.send_window += delta;
                                if stream.send_window > WINDOW_MAX {
                                    return Err(malformed("HTTP/2 stream window overflow"));
                                }
                            }
                            5 => {
                                if !(16_384..(1 << 24)).contains(&value) {
                                    return Err(malformed("invalid HTTP/2 MAX_FRAME_SIZE"));
                                }
                                // Send at most the default: smaller writes,
                                // same throughput over TLS records.
                                self.peer_frame = MAX_FRAME;
                            }
                            _ => {}
                        }
                    }
                    let mut out = Vec::new();
                    frame(&mut out, SETTINGS, ACK, 0, &[]);
                    self.send(wire, &out)?;
                    return Ok(Event::Window);
                }
                PUSH_PROMISE => return Err(malformed("HTTP/2 server push was disabled")),
                PING => {
                    if id != 0 || payload.len() != 8 {
                        return Err(malformed("invalid HTTP/2 PING"));
                    }
                    if flags & ACK == 0 {
                        let mut out = Vec::new();
                        frame(&mut out, PING, ACK, 0, &payload);
                        self.send(wire, &out)?;
                    }
                }
                GOAWAY => {
                    if id != 0 || payload.len() < 8 {
                        return Err(malformed("invalid HTTP/2 GOAWAY"));
                    }
                    let last = u32::from_be_bytes(payload[..4].try_into().unwrap()) & 0x7fff_ffff;
                    let code = u32::from_be_bytes(payload[4..8].try_into().unwrap());
                    self.goaway = Some(last);
                    if stream.id > last {
                        self.refused = true;
                        return Err(WebError::Connection(format!(
                            "the server closed the HTTP/2 connection before this request (error code {code})"
                        )));
                    }
                }
                WINDOW_UPDATE => {
                    if payload.len() != 4 {
                        return Err(malformed("invalid HTTP/2 WINDOW_UPDATE"));
                    }
                    let increment = i64::from(u32::from_be_bytes(payload[..4].try_into().unwrap()) & 0x7fff_ffff);
                    if increment == 0 {
                        return Err(malformed("zero HTTP/2 WINDOW_UPDATE"));
                    }
                    let window = if id == 0 {
                        &mut self.send_window
                    } else if ours {
                        &mut stream.send_window
                    } else {
                        continue;
                    };
                    *window += increment;
                    if *window > WINDOW_MAX {
                        return Err(malformed("HTTP/2 flow-control window overflow"));
                    }
                    return Ok(Event::Window);
                }
                CONTINUATION => return Err(malformed("HTTP/2 CONTINUATION without HEADERS")),
                // PRIORITY and unknown or extension frames are ignored.
                _ => {}
            }
        }
    }

    fn send(&mut self, wire: &mut dyn Wire, out: &[u8]) -> WebResult<()> {
        if !out.is_empty() {
            wire.write(out)?;
            wire.flush()?;
        }
        Ok(())
    }

    /// One whole frame: type, flags, stream and payload.
    fn frame(&mut self, wire: &mut dyn Wire) -> WebResult<(u8, u8, u32, Vec<u8>)> {
        self.fill(wire, 9)?;
        let head = &self.buf[self.at..self.at + 9];
        let len = usize::from(head[0]) << 16 | usize::from(head[1]) << 8 | usize::from(head[2]);
        let (kind, flags) = (head[3], head[4]);
        let id = u32::from_be_bytes(head[5..9].try_into().unwrap()) & 0x7fff_ffff;
        if len > MAX_FRAME {
            return Err(malformed("HTTP/2 frame larger than MAX_FRAME_SIZE"));
        }
        self.fill(wire, 9 + len)?;
        let payload = self.buf[self.at + 9..self.at + 9 + len].to_vec();
        self.at += 9 + len;
        Ok((kind, flags, id, payload))
    }

    fn fill(&mut self, wire: &mut dyn Wire, want: usize) -> WebResult<()> {
        if self.buf.len() - self.at >= want {
            return Ok(());
        }
        self.buf.drain(..self.at);
        self.at = 0;
        let mut block = [0u8; 16 << 10];
        while self.buf.len() < want {
            let n = wire.read(&mut block)?;
            if n == 0 {
                return Err(WebError::Connection("the server closed the HTTP/2 connection".into()));
            }
            self.buf.extend_from_slice(&block[..n]);
        }
        Ok(())
    }
}

fn unpad(flags: u8, mut payload: Vec<u8>) -> WebResult<Vec<u8>> {
    if flags & PADDED != 0 {
        let pad = usize::from(*payload.first().ok_or(malformed("short HTTP/2 padding"))?);
        if pad >= payload.len() {
            return Err(malformed("HTTP/2 padding longer than its frame"));
        }
        payload.truncate(payload.len() - pad);
        payload.remove(0);
    }
    Ok(payload)
}

fn frame(out: &mut Vec<u8>, kind: u8, flags: u8, stream: u32, payload: &[u8]) {
    let len = payload.len() as u32;
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    out.push(kind);
    out.push(flags);
    out.extend_from_slice(&stream.to_be_bytes());
    out.extend_from_slice(payload);
}

/// RFC 9113 8.2.2: these only make sense on one HTTP/1.1 hop.
pub(crate) fn connection_specific(name: &str, value: &str) -> bool {
    ["connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade"].contains(&name)
        || (name == "te" && !value.eq_ignore_ascii_case("trailers"))
}

/// The request's field list: pseudo-headers, then lowercase names, with
/// `Host` folded into `:authority` and HTTP/1.1-only fields left out.
pub(crate) fn request_fields(
    method: &str,
    scheme: &str,
    authority: &str,
    resource: &str,
    headers: &[(String, String)],
    length: Option<u64>,
) -> Vec<(String, String)> {
    let host = headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("host")).map(|(_, v)| v.as_str());
    let path = if resource.starts_with('/') { resource.to_owned() } else { format!("/{resource}") };
    let mut fields = vec![
        (":method".to_owned(), method.to_owned()),
        (":scheme".to_owned(), scheme.to_owned()),
        (":authority".to_owned(), host.unwrap_or(authority).trim_matches([' ', '\t']).to_owned()),
        (":path".to_owned(), path),
    ];
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        let value = value.trim_matches([' ', '\t']);
        if name != "host" && !connection_specific(&name, value) {
            fields.push((name, value.to_owned()));
        }
    }
    let expects_body = ["POST", "PUT", "PATCH"].iter().any(|m| method.eq_ignore_ascii_case(m));
    if let Some(n) = length.filter(|&n| n != 0 || expects_body) {
        fields.push(("content-length".into(), n.to_string()));
    }
    fields
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    /// A scripted server: reads what the client writes and replies with
    /// frames queued ahead or produced by `answer` as the client writes.
    pub(crate) struct Peer {
        pub(crate) inbound: Vec<u8>,
        pub(crate) outbound: Vec<u8>,
        pub(crate) at: usize,
        pub(crate) piece: usize,
    }

    impl Wire for Peer {
        fn read(&mut self, buf: &mut [u8]) -> WebResult<usize> {
            let n = buf.len().min(self.piece).min(self.outbound.len() - self.at);
            buf[..n].copy_from_slice(&self.outbound[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
        fn write(&mut self, bytes: &[u8]) -> WebResult<()> {
            self.inbound.extend_from_slice(bytes);
            Ok(())
        }
        fn flush(&mut self) -> WebResult<()> {
            Ok(())
        }
    }

    pub(crate) fn server_frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        frame(&mut out, kind, flags, stream, payload);
        out
    }

    /// Frames the client sent after the preface, parsed.
    pub(crate) fn client_frames(inbound: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
        assert!(inbound.starts_with(PREFACE));
        let mut at = PREFACE.len();
        let mut out = Vec::new();
        while at < inbound.len() {
            let len = usize::from(inbound[at]) << 16 | usize::from(inbound[at + 1]) << 8 | usize::from(inbound[at + 2]);
            let id = u32::from_be_bytes(inbound[at + 5..at + 9].try_into().unwrap());
            out.push((inbound[at + 3], inbound[at + 4], id, inbound[at + 9..at + 9 + len].to_vec()));
            at += 9 + len;
        }
        out
    }

    pub(crate) fn headers_block(fields: &[(&str, &str)]) -> Vec<u8> {
        hpack::encode(fields.iter().copied())
    }

    type Got = (Head, Vec<u8>, Vec<(String, String)>);

    fn get(conn: &mut Connection, peer: &mut Peer) -> WebResult<Got> {
        let fields = request_fields("GET", "https", "example.com", "/a?b", &[("Accept".into(), "*/*".into())], Some(0));
        let mut stream = conn.open(peer, &fields, false)?;
        let head = conn.head(peer, &mut stream)?;
        let mut body = Vec::new();
        let length = head.fields.iter().find(|(n, _)| n == "content-length").and_then(|(_, v)| v.parse().ok());
        let trailers = conn.body(peer, &mut stream, &head, length, &mut |b| { body.extend_from_slice(b); Ok(()) })?;
        Ok((head, body, trailers))
    }

    fn peer(outbound: Vec<u8>, piece: usize) -> Peer {
        Peer { inbound: Vec::new(), outbound, at: 0, piece }
    }

    #[test]
    fn reads_a_response_across_settings_ping_continuation_padding_and_trailers() {
        for piece in [1, 5, 1 << 16] {
            let mut out = server_frame(SETTINGS, 0, 0, &[0, 4, 0, 1, 0, 0]);
            out.extend(server_frame(PING, 0, 0, b"pingpong"));
            out.extend(server_frame(HEADERS, END_HEADERS, 1, &headers_block(&[(":status", "103"), ("link", "</a>")])));
            let block = headers_block(&[(":status", "200"), ("content-length", "5"), ("x-a", "1")]);
            out.extend(server_frame(HEADERS, 0, 1, &block[..3]));
            out.extend(server_frame(CONTINUATION, END_HEADERS, 1, &block[3..]));
            out.extend(server_frame(DATA, PADDED, 1, b"\x02hel\0\0"));
            out.extend(server_frame(DATA, 0, 1, b"lo"));
            out.extend(server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[("x-sum", "9")])));
            let mut wire = peer(out, piece);
            let mut conn = Connection::start(&mut wire).unwrap();
            let (head, body, trailers) = get(&mut conn, &mut wire).unwrap();
            assert_eq!((head.status, body.as_slice()), (200, &b"hello"[..]));
            assert_eq!(head.fields[1], ("x-a".into(), "1".into()));
            assert_eq!(trailers, [("x-sum".into(), "9".into())]);
            assert!(conn.usable());
            let sent = client_frames(&wire.inbound);
            assert_eq!(sent[0].0, SETTINGS);
            assert_eq!(sent[0].3, [0, 2, 0, 0, 0, 0, 0, 4, 0, 0x40, 0, 0, 0, 6, 0, 1, 0, 0], "push off, 4 MiB window, 64 KiB headers");
            assert_eq!((sent[1].0, sent[1].3.as_slice()), (WINDOW_UPDATE, &(CONNECTION_WINDOW - 65_535).to_be_bytes()[..]));
            let request = &sent[2];
            assert_eq!((request.0, request.1, request.2), (HEADERS, END_HEADERS | END_STREAM, 1));
            let fields = hpack::Decoder::new().decode(&request.3, 1 << 16).unwrap();
            assert_eq!(fields[..4], [(":method".into(), "GET".into()), (":scheme".into(), "https".into()), (":authority".into(), "example.com".into()), (":path".into(), "/a?b".into())]);
            assert!(sent.iter().any(|f| f.0 == SETTINGS && f.1 == ACK));
            assert!(sent.iter().any(|f| f.0 == PING && f.1 == ACK && f.3 == b"pingpong"));
        }
    }

    #[test]
    fn reuses_the_connection_and_replenishes_flow_control_windows() {
        let big = vec![7u8; 3 * STREAM_WINDOW as usize / 2];
        let mut out = Vec::new();
        for id in [1, 3] {
            out.extend(server_frame(HEADERS, END_HEADERS, id, &headers_block(&[(":status", "200")])));
            for (i, part) in big.chunks(MAX_FRAME).enumerate() {
                let last = (i + 1) * MAX_FRAME >= big.len();
                out.extend(server_frame(DATA, if last { END_STREAM } else { 0 }, id, part));
            }
        }
        let mut wire = peer(out, 1 << 16);
        let mut conn = Connection::start(&mut wire).unwrap();
        for _ in 0..2 {
            let (_, body, _) = get(&mut conn, &mut wire).unwrap();
            assert!(body == big);
        }
        let updates: Vec<_> = client_frames(&wire.inbound).into_iter().filter(|f| f.0 == WINDOW_UPDATE).collect();
        assert!(updates.iter().filter(|f| f.2 == 1).count() >= 1, "stream 1 window replenished");
        assert!(updates.iter().filter(|f| f.2 == 0).count() >= 1, "connection window replenished");
        assert_eq!(conn.next_id, 5);
    }

    #[test]
    fn uploads_within_the_servers_windows() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(5), &cancel);
        let payload = vec![1u8; 100_000];
        let mut out = server_frame(SETTINGS, 0, 0, &[0, 4, 0, 0x40, 0, 0]);
        // The server opens the connection window as the client waits.
        out.extend(server_frame(WINDOW_UPDATE, 0, 0, &60_000u32.to_be_bytes()));
        out.extend(server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[(":status", "204")])));
        let mut wire = peer(out, 1 << 16);
        let mut conn = Connection::start(&mut wire).unwrap();
        let fields = request_fields("PUT", "https", "example.com", "/", &[], Some(payload.len() as u64));
        assert_eq!(fields.last().unwrap(), &("content-length".into(), "100000".into()));
        let mut stream = conn.open(&mut wire, &fields, true).unwrap();
        conn.upload(&mut wire, &mut stream, &mut Upload::Bytes(&payload), &budget).unwrap();
        let head = conn.head(&mut wire, &mut stream).unwrap();
        assert_eq!(head.status, 204);
        let data: Vec<_> = client_frames(&wire.inbound).into_iter().filter(|f| f.0 == DATA).collect();
        assert_eq!(data.iter().map(|f| f.3.len()).sum::<usize>(), 100_000);
        assert!(data.iter().all(|f| f.3.len() <= MAX_FRAME));
        assert_eq!(data.last().unwrap().1, END_STREAM);
    }

    #[test]
    fn an_early_answer_stops_the_upload() {
        let cancel = AtomicBool::new(false);
        let budget = Budget::new(Duration::from_secs(5), &cancel);
        let mut out = server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[(":status", "413")]));
        out.extend(server_frame(RST_STREAM, 0, 1, &NO_ERROR.to_be_bytes()));
        let mut wire = peer(out, 1 << 16);
        let mut conn = Connection::start(&mut wire).unwrap();
        let mut stream = conn.open(&mut wire, &request_fields("POST", "https", "h", "/", &[], Some(200_000)), true).unwrap();
        conn.upload(&mut wire, &mut stream, &mut Upload::Bytes(&vec![0; 200_000]), &budget).unwrap();
        assert_eq!(conn.head(&mut wire, &mut stream).unwrap().status, 413);
        let sent: usize = client_frames(&wire.inbound).iter().filter(|f| f.0 == DATA).map(|f| f.3.len()).sum();
        assert!(sent <= 65_535, "stopped at the first window, sent {sent}");
    }

    #[test]
    fn refused_streams_and_goaway_are_safe_to_retry_other_errors_break_the_connection() {
        let mut wire = peer(server_frame(RST_STREAM, 0, 1, &REFUSED_STREAM.to_be_bytes()), 64);
        let mut conn = Connection::start(&mut wire).unwrap();
        assert!(matches!(get(&mut conn, &mut wire), Err(WebError::Connection(_))));
        assert!(conn.refused);
        let mut out = server_frame(GOAWAY, 0, 0, &[0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend(server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[(":status", "200")])));
        let mut wire = peer(out, 64);
        let mut conn = Connection::start(&mut wire).unwrap();
        assert!(matches!(get(&mut conn, &mut wire), Err(WebError::Connection(_))));
        assert!(conn.refused && !conn.usable());
        assert!(matches!(conn.open(&mut wire, &[], false), Err(WebError::Connection(_))) && conn.refused);
        let bad = [
            server_frame(PUSH_PROMISE, END_HEADERS, 1, &[0, 0, 0, 2]),
            server_frame(DATA, 0, 1, b"x"),
            server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[(":status", "200"), ("connection", "close")])),
            server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[("x", "1"), (":status", "200")])),
            server_frame(HEADERS, END_HEADERS | END_STREAM, 1, &headers_block(&[(":status", "20")])),
            server_frame(HEADERS, 0, 1, &headers_block(&[(":status", "200")])),
            [server_frame(HEADERS, END_HEADERS, 1, &headers_block(&[(":status", "200"), ("content-length", "1")])), server_frame(DATA, END_STREAM, 1, b"xy")].concat(),
            [server_frame(HEADERS, END_HEADERS, 1, &headers_block(&[(":status", "200"), ("content-length", "3")])), server_frame(DATA, END_STREAM, 1, b"xy")].concat(),
            [server_frame(HEADERS, END_HEADERS, 1, &headers_block(&[(":status", "200")])), server_frame(DATA, 0, 1, b"xy")].concat(),
            server_frame(DATA, 0, 1, &[0u8; MAX_FRAME + 1]),
            server_frame(WINDOW_UPDATE, 0, 0, &0u32.to_be_bytes()),
        ];
        for (i, out) in bad.into_iter().enumerate() {
            let mut wire = peer(out, 7);
            let mut conn = Connection::start(&mut wire).unwrap();
            assert!(get(&mut conn, &mut wire).is_err(), "case {i}");
            assert!(!conn.refused, "case {i}");
        }
    }

    #[test]
    fn request_fields_fold_host_and_drop_hop_by_hop_fields() {
        let headers = [("Host".into(), "cdn.example".into()), ("X-Key".into(), " v ".into()), ("TE".into(), "gzip".into()), ("Upgrade".into(), "h2c".into())];
        let fields = request_fields("POST", "https", "example.com:8443", "", &headers, Some(0));
        let names: Vec<_> = fields.iter().map(|(n, v)| format!("{n}={v}")).collect();
        assert_eq!(names, [":method=POST", ":scheme=https", ":authority=cdn.example", ":path=/", "x-key=v", "content-length=0"]);
        assert!(request_fields("GET", "http", "a", "/", &[], None).iter().all(|(n, _)| n != "content-length"));
    }
}
