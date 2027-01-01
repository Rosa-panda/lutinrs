//! Isolated default-network observation and private loopback acceptance.
use core::{
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};
use lutin_android_bridge::raw::{
    android::{DefaultNetworkClose, DefaultNetworkRegistration},
    Env, Error, NativeMethod,
};
use std::{
    sync::{Condvar, Mutex},
    time::Duration,
};

static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/network-delivery.dex"));
static STARTED: AtomicBool = AtomicBool::new(false);
static DELIVERY: Mutex<Delivery> = Mutex::new(Delivery::Closed);
static NOTIFY: Condvar = Condvar::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delivery {
    Closed,
    AwaitingNetwork,
    AwaitingCapabilities,
    AwaitingPolicy,
    Received,
    Invalid,
}

struct CloseOnExit;
impl Drop for CloseOnExit {
    fn drop(&mut self) {
        // This only fences callback acceptance; never invokes Java.
        if let Ok(mut delivery) = DELIVERY.lock() {
            *delivery = Delivery::Closed;
        }
    }
}

extern "system" fn available(_: *mut c_void, _: *mut c_void, network: *mut c_void) {
    if let Ok(mut delivery) = DELIVERY.lock() {
        if *delivery == Delivery::AwaitingNetwork {
            *delivery = if network.is_null() {
                Delivery::Invalid
            } else {
                Delivery::AwaitingCapabilities
            };
            NOTIFY.notify_one();
        }
    }
}

extern "system" fn capabilities(
    raw: *mut c_void,
    _: *mut c_void,
    network: *mut c_void,
    caps: *mut c_void,
) {
    if !matches!(
        DELIVERY.lock().as_deref(),
        Ok(Delivery::AwaitingCapabilities)
    ) {
        return;
    }
    // Android passed this frame and the live payload from the newly
    // registered default callback. Read only its coarse public flags.
    // Do not acquire a Rust lock across a JNI call.
    let valid = match (NonNull::new(network), NonNull::new(caps)) {
        (Some(_), Some(caps)) => match unsafe { Env::from_raw(raw) } {
            Ok(env) => match unsafe { env.network_availability_from_callback(caps) } {
                Ok(_) => true,
                Err(_) => {
                    // This probe controls the native exception boundary.
                    let _ = env.discard_pending_exception();
                    false
                }
            },
            Err(_) => false,
        },
        _ => false,
    };
    if let Ok(mut delivery) = DELIVERY.lock() {
        if *delivery == Delivery::AwaitingCapabilities {
            *delivery = if valid {
                Delivery::AwaitingPolicy
            } else {
                Delivery::Invalid
            };
            NOTIFY.notify_one();
        }
    }
}

extern "system" fn policy(_: *mut c_void, _: *mut c_void, network: *mut c_void, blocked: u8) {
    if let Ok(mut delivery) = DELIVERY.lock() {
        if *delivery == Delivery::AwaitingPolicy {
            *delivery = if network.is_null() || blocked > 1 {
                Delivery::Invalid
            } else {
                Delivery::Received
            };
            NOTIFY.notify_one();
        }
    }
}

extern "system" fn lost(_: *mut c_void, _: *mut c_void, _: *mut c_void) {
    if let Ok(mut delivery) = DELIVERY.lock() {
        if matches!(
            *delivery,
            Delivery::AwaitingCapabilities | Delivery::AwaitingPolicy
        ) {
            *delivery = Delivery::AwaitingNetwork;
        }
    }
}

