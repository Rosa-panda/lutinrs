#!/usr/bin/env bash
# Installs only the isolated disposable observer on the CI emulator.
set -euo pipefail
apk=${1:?Pass the isolated network probe APK}
mode=${2:-observer}
case "$mode" in
    observer) package=dev.lutinrs.networkprobe ;;
    socket) package=dev.lutinrs.socketprobe ;;
    *) exit 2 ;;
esac
readonly component="$package/dev.lutinrs.runnable.NetworkDeliveryProbe"
readonly marker='INSTRUMENTATION_RESULT: lutinrs_network_delivery=received Android default-network capabilities and unregistered on ART'
timeout 30 adb -s emulator-5554 install -r "$apk"
result=$(timeout 35 adb -s emulator-5554 shell am instrument -w -r "$component" | tr -d '\r')
printf '%s\n' "$result"
test "$(grep -Fxc "$marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_network_policy=received Android app default-network policy on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_network_link_mtu=verified default, explicit and live SDK link MTU without probing the network' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

binding='INSTRUMENTATION_RESULT: lutinrs_network_socket=bound and cleared one idle app socket through the NDK'
timestamp='INSTRUMENTATION_RESULT: lutinrs_udp_ingress_clock=verified time64 ingress on private loopback only'
overflow='INSTRUMENTATION_RESULT: lutinrs_udp_queue_overflow=verified cumulative overflow on private loopback only'
clock_bracket='INSTRUMENTATION_RESULT: lutinrs_udp_clock_bracket=verified app datagram realtime timestamp is bounded by local monotonic observations'
batch_wait='INSTRUMENTATION_RESULT: lutinrs_udp_batch_wait=verified UDP batch cancellation preserves reports and queued loopback packets including an empty datagram'
batch='INSTRUMENTATION_RESULT: lutinrs_udp_receive_batch=verified bounded recvmmsg on private loopback only'
send_wait='INSTRUMENTATION_RESULT: lutinrs_udp_send_wait=verified connected UDP send cancellation preserves the batch and resumed send reports only the accepted prefix'
send_batch='INSTRUMENTATION_RESULT: lutinrs_udp_send_batch=verified scatter-gather datagrams and accepted prefix on private loopback only'
segmented='INSTRUMENTATION_RESULT: lutinrs_udp_segmented=verified per-message UDP segmentation preserves private loopback datagrams and ordinary sends'
scatter='INSTRUMENTATION_RESULT: lutinrs_udp_segmented_scatter=verified UDP segmentation directly from split app datagram slices on loopback'
segment_wait='INSTRUMENTATION_RESULT: lutinrs_udp_segmented_wait=verified cancelled UDP segmentation preserves the signal and resumes on private loopback'
gro_admission='INSTRUMENTATION_RESULT: lutinrs_udp_gro_admission=verified timestamped UDP rejects an aggregate-enabled app socket without changing either option'
ipv4_ingress='INSTRUMENTATION_RESULT: lutinrs_udp_ipv4_ingress=verified app-local IPv4 packet info and ingress timestamp on the same loopback datagram'
ipv6_ingress='INSTRUMENTATION_RESULT: lutinrs_udp_ipv6_ingress=verified app-local IPv6 packet destination and timestamp on the same loopback datagram'
hop_limit='INSTRUMENTATION_RESULT: lutinrs_udp_hop_limit=verified exact IPv4 TTL and IPv6 hop limit with timestamp on private loopback'
ip_batch='INSTRUMENTATION_RESULT: lutinrs_udp_ip_batch=verified separate destination TTL and timestamp for truncated and empty loopback datagrams in one batch'
ip_batch_wait='INSTRUMENTATION_RESULT: lutinrs_udp_ip_batch_wait=verified cancelled IPv4 metadata batch preserves queued data and receipts before successful resume'
udp_buffer='INSTRUMENTATION_RESULT: lutinrs_udp_receive_buffer=verified UDP receive request and kernel memory readback without changing private loopback delivery'
udp_class='INSTRUMENTATION_RESULT: lutinrs_udp_traffic_class=verified IPv4 and IPv6 traffic-class octets with their exact ECN bits on private loopback'
tcp='INSTRUMENTATION_RESULT: lutinrs_tcp_info=verified TCP_INFO byte delta and send limitation times on private loopback only'
tcp_wait='INSTRUMENTATION_RESULT: lutinrs_tcp_wait_cancel=verified cancelling a TCP scatter wait preserves unread loopback bytes and separate EOF'
tcp_timeout='INSTRUMENTATION_RESULT: lutinrs_tcp_timeout=verified TCP_USER_TIMEOUT readback and reset on private loopback only'
tcp_lowat='INSTRUMENTATION_RESULT: lutinrs_tcp_lowat=verified unsigned TCP_NOTSENT_LOWAT and inheritance on private loopback only'
tcp_keepalive='INSTRUMENTATION_RESULT: lutinrs_tcp_keepalive=verified isolated TCP keepalive policy and nonimplicit enabling on private loopback only'
tcp_memory='INSTRUMENTATION_RESULT: lutinrs_tcp_memory=verified kernel SO_MEMINFO for both app-owned TCP loopback endpoints'
tcp_queue_depth='INSTRUMENTATION_RESULT: lutinrs_tcp_queue_depth=verified nonconsuming TCP receive queue observation on private loopback only'
udp_size='INSTRUMENTATION_RESULT: lutinrs_udp_datagram_size=verified nonconsuming UDP datagram length including zero-length packet on private loopback only'
udp_mtu='INSTRUMENTATION_RESULT: lutinrs_udp_path_mtu=verified connected IPv4 and IPv6 UDP MTU on private loopback only'
udp_mapped_mtu='INSTRUMENTATION_RESULT: lutinrs_udp_mapped_mtu=verified IPv4-mapped UDP uses IPv4 path MTU on private loopback only'
ipv4_error_queue='INSTRUMENTATION_RESULT: lutinrs_udp_ipv4_error_queue=verified a private loopback ICMP error dequeues separately from ordinary data'
same_socket='INSTRUMENTATION_RESULT: lutinrs_udp_same_socket=verified timestamped receive and scatter-gather reply on the same app socket'
# Every socket-only receipt must appear exactly once in socket mode and never
# in observer mode. Every mismatch exits explicitly, because a bare `! grep`
# does not trigger errexit under `set -e`.
socket_only=(
    "$binding" "$timestamp" "$overflow" "$batch" "$batch_wait" "$clock_bracket"
    "$send_batch" "$send_wait" "$segmented" "$scatter" "$segment_wait"
    "$gro_admission" "$ipv4_ingress" "$ipv6_ingress" "$hop_limit" "$ip_batch"
    "$ip_batch_wait" "$udp_buffer" "$udp_class" "$same_socket" "$tcp" "$tcp_wait"
    "$tcp_timeout" "$tcp_lowat" "$tcp_keepalive" "$tcp_memory" "$tcp_queue_depth"
    "$udp_size" "$udp_mtu" "$udp_mapped_mtu" "$ipv4_error_queue"
)
test "${#socket_only[@]}" = 31
if [[ "$mode" == socket ]]; then
    expected=1
else
    expected=0
fi
for receipt in "${socket_only[@]}"; do
    count=$(grep -Fxc -- "$receipt" <<< "$result" || true)
    if [[ "$count" != "$expected" ]]; then
        printf '%s mode expected %s copies of receipt, saw %s: %s\n' \
            "$mode" "$expected" "$count" "$receipt" >&2
        exit 1
    fi
done
