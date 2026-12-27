# Observe an Android link MTU setting

On Android 11 and newer, `Env::app_default_network_link_mtu` queries
the app's active Network and calls
[ConnectivityManager.getLinkProperties](https://developer.android.com/reference/android/net/ConnectivityManager#getLinkProperties(android.net.Network)).
The app needs its existing `ACCESS_NETWORK_STATE` permission; the
library never requests it. A missing default and missing properties are
separate results. The observation can become stale if the network changes.

For an app-scoped callback already holding LinkProperties,
`Env::network_link_mtu_from_properties` reads only
[LinkProperties.getMtu](https://developer.android.com/reference/android/net/LinkProperties#getMtu()).
A reported zero means Android is using the default, not 1500 bytes or
any other assumed value. No interface names, addresses, routes, or
network handles are returned. Neither API opens a socket or sends data.

This is not a remote path MTU or a safe UDP payload limit. Use
`connected_udp_path_mtu` for the kernel's current IP-layer observation
on a specific connected app socket, and account for protocol overhead.
The emulator fixture compares with the SDK on a live default network,
checks the zero and positive cases on disposable LinkProperties value
objects, and exercises permission refusal in the ordinary smoke APK.

## Native asynchronous UDP errors

For a connected, app-owned IPv4 UDP socket,
`Ipv4UdpErrorQueue::enable` opts in to Linux
[IP_RECVERR](https://www.man7.org/linux/man-pages/man2/IP_RECVERR.2const.html).
For native IPv6 use `Ipv6UdpErrorQueue::enable` (`IPV6_RECVERR`); it
rejects IPv4-mapped endpoints. The two queues distinguish `Icmp` and
`Icmp6` respectively, and preserve local and unknown origin values.
Both are part of the default `socket-io` feature. Enabling either option
changes error reporting on the socket and all descriptor aliases.
The wrapper never sends a packet and requires one coordinated consumer.
`try_take` dequeues one nonblocking `MSG_ERRQUEUE` record. It returns
numeric diagnostics from [Linux's sock_extended_err UAPI](https://raw.githubusercontent.com/torvalds/linux/v6.6/include/uapi/linux/errqueue.h),
not the original packet or offender address. This consumes an error
independently of ordinary UDP data; it can change the pending socket
error. It is not a probe, a reachability verdict, or full error history.
The isolated test uses only an app-owned private loopback endpoint,
then verifies data still arrives on the same socket.