fn target_function(function: *mut c_void) -> Result<NonNull<c_void>, Error> {
    NonNull::new(function).ok_or(Error::NullResult("network fixture JNI function"))
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_observe(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    loader: *mut c_void,
) -> i32 {
    if STARTED.swap(true, Ordering::AcqRel) {
        return 2;
    }
    let run = || -> Result<i32, Error> {
        // SAFETY: self-target instrumentation supplies its own JNI frame,
        // live Context and application ClassLoader. Runs off Android's
        // main and connectivity Handler threads.
        let env = unsafe { Env::from_raw(raw) }?;
        let vm = env.java_vm()?;
        let context = NonNull::new(context).ok_or(Error::NullResult("probe Context"))?;
        let loader = NonNull::new(loader).ok_or(Error::NullResult("probe ClassLoader"))?;
        let class = unsafe {
            env.load_embedded_dex_class(
                Some(loader),
                DEX,
                c"dev.lutinrs.runnable.NetworkDeliveryCallback",
            )
        }?;
        let available = NativeMethod::new(
            c"onAvailable",
            c"(Landroid/net/Network;)V",
            target_function(available as *mut c_void)?,
        );
        let capabilities = NativeMethod::new(
            c"onCapabilitiesChanged",
            c"(Landroid/net/Network;Landroid/net/NetworkCapabilities;)V",
            target_function(capabilities as *mut c_void)?,
        );
        let lost = NativeMethod::new(
            c"onLost",
            c"(Landroid/net/Network;)V",
            target_function(lost as *mut c_void)?,
        );
        let policy = NativeMethod::new(
            c"onBlockedStatusChanged",
            c"(Landroid/net/Network;Z)V",
            target_function(policy as *mut c_void)?,
        );
        let (Some(available), Some(capabilities), Some(lost), Some(policy)) =
            (available, capabilities, lost, policy)
        else {
            return Ok(3);
        };
        // SAFETY: this class has exact native methods generated by this build;
        // process-static functions match JNI and are never rebound.
        unsafe { class.register_natives(&[available, capabilities, lost, policy]) }?;
        let callback = unsafe { class.construct_no_args() }?;
        let callback_ref = NonNull::new(callback.as_raw()).ok_or(Error::NullResult("callback"))?;
        let guard = CloseOnExit;
        {
            let Ok(mut state) = DELIVERY.lock() else {
                return Ok(4);
            };
            *state = Delivery::AwaitingNetwork;
        }
        // Android may deliver immediately. Already armed, with no mutex held.
        let mut token =
            match unsafe { vm.register_app_default_network(&env, context, callback_ref) }? {
                DefaultNetworkRegistration::Registered(token) => token,
                DefaultNetworkRegistration::PermissionUnavailable(_) => return Ok(5),
                DefaultNetworkRegistration::WrongCallbackType => return Ok(6),
                DefaultNetworkRegistration::Uncertain {
                    mut subscription, ..
                } => {
                    // This is a disposable test boundary; the status reports
                    // failure. Explicitly consume the fixture exception and make
                    // one cleanup attempt with the original callback object.
                    drop(guard);
                    env.discard_pending_exception()?;
                    let _ = subscription.unregister(&env)?;
                    return Ok(7);
                }
            };
        let observed = DELIVERY.lock().ok().and_then(|state| {
            NOTIFY
                .wait_timeout_while(state, Duration::from_secs(15), |state| {
                    matches!(
                        *state,
                        Delivery::AwaitingNetwork
                            | Delivery::AwaitingCapabilities
                            | Delivery::AwaitingPolicy
                    )
                })
                .ok()
                .map(|(state, _)| *state)
        });
        // Disarm before Android cleanup, and do not hold the callback mutex
        // over unregister. Late delivery must not overwrite this result.
        drop(guard);
        let close = token.unregister(&env)?;
        if close != DefaultNetworkClose::Unregistered {
            return Ok(8);
        }
        Ok(match observed {
            Some(Delivery::Received) => 0,
            Some(Delivery::AwaitingNetwork) => 9,
            Some(Delivery::AwaitingCapabilities) => 10,
            Some(Delivery::AwaitingPolicy) => 12,
            _ => 11,
        })
    };
    run().unwrap_or(1)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifySocketBinding(
    raw: *mut c_void,
    _: *mut c_void,
    network: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::AppSocketNetwork;
    use std::{
        fs::File,
        net::{Ipv4Addr, UdpSocket},
        os::fd::AsFd,
    };
    let Some(network) = NonNull::new(network) else {
        return 1;
    };
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return 2;
    };
    // The instrumentation supplies its own active Network on a live frame.
    let Ok(binding) = (unsafe { env.app_socket_network(network) }) else {
        return 3;
    };
    // Bind only to a local unspecified address and ephemeral port. No peer,
    // DNS, packet transmission, listening server, or process route change.
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return 4;
    };
    let Ok(address) = socket.local_addr() else {
        return 5;
    };
    if socket.peer_addr().is_ok() || binding.bind_unconnected(socket.as_fd()).is_err() {
        return 6;
    }
    if AppSocketNetwork::clear_unconnected_binding(socket.as_fd()).is_err()
        || socket.local_addr().ok() != Some(address)
        || socket.peer_addr().is_ok()
    {
        return 7;
    }
    let Ok(file) = File::open("/dev/null") else {
        return 8;
    };
    if binding.bind_unconnected(file.as_fd()).is_ok() || file.metadata().is_err() {
        return 9;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateDatagramTimestamp(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    use lutin_android_bridge::native::{
        ConnectedUdpBatchSender, DatagramBatchWait, DatagramParts, DatagramQueueDrops,
        DatagramSendWait, DatagramStamp, NativeEventCounter, ReceivedDatagram, TimestampedUdp,
    };
    use std::os::fd::AsRawFd;
    #[link(name = "c")]
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, len: u32) -> i32;
    }
    use std::{net::{Ipv4Addr, UdpSocket}, time::{Duration, Instant}};
    // Both peers are bound by this same disposable app, to loopback only.
    // No LAN endpoint, unspecified address, DNS or external routing is used.
    let result = (|| -> Result<(), u8> {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| 1)?;
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| 2)?;
        let red = receiver.local_addr().map_err(|_| 3)?;
        let blue = sender.local_addr().map_err(|_| 4)?;
        if !red.ip().is_loopback() || !blue.ip().is_loopback() { return Err(5); }
        receiver.connect(blue).map_err(|_| 6)?;
        sender.connect(red).map_err(|_| 7)?;
        let size = 4096_i32;
        // SAFETY: exact socket option ABI on this same disposable private
        // endpoint. This never resizes a real application socket.
        if unsafe { setsockopt(receiver.as_raw_fd(), 1, 8, core::ptr::from_ref(&size).cast(), 4) } != 0 {
            return Err(17);
        }
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| 8)?;
        receiver.enable_queue_drop_count().map_err(|_| 18)?;
        let mut storage = [0_u8; 3];
        if receiver.try_receive(&mut storage).map_err(|_| 9)?.is_some() { return Err(10); }
        if sender.send(b"udp").map_err(|_| 11)? != 3 { return Err(12); }
        let deadline = Instant::now() + Duration::from_millis(900);
        let packet = loop {
            if let Some(packet) = receiver.try_receive(&mut storage).map_err(|_| 13)? { break packet; }
            if Instant::now() >= deadline { return Err(14); }
            std::thread::sleep(Duration::from_millis(2));
        };
        if storage != *b"udp" || packet.copied != 3 || packet.payload_truncated { return Err(15); }
        if !matches!(packet.stamp, DatagramStamp::Realtime(stamp) if stamp.seconds > 0) { return Err(16); }
        for _ in 0..64 { sender.send(&[0; 64]).map_err(|_| 19)?; }
        for _ in 0..64 {
            if receiver.try_receive(&mut storage).map_err(|_| 20)?.is_none() { break; }
        }
        sender.send(b"end").map_err(|_| 21)?;
        let end = Instant::now() + Duration::from_millis(900);
        let packet = loop {
            if let Some(packet) = receiver.try_receive(&mut storage).map_err(|_| 22)? { break packet; }
            if Instant::now() >= end { return Err(23); }
            std::thread::sleep(Duration::from_millis(2));
        };
        if storage != *b"end" || packet.copied != 3 || packet.payload_truncated
            || !matches!(packet.stamp, DatagramStamp::Realtime(_))
            || !matches!(packet.queue_drops, DatagramQueueDrops::Cumulative(n) if n > 0)
        {
            return Err(24);
        }
        // Reuse the timestamped receiver's own socket for a reply before
        // handing the opposite endpoint to the separate send-only wrapper.
        let reply = [DatagramParts { header: b"a", payload: b"ck" }];
        let mut send_cancel = NativeEventCounter::new().map_err(|_| 57)?;
        let one_send = core::num::NonZeroU64::MIN;
        send_cancel.sender().map_err(|_| 57)?.notify(one_send).map_err(|_| 57)?;
        if receiver.wait_send_batch(&reply, Duration::ZERO, &send_cancel).map_err(|_| 58)?
            != DatagramSendWait::Cancelled
            || lutin_android_bridge::native::next_udp_datagram_size(&sender).map_err(|_| 58)?.is_some()
            || send_cancel.try_take().map_err(|_| 59)? != Some(one_send)
        {
            return Err(59);
        }
        if !matches!(receiver.wait_send_batch(&reply, Duration::from_millis(900), &send_cancel)
            .map_err(|_| 34)?, DatagramSendWait::Accepted(n) if n.get() == 1)
        {
            return Err(35);
        }
        sender.set_read_timeout(Some(Duration::from_millis(900))).map_err(|_| 36)?;
        let mut echo = [0_u8; 4];
        let echoed = sender.recv(&mut echo).map_err(|_| 37)?;
        if echoed != 3 || &echo[..3] != b"ack" { return Err(38); }
        let mut sender = ConnectedUdpBatchSender::new(sender).map_err(|_| 25)?;
        let parts = [
            DatagramParts { header: b"w", payload: b"ide" },
            DatagramParts { header: b"", payload: b"" },
            DatagramParts { header: b"o", payload: b"k" },
        ];
        if sender.try_send_batch(&parts).map_err(|_| 28)? != 3 { return Err(29); }
        let (mut a, mut b, mut c, mut d) = ([0_u8; 2], [0_u8; 2], [0_u8; 2], [0x77_u8; 2]);
        let mut cancel = NativeEventCounter::new().map_err(|_| 41)?;
        let mut reports = [Some(packet); 4];
        let unchanged = reports;
        let one = core::num::NonZeroU64::MIN;
        cancel.sender().map_err(|_| 42)?.notify(one).map_err(|_| 42)?;
        if receiver.wait_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports,
            Duration::ZERO, &cancel).map_err(|_| 43)? != DatagramBatchWait::Cancelled
            || reports != unchanged || a != [0; 2] || b != [0; 2] || c != [0; 2] || d != [0x77; 2]
            || cancel.try_take().map_err(|_| 44)? != Some(one)
        {
            return Err(45);
        }
        let batch = receiver.wait_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports,
            Duration::from_millis(900), &cancel).map_err(|_| 26)?;
        if !matches!(batch, DatagramBatchWait::Received(n) if n.get() == 3) || a != *b"wi" || c != *b"ok" || d != [0x77; 2]
            || !matches!(reports[0], Some(p) if p.payload_truncated && p.copied == 2 && matches!(p.stamp, DatagramStamp::Realtime(_)))
            || !matches!(reports[1], Some(p) if !p.payload_truncated && p.copied == 0)
            || !matches!(reports[2], Some(p) if !p.payload_truncated && p.copied == 2)
            || reports[3].is_some()
        {
            return Err(27);
        }

        let unchanged = reports;
        if receiver.wait_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports,
            Duration::ZERO, &cancel).map_err(|_| 46)? != DatagramBatchWait::TimedOut
            || reports != unchanged || a != *b"wi" || c != *b"ok"
        {
            return Err(47);
        }

        use lutin_android_bridge::native::{RealtimeClockSample, TimerClock};
        let outer_before = TimerClock::Monotonic.now().map_err(|_| 49)?;
        let before = RealtimeClockSample::sample(Duration::from_millis(100)).map_err(|_| 49)?;
        if sender.try_send_batch(&[parts[2]]).map_err(|_| 50)? != 1 {
            return Err(50);
        }
        if !matches!(receiver.wait_receive_batch(&mut [&mut a], &mut reports[..1],
            Duration::from_millis(900), &cancel).map_err(|_| 51)?,
            DatagramBatchWait::Received(n) if n.get() == 1)
        {
            return Err(51);
        }
        let Some(ReceivedDatagram { stamp: DatagramStamp::Realtime(stamp), .. }) = reports[0] else {
            return Err(52);
        };
        let after = RealtimeClockSample::sample(Duration::from_millis(100)).map_err(|_| 53)?;
        let outer_after = TimerClock::Monotonic.now().map_err(|_| 53)?;
        let interval = before.datagram_to_monotonic(after, stamp, Duration::from_secs(1))
            .map_err(|_| 54)?;
        if interval.earliest < outer_before || interval.latest > outer_after
            || interval.earliest > interval.latest || a != *b"ok" {
            return Err(55);
        }

        // The oversized middle datagram never enters the loopback queue.
        // Only the prefix is accepted, and the later datagram stays unsent.
        let oversized = vec![0_u8; 65_536];
        let invalid = DatagramParts { header: b"", payload: &oversized };
        if !matches!(sender.wait_send_batch(&[parts[2], invalid, parts[0]], Duration::from_millis(900),
            &send_cancel).map_err(|_| 30)?, DatagramSendWait::Accepted(n) if n.get() == 1)
            || sender.try_send_batch(&[invalid]).is_ok()
        {
            return Err(31);
        }
        if receiver.try_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports).map_err(|_| 32)? != 1
            || a != *b"ok" || !matches!(reports[0], Some(p) if p.copied == 2 && !p.payload_truncated)
            || reports[1..].iter().any(Option::is_some)
        {
            return Err(33);
        }

        Ok(())
    })();
    result.err().map_or(0, i32::from)
}

