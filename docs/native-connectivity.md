# Android default network callbacks

The explicit API-24+ `Vm::register_app_default_network` pairs Android's
default callback registration with `DefaultNetworkSubscription::unregister`.
The VM-owned token pins the original manager and initialized callback across
frames, and checks that an unregistering environment belongs to the same VM.
A local error before dispatch is retryable; a throwing dispatch returns an
uncertain result, and unregister is not automatically repeated. Retain the
token even when registration is uncertain and explicitly close it at the
app's lifecycle boundary; the Rust token's destructor only drops JNI
references. Deliver callbacks to the app's own generation-scoped receiver.
Queued Rust deliveries may outlive unregister and must be discarded when
closing that generation. Use a fresh callback object for a new registration.

`Env::network_availability_from_callback` uses only Android's supplied
capability object; never synchronously ask the manager for the current
network from a callback. The
[AOSP implementation](https://android.googlesource.com/platform/frameworks/base/+/android10-release/core/java/android/net/ConnectivityManager.java)
pairs a callback object with its request, dispatches on the framework's
handler, and implements explicit unregister. Host CheckJNI exercises
original-object pairing across attachments, permission/type denial and both
exception-after-effect cases using local stubs. The permission-free ART
fixture checks descriptors and permission refusal; it does not register a real
subscription or use the network. Capability parsing is covered by the
CheckJNI fixture, not by real callback delivery yet.


`default_network_callback_class` builds an app-owned concrete class with the
framework constructor and three exact overrides. Load this trusted DEX using
the app loader as parent, register the native ABIs before exposing the object,
then call `LocalClass::construct_no_args`. Never use `AllocObject` here:
the public framework class constructor must establish its own lifecycle state.
The generated class does not load a native library. Reject old generations in
the Rust receiver; JNI methods must never unwind or hold a mutable receiver
borrow across Android calls. The ART fixture constructs the class and checks
synthetic virtual dispatch. It does not constitute real framework delivery.

`DefaultNetworkTracker` changes state only for the active registration
generation. It retains at most one opaque network reference and uses
[Android's Network equality](https://android.googlesource.com/platform/prebuilts/fullsdk/sources/+/refs/heads/androidx-core-telecom-release/android-35/android/net/Network.java)
rather than JNI object identity: parcel delivery may create distinct Java
wrappers for the same logical network. Discard old capabilities or losses
when a new default arrives; do not log or expose the network's identifier.
The host test covers equal-but-distinct objects, replacements, duplicate
flags, old losses, and teardown while work is queued. The tracker consumes
ordered callbacks; if the app forwards them to a worker, maintain that order
within each registration.


A separate API 35 CI probe has only `ACCESS_NETWORK_STATE` and self-targeted
instrumentation. It loads the Rust-generated callback, registers from an
instrumentation thread, waits up to 15 seconds for a real default-network
callback and parses Android's capabilities payload. It fences fixture
delivery before an explicit unregister. It never opens a socket, changes
routes, fetches a network ID, or requests `INTERNET`. The ordinary test APK
still validates permission denial. Test evidence covers delivery and successful
unregister, not the absence of every callback already queued by Android.

The packaging check rejects any additional permission or app component and
checks the exact self-target instrumentation, signature and 16 KiB entry
alignment before the CLI smoke job installs it on its own emulator.

### App policy is separate from capabilities (API 29+)

Opt into the fourth native override with
`default_network_policy_callback_class`; the baseline three-method DEX is
unchanged. Register `onBlockedStatusChanged(Network, boolean)` using
`(Landroid/net/Network;Z)V`. Feed it to the same ordered
`DefaultNetworkTracker` to get a separate app-policy snapshot. Replacement,
loss or close resets that value. Stale defaults, superseded registration
generations and repeated values are ignored. An unreported policy is
distinct from an explicit not-blocked event, and neither implies actual
reachability. The bridge neither toggles policy nor sends traffic.

References: [Android NetworkCallback API](https://developer.android.com/reference/android/net/ConnectivityManager.NetworkCallback#onBlockedStatusChanged(android.net.Network,%20boolean))
and [Android 35 ConnectivityManager](https://android.googlesource.com/platform/prebuilts/fullsdk/sources/+/dc3f885ebe8ddc75bd9cf2d567eef4d1ed433a09/android-35/android/net/ConnectivityManager.java).
The disposable permission-limited ART callback requires a real policy
notification and original-object unregister, without changing system settings.
Host CheckJNI tests coalescing, equal JNI parcel wrappers and stale events.

### Software ingress times for app-owned UDP

`TimestampedUdp` wraps an application-supplied connected UDP socket.
It requests only the time64 `SO_TIMESTAMPNS_NEW` per-socket software
receive timestamp. Setting up timestamped receive does not open or
connect a socket, change network policy, inspect a foreign socket, or
send any data. The option is shared by
descriptor aliases; do not use a second reader or modifier on that socket.
Nonblocking receive writes directly to the caller's payload buffer. An
empty received datagram, a would-block result, payload truncation, and
missing/truncated/malformed timestamp metadata remain distinct.

The reported time is kernel `CLOCK_REALTIME`, not a monotonic clock, media
timestamp, remote sender time, or network latency measurement. The old
32-bit timestamp ABI is not silently used if the option is unavailable.
See the [Linux kernel timestamping contract](https://docs.kernel.org/networking/timestamping.html#so-timestampns-also-so-timestampns-old-and-so-timestampns-new)
and [Android bionic socket UAPI](https://android.googlesource.com/platform/bionic/+/7123abff5170eea24a895e673562815a11fa53ca/libc/kernel/uapi/asm-generic/socket.h).
Host tests exercise an actual private loopback pair. No external traffic
is required. The Android ABI check is distinct from runtime socket permission
or platform support.

The Android instrumentation uses the existing socket-enabled test APK only.
It also binds both peers to the same app's IPv4 loopback and sends three
synthetic bytes; the regular observer APK still has no socket permission
and sends nothing. Neither test talks to a remote host.

`enable_queue_drop_count` opts that same socket in to Linux
`SO_RXQ_OVFL`. A present record reports the wrapping cumulative kernel
receive-queue count attached to this datagram. An absent record is not
a confirmed zero, and a locally truncated payload is separate from
a kernel queue drop. This is not an estimate of end-to-end packet loss.
See [Android common kernel ancillary dispatch](https://android.googlesource.com/kernel/common/+/e095493091e850d5292ad01d8fbf5cde1d89ac53/net/socket.c).
The host fixture fills and drains only its two private loopback endpoints
to validate the genuine kernel record alongside the time64 timestamp.
The corresponding Android socket fixture uses a bounded 4 KiB of
generated payload sent only within its own loopback pair. It does not
saturate any external interface or observe a different application's
queue.

The bounded `try_receive_batch` drains at most eight ready datagrams
with one nonblocking Bionic/Linux `recvmmsg` call. Payload writes
directly into disjoint caller buffers; fixed stack storage supplies a
different control area for each datagram. No timeout layout or internal
heap allocation is needed. Only the returned prefix contains valid
reports and zero received packets is distinct from one empty packet.
A packet's payload or control truncation does not transfer to another
packet. See [Bionic's recvmmsg ABI](https://android.googlesource.com/platform/bionic/+/refs/heads/android13-frc-conscrypt-release/libc/bionic/recvmsg.cpp)
and [the kernel nonblocking receive loop](https://android.googlesource.com/kernel/common/+/refs/heads/android12-5.10/net/socket.c).
This reduces native calls for queued bursts; no latency or throughput
benchmark is claimed.

### Destination and TTL in one receive batch

For a connected native IPv4 socket, opt into destination and interface
metadata with `enable_ipv4_packet_info()`. For native IPv6 use
`enable_ipv6_packet_info()`; IPv4-mapped sockets are not accepted by
those options. Opt into the received IPv4 TTL or IPv6 hop limit separately
with `enable_hop_limit()`. These are receive options on the caller's
socket, not route or outgoing TTL settings.

```rust,no_run
use lutin_android_bridge::native::TimestampedUdp;
use std::{io, net::UdpSocket};

fn receive_ready(socket: UdpSocket) -> io::Result<usize> {
    let mut receiver = TimestampedUdp::new(socket).map_err(|(_, error)| error)?;
    receiver.enable_ipv4_packet_info()?;
    receiver.enable_hop_limit()?;

    let mut first = [0_u8; 2048];
    let mut second = [0_u8; 2048];
    let mut reports = [None; 2];
    let n = receiver.try_receive_ip_batch(&mut [&mut first, &mut second], &mut reports)?;
    for (slot, report) in reports[..n].iter().enumerate() {
        if let Some(report) = report {
            println!("slot {slot}: {:?} {:?}", report.packet_info, report.hop_limit);
        }
    }
    Ok(n)
}
```

`try_receive_ip_batch` uses one nonblocking `recvmmsg` for one through
eight destinations and publishes reports only for received slots. An empty
packet still gets a report; an empty queue gets none. Payload truncation and
control truncation are separate. Optional metadata can be absent, truncated,
or invalid without losing the already copied bytes. TTL and hop limit are
received header fields, not a count of traversed routers.

The reference layouts follow the [Linux IPv4 control-message writer](https://github.com/torvalds/linux/blob/v6.6/net/ipv4/ip_sockglue.c)
and the [Linux IPv6 control-message writer](https://github.com/torvalds/linux/blob/v6.6/net/ipv6/datagram.c).
The NDK check covers native header width and control alignment across four
ABIs; loopback exercises data/metadata ordering, not real-network throughput.

`wait_receive_ip_batch` applies the same per-slot metadata on a worker's
bounded wait. Simultaneous cancellation consumes neither the datagram nor
the cancellation signal, and a timeout preserves existing bytes and
reports. Clear the app-owned cancellation signal explicitly before
trying again; do not wait on the UI thread.

### Request and inspect the app's UDP receive-buffer policy

`request_receive_buffer` sets normal `SO_RCVBUF` on the supplied
app socket. It does not bypass Linux limits, alter sysctls, or use the
privileged force option. `receive_buffer_limit` reads the effective
Linux socket memory accounting separately: bookkeeping, minimums,
and clamping mean it is not the payload byte budget and it is not
the current queue depth. The source is the
[Linux v6.6 ordinary socket option implementation](https://github.com/torvalds/linux/blob/v6.6/net/core/sock.c).

### Read the delivered traffic class and ECN bits

`enable_traffic_class` opts into the ordinary receive option on a native
IPv4 or IPv6 socket, without applying outgoing packet markings or any
network policy. `try_receive_with_traffic_class` returns the exact octet
with the same payload and timestamp. IPv4 uses the one-byte TOS control
message; IPv6 uses the native integer traffic-class message. Absent,
malformed and truncated controls are not treated as zero.

The typed ECN field is only the two on-wire bits defined by
[RFC 3168](https://www.rfc-editor.org/rfc/rfc3168#section-5). It is not a
congestion or throughput measurement. The NDK fixture checks the full
ancillary-buffer budget and Android loops back only disposable packets.

### Connected, bounded scatter/gather send

`ConnectedUdpBatchSender` accepts an already-connected, application-owned
UDP socket. It offers at most eight datagrams in one `sendmmsg` call.
Each datagram can carry a fixed header and a borrowed payload without first
joining them in a Rust buffer. This does not eliminate the kernel's copy.
The same send operation is available directly on an existing
`TimestampedUdp` for two-way traffic without cloning its descriptor.
A zero-length message is valid. No endpoint is selected by the bridge.
The wrapper does not change the descriptor's nonblocking mode.

Only the accepted prefix may have entered the local stack. Callers should
reoffer only the suffix; a nonempty prefix can mask a later error. Nothing
here confirms delivery. Use it with ordinary UDP datagram settings, not
UDP corking or segmentation that intentionally changes message boundaries.
The host and socket-enabled Android fixtures are private loopback only.
They check exact message boundaries and the accepted prefix by following a
valid datagram with one that is larger than UDP permits. The observer APK
still does not need socket permission.

ABI: [Bionic Android 15 socket header](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/socket.h)
and NDK r27c checks for all four Android targets. Partial progress follows
[Linux sendmmsg(2)](https://man7.org/linux/man-pages/man2/sendmmsg.2.html)
and the [Linux v6.12 native send loop](https://github.com/torvalds/linux/blob/v6.12/net/socket.c).

### App-owned TCP transport snapshot

The same `tcp_transport_info` read also exposes `busy_sending`,
`receive_window_limited`, and `send_buffer_limited`. These are Linux
TCP elapsed-time counters in microseconds, not bytes, latency, or network
throughput. The busy timer includes both limited categories. A field
missing from an older kernel's returned prefix stays `None`; a present
zero stays zero. Compare observations of the same connection, not raw
lifetime totals across different sockets. The disposable Android probe
checks an initially idle private sender and an actual nonzero
receive-window-limited counter after bounded writes to a small-window
loopback peer. It does not induce a link fault or assert a transfer rate.

References: [Android Common Kernel 6.6 TCP UAPI](https://android.googlesource.com/kernel/common/+/refs/tags/android15-6.6-2026-01_r44/include/uapi/linux/tcp.h)
and [Android Common Kernel TCP timer accounting](https://android.googlesource.com/kernel/common/+/refs/tags/PSTEST-2026-01-27-android15-6.6/net/ipv4/tcp.c).

`tcp_transport_info` borrows an existing `TcpStream` and reads its
kernel counters with one `getsockopt(TCP_INFO)`. It sends no traffic
and does not alter the socket. The fixed-width UAPI prefix exposes
congestion window in segments, pending packets, and RTT estimates in
microseconds. The length copied by the kernel governs which extensions
are present. Missing bytes are not zero, and the kernel's missing
minimum RTT sentinel is not a 71-minute observation. Neither loopback
RTT nor bytes acknowledged indicates application latency or delivery.

NDK r27c checks every field offset across four Android ABIs. Linux v6.12
[UAPI fields](https://github.com/torvalds/linux/blob/v6.12/include/uapi/linux/tcp.h),
[kernel copy limit](https://github.com/torvalds/linux/blob/v6.12/net/ipv4/tcp.c#L4117-L4129)
and [minimum RTT contract](https://github.com/torvalds/linux/blob/v6.12/include/net/tcp.h#L744-L748)
are the source references. The host and socket-enabled ART fixtures send
a fixed synthetic message between two private loopback sockets and check
the exact receiver-counter delta. No external endpoint is used.

`set_tcp_user_timeout` is separate from the read-only snapshot. It sets
the local TCP policy on an existing app-owned stream, accepting only
positive whole milliseconds in the kernel's signed range. Passing `None`
restores kernel policy. `tcp_user_timeout` reads the configured option
back, not a countdown or the calculated default. Cloned handles share
the option; the opposite loopback endpoint remains unchanged. This is
neither an app request deadline nor a connect/idle timer. See
[Linux tcp(7)](https://man7.org/linux/man-pages/man7/tcp.7.html) and
[Linux v6.12 option dispatch](https://github.com/torvalds/linux/blob/v6.12/net/ipv4/tcp.c).
Tests confirm readback and reset; they do not induce packet loss or claim
deadline accuracy.

### App TCP unsent-bytes readiness policy

The typed `TCP_NOTSENT_LOWAT` getter and setter are limited to the
supplied app-owned TCP stream. A nonzero value overrides unsent-byte
write-readiness policy for that socket; `None` writes zero and restores
kernel inheritance. The getter reports the per-socket override and
preserves all 32 bits, not the inherited global value. The kernel
still considers queue space; this is neither a hard buffer cap nor an
assertion about application performance. Socket clones share the setting.
The isolated fixture verifies an ordinary value, the unsigned high bit,
independent peer and reset; it does not generate remote traffic or
measure backpressure or latency.

References: [Linux TCP readiness contract](https://www.kernel.org/doc/html/latest/networking/ip-sysctl.html#tcp-notsent-lowat)
and [Linux v6.6 TCP option ABI](https://raw.githubusercontent.com/torvalds/linux/v6.6/net/ipv4/tcp.c).

### App TCP keepalive

Read the effective socket settings or set one option (enable, delay,
interval, or probe count) at a time. Tuning the three numeric values does
not switch on keepalive. Whole seconds are required and the Linux v6.6
limits are enforced before calling the kernel. Linux may inherit settings
from the network namespace; readback does not claim to distinguish a
socket override from inherited settings. No global setting is changed.
The same-socket clone sees the change and the peer retains its own policy.
The loopback test checks option readback only, not probe transmission or
failure detection latency.

References: [Linux tcp(7)](https://man7.org/linux/man-pages/man7/tcp.7.html)
and [Linux v6.6 TCP option limits](https://raw.githubusercontent.com/torvalds/linux/v6.6/include/net/tcp.h).

### App TCP socket memory

`tcp_socket_memory` reads only the supplied TCP descriptor, without
sending traffic or changing kernel options. The parser reads only
complete kernel-returned words, requires the four base buffer fields,
and reports optional fields as absent rather than zero when the kernel
returns a shorter prefix. These are local kernel accounting values,
including overhead, not payload bytes or process RSS. The loopback
fixture compares the configured limits with the independent SO_RCVBUF
and SO_SNDBUF getters at both app endpoints. Those two getters are also
available as `tcp_socket_buffer_limits` if SO_MEMINFO is unavailable. The
fixture makes no throughput or latency claim.

References: [Linux v6.6 socket memory index ABI](https://raw.githubusercontent.com/torvalds/linux/v6.6/include/uapi/linux/sock_diag.h)
and [kernel SO_MEMINFO implementation](https://raw.githubusercontent.com/torvalds/linux/v6.6/net/core/sock.c).

### App TCP queue bytes without a read

`tcp_queue_depth` uses fixed socket ioctls on the supplied app-owned TCP
stream. Readable queue bytes are separate from SO_MEMINFO's kernel memory
accounting. Zero does not establish EOF. The send field reports
outstanding local sequence bytes, including unsent data, not remote
application acknowledgement. The two counters are read separately and
are only observations. The loopback fixture peeks at an arrived byte,
checks the queue without consuming it, then reads the same byte and
checks the queue again. It never connects to a third-party endpoint.

### Observe the next UDP payload length

`next_udp_datagram_size` uses Linux/Bionic `MSG_PEEK | MSG_TRUNC |
MSG_DONTWAIT` on an app-owned socket. It reads into one stack byte while
the kernel returns the complete datagram length. None is a currently
empty queue; Some(0) is a real queued zero-byte packet. The call does not
consume the datagram, return the sender address, or change blocking mode.
Serialize competing consumers if the size must describe the next read.
The private loopback fixture verifies both cases and the original data.

References: [recv(2)](https://man7.org/linux/man-pages/man2/recv.2.html),
[Linux v6.6 UDP receive path](https://raw.githubusercontent.com/torvalds/linux/v6.6/net/ipv4/udp.c),
and [Android 15 Bionic socket flags](https://raw.githubusercontent.com/aosp-mirror/platform_bionic/android-15.0.0_r1/libc/include/sys/socket.h).

### Read a connected UDP path's current packet ceiling

`connected_udp_path_mtu` reads the kernel's cached IP-layer MTU from
an app-owned connected IPv4 or IPv6 UDP socket. It sends no traffic,
changes no socket settings, and never exposes the peer address. The
caller must serialize reconnects. The timestamped and batch-send owners
can query the same socket through their `path_mtu` methods. For
IPv4-mapped IPv6 peers, the dual-stack socket uses the IPv4 path MTU
and IPv4 header budget even though the peer address is
represented by an IPv6 socket structure.
Results can change after routing changes; callers still handle send
errors independently. The optional base-header payload calculation
does not account for IP options, extension headers, encapsulation,
or IPv6 jumbograms. It is not a path probe, rate test, or delivery
guarantee.

Sources: [IPv4 IP_MTU](https://man7.org/linux/man-pages/man7/ip.7.html),
[IPv6 connected MTU convention, RFC 3542 §11.3](https://datatracker.ietf.org/doc/html/rfc3542#section-11.3)
and the [Linux v6.12 IPv4](https://github.com/torvalds/linux/blob/v6.12/net/ipv4/ip_sockglue.c) /
[IPv6 socket options](https://github.com/torvalds/linux/blob/v6.12/net/ipv6/ipv6_sockglue.c).
The dual-family fixture uses only private loopback, including an
unconnected rejection and a small ordinary datagram after observation.

Android and host fixtures also connect one dual-stack IPv6 socket to a
mapped IPv4 loopback peer. They compare its cached MTU against an
independent IPv4 socket to the same listener and verify ordinary UDP
delivery. No active PMTU probing is performed. See [Linux IPv6 mapped
address semantics](https://man7.org/linux/man-pages/man7/ipv6.7.html).

### TCP queue hint on the same read

`TcpInqReader` reads an app-owned connected TCP stream into caller memory
and returns the Linux `TCP_CM_INQ` control value on that same receive.
It is a nonblocking read and does not change descriptor blocking flags.
Unlike a separate queue-depth ioctl, the hint accompanies the consumed
data; it is not an atomic promise about the next read. The kernel may
count FIN as one additional unit, so the hint is not a payload length
or EOF indication. Only a zero-byte native read into a nonempty buffer
reports EOF. Malformed, missing or truncated control does not discard
successfully read bytes. See [Linux 6.6 TCP UAPI](https://github.com/torvalds/linux/blob/v6.6/include/uapi/linux/tcp.h)
and [kernel self-test](https://github.com/torvalds/linux/blob/v6.6/tools/testing/selftests/net/tcp_inq.c).

`try_read_vectored` provides the same hint while scattering into at most
eight caller-owned slices, including the two writable spans of a wrapped
buffer. Empty spans are skipped, and unused bytes after the returned
prefix remain unchanged. This is the same public
[Bionic socket ABI](https://android.googlesource.com/platform/bionic/+/34c599a/libc/include/sys/socket.h)
and [recvmsg scatter read contract](https://man7.org/linux/man-pages/man2/recvmsg.2.html).
