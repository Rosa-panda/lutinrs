//! One worker owns the listener and all peer streams, including partial frames.
use super::{
    local::{self, Transfer::{Receive, Send}, Watch},
    valid_label, BodyKind, Direction, Pairing, PendingReview, Queue, ReviewAnswer, Slot,
    MAX_BODY_BYTES, MAX_LABEL_BYTES, MAX_PENDING, MAX_WAIT,
};
use std::{
    io::{self, ErrorKind, Read},
    os::unix::net::{UnixListener, UnixStream},
    str,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

// An incomplete pairing/upload or an unread reply must not tie up a slot for
// the full human review interval. Partial reads do not extend this deadline.
const TRANSFER_LIMIT: Duration = Duration::from_secs(3);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn serve(
    listener: UnixListener,
    mut signal: UnixStream,
    pairing: Pairing,
    expires: Instant,
    queue: &Queue,
) {
    let mut paired_uid = None;
    let mut peers: Vec<Peer> = Vec::with_capacity(MAX_PENDING);
    let mut watches = Vec::with_capacity(MAX_PENDING + 2);
    while Instant::now() < expires {
        watches.clear();
        watches.push(Watch::new(&signal, false));
        watches.push(Watch::new(&listener, false));
        let mut next = expires;
        for peer in &peers {
            watches.push(Watch::new(&peer.stream, peer.writing()));
            next = next.min(peer.until);
        }
        if local::wait(&mut watches, next).is_err() || Instant::now() >= expires {
            return;
        }
        if watches[0].ready() {
            match signal.read(&mut [0; 64]) {
                Ok(0) => return, // desk dropped
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(_) => return,
            }
        }
        for i in (0..peers.len()).rev() {
            let peer = &mut peers[i];
            let ready = watches[i + 2].ready();
            let keep = Instant::now() < peer.until && match peer.stage {
                // No more client bytes are legal. Readability here means EOF,
                // an error or a second frame: abandon the item in all cases.
                Stage::Waiting(id) => !ready && peer.take_answer(queue, id),
                _ => !ready || peer.advance(&pairing, &mut paired_uid, expires, queue).unwrap_or(false),
            };
            if !keep {
                if let Stage::Waiting(id) = peer.stage {
                    queue.lock().unwrap().retain(|s| s.request.id != id);
                }
                peers.swap_remove(i);
            }
        }
        if watches[1].ready() {
            // Bound each accept burst as well as the total number of live peers.
            for _ in 0..MAX_PENDING {
                match listener.accept() {
                    Ok((stream, _)) if peers.len() < MAX_PENDING => {
                        if let Ok(peer) = Peer::new(stream, expires) {
                            if paired_uid.is_none_or(|uid| uid == peer.uid) {
                                peers.push(peer);
                            }
                        }
                    }
                    Ok(_) => {} // full: close without reading a frame
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {}
                    Err(_) => return,
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Authenticate,
    Confirm,
    Header,
    Body { direction: Direction, kind: BodyKind, label_len: usize, deadline: Instant },
    Waiting(u64),
    Reply,
}

struct Peer {
    stream: UnixStream,
    uid: u32,
    until: Instant,
    stage: Stage,
    bytes: Vec<u8>,
    pos: usize,
}

impl Peer {
    fn new(stream: UnixStream, expires: Instant) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let uid = local::peer_uid(&stream)?;
        Ok(Self {
            stream,
            uid,
            until: expires.min(Instant::now() + TRANSFER_LIMIT),
            stage: Stage::Authenticate,
            bytes: vec![0; 16],
            pos: 0,
        })
    }

    fn writing(&self) -> bool {
        matches!(self.stage, Stage::Confirm | Stage::Reply)
    }

    fn advance(
        &mut self,
        pairing: &Pairing,
        paired_uid: &mut Option<u32>,
        expires: Instant,
        queue: &Queue,
    ) -> io::Result<bool> {
        let mut op = if self.writing() { Send(&self.bytes) } else { Receive(&mut self.bytes) };
        if !op.step(&mut self.stream, &mut self.pos)? {
            return Ok(true);
        }
        self.pos = 0;
        match self.stage {
            Stage::Authenticate => {
                if self.bytes != pairing.client() || paired_uid.is_some_and(|uid| uid != self.uid) {
                    return Ok(false);
                }
                *paired_uid = Some(self.uid);
                self.bytes.copy_from_slice(pairing.desk());
                self.stage = Stage::Confirm;
            }
            Stage::Confirm => {
                self.bytes = vec![0; 11];
                self.stage = Stage::Header;
            }
            Stage::Header => {
                let direction = match self.bytes[0] {
                    0 => Direction::Request,
                    1 => Direction::Response,
                    _ => return Ok(false),
                };
                let kind = match self.bytes[1] {
                    0 => BodyKind::Text,
                    1 => BodyKind::Json,
                    _ => return Ok(false),
                };
                let label_len = self.bytes[2] as usize;
                let len = u32::from_be_bytes(self.bytes[3..7].try_into().unwrap()) as usize;
                let ms = u32::from_be_bytes(self.bytes[7..].try_into().unwrap());
                let wait = Duration::from_millis(ms.into());
                if !(1..=MAX_LABEL_BYTES).contains(&label_len) || len > MAX_BODY_BYTES
                    || wait.is_zero() || wait > MAX_WAIT
                {
                    return Ok(false);
                }
                let deadline = expires.min(Instant::now() + wait);
                self.until = self.until.min(deadline);
                self.bytes = vec![0; label_len + len];
                self.stage = Stage::Body { direction, kind, label_len, deadline };
            }
            Stage::Body { direction, kind, label_len, deadline } => {
                let (label, body) = self.bytes.split_at(label_len);
                let label = str::from_utf8(label).map_err(|_| ErrorKind::InvalidData)?;
                if !valid_label(label) {
                    return Ok(false);
                }
                let body = str::from_utf8(body).map_err(|_| ErrorKind::InvalidData)?;
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                let request = PendingReview {
                    id,
                    peer_uid: self.uid,
                    label: label.to_owned(),
                    direction,
                    kind,
                    body: body.into(),
                    remaining: deadline.saturating_duration_since(Instant::now()),
                };
                self.bytes = Vec::new();
                self.until = deadline;
                self.stage = Stage::Waiting(id);
                queue.lock().unwrap().push(Slot { request, until: deadline, answer: None });
            }
            Stage::Reply | Stage::Waiting(_) => return Ok(false),
        }
        Ok(true)
    }

    fn take_answer(&mut self, queue: &Queue, id: u64) -> bool {
        let slot = {
            let mut slots = queue.lock().unwrap();
            let Some(index) = slots.iter().position(|s| s.request.id == id) else {
                return false;
            };
            if slots[index].answer.is_none() {
                return true;
            }
            slots.remove(index)
        };
        let (tag, body) = match slot.answer.unwrap() {
            ReviewAnswer::Original => (0, String::new()),
            ReviewAnswer::Replace(text) => (1, text),
            ReviewAnswer::Cancel => (2, String::new()),
        };
        self.bytes.reserve_exact(5 + body.len());
        self.bytes.push(tag);
        self.bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
        self.bytes.extend_from_slice(body.as_bytes());
        self.until = self.until.min(Instant::now() + TRANSFER_LIMIT);
        self.stage = Stage::Reply;
        true
    }
}
