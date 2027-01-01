use super::*;
use std::{net::TcpListener, os::unix::net::UnixDatagram};

#[test]
fn fragment_order_and_overlaps() {
    for (src, dst) in [("192.0.2.7", "192.0.2.9"), ("2001:db8::7", "2001:db8::9")] {
        let src = src.parse().unwrap();
        let dst = dst.parse().unwrap();
        let head = ip::wrap(src, dst, 17, b"12345678abcdefgh", 77, Some((0, true)));
        let tail = ip::wrap(src, dst, 17, b"xyz", 77, Some((16, false)));
        let bad = ip::wrap(src, dst, 17, b"01234567890", 77, Some((8, false)));
        let now = Instant::now();
        let mut parts = Fragments::default();
        let mut add = |p: &[u8]| parts.add(Ip::parse(p).unwrap(), now).1;
        assert!(add(&head).is_none());
        assert!(add(&bad).is_none());
        assert!(add(&tail).is_none());
        assert_eq!(add(&head).unwrap(), b"12345678abcdefghxyz");
    }
}

/// No TUN privileges required: a datagram pair preserves the packet boundary.
/// Test an out-of-order FIN across wraparound and a retransmitted overlap.
#[test]
fn tcp_reassembly_across_wrap_and_half_close() {
    let (phone, relay) = UnixDatagram::pair().unwrap();
    let (tx, _rx) = sync_channel(16);
    let mut out = Output {
        tun: File::from(OwnedFd::from(relay)),
        mtu: 1500,
        tx,
        report: RelayReport::default(),
        pending: VecDeque::new(),
        fragment_id: 0,
        flow: 4,
        fatal: None,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let k = Key {
        protocol: 6,
        local: "127.0.0.1:4000".parse().unwrap(),
        remote: server.local_addr().unwrap(),
    };
    let stream = TcpStream::connect(k.remote).unwrap();
    stream.set_nonblocking(true).unwrap();
    let (mut upstream, _) = server.accept().unwrap();
    upstream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let make = |seq: u32, flags: u8, data: &[u8]| {
        let mut b = vec![0; 20];
        b[4..8].copy_from_slice(&seq.to_be_bytes());
        b[8..12].copy_from_slice(&101u32.to_be_bytes());
        b[12] = 0x50;
        b[13] = flags;
        b[14..16].copy_from_slice(&8192u16.to_be_bytes());
        b.extend_from_slice(data);
        b
    };
    let now = Instant::now();
    let syn = make(u32::MAX - 3, 2, &[]);
    let mut tcp = Tcp::new(stream, k, &Segment::parse(&syn).unwrap(), 100, now, 1500);
    tcp.ready(OUT, now, &mut out, &mut [0; 256]).unwrap();
    phone
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let mut buf = [0; 256];
    let n = phone.recv(&mut buf).unwrap();
    let reply = Ip::parse(&buf[..n]).unwrap();
    assert!(reply.valid());
    assert_eq!(reply.body[13], 0x12);
    for b in [
        make(u32::MAX - 2, 16, b""),
        make(1, 17, b"ef"),
        make(u32::MAX - 2, 16, b"abc"),
        make(u32::MAX, 16, b"cd"),
    ] {
        assert!(tcp
            .input(&Segment::parse(&b).unwrap(), now, &mut out)
            .unwrap());
    }
    let mut received = Vec::new();
    upstream.read_to_end(&mut received).unwrap();
    assert_eq!(received, b"abcdef");
    upstream.shutdown(std::net::Shutdown::Write).unwrap();
    tcp.ready(IN, now, &mut out, &mut buf).unwrap();
    let mut ack = make(4, 16, b"");
    ack[8..12].copy_from_slice(&102u32.to_be_bytes());
    tcp.input(&Segment::parse(&ack).unwrap(), now, &mut out)
        .unwrap();
    assert!(tcp.socket.is_none());
    assert!(tcp.tick(now, &mut out));
    assert!(!tcp.tick(now + Duration::from_secs(61), &mut out));
}

/// A panicking `RelayHost` callback fails only its own flow: the policy and
/// protection workers survive, and observer panics end up in the report.
#[test]
fn panicking_callbacks_fail_only_their_flow() {
    use std::sync::atomic::AtomicUsize;
    struct Crashy {
        protects: AtomicUsize,
    }
    impl RelayHost for Crashy {
        fn protect(&self, _: BorrowedFd<'_>) -> bool {
            if self.protects.fetch_add(1, Ordering::AcqRel) < 3 {
                panic!("protect boom");
            }
            true
        }
        fn route(&self, flow: FlowInfo) -> Route {
            if flow.remote.port() == 1 {
                panic!("route boom");
            }
            Route::Forward
        }
        fn packet(&self, _: bool, _: &[u8], _: FlowInfo) {
            panic!("packet boom");
        }
    }
    let (phone, relay) = UnixDatagram::pair().unwrap();
    phone
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let stop = Arc::new(StopSignal::new().unwrap());
    let host = Arc::new(Crashy {
        protects: AtomicUsize::new(0),
    });
    let running = {
        let stop = stop.clone();
        thread::spawn(move || TunRelay::run(OwnedFd::from(relay), 1500, host, stop))
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let local: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let syn = |from: u16, to: u16| {
        let mut b = vec![0; 20];
        b[0..2].copy_from_slice(&from.to_be_bytes());
        b[2..4].copy_from_slice(&to.to_be_bytes());
        b[4..8].copy_from_slice(&1000u32.to_be_bytes());
        b[12] = 0x50;
        b[13] = 2;
        b[14..16].copy_from_slice(&8192u16.to_be_bytes());
        let k = Key {
            protocol: 6,
            local: SocketAddr::new(local, from),
            remote: SocketAddr::new(local, to),
        };
        ip::seal(k, &mut b);
        ip::wrap(local, local, 6, &b, u32::from(from), None)
    };
    let answer = |from: u16, to: u16| {
        phone.send(&syn(from, to)).unwrap();
        let mut buf = [0; 1500];
        let n = phone.recv(&mut buf).unwrap();
        Ip::parse(&buf[..n]).unwrap().body[13]
    };
    let port = server.local_addr().unwrap().port();
    // More panics than policy workers (4), then more than protectors (2).
    for i in 0..6 {
        assert_ne!(answer(40000 + i, 1) & 4, 0, "RST for a panicking route");
    }
    for i in 0..3 {
        assert_ne!(answer(41000 + i, port) & 4, 0, "RST for a panicking protect");
    }
    // Both pools still work.
    assert_eq!(answer(42000, port), 0x12, "SYN-ACK once the host behaves");
    stop.stop();
    let report = running.join().unwrap().unwrap();
    assert_eq!(report.rejected, 9);
    let why = report.last_error.unwrap();
    assert!(why.contains("RelayHost::packet callback panicked: packet boom"), "{why}");
}

/// `connect_to` moves only the network socket: a datagram the app sent to
/// port 53 reaches another server, and the reply still comes from port 53.
#[test]
fn connect_to_redirects_the_socket_but_not_the_flow() {
    struct Redirect {
        to: SocketAddr,
    }
    impl RelayHost for Redirect {
        fn protect(&self, _: BorrowedFd<'_>) -> bool {
            true
        }
        fn connect_to(&self, flow: FlowInfo) -> SocketAddr {
            if flow.remote.port() == 53 {
                self.to
            } else {
                flow.remote
            }
        }
    }
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let (phone, relay) = UnixDatagram::pair().unwrap();
    phone
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let stop = Arc::new(StopSignal::new().unwrap());
    let host = Arc::new(Redirect {
        to: server.local_addr().unwrap(),
    });
    let running = {
        let stop = stop.clone();
        thread::spawn(move || TunRelay::run(OwnedFd::from(relay), 1500, host, stop))
    };
    let local: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let k = Key {
        protocol: 17,
        local: SocketAddr::new(local, 40053),
        remote: SocketAddr::new(local, 53),
    };
    let mut b = vec![0; 8];
    b[0..2].copy_from_slice(&40053u16.to_be_bytes());
    b[2..4].copy_from_slice(&53u16.to_be_bytes());
    b.extend_from_slice(b"query");
    let len = b.len() as u16;
    b[4..6].copy_from_slice(&len.to_be_bytes());
    ip::seal(k, &mut b);
    phone.send(&ip::wrap(local, local, 17, &b, 1, None)).unwrap();
    let mut buf = [0; 1500];
    let (n, from) = server.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"query");
    server.send_to(b"answer", from).unwrap();
    let n = phone.recv(&mut buf).unwrap();
    let reply = Ip::parse(&buf[..n]).unwrap();
    assert_eq!(u16_at(reply.body, 0), 53, "the app sees the address it asked");
    assert_eq!(u16_at(reply.body, 2), 40053);
    assert_eq!(&reply.body[8..], b"answer");
    stop.stop();
    running.join().unwrap().unwrap();
}
