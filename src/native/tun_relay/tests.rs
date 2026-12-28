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
