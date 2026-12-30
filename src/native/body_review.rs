//! Explicit, same-device body review for your own Android development builds.
//!
//! Open a [`ReviewDesk`] only on a user action. Show its temporary code privately,
//! poll [`ReviewDesk::pending`] on UI ticks and call [`ReviewDesk::answer`] for
//! that exact ID. Drop the desk when leaving the session. Do not log, save or
//! sync the code, snapshots or edits. No HTTP client, connection or app is hooked.
//!
//! In your own debug client, after explicit opt-in, call [`review`] on a worker
//! before sending a selected body or before consuming a decoded response. Only
//! pass non-sensitive UTF-8 text, never URLs, headers, credentials or keys. For
//! example, with your existing `send_json` and `consume_json` functions:
//!
//! ```text
//! use lutin_android_bridge::native::body_review::{review, BodyKind, Direction, ReviewAnswer};
//! use std::{io, time::Duration};
//!
//! fn selected(code: &str, side: Direction, body: String) -> io::Result<Option<String>> {
//!     Ok(match review(code, "draft", side, BodyKind::Json, &body, Duration::from_secs(90))? {
//!         ReviewAnswer::Original => Some(body),
//!         ReviewAnswer::Replace(edit) => Some(edit),
//!         ReviewAnswer::Cancel => None,
//!     })
//! }
//!
//! let Some(request) = selected(code, Direction::Request, draft)? else { return Ok(()) };
//! let reply = send_json(request)?;
//! let Some(reply) = selected(code, Direction::Response, reply)? else { return Ok(()) };
//! consume_json(reply)?;
//! ```
//!
//! Errors never imply approval. Your app still owns validation, serialization and
//! transport. If Android policy denies local IPC, the operation fails; there is
//! no network fallback.

mod desk;
mod local;
#[cfg(target_os = "android")]
pub(crate) use local::peer_uid;

use super::encoding::Encoding;
use local::Transfer::{Receive, Send};
use std::{
    fs::File,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Maximum UTF-8 byte length of either an original or a replacement.
pub const MAX_BODY_BYTES: usize = 1 << 20;
const MAX_PENDING: usize = 8;
const MAX_LABEL_BYTES: usize = 128;
const SESSION: Duration = Duration::from_secs(15 * 60);
const MAX_WAIT: Duration = Duration::from_secs(5 * 60);

/// The point at which the cooperating client explicitly paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Direction {
    Request = 0,
    Response = 1,
}

/// Presentation hint only. JSON is not parsed or rewritten by this channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BodyKind {
    Text = 0,
    Json = 1,
}

/// A user decision for exactly one body. An empty replacement is a real edit.
#[derive(PartialEq, Eq)]
#[must_use]
pub enum ReviewAnswer {
    Original,
    Replace(String),
    Cancel,
}

/// One snapshot. The label and text are client input, not proof of identity.
/// Discard snapshots and UI copies as soon as the item leaves the queue.
#[derive(Clone)]
pub struct PendingReview {
    pub id: u64,
    /// Kernel-reported UID of the paired client, not a package name.
    pub peer_uid: u32,
    pub label: String,
    pub direction: Direction,
    pub kind: BodyKind,
    pub body: Arc<str>,
    /// Time left when the snapshot was taken, capped by the session lifetime.
    pub remaining: Duration,
}

// UID | public socket number | client capability | desk capability. Only the
// socket number is used in the abstract name, which other processes may see.
struct Pairing([u8; 40]);

impl Pairing {
    fn fresh() -> io::Result<Self> {
        let mut bytes = [0; 40];
        bytes[..4].copy_from_slice(&local::uid().to_be_bytes());
        File::open("/dev/urandom")?.read_exact(&mut bytes[4..])?;
        Ok(Self(bytes))
    }

    fn parse(code: &str) -> io::Result<Self> {
        if code.len() != 54 {
            return Err(ErrorKind::InvalidInput.into());
        }
        let bytes = Encoding::Base64Url.decode(code).map_err(|_| ErrorKind::InvalidInput)?;
        Ok(Self(bytes.try_into().map_err(|_| ErrorKind::InvalidInput)?))
    }

    fn uid(&self) -> u32 {
        u32::from_be_bytes(self.0[..4].try_into().unwrap())
    }

    fn number(&self) -> u32 {
        u32::from_be_bytes(self.0[4..8].try_into().unwrap())
    }

    fn client(&self) -> &[u8] {
        &self.0[8..24]
    }

    fn desk(&self) -> &[u8] {
        &self.0[24..]
    }
}

struct Slot {
    request: PendingReview,
    until: Instant,
    answer: Option<ReviewAnswer>,
}

type Queue = Arc<Mutex<Vec<Slot>>>;

/// A temporary, app-owned review session. At most eight exchanges, including
/// incomplete handshakes, can be in progress. Dropping it stops the worker and
/// disconnects clients without approving any unanswered body.
pub struct ReviewDesk {
    code: String,
    until: Instant,
    queue: Queue,
    wake: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl ReviewDesk {
    /// Start a new 15-minute session on a local abstract Unix socket. The first
    /// client to prove possession pins its kernel UID for the entire session.
    pub fn open() -> io::Result<Self> {
        let pairing = Pairing::fresh()?;
        let code = Encoding::Base64Url.encode(&pairing.0).map_err(io::Error::other)?;
        let listener = local::listen(pairing.number())?;
        let (wake, signal) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        signal.set_nonblocking(true)?;
        let until = Instant::now() + SESSION;
        let queue = Arc::new(Mutex::new(Vec::with_capacity(MAX_PENDING)));
        let inbox = Arc::clone(&queue);
        let worker = thread::Builder::new().name("body-review".into()).spawn(move || {
            desk::serve(listener, signal, pairing, until, &inbox);
            inbox.lock().unwrap().clear();
        })?;
        Ok(Self { code, until, queue, wake, worker: Some(worker) })
    }

    /// Sensitive, case-sensitive pairing capability for this session only.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Zero once expired or stopped. Open a new desk to pair again.
    pub fn remaining(&self) -> Duration {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return Duration::ZERO;
        }
        self.until.saturating_duration_since(Instant::now())
    }