// Force a small receive window on a separate private test connection. The
// listener supplies that limit before the TCP handshake; never set defaults.
fn verify_private_send_timers() -> std::io::Result<()> {
    use lutin_android_bridge::native::tcp_transport_info;
    use std::{
        io::{self, Write},
        net::{Ipv4Addr, TcpListener, TcpStream},
        os::fd::AsRawFd,
        time::{Duration, Instant},
    };
    unsafe extern "C" {
        fn setsockopt(
            fd: i32, level: i32, option: i32, value: *const core::ffi::c_void, length: u32,
        ) -> i32;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let receive_bytes = 4096_i32;
    // SAFETY: the private listener is live; Bionic reads one int-sized SO_RCVBUF value.
    if unsafe { setsockopt(listener.as_raw_fd(), 1, 8, (&receive_bytes as *const i32).cast(), 4) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut sender =
        TcpStream::connect_timeout(&listener.local_addr()?, Duration::from_secs(1))?;
    let (_receiver, _) = listener.accept()?;
    sender.set_nonblocking(true)?;
    let before = tcp_transport_info(&sender)?;
    if before.receive_window_limited != Some(Duration::ZERO) {
        return Err(io::Error::other("idle sender already has receive-window time"));
    }
    let mut accepted = 0;
    let burst = [0x51; 16 * 1024];
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if accepted < 512 * 1024 {
            match sender.write(&burst[..burst.len().min(512 * 1024 - accepted)]) {
                Ok(n) => accepted += n,
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => (),
                Err(e) => return Err(e),
            }
        }
        let now = tcp_transport_info(&sender)?;
        if let (Some(busy), Some(receive), Some(send)) = (
            now.busy_sending, now.receive_window_limited, now.send_buffer_limited,
        ) {
            if accepted != 0 && !receive.is_zero() && busy >= receive.saturating_add(send) {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(io::Error::other("no bounded receive-window time observed"))
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateTcpInfo(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    use lutin_android_bridge::native::{
        set_tcp_keepalive, set_tcp_notsent_low_watermark, set_tcp_user_timeout, tcp_keepalive,
        tcp_notsent_low_watermark, tcp_queue_depth, tcp_socket_buffer_limits, tcp_socket_memory, tcp_transport_info,
        tcp_user_timeout, NativeEventCounter, TcpInqRead, TcpInqReader, TcpInqWait, TcpKeepalive,
        TcpKeepaliveOption, TcpReceiveQueueHint,
    };
    use std::num::NonZeroU32;
    use std::{io::{Read, Write}, net::{Ipv4Addr, TcpListener, TcpStream}, time::Duration};
    let result = (|| -> Result<(), u8> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| 1)?;
        let address = listener.local_addr().map_err(|_| 2)?;
        if !address.ip().is_loopback() { return Err(3); }
        let timeout = Duration::from_secs(1);
        let mut sender = TcpStream::connect_timeout(&address, timeout).map_err(|_| 4)?;
        let (mut receiver, peer) = listener.accept().map_err(|_| 5)?;
        if !peer.ip().is_loopback() { return Err(6); }
        sender.set_write_timeout(Some(timeout)).map_err(|_| 7)?;
        receiver.set_read_timeout(Some(timeout)).map_err(|_| 8)?;
        let before = tcp_transport_info(&receiver).map_err(|_| 9)?;
        if before.state != 1 || before.congestion_window_segments == 0 { return Err(10); }
        sender.write_all(b"tcp-info").map_err(|_| 11)?;
        let mut data = [0_u8; 8];
        receiver.read_exact(&mut data).map_err(|_| 12)?;
        let after = tcp_transport_info(&receiver).map_err(|_| 13)?;
        if data != *b"tcp-info" || before.bytes_received.zip(after.bytes_received)
            .and_then(|(before, after)| after.checked_sub(before)) != Some(8)
        {
            return Err(14);
        }
        let alias = sender.try_clone().map_err(|_| 15)?;
        let policy = Some(Duration::from_millis(2_375));
        set_tcp_user_timeout(&sender, policy).map_err(|_| 16)?;
        if tcp_user_timeout(&alias).map_err(|_| 17)? != policy
            || tcp_user_timeout(&receiver).map_err(|_| 18)?.is_some()
        {
            return Err(19);
        }
        set_tcp_user_timeout(&sender, None).map_err(|_| 20)?;
        if tcp_user_timeout(&alias).map_err(|_| 21)?.is_some() { return Err(22); }
        if tcp_notsent_low_watermark(&sender).map_err(|_| 23)?.is_some() { return Err(24); }
        for bytes in [4096, 0x8000_0000] {
            let override_bytes = NonZeroU32::new(bytes);
            set_tcp_notsent_low_watermark(&sender, override_bytes).map_err(|_| 25)?;
            if tcp_notsent_low_watermark(&alias).map_err(|_| 26)? != override_bytes
                || tcp_notsent_low_watermark(&receiver).map_err(|_| 27)?.is_some()
            {
                return Err(28);
            }
        }
        set_tcp_notsent_low_watermark(&sender, None).map_err(|_| 29)?;
        if tcp_notsent_low_watermark(&alias).map_err(|_| 30)?.is_some() { return Err(31); }
        let before = tcp_keepalive(&sender).map_err(|_| 32)?;
        let peer_before = tcp_keepalive(&receiver).map_err(|_| 33)?;
        let probes = NonZeroU32::new(7).ok_or(34)?;
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Idle(Duration::from_secs(37)))
            .map_err(|_| 35)?;
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Interval(Duration::from_secs(9)))
            .map_err(|_| 36)?;
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Probes(probes)).map_err(|_| 37)?;
        let expected = TcpKeepalive {
            enabled: before.enabled,
            idle: Duration::from_secs(37), interval: Duration::from_secs(9), probes,
        };
        if tcp_keepalive(&alias).map_err(|_| 38)? != expected { return Err(39); }
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Enabled(!before.enabled)).map_err(|_| 40)?;
        if tcp_keepalive(&alias).map_err(|_| 41)? != (TcpKeepalive { enabled: !before.enabled, ..expected })
            || tcp_keepalive(&receiver).map_err(|_| 42)? != peer_before
        {
            return Err(43);
        }
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Enabled(before.enabled)).map_err(|_| 44)?;
        for stream in [&sender, &receiver] {
            let memory = tcp_socket_memory(stream).map_err(|_| 45)?;
            let limits = tcp_socket_buffer_limits(stream).map_err(|_| 46)?;
            if memory.receive_limit_bytes != limits.receive_bytes.get()
                || memory.send_limit_bytes != limits.send_bytes.get()
            {
                return Err(47);
            }
        }



        if tcp_queue_depth(&receiver).map_err(|_| 48)?.readable_payload_bytes != 0 {
            return Err(49);
        }
        sender.write_all(b"q").map_err(|_| 50)?;
        let mut byte = [0];
        if receiver.peek(&mut byte).map_err(|_| 51)? != 1
            || tcp_queue_depth(&receiver).map_err(|_| 52)?.readable_payload_bytes != 1
        {
            return Err(54);
        }
        // Prior fixture bytes can still be awaiting ACK. Verify the ABI
        // query itself, not asynchronous TCP acknowledgement timing.
        let _sender_observation = tcp_queue_depth(&sender).map_err(|_| 53)?;
        receiver.read_exact(&mut byte).map_err(|_| 55)?;
        if byte != *b"q" || tcp_queue_depth(&receiver).map_err(|_| 56)?.readable_payload_bytes != 0 {
            return Err(57);
        }
        sender.write_all(b"inq!?").map_err(|_| 58)?;
        let mut peeked = [0; 5];
        let deadline = std::time::Instant::now() + timeout;
        while receiver.peek(&mut peeked).map_err(|_| 59)? < peeked.len() {
            if std::time::Instant::now() >= deadline { return Err(60); }
            std::thread::yield_now();
        }
        let mut receive = TcpInqReader::new(receiver).map_err(|_| 61)?;
        use std::io::IoSliceMut;
        let mut data = [0_u8; 4];
        if !matches!(receive.try_read_vectored(&mut [IoSliceMut::new(&mut [])]), Err(error) if error.kind() == std::io::ErrorKind::InvalidInput) {
            return Err(69);
        }
        let first = receive.try_read(&mut data[..1]).map_err(|_| 62)?;
        let mut left = [0; 2];
        let mut right = [0, 0, 0x89];
        let mut cancel = NativeEventCounter::new().map_err(|_| 71)?;
        let one = core::num::NonZeroU64::MIN;
        cancel.sender().map_err(|_| 72)?.notify(one).map_err(|_| 72)?;
        if receive.wait_read_vectored(&mut [
            IoSliceMut::new(&mut left), IoSliceMut::new(&mut right),
        ], Duration::ZERO, &cancel).map_err(|_| 73)? != TcpInqWait::Cancelled
            || left != [0; 2] || right != [0, 0, 0x89]
            || cancel.try_take().map_err(|_| 74)? != Some(one)
        {
            return Err(75);
        }
        let second = receive.wait_read_vectored(&mut [
            IoSliceMut::new(&mut left),
            IoSliceMut::new(&mut []),
            IoSliceMut::new(&mut right),
        ], timeout, &cancel).map_err(|_| 63)?;
        if !matches!(first, TcpInqRead::Data { copied, hint: TcpReceiveQueueHint::Kernel(4) } if copied.get() == 1)
            || !matches!(second, TcpInqWait::Data { copied, hint: TcpReceiveQueueHint::Kernel(0) } if copied.get() == 4)
            || data[0] != b'i' || left != *b"nq" || right != [b'!', b'?', 0x89]
            || receive.try_read(&mut data).map_err(|_| 64)? != TcpInqRead::WouldBlock
        {
            return Err(65);
        }
        sender.shutdown(std::net::Shutdown::Write).map_err(|_| 66)?;
        if receive.wait_read_vectored(&mut [IoSliceMut::new(&mut data)], timeout, &cancel)
            .map_err(|_| 67)? != TcpInqWait::EndOfStream
        {
            return Err(68);
        }
        log::info!("LutinRS verified scatter TCP INQ preserves trailing destination and separate EOF");
        verify_private_send_timers().map_err(|error| {
            log::warn!("LutinRS private TCP send timer validation failed: {error}");
            70
        })?;
        Ok(())
    })();
    result.err().map_or(0, i32::from)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateUdpPeek(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    use lutin_android_bridge::native::next_udp_datagram_size;
    use std::{net::{Ipv4Addr, UdpSocket}, time::Duration};
    let check = || -> Result<(), u8> {
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| 1)?;
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| 2)?;
        sender.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.connect(sender.local_addr().map_err(|_| 5)?).map_err(|_| 6)?;
        receiver.set_read_timeout(Some(Duration::from_secs(1))).map_err(|_| 7)?;
        let mut bytes = [0_u8; 8];
        if next_udp_datagram_size(&receiver).map_err(|_| 8)?.is_some() { return Err(9); }
        sender.send(&[]).map_err(|_| 10)?;
        if receiver.peek(&mut bytes).map_err(|_| 11)? != 0
            || next_udp_datagram_size(&receiver).map_err(|_| 12)? != Some(0)
            || receiver.recv(&mut bytes).map_err(|_| 13)? != 0
        {
            return Err(14);
        }
        sender.send(b"size").map_err(|_| 15)?;
        if receiver.peek(&mut bytes[..1]).map_err(|_| 16)? != 1
            || next_udp_datagram_size(&receiver).map_err(|_| 17)? != Some(4)
            || next_udp_datagram_size(&receiver).map_err(|_| 18)? != Some(4)
            || receiver.recv(&mut bytes).map_err(|_| 19)? != 4
            || &bytes[..4] != b"size"
            || next_udp_datagram_size(&receiver).map_err(|_| 20)?.is_some()
        {
            return Err(21);
        }
        Ok(())
    };
    check().err().map_or(0, i32::from)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateUdpPathMtu(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{connected_udp_path_mtu, UdpPathFamily};
    use std::net::UdpSocket;
    let check = || -> Result<(), i32> {
        for (address, family) in [("127.0.0.1:0", UdpPathFamily::Ipv4), ("[::1]:0", UdpPathFamily::Ipv6)] {
            let sender = UdpSocket::bind(address).map_err(|_| 1)?;
            let receiver = UdpSocket::bind(address).map_err(|_| 2)?;
            if connected_udp_path_mtu(&sender).is_ok() { return Err(3); }
            sender.connect(receiver.local_addr().map_err(|_| 4)?).map_err(|_| 4)?;
            let mtu = connected_udp_path_mtu(&sender).map_err(|_| 5)?;
            if mtu.family() != family || !mtu.base_header_payload_ceiling().is_some_and(|n| n >= 3) {
                return Err(6);
            }
            receiver.set_read_timeout(Some(Duration::from_millis(350))).map_err(|_| 7)?;
            let mut label = [0_u8; 3];
            if sender.send(b"mtu").map_err(|_| 7)? != 3
                || receiver.recv(&mut label).map_err(|_| 7)? != 3
                || label != *b"mtu"
                || connected_udp_path_mtu(&sender).map_err(|_| 8)? != mtu
            {
                return Err(8);
            }
        }
        Ok(())
    };
    check().err().unwrap_or_default()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyMappedUdpPathMtu(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{connected_udp_path_mtu, UdpPathFamily};
    use std::net::{Ipv4Addr, SocketAddr, SocketAddrV6, UdpSocket};
    let check = || -> Result<(), i32> {
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let native = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        let mapped = UdpSocket::bind("[::ffff:127.0.0.1]:0").map_err(|_| 3)?;
        let peer = receiver.local_addr().map_err(|_| 4)?;
        let mapped_peer = SocketAddrV6::new(Ipv4Addr::LOCALHOST.to_ipv6_mapped(), peer.port(), 0, 0);
        native.connect(peer).map_err(|_| 5)?;
        mapped.connect(mapped_peer).map_err(|_| 6)?;
        if !matches!(mapped.peer_addr().map_err(|_| 7)?, SocketAddr::V6(addr) if addr.ip().to_ipv4_mapped() == Some(Ipv4Addr::LOCALHOST)) {
            return Err(7);
        }
        let expected = connected_udp_path_mtu(&native).map_err(|_| 8)?;
        let observed = connected_udp_path_mtu(&mapped).map_err(|_| 9)?;
        if observed.family() != UdpPathFamily::Ipv4 || observed != expected {
            return Err(10);
        }
        receiver.set_read_timeout(Some(Duration::from_millis(350))).map_err(|_| 11)?;
        let mut result = [0_u8; 2];
        if mapped.send(b"v4").map_err(|_| 11)? != 2
            || receiver.recv(&mut result).map_err(|_| 12)? != 2 || result != *b"v4"
        {
            return Err(12);
        }
        Ok(())
    };
    check().err().unwrap_or_default()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateSegmentedUdp(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use core::num::NonZeroU16;
    use std::{io::ErrorKind, net::UdpSocket, time::Duration};
    use lutin_android_bridge::native::{ConnectedUdpBatchSender, DatagramParts};
    let check = || -> Result<(), i32> {
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let native = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        native.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.set_read_timeout(Some(Duration::from_secs(1))).map_err(|_| 5)?;
        let mut sender = ConnectedUdpBatchSender::new(native).map_err(|_| 6)?;
        let segment = NonZeroU16::new(3).ok_or(7)?;
        if !matches!(sender.try_send_segmented(b"bad", segment), Err(e) if e.kind() == ErrorKind::InvalidInput) {
            return Err(8);
        }
        if sender.try_send_segmented(b"abcXYZ12", segment).map_err(|_| 9)?.map(|n| n.get()) != Some(3) {
            return Err(10);
        }
        let mut bytes = [0_u8; 16];
        for packet in [b"abc".as_slice(), b"XYZ".as_slice(), b"12".as_slice()] {
            let read = receiver.recv(&mut bytes).map_err(|_| 11)?;
            if &bytes[..read] != packet { return Err(12); }
        }
        if sender.try_send_batch(&[DatagramParts { header: b"one", payload: b"piece" }])
            .map_err(|_| 13)? != 1
        {
            return Err(14);
        }
        let read = receiver.recv(&mut bytes).map_err(|_| 15)?;
        if &bytes[..read] != b"onepiece" { return Err(16); }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateSegmentedScatter(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use std::{io::ErrorKind, net::UdpSocket, time::Duration};
    use lutin_android_bridge::native::{ConnectedUdpBatchSender, DatagramParts};
    let check = || -> Result<(), i32> {
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let native = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        native.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.set_read_timeout(Some(Duration::from_secs(1))).map_err(|_| 5)?;
        let mut sender = ConnectedUdpBatchSender::new(native).map_err(|_| 6)?;
        let packets = [
            DatagramParts { header: b"a", payload: b"bc" },
            DatagramParts { header: b"XY", payload: b"Z" },
            DatagramParts { header: b"", payload: b"12" },
        ];
        let invalid = [packets[0], packets[2], packets[1]];
        if !matches!(sender.try_send_segmented_batch(&invalid), Err(e) if e.kind() == ErrorKind::InvalidInput) {
            return Err(7);
        }
        if sender.try_send_segmented_batch(&packets).map_err(|_| 8)?.map(|n| n.get()) != Some(3) {
            return Err(9);
        }
        let mut bytes = [0_u8; 16];
        for expected in [b"abc".as_slice(), b"XYZ".as_slice(), b"12".as_slice()] {
            let count = receiver.recv(&mut bytes).map_err(|_| 10)?;
            if &bytes[..count] != expected { return Err(11); }
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateSegmentedWait(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use std::{net::UdpSocket, time::Duration};
    use core::num::NonZeroU64;
    use lutin_android_bridge::native::{
        next_udp_datagram_size, ConnectedUdpBatchSender, DatagramParts, DatagramSendWait, NativeEventCounter,
    };
    let check = || -> Result<(), i32> {
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let native = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        native.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.set_read_timeout(Some(Duration::from_secs(1))).map_err(|_| 5)?;
        let mut sender = ConnectedUdpBatchSender::new(native).map_err(|_| 6)?;
        let mut cancel = NativeEventCounter::new().map_err(|_| 7)?;
        cancel.sender().map_err(|_| 8)?.notify(NonZeroU64::MIN).map_err(|_| 9)?;
        let packets = [
            DatagramParts { header: b"o", payload: b"ne" },
            DatagramParts { header: b"", payload: b"ok" },
        ];
        if sender.wait_send_segmented_batch(&packets, Duration::ZERO, &cancel).map_err(|_| 10)?
            != DatagramSendWait::Cancelled
            || next_udp_datagram_size(&receiver).map_err(|_| 11)?.is_some()
            || cancel.try_take().map_err(|_| 12)? != Some(NonZeroU64::MIN)
        {
            return Err(13);
        }
        if !matches!(sender.wait_send_segmented_batch(&packets, Duration::from_millis(900), &cancel)
            .map_err(|_| 14)?, DatagramSendWait::Accepted(n) if n.get() == 2)
        {
            return Err(15);
        }
        let mut data = [0_u8; 8];
        for expected in [b"one".as_slice(), b"ok".as_slice()] {
            let count = receiver.recv(&mut data).map_err(|_| 16)?;
            if &data[..count] != expected { return Err(17); }
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyUdpGroAdmission(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use std::{io::ErrorKind, net::UdpSocket, os::fd::AsRawFd};
    use lutin_android_bridge::native::TimestampedUdp;
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
        fn getsockopt(fd: i32, level: i32, option: i32, value: *mut c_void, length: *mut u32) -> i32;
    }
    let check = || -> Result<(), i32> {
        let peer = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let socket = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        socket.connect(peer.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        let set = |socket: &UdpSocket, value: i32| {
            unsafe { setsockopt(socket.as_raw_fd(), 17, 104, core::ptr::from_ref(&value).cast(), 4) }
        };
        let get = |socket: &UdpSocket, level: i32, option: i32| {
            let mut value = -1_i32;
            let mut length = 4_u32;
            let status = unsafe {
                getsockopt(socket.as_raw_fd(), level, option, core::ptr::from_mut(&mut value).cast(), &mut length)
            };
            (status == 0 && length == 4).then_some(value)
        };
        if set(&socket, 1) != 0 { return Err(5); }
        let Err((socket, error)) = TimestampedUdp::new(socket) else { return Err(6) };
        if error.kind() != ErrorKind::InvalidInput || get(&socket, 17, 104) != Some(1)
            || get(&socket, 1, 64) != Some(0)
        {
            return Err(7);
        }
        if set(&socket, 0) != 0 || TimestampedUdp::new(socket).is_err() { return Err(8); }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateIpv4Ingress(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use std::{net::{Ipv4Addr, UdpSocket}, time::{Duration, Instant}};
    use lutin_android_bridge::native::{DatagramStamp, Ipv4DatagramIngress, TimestampedUdp};
    let check = || -> Result<(), i32> {
        let sender = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        sender.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.connect(sender.local_addr().map_err(|_| 5)?).map_err(|_| 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| 7)?;
        receiver.enable_ipv4_packet_info().map_err(|_| 8)?;
        let mut bytes = [0x6d_u8; 8];
        if receiver.try_receive_with_ipv4_info(&mut bytes).map_err(|_| 9)?.is_some() { return Err(10); }
        sender.send(b"info").map_err(|_| 11)?;
        let deadline = Instant::now() + Duration::from_secs(1);
        let receipt = loop {
            if let Some(receipt) = receiver.try_receive_with_ipv4_info(&mut bytes).map_err(|_| 12)? { break receipt; }
            if Instant::now() >= deadline { return Err(13); }
            std::thread::sleep(Duration::from_millis(1));
        };
        let Ipv4DatagramIngress::Present(info) = receipt.ingress else { return Err(14) };
        if info.local_address != Ipv4Addr::LOCALHOST || info.header_destination != Ipv4Addr::LOCALHOST
            || receipt.datagram.copied != 4 || receipt.datagram.payload_truncated
            || !matches!(receipt.datagram.stamp, DatagramStamp::Realtime(_)) || &bytes != b"infommmm"
        {
            return Err(15);
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateIpv6Ingress(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use std::{net::{Ipv6Addr, UdpSocket}, time::{Duration, Instant}};
    use lutin_android_bridge::native::{DatagramStamp, Ipv6DatagramIngress, TimestampedUdp};
    let check = || -> Result<(), i32> {
        let sender = UdpSocket::bind("[::1]:0").map_err(|_| 1)?;
        let receiver = UdpSocket::bind("[::1]:0").map_err(|_| 2)?;
        sender.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.connect(sender.local_addr().map_err(|_| 5)?).map_err(|_| 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| 7)?;
        receiver.enable_ipv6_packet_info().map_err(|_| 8)?;
        let mut bytes = [0x6d_u8; 8];
        if receiver.try_receive_with_ipv6_info(&mut bytes).map_err(|_| 9)?.is_some() { return Err(10); }
        sender.send(b"info").map_err(|_| 11)?;
        let deadline = Instant::now() + Duration::from_secs(1);
        let receipt = loop {
            if let Some(receipt) = receiver.try_receive_with_ipv6_info(&mut bytes).map_err(|_| 12)? { break receipt; }
            if Instant::now() >= deadline { return Err(13); }
            std::thread::sleep(Duration::from_millis(1));
        };
        let Ipv6DatagramIngress::Present(info) = receipt.ingress else { return Err(14) };
        if info.header_destination != Ipv6Addr::LOCALHOST
            || receipt.datagram.copied != 4 || receipt.datagram.payload_truncated
            || !matches!(receipt.datagram.stamp, DatagramStamp::Realtime(_)) || &bytes != b"infommmm"
        {
            return Err(15);
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateHopLimit(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{DatagramHopLimit, DatagramStamp, TimestampedUdp};
    use std::{net::UdpSocket, os::fd::AsRawFd, time::{Duration, Instant}};

    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    }

    let check = |ipv6: bool, base: i32| -> Result<(), i32> {
        let addr = if ipv6 { "[::1]:0" } else { "127.0.0.1:0" };
        let sender = UdpSocket::bind(addr).map_err(|_| base + 1)?;
        let receiver = UdpSocket::bind(addr).map_err(|_| base + 2)?;
        sender.connect(receiver.local_addr().map_err(|_| base + 3)?).map_err(|_| base + 4)?;
        receiver.connect(sender.local_addr().map_err(|_| base + 5)?).map_err(|_| base + 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| base + 7)?;
        let mut bytes = [0x6d_u8; 8];
        if receiver.try_receive_with_hop_limit(&mut bytes).map_err(|_| base + 8)?.is_some() {
            return Err(base + 9);
        }
        let mut read = |receiver: &mut TimestampedUdp| {
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                if let Some(receipt) = receiver.try_receive_with_hop_limit(&mut bytes)
                    .map_err(|_| base + 10)?
                {
                    if receipt.datagram.copied != 4 || receipt.datagram.payload_truncated
                        || !matches!(receipt.datagram.stamp, DatagramStamp::Realtime(_))
                        || &bytes != b"hop!mmmm"
                    {
                        return Err(base + 11);
                    }
                    return Ok(receipt.hop_limit);
                }
                if Instant::now() >= deadline { return Err(base + 12); }
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        sender.send(b"hop!").map_err(|_| base + 13)?;
        if read(&mut receiver)? != DatagramHopLimit::Absent { return Err(base + 14); }
        receiver.enable_hop_limit().map_err(|_| base + 15)?;
        receiver.enable_queue_drop_count().map_err(|_| base + 16)?;
        if ipv6 {
            receiver.enable_ipv6_packet_info().map_err(|_| base + 17)?;
        } else {
            receiver.enable_ipv4_packet_info().map_err(|_| base + 17)?;
        }
        for expected in [37_u8, 113] {
            if ipv6 {
                let outgoing = i32::from(expected);
                // SAFETY: public IPV6_UNICAST_HOPS int option on this live IPv6 fixture socket only.
                let result = unsafe {
                    setsockopt(sender.as_raw_fd(), 41, 16, core::ptr::from_ref(&outgoing).cast(), 4)
                };
                if result != 0 { return Err(base + 18); }
            } else {
                sender.set_ttl(u32::from(expected)).map_err(|_| base + 18)?;
            }
            sender.send(b"hop!").map_err(|_| base + 19)?;
            let expected = if ipv6 {
                DatagramHopLimit::Ipv6HopLimit(expected)
            } else {
                DatagramHopLimit::Ipv4Ttl(expected)
            };
            if read(&mut receiver)? != expected { return Err(base + 20); }
        }
        Ok(())
    };

    check(false, 0).and_then(|()| check(true, 20)).err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateIpBatch(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{
        DatagramBatchWait, DatagramHopLimit, DatagramPacketInfo, DatagramStamp, NativeEventCounter, TimestampedUdp,
    };
    use std::{net::{Ipv4Addr, UdpSocket}, num::NonZeroU64, time::Duration};

    let check = || -> Result<(), i32> {
        let sender = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        sender.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.connect(sender.local_addr().map_err(|_| 5)?).map_err(|_| 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| 7)?;
        receiver.enable_ipv4_packet_info().map_err(|_| 8)?;
        receiver.enable_hop_limit().map_err(|_| 9)?;
        sender.set_ttl(33).map_err(|_| 10)?;
        sender.send(b"abc").map_err(|_| 11)?;
        sender.set_ttl(211).map_err(|_| 12)?;
        sender.send(&[]).map_err(|_| 13)?;
        let (mut a, mut b, mut c) = ([0x6d; 2], [0x6d; 4], [0x6d; 4]);
        let mut reports = [None; 3];
        let count = receiver.try_receive_ip_batch(&mut [&mut a, &mut b, &mut c], &mut reports)
            .map_err(|_| 14)?;
        if count != 2 || a != *b"ab" || b != *b"mmmm" || c != *b"mmmm" || reports[2].is_some() {
            return Err(15);
        }
        let (Some(a), Some(b)) = (reports[0], reports[1]) else { return Err(16) };
        for report in [a, b] {
            if !matches!(report.packet_info, DatagramPacketInfo::Ipv4(p) if p.header_destination == Ipv4Addr::LOCALHOST)
                || !matches!(report.datagram.stamp, DatagramStamp::Realtime(_))
            {
                return Err(17);
            }
        }
        if a.hop_limit != DatagramHopLimit::Ipv4Ttl(33) || b.hop_limit != DatagramHopLimit::Ipv4Ttl(211)
            || a.datagram.copied != 2 || !a.datagram.payload_truncated
            || b.datagram.copied != 0 || b.datagram.payload_truncated
        {
            return Err(18);
        }

        let mut cancel = NativeEventCounter::new().map_err(|_| 19)?;
        let mut next = [0x55_u8; 3];
        let mut receipts = [Some(a)];
        sender.set_ttl(83).map_err(|_| 20)?;
        sender.send(b"ok").map_err(|_| 21)?;
        let one = NonZeroU64::MIN;
        cancel.sender().map_err(|_| 22)?.notify(one).map_err(|_| 23)?;
        let stopped = receiver.wait_receive_ip_batch(&mut [&mut next], &mut receipts, Duration::ZERO, &cancel)
            .map_err(|_| 24)?;
        if stopped != DatagramBatchWait::Cancelled || next != [0x55; 3] || receipts != [Some(a)]
            || cancel.try_take().map_err(|_| 25)? != Some(one)
        {
            return Err(26);
        }
        let resumed = receiver.wait_receive_ip_batch(&mut [&mut next], &mut receipts, Duration::from_secs(1), &cancel)
            .map_err(|_| 27)?;
        if !matches!(resumed, DatagramBatchWait::Received(n) if n.get() == 1) || next != *b"okU"
            || !matches!(receipts[0], Some(p) if p.hop_limit == DatagramHopLimit::Ipv4Ttl(83)
                && matches!(p.packet_info, DatagramPacketInfo::Ipv4(info) if info.header_destination == Ipv4Addr::LOCALHOST)
                && matches!(p.datagram.stamp, DatagramStamp::Realtime(_)) && p.datagram.copied == 2)
        {
            return Err(28);
        }
        let unchanged = receipts;
        if receiver.wait_receive_ip_batch(&mut [&mut next], &mut receipts, Duration::ZERO, &cancel)
            .map_err(|_| 29)? != DatagramBatchWait::TimedOut || next != *b"okU" || receipts != unchanged
        {
            return Err(30);
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateUdpBufferLimit(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{DatagramStamp, TimestampedUdp};
    use std::{io, net::UdpSocket, num::NonZeroU32, time::{Duration, Instant}};
    let check = || -> Result<(), i32> {
        let sender = UdpSocket::bind("127.0.0.1:0").map_err(|_| 1)?;
        let receiver = UdpSocket::bind("127.0.0.1:0").map_err(|_| 2)?;
        sender.connect(receiver.local_addr().map_err(|_| 3)?).map_err(|_| 4)?;
        receiver.connect(sender.local_addr().map_err(|_| 5)?).map_err(|_| 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| 7)?;
        let before = receiver.receive_buffer_limit().map_err(|_| 8)?;
        let rejected = receiver.request_receive_buffer(NonZeroU32::MAX);
        if !matches!(rejected, Err(e) if e.kind() == io::ErrorKind::InvalidInput)
            || receiver.receive_buffer_limit().map_err(|_| 9)? != before
        {
            return Err(10);
        }
        let request = NonZeroU32::new(8192).ok_or(11)?;
        receiver.request_receive_buffer(request).map_err(|_| 11)?;
        // API 35 emulator's default rmem_max is above this fixture request.
        // The production API never assumes that a given device has this capacity.
        if receiver.receive_buffer_limit().map_err(|_| 12)?.get() != request.get() * 2 {
            return Err(13);
        }
        sender.send(b"ok").map_err(|_| 14)?;
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut bytes = [0x42_u8; 3];
        let receipt = loop {
            if let Some(r) = receiver.try_receive(&mut bytes).map_err(|_| 15)? { break r; }
            if Instant::now() >= deadline { return Err(16); }
            std::thread::sleep(Duration::from_millis(1));
        };
        if receipt.copied != 2 || receipt.payload_truncated
            || !matches!(receipt.stamp, DatagramStamp::Realtime(_)) || bytes != *b"okB"
        {
            return Err(17);
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateUdpTrafficClass(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{DatagramEcn, DatagramStamp, DatagramTrafficClass, TimestampedUdp};
    use std::{net::UdpSocket, os::fd::AsRawFd, time::{Duration, Instant}};
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    }
    let check = |ipv6: bool, base: i32| -> Result<(), i32> {
        let address = if ipv6 { "[::1]:0" } else { "127.0.0.1:0" };
        let sender = UdpSocket::bind(address).map_err(|_| base + 1)?;
        let receiver = UdpSocket::bind(address).map_err(|_| base + 2)?;
        sender.connect(receiver.local_addr().map_err(|_| base + 3)?).map_err(|_| base + 4)?;
        receiver.connect(sender.local_addr().map_err(|_| base + 5)?).map_err(|_| base + 6)?;
        let mut receiver = TimestampedUdp::new(receiver).map_err(|_| base + 7)?;
        let mut bytes = [0x42_u8; 3];
        let mut read = |receiver: &mut TimestampedUdp| {
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                if let Some(receipt) = receiver.try_receive_with_traffic_class(&mut bytes).map_err(|_| base + 8)? {
                    if receipt.datagram.copied != 2 || receipt.datagram.payload_truncated
                        || !matches!(receipt.datagram.stamp, DatagramStamp::Realtime(_))
                        || bytes != *b"okB"
                    {
                        return Err(base + 9);
                    }
                    return Ok(receipt.traffic_class);
                }
                if Instant::now() >= deadline { return Err(base + 10); }
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        sender.send(b"ok").map_err(|_| base + 11)?;
        if read(&mut receiver)? != DatagramTrafficClass::Absent { return Err(base + 12); }
        receiver.enable_traffic_class().map_err(|_| base + 13)?;
        receiver.enable_hop_limit().map_err(|_| base + 14)?;
        receiver.enable_queue_drop_count().map_err(|_| base + 15)?;
        let (level, option) = if ipv6 {
            receiver.enable_ipv6_packet_info().map_err(|_| base + 16)?;
            (41, 67)
        } else {
            receiver.enable_ipv4_packet_info().map_err(|_| base + 16)?;
            (0, 1)
        };
        for (raw, ecn) in [(0x2a_u8, DatagramEcn::Ect0), (0xb3, DatagramEcn::CongestionExperienced)] {
            let input = i32::from(raw);
            // SAFETY: public integer TOS/TCLASS option on this isolated loopback sender only.
            if unsafe { setsockopt(sender.as_raw_fd(), level, option, core::ptr::from_ref(&input).cast(), 4) } != 0 {
                return Err(base + 17);
            }
            sender.send(b"ok").map_err(|_| base + 18)?;
            let marking = read(&mut receiver)?;
            let expected = if ipv6 { DatagramTrafficClass::Ipv6(raw) } else { DatagramTrafficClass::Ipv4(raw) };
            if marking != expected || marking.dscp() != Some(raw >> 2) || marking.ecn() != Some(ecn) {
                return Err(base + 19);
            }
        }
        Ok(())
    };
    check(false, 0).and_then(|()| check(true, 20)).err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_currentLinkMtu(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{AppDefaultNetworkLinkMtu, AppLinkMtu};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -90; };
    match unsafe { env.app_default_network_link_mtu(context) } {
        Ok(AppDefaultNetworkLinkMtu::NoDefaultNetwork) => -1,
        Ok(AppDefaultNetworkLinkMtu::LinkPropertiesUnavailable) => -2,
        Ok(AppDefaultNetworkLinkMtu::PermissionUnavailable(_)) => -3,
        Ok(AppDefaultNetworkLinkMtu::Observed(AppLinkMtu::SystemDefault)) => 0,
        Ok(AppDefaultNetworkLinkMtu::Observed(AppLinkMtu::Explicit(mtu))) => mtu.get() as i32,
        Err(_) => -91,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_linkMtuFromProperties(
    raw: *mut c_void, _: *mut c_void, properties: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{AppLinkMtu, AppLinkMtuError};
    let (Ok(env), Some(properties)) = (unsafe { Env::from_raw(raw) }, NonNull::new(properties))
    else { return -90; };
    match unsafe { env.network_link_mtu_from_properties(properties) } {
        Ok(AppLinkMtu::SystemDefault) => 0,
        Ok(AppLinkMtu::Explicit(mtu)) => mtu.get() as i32,
        Err(AppLinkMtuError::Bridge(Error::UnexpectedJavaType(_))) => -4,
        Err(_) => -91,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_NetworkDeliveryProbe_verifyPrivateIpv4ErrorQueue(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{Ipv4UdpErrorOrigin, Ipv4UdpErrorQueue};
    use std::{net::{Ipv4Addr, UdpSocket}, time::{Duration, Instant}};
    let run = || -> std::io::Result<i32> {
        let held_port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let closed = held_port.local_addr()?;
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        sender.connect(closed)?;
        let mut queue = Ipv4UdpErrorQueue::enable(sender).map_err(|(_, error)| error)?;
        if queue.try_take()?.is_some() { return Ok(1); }
        drop(held_port);
        if queue.socket().send(b"fixture")? != 7 { return Ok(2); }
        let deadline = Instant::now() + Duration::from_secs(1);
        let error = loop {
            if let Some(error) = queue.try_take()? { break error; }
            if Instant::now() >= deadline { return Ok(3); }
            std::thread::sleep(Duration::from_millis(2));
        };
        // Linux/Bionic ECONNREFUSED and IPv4 ICMP destination/port unreachable.
        if error.errno.get() != 111 || error.origin != Ipv4UdpErrorOrigin::Icmp
            || error.kind != 3 || error.code != 3 || queue.try_take()?.is_some()
        {
            return Ok(4);
        }

        // Return to normal traffic on the exact same app-owned connected socket.
        let receiver = UdpSocket::bind(closed)?;
        if receiver.send_to(b"ok", queue.socket().local_addr()?)? != 2 { return Ok(5); }
        queue.socket().set_read_timeout(Some(Duration::from_millis(500)))?;
        let mut buf = [0_u8; 4];
        if queue.socket().recv(&mut buf)? != 2 || &buf[..2] != b"ok"
            || queue.try_take()?.is_some()
        {
            return Ok(6);
        }
        Ok(0)
    };
    run().unwrap_or(7)
}
