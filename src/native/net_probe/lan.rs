use super::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub struct DiscoveryOptions {
    /// Largest network accepted, counting reserved addresses. Default 1024 (/22), at most 65536 (/16).
    pub max_hosts: usize,
    /// Peers checked at the same time (1..=512, default 64), each using up to two descriptors.
    pub concurrency: usize,
    /// Port of the single local service to check. Set None for ICMP and service discovery only.
    pub tcp_port: Option<u16>,
    pub timeout: Duration,
}
impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            max_hosts: 1024,
            concurrency: 64,
            tcp_port: Some(80),
            timeout: Duration::from_millis(400),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryMethod {
    Icmp,
    Tcp { port: u16, state: PortState },
    Mdns,
    Ssdp,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub ip: Ipv4Addr,
    pub via: Vec<DiscoveryMethod>,
}

struct LocalCheck {
    ip: Ipv4Addr,
    echo: Option<Echo>,
    tcp: Option<TcpStream>,
}
fn service_reply(socket: &UdpSocket, mdns: bool) -> io::Result<Option<Ipv4Addr>> {
    let mut buf = [0; 4096];
    let (n, from) = match socket.recv_from(&mut buf) {
        Ok(r) => r,
        Err(e) if retry(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let valid = if mdns {
        from.port() == 5353
            && n >= 12
            && buf[..2] == [0, 0]
            && buf[2] & 0xf8 == 0x80
            && buf[6..8] != [0, 0]
    } else {
        buf[..n].starts_with(b"HTTP/1.1 200 ")
            && buf[..n].split(|&b| b == b'\n').any(|line| {
                line.get(..4)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"USN:"))
            })
    };
    Ok(match from.ip() {
        IpAddr::V4(ip) if valid => Some(ip),
        _ => None,
    })
}
impl Probe<'_> {
    /// Discover neighbors on a directly connected IPv4 network.
    /// Supply the interface's actual address and prefix, not a remote network.
    /// Networks larger than `max_hosts` are refused, never silently truncated.
    /// Silent peers cost `hosts / concurrency * timeout` in total: about 2 s for a
    /// /24 with defaults; a /16 needs a higher concurrency and `Probe::timeout`.
    /// Excludes this device and reserved addresses.
    /// Sends one link-local mDNS and SSDP request; ICMP and one optional TCP
    /// service check run on `concurrency` peers at a time without a gateway.
    /// ICMP permission failure falls back to the remaining methods. Silence does
    /// not prove absence (client isolation, Wi-Fi multicast filtering, firewall).
    /// Each new observation reports a cumulative device; results are unique by IP.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, DiscoveryOptions};
    /// let local = std::net::Ipv4Addr::new(192,168,1,42); // read from your interface
    /// let devices = Probe::default().discover(local, 24, DiscoveryOptions::default(),
    ///     |d| println!("{} {:?}", d.ip, d.via))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn discover(
        &self,
        local: Ipv4Addr,
        prefix: u8,
        options: DiscoveryOptions,
        mut progress: impl FnMut(Device),
    ) -> io::Result<Vec<Device>> {
        self.remaining()?;
        let subnet = subnet(local.into(), prefix)?;
        if !(1..=512).contains(&options.concurrency) {
            return Err(input("concurrency must be 1..=512"));
        }
        if options.max_hosts > 65536 || prefix < 16 || (1usize << (32 - prefix)) > options.max_hosts
        {
            return Err(input(
                "the subnet has more addresses than max_hosts (at most 65536, a /16)",
            ));
        }
        if options.tcp_port == Some(0) || options.timeout.is_zero() {
            return Err(input("give a nonzero wait and a valid local service port"));
        }
        let (IpAddr::V4(first), IpAddr::V4(last)) = (subnet.first_host, subnet.last_host) else {
            unreachable!()
        };
        if local < first || local > last {
            return Err(input("give this device's interface address, not the network or broadcast address"));
        }
        // Binding a concrete source rejects unassigned addresses before any probe.
        let mdns = sys::udp(self, local.into())?;
        if first == last {
            return Ok(Vec::new());
        }
        let ssdp = sys::udp(self, local.into())?;
        sys::multicast(&mdns, local)?;
        sys::multicast(&ssdp, local)?;
        let mut q = dns::question(0, "_services._dns-sd._udp.local", RecordType::PTR)?;
        q[2] = 0;
        mdns.send_to(&q, (Ipv4Addr::new(224, 0, 0, 251), 5353))?;
        ssdp.send_to(b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n",(Ipv4Addr::new(239,255,255,250),1900))?;
        let listen = self.deadline(Duration::from_secs(1))?;
        let mut devices = BTreeMap::new();
        let mut observe = |ip: Ipv4Addr, method: DiscoveryMethod| -> io::Result<()> {
            if ip >= first && ip <= last && ip != local {
                let d = devices.entry(ip).or_insert_with(|| Device {
                    ip,
                    via: Vec::new(),
                });
                if !d.via.contains(&method) {
                    d.via.push(method);
                    progress(d.clone());
                }
            }
            self.remaining().map(|_| ())
        };
        let mut peers = (u32::from(first)..=u32::from(last))
            .map(Ipv4Addr::from)
            .filter(|ip| *ip != local)
            .peekable();
        let mut allow_echo = true;
        while peers.peek().is_some() {
            let mut batch = Vec::new();
            for ip in peers.by_ref().take(options.concurrency) {
                let echo = if allow_echo {
                    match Echo::start(self, ip.into(), 1, true) {
                        Ok(e) => Some(e),
                        Err(e) if e.kind() == ErrorKind::Unsupported => {
                            allow_echo = false;
                            None
                        }
                        Err(e) if offline(&e) => None,
                        Err(e) => return Err(e),
                    }
                } else {
                    None
                };
                let mut tcp = None;
                if let Some(port) = options.tcp_port {
                    let (s, result) = sys::stream(self, SocketAddr::new(ip.into(), port), true)?;
                    match result {
                        Ok(()) => tcp = Some(s),
                        Err(e) if e.kind() == ErrorKind::ConnectionRefused => observe(
                            ip,
                            DiscoveryMethod::Tcp {
                                port,
                                state: PortState::Refused,
                            },
                        )?,
                        Err(e) if offline(&e) => (),
                        Err(e) => return Err(e),
                    }
                }
                batch.push(LocalCheck { ip, echo, tcp });
            }
            let until = self.deadline(options.timeout)?;
            let final_batch = peers.peek().is_none();
            loop {
                let mut events = vec![Interest::read(&mdns), Interest::read(&ssdp)];
                for c in &batch {
                    if let Some(e) = &c.echo {
                        events.push(Interest::read(&e.socket));
                    }
                    if let Some(s) = &c.tcp {
                        events.push(Interest::stream(s, true));
                    }
                }
                let pending = events.len() > 2 && Instant::now() < until;
                if !pending && (!final_batch || Instant::now() >= listen) {
                    break;
                }
                self.poll(&mut events, if pending { until } else { listen })?;
                for (i, s, via) in [
                    (0, &mdns, DiscoveryMethod::Mdns),
                    (1, &ssdp, DiscoveryMethod::Ssdp),
                ] {
                    if events[i].ready() {
                        if let Some(ip) = service_reply(s, i == 0)? {
                            observe(ip, via)?;
                        }
                    }
                }
                let mut idx = 2;
                for c in &mut batch {
                    if let Some(e) = &c.echo {
                        if events[idx].ready() {
                            match e.received() {
                                Ok(true) => {
                                    observe(c.ip, DiscoveryMethod::Icmp)?;
                                    c.echo = None;
                                }
                                Ok(false) => (),
                                Err(err) if offline(&err) => c.echo = None,
                                Err(err) => return Err(err),
                            }
                        }
                        idx += 1;
                    }
                    if let Some(s) = &c.tcp {
                        if events[idx].ready() {
                            let state = match s.take_error()? {
                                None => Some(PortState::Open),
                                Some(e) if e.kind() == ErrorKind::ConnectionRefused => {
                                    Some(PortState::Refused)
                                }
                                Some(e) if offline(&e) => None,
                                Some(e) => return Err(e),
                            };
                            if let (Some(state), Some(port)) = (state, options.tcp_port) {
                                observe(c.ip, DiscoveryMethod::Tcp { port, state })?;
                            }
                            c.tcp = None;
                        }
                        idx += 1;
                    }
                }
                if Instant::now() >= until {
                    batch.clear();
                }
            }
        }
        Ok(devices.into_values().collect())
    }
}
fn offline(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::TimedOut
    ) || matches!(e.raw_os_error(), Some(13 | 105)) // EACCES: a broadcast address inside
                                                    // a wider prefix. ENOBUFS: neighbor table full.
}