    /// Snapshot unanswered items without waiting for peer I/O or copying bodies.
    pub fn pending(&self) -> Vec<PendingReview> {
        let queue = self.queue.lock().unwrap();
        let now = Instant::now();
        queue.iter().filter(|s| s.answer.is_none() && s.until > now).map(|s| {
            let mut snapshot = s.request.clone();
            snapshot.remaining = s.until - now;
            snapshot
        }).collect()
    }

    /// Claim a live ID once. Success means queued, not guaranteed delivery.
    /// No peer I/O runs on this thread. An oversized edit leaves the ID pending.
    pub fn answer(&self, id: u64, answer: ReviewAnswer) -> io::Result<()> {
        self.answer_batch(vec![(id, answer)])
    }

    /// Claim one displayed batch under a single lock. Stale, duplicate or expired
    /// IDs and oversized edits reject the entire batch before marking any item.
    /// Newly arrived items are untouched. As with [`Self::answer`], delivery to
    /// each cooperating client is independent of this local queue transaction.
    pub fn answer_batch(&self, batch: Vec<(u64, ReviewAnswer)>) -> io::Result<()> {
        if batch.is_empty() || batch.len() > MAX_PENDING {
            return Err(ErrorKind::InvalidInput.into());
        }
        {
            let mut queue = self.queue.lock().unwrap();
            let mut indices = Vec::with_capacity(batch.len());
            for (id, answer) in &batch {
                if matches!(answer, ReviewAnswer::Replace(s) if s.len() > MAX_BODY_BYTES) {
                    return Err(ErrorKind::InvalidInput.into());
                }
                let index = queue.iter().position(|s| s.request.id == *id && s.answer.is_none())
                    .ok_or(ErrorKind::NotFound)?;
                if indices.contains(&index) { return Err(ErrorKind::InvalidInput.into()); }
                indices.push(index);
            }
            let now = Instant::now();
            if indices.iter().any(|&i| queue[i].until <= now) {
                return Err(ErrorKind::TimedOut.into());
            }
            for (index, (_, answer)) in indices.into_iter().zip(batch) {
                queue[index].answer = Some(answer);
            }
        }
        // A full private wake pipe already has a wakeup pending.
        match (&self.wake).write_all(&[1]) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            result => result,
        }
    }
}

impl Drop for ReviewDesk {
    fn drop(&mut self) {
        let _ = self.wake.shutdown(Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn valid_label(label: &str) -> bool {
    label.len() <= MAX_LABEL_BYTES && !label.trim().is_empty() && !label.chars().any(char::is_control)
}

/// Submit one explicitly selected UTF-8 body and block for one decision. Call
/// only on a worker. `label` is a nonblank local name (at most 128 UTF-8 bytes,
/// no controls). `timeout` covers the entire exchange, from 1 ms to 5 minutes.
/// A full desk, disconnect, failed pairing or timeout is an error, not Original.
/// The peer's kernel UID is checked before sending even the client capability.
pub fn review(
    code: &str,
    label: &str,
    direction: Direction,
    kind: BodyKind,
    body: &str,
    timeout: Duration,
) -> io::Result<ReviewAnswer> {
    if !valid_label(label) || body.len() > MAX_BODY_BYTES
        || !(Duration::from_millis(1)..=MAX_WAIT).contains(&timeout)
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let until = Instant::now() + timeout;
    let pairing = Pairing::parse(code)?;
    let mut stream = local::connect(pairing.number())?;
    if local::peer_uid(&stream)? != pairing.uid() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Send(pairing.client()).finish(&mut stream, until)?;
    let mut proof = [0; 16];
    Receive(&mut proof).finish(&mut stream, until)?;
    if proof.as_slice() != pairing.desk() {
        return Err(ErrorKind::PermissionDenied.into());
    }

    // All lengths are byte counts. No label or body is sent before both checks.
    let left = until.saturating_duration_since(Instant::now());
    let ms = left.as_nanos().div_ceil(1_000_000) as u32;
    let mut header = [0; 11];
    header[..3].copy_from_slice(&[direction as u8, kind as u8, label.len() as u8]);
    header[3..7].copy_from_slice(&(body.len() as u32).to_be_bytes());
    header[7..].copy_from_slice(&ms.to_be_bytes());
    Send(&header).finish(&mut stream, until)?;
    Send(label.as_bytes()).finish(&mut stream, until)?;
    Send(body.as_bytes()).finish(&mut stream, until)?;

    let mut reply = [0; 5];
    Receive(&mut reply).finish(&mut stream, until)?;
    let len = u32::from_be_bytes(reply[1..].try_into().unwrap()) as usize;
    match (reply[0], len) {
        (0, 0) => Ok(ReviewAnswer::Original),
        (1, 0..=MAX_BODY_BYTES) => {
            let mut bytes = vec![0; len];
            Receive(&mut bytes).finish(&mut stream, until)?;
            let text = String::from_utf8(bytes).map_err(|_| ErrorKind::InvalidData)?;
            Ok(ReviewAnswer::Replace(text))
        }
        (2, 0) => Ok(ReviewAnswer::Cancel),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}
