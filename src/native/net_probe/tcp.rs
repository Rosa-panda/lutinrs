use super::*;
use std::io::{Read, Write};

#[derive(Clone, Copy, Debug)]
pub struct PortOptions {
    /// Maximum in-flight checks (1..=1024, default 128), the same for every
    /// target. Descriptor pressure can reduce it while the check runs.
    pub concurrency: usize,
    /// Per-service timeout, independent of the shared [`Probe::timeout`].
    pub timeout: Duration,
}
impl Default for PortOptions {
    fn default() -> Self {
        Self {
            concurrency: 128,
            timeout: Duration::from_secs(2),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortState {
    Open,
    Refused,
    Timeout,
    Unreachable,
}
#[derive(Clone, Copy, Debug)]
pub struct PortResult {
    pub port: u16,
    pub state: PortState,
    pub elapsed: Duration,
}
struct Pending {
    index: usize,
    socket: TcpStream,
    start: Instant,
    until: Instant,
}
fn classify(e: io::Error) -> io::Result<PortState> {
    match e.kind() {
        ErrorKind::ConnectionRefused => Ok(PortState::Refused),
        ErrorKind::TimedOut => Ok(PortState::Timeout),
        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::NetworkDown => {
            Ok(PortState::Unreachable)
        }
        _ => Err(e),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Download,
    Upload,
}
#[derive(Clone, Copy, Debug)]
pub struct TransferProgress {
    pub bytes: u64,
    pub elapsed: Duration,
}

impl Probe<'_> {
    /// Check TCP services on one host, local or remote. Supply 1..=65535 nonzero
    /// port numbers; any subset up to the full range is accepted for any address.
    /// Duplicates are checked only once. Progress arrives in completion order;
    /// the final list follows first occurrence order.
    ///
    /// Size the total budget first. A host that answers finishes the full range in
    /// seconds; one that silently drops packets costs
    /// `ports / concurrency * PortOptions::timeout` (65535 / 512 * 1 s = 128 s),
    /// so raise `concurrency`, lower `timeout` and extend `Probe::timeout`. Keep the callback
    /// lightweight and collect partial results there: the overall deadline returns
    /// `Err(TimedOut)` and cancellation `Err(Interrupted)`, never fabricated results
    /// for unchecked ports. An individual service timeout is [`PortState::Timeout`].
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, PortOptions};
    /// let results = Probe::default().ports([127,0,0,1].into(), &[443, 8443],
    ///     PortOptions::default(), |r| println!("{:?}", r.state))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn ports(
        &self,
        ip: IpAddr,
        ports: &[u16],
        options: PortOptions,
        mut progress: impl FnMut(PortResult),
    ) -> io::Result<Vec<PortResult>> {
        target(ip)?;
        self.remaining()?;
        if !(1..=65535).contains(&ports.len())
            || ports.contains(&0)
            || !(1..=1024).contains(&options.concurrency)
            || options.timeout.is_zero()
        {
            return Err(input(
                "give 1..=65535 nonzero ports, concurrency 1..=1024 and a nonzero wait",
            ));
        }
        let mut seen = std::collections::HashSet::new();
        let ports: Vec<_> = ports.iter().copied().filter(|p| seen.insert(*p)).collect();
        drop(seen);
        let mut concurrency = options.concurrency;
        let mut pending = Vec::new();
        let mut out = vec![None; ports.len()];
        let mut next = 0;
        let mut record = |index: usize, start: Instant, state: PortState| -> io::Result<()> {
            let result = PortResult {
                port: ports[index],
                state,
                elapsed: start.elapsed(),
            };
            out[index] = Some(result);
            progress(result);
            self.remaining().map(|_| ())
        };
        while next < ports.len() || !pending.is_empty() {
            while next < ports.len() && pending.len() < concurrency {
                let index = next;
                let until = self.deadline(options.timeout)?;
                let start = Instant::now();
                let remote = SocketAddr::new(ip, ports[index]);
                let (socket, result) = match sys::stream(self, remote, false) {
                    // Linux/Bionic ENFILE or EMFILE. Drain a slot and retry this
                    // same port. If nothing is owned here, propagate the actual error.
                    Err(e) if matches!(e.raw_os_error(), Some(23 | 24)) && !pending.is_empty() => {
                        concurrency = pending.len();
                        break;
                    }
                    other => other?,
                };
                // On loopback the kernel can select the destination itself as
                // the ephemeral source. A TCP self-connect is not a listening service.
                if ip.is_loopback() && result.is_ok() && socket.local_addr()? == remote {
                    continue;
                }
                next += 1;
                match result {
                    Ok(()) => pending.push(Pending {
                        index,
                        socket,
                        start,
                        until,
                    }),
                    Err(e) => record(index, start, classify(e)?)?,
                }
            }
            let Some(first) = pending.iter().map(|p| p.until).min() else {
                break;
            };
            let mut events: Vec<_> = pending
                .iter()
                .map(|p| Interest::stream(&p.socket, true))
                .collect();
            self.poll(&mut events, first)?;
            for i in (0..pending.len()).rev() {
                let p = &pending[i];
                let state = if events[i].ready() {
                    match p.socket.take_error()? {
                        None => PortState::Open,
                        Some(e) => classify(e)?,
                    }
                } else if Instant::now() >= p.until {
                    PortState::Timeout
                } else {
                    continue;
                };
                let p = pending.swap_remove(i);
                drop(p.socket);
                record(p.index, p.start, state)?;
            }
        }
        Ok(out.into_iter().flatten().collect())
    }
    /// Open one TCP connection within this probe's time budget and return it as
    /// an ordinary blocking stream. Unlike `TcpStream::connect_timeout` it can be
    /// canceled and calls [`Probe::on_socket`] first, so a VPN app can protect it.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::Probe;
    /// let stream = Probe::default().connect_tcp(([127,0,0,1], 8080).into())?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn connect_tcp(&self, endpoint: SocketAddr) -> io::Result<TcpStream> {
        target(endpoint.ip())?;
        let stream = self.connect(endpoint)?;
        stream.set_nonblocking(false)?;
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }
    pub(super) fn connect(&self, addr: SocketAddr) -> io::Result<TcpStream> {
        let (s, status) = sys::stream(self, addr, false)?;
        status?;
        self.wait_stream(&s, true)?;
        if let Some(e) = s.take_error()? {
            return Err(e);
        }
        Ok(s)
    }
    fn wait_stream(&self, s: &TcpStream, write: bool) -> io::Result<()> {
        if !self.ready(
            Interest::stream(s, write),
            self.deadline(self.remaining()?)?,
        )? {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(())
    }
    pub(super) fn transfer_io(
        &self,
        s: &mut TcpStream,
        write: bool,
        mut action: impl FnMut(&mut TcpStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            self.remaining()?;
            match action(s) {
                Ok(0) => {
                    return Err(io::Error::new(
                        if write {
                            ErrorKind::WriteZero
                        } else {
                            ErrorKind::UnexpectedEof
                        },
                        "the endpoint ended early; check the direction and byte count",
                    ))
                }
                Err(e) if retry(&e) => self.wait_stream(s, write)?,
                result => return result,
            }
        }
    }
    /// Measure payload bytes read or accepted by the local TCP stack, excluding
    /// connection setup. Supply your own plain TCP source or sink (not an HTTP URL).
    /// Upload sends zeros, not user files. No remote acknowledgement is assumed.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, Transfer};
    /// let endpoint = ([127,0,0,1], 8080).into();
    /// let sample = Probe::default().throughput(endpoint, Transfer::Download,
    ///     1_048_576, |p| println!("{} bytes", p.bytes))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn throughput(
        &self,
        endpoint: SocketAddr,
        direction: Transfer,
        bytes: u64,
        mut progress: impl FnMut(TransferProgress),
    ) -> io::Result<TransferProgress> {
        target(endpoint.ip())?;
        if bytes == 0 || endpoint.port() == 0 {
            return Err(input("give a nonzero byte count and the port of your own TCP endpoint"));
        }
        let mut s = self.connect(endpoint)?;
        let mut buf = vec![0; 64 * 1024];
        let start = Instant::now();
        let mut last = Duration::ZERO;
        let mut done = 0;
        loop {
            let n = (bytes - done).min(buf.len() as u64) as usize;
            let write = direction == Transfer::Upload;
            done += self.transfer_io(&mut s, write, |s| {
                if write {
                    s.write(&buf[..n])
                } else {
                    s.read(&mut buf[..n])
                }
            })? as u64;
            let elapsed = start.elapsed();
            if done == bytes || elapsed - last >= Duration::from_millis(100) {
                let sample = TransferProgress {
                    bytes: done,
                    elapsed,
                };
                progress(sample);
                self.remaining()?;
                if done == bytes {
                    return Ok(sample);
                }
                last = elapsed;
            }
        }
    }
}
