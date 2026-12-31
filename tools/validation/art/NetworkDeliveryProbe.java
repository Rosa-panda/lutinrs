package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.os.Bundle;
import android.os.SystemClock;

/** Isolated observer; the socket-enabled build additionally uses a private loopback pair. */
public final class NetworkDeliveryProbe extends Instrumentation {
    private static native int observe(Context context, ClassLoader loader);
    private static native int verifySocketBinding(Network network);
    private static native int verifyPrivateDatagramTimestamp();
    private static native int verifyPrivateTcpInfo();
    private static native int verifyPrivateUdpPeek();
    private static native int verifyPrivateSegmentedUdp();
    private static native int verifyPrivateSegmentedScatter();
    private static native int verifyPrivateSegmentedWait();
    private static native int verifyUdpGroAdmission();
    private static native int verifyPrivateIpv4Ingress();
    private static native int verifyPrivateIpv6Ingress();
    private static native int verifyPrivateHopLimit();
    private static native int verifyPrivateIpBatch();
    private static native int verifyPrivateUdpBufferLimit();
    private static native int verifyPrivateUdpTrafficClass();
    private static native int verifyPrivateUdpPathMtu();
    private static native int verifyMappedUdpPathMtu();
    private static native int verifyPrivateIpv4ErrorQueue();
    private static native int currentLinkMtu(Context context);
    private static native int linkMtuFromProperties(Object properties);

    private static int linkMtuFor(ConnectivityManager manager, Network network) {
        if (network == null) return -1;
        LinkProperties link = manager.getLinkProperties(network);
        return link == null ? -2 : link.getMtu();
    }

    private static void requireLinkMtu(Context context) {
        ConnectivityManager manager = context.getSystemService(ConnectivityManager.class);
        LinkProperties empty = new LinkProperties();
        if (empty.getMtu() != 0 || linkMtuFromProperties(empty) != 0
                || linkMtuFromProperties(new Object()) != -4)
            throw new IllegalStateException("invalid LinkProperties ABI");
        // This changes a disposable value object, never an actual network.
        LinkProperties explicit = new LinkProperties();
        explicit.setMtu(1420);
        if (explicit.getMtu() != 1420 || linkMtuFromProperties(explicit) != 1420)
            throw new IllegalStateException("invalid positive LinkProperties MTU ABI");
        for (int attempt = 0; attempt < 3; attempt++) {
            Network before = manager.getActiveNetwork();
            int low = linkMtuFor(manager, before);
            int rust = currentLinkMtu(context);
            Network after = manager.getActiveNetwork();
            int high = linkMtuFor(manager, after);
            if (before != null && before.equals(after) && low >= 0 && low == high) {
                if (rust != high)
                    throw new IllegalStateException("Rust and SDK link MTU differed");
                return;
            }
        }
        throw new IllegalStateException("no stable live LinkProperties snapshot");
    }


    @Override public void onCreate(Bundle extras) {
        super.onCreate(extras);
        start();
    }

    @Override public void onStart() {
        Bundle output = new Bundle();
        int result = Activity.RESULT_CANCELED;
        // Fixed stage names only, so a failure says where it stopped without device data.
        String stage = "load_library";
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            stage = "observe";
            Context context = getTargetContext();
            int status = observe(context, context.getClassLoader());
            if (status == 0) {
                output.putString("lutinrs_network_delivery", "received Android default-network capabilities and unregistered on ART");
                output.putString("lutinrs_network_policy", "received Android app default-network policy on ART");
                stage = "link_mtu";
                requireLinkMtu(context);
                output.putString("lutinrs_network_link_mtu",
                        "verified default, explicit and live SDK link MTU without probing the network");
                if (context.checkSelfPermission(android.Manifest.permission.INTERNET)
                        == PackageManager.PERMISSION_GRANTED) {
                    stage = "active_network";
                    ConnectivityManager manager = context.getSystemService(ConnectivityManager.class);
                    // The preceding test unregisters its callback. Android can
                    // briefly have no current default after reporting the earlier
                    // capabilities. Wait only for the fresh app default; do not
                    // send traffic, pick another network, or retry native errors.
                    final long deadline = SystemClock.elapsedRealtime() + 2500;
                    Network active;
                    do {
                        active = manager.getActiveNetwork();
                        if (active != null) {
                            break;
                        }
                        long remaining = deadline - SystemClock.elapsedRealtime();
                        if (remaining <= 0) {
                            break;
                        }
                        SystemClock.sleep(Math.min(remaining, 50));
                    } while (true);
                    if (active == null) {
                        output.putString("lutinrs_network_socket_prerequisite",
                                "no current app default network before the deadline");
                    }
                    stage = "socket";
                    int socketStatus = verifySocketBinding(active);
                    if (socketStatus != 0) {
                        output.putInt("lutinrs_network_socket_failure", socketStatus);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_network_socket", "bound and cleared one idle app socket through the NDK");
                    int stamp = verifyPrivateDatagramTimestamp();
                    if (stamp != 0) {
                        output.putInt("lutinrs_udp_ingress_clock_failure", stamp);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_udp_ingress_clock", "verified time64 ingress on private loopback only");
                    output.putString("lutinrs_udp_queue_overflow", "verified cumulative overflow on private loopback only");
                    output.putString("lutinrs_udp_clock_bracket", "verified app datagram realtime timestamp is bounded by local monotonic observations");
                    output.putString("lutinrs_udp_batch_wait", "verified UDP batch cancellation preserves reports and queued loopback packets including an empty datagram");
                    output.putString("lutinrs_udp_receive_batch", "verified bounded recvmmsg on private loopback only");
                    output.putString("lutinrs_udp_send_wait", "verified connected UDP send cancellation preserves the batch and resumed send reports only the accepted prefix");
                    int segmented = verifyPrivateSegmentedUdp();
                    if (segmented == 0) output.putString("lutinrs_udp_segmented", "verified per-message UDP segmentation preserves private loopback datagrams and ordinary sends");
                    else output.putInt("lutinrs_udp_segmented_failure", segmented);
                    int scatter = verifyPrivateSegmentedScatter();
                    if (scatter == 0) output.putString("lutinrs_udp_segmented_scatter", "verified UDP segmentation directly from split app datagram slices on loopback");
                    else output.putInt("lutinrs_udp_segmented_scatter_failure", scatter);
                    int segmentedWait = verifyPrivateSegmentedWait();
                    if (segmentedWait == 0) output.putString("lutinrs_udp_segmented_wait", "verified cancelled UDP segmentation preserves the signal and resumes on private loopback");
                    else output.putInt("lutinrs_udp_segmented_wait_failure", segmentedWait);
                    int gro = verifyUdpGroAdmission();
                    if (gro == 0) output.putString("lutinrs_udp_gro_admission", "verified timestamped UDP rejects an aggregate-enabled app socket without changing either option");
                    else output.putInt("lutinrs_udp_gro_admission_failure", gro);
                    int ipv4Ingress = verifyPrivateIpv4Ingress();
                    if (ipv4Ingress == 0) output.putString("lutinrs_udp_ipv4_ingress", "verified app-local IPv4 packet info and ingress timestamp on the same loopback datagram");
                    else output.putInt("lutinrs_udp_ipv4_ingress_failure", ipv4Ingress);
                    int ipv6Ingress = verifyPrivateIpv6Ingress();
                    if (ipv6Ingress == 0) output.putString("lutinrs_udp_ipv6_ingress", "verified app-local IPv6 packet destination and timestamp on the same loopback datagram");
                    else output.putInt("lutinrs_udp_ipv6_ingress_failure", ipv6Ingress);
                    int hopLimit = verifyPrivateHopLimit();
                    if (hopLimit == 0) output.putString("lutinrs_udp_hop_limit", "verified exact IPv4 TTL and IPv6 hop limit with timestamp on private loopback");
                    else output.putInt("lutinrs_udp_hop_limit_failure", hopLimit);
                    int ipBatch = verifyPrivateIpBatch();
                    if (ipBatch == 0) output.putString("lutinrs_udp_ip_batch", "verified separate destination TTL and timestamp for truncated and empty loopback datagrams in one batch");
                    else output.putInt("lutinrs_udp_ip_batch_failure", ipBatch);
                    if (ipBatch == 0) output.putString("lutinrs_udp_ip_batch_wait", "verified cancelled IPv4 metadata batch preserves queued data and receipts before successful resume");
                    int bufferLimit = verifyPrivateUdpBufferLimit();
                    if (bufferLimit == 0) output.putString("lutinrs_udp_receive_buffer", "verified UDP receive request and kernel memory readback without changing private loopback delivery");
                    else output.putInt("lutinrs_udp_receive_buffer_failure", bufferLimit);
                    int trafficClass = verifyPrivateUdpTrafficClass();
                    if (trafficClass == 0) output.putString("lutinrs_udp_traffic_class", "verified IPv4 and IPv6 traffic-class octets with their exact ECN bits on private loopback");
                    else output.putInt("lutinrs_udp_traffic_class_failure", trafficClass);
                    output.putString("lutinrs_udp_send_batch", "verified scatter-gather datagrams and accepted prefix on private loopback only");
                    output.putString("lutinrs_udp_same_socket", "verified timestamped receive and scatter-gather reply on the same app socket");
                    int udpSize = verifyPrivateUdpPeek();
                    if (udpSize != 0) {
                        output.putInt("lutinrs_udp_datagram_size_failure", udpSize);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_udp_datagram_size", "verified nonconsuming UDP datagram length including zero-length packet on private loopback only");
                    final int mtu = verifyPrivateUdpPathMtu();
                    if (mtu != 0) {
                        output.putInt("lutinrs_udp_path_mtu_failure", mtu);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_udp_path_mtu", "verified connected IPv4 and IPv6 UDP MTU on private loopback only");
                    final int mappedMtu = verifyMappedUdpPathMtu();
                    if (mappedMtu != 0) {
                        output.putInt("lutinrs_udp_mapped_mtu_failure", mappedMtu);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_udp_mapped_mtu", "verified IPv4-mapped UDP uses IPv4 path MTU on private loopback only");
                    int errorQueue = verifyPrivateIpv4ErrorQueue();
                    if (errorQueue != 0) {
                        output.putInt("lutinrs_udp_ipv4_error_queue_failure", errorQueue);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_udp_ipv4_error_queue",
                            "verified a private loopback ICMP error dequeues separately from ordinary data");
                    int tcp = verifyPrivateTcpInfo();
                    if (tcp != 0) {
                        output.putInt("lutinrs_tcp_info_failure", tcp);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_tcp_wait_cancel", "verified cancelling a TCP scatter wait preserves unread loopback bytes and separate EOF");
                    output.putString("lutinrs_tcp_info", "verified TCP_INFO byte delta and send limitation times on private loopback only");
                    output.putString("lutinrs_tcp_timeout", "verified TCP_USER_TIMEOUT readback and reset on private loopback only");
                    output.putString("lutinrs_tcp_lowat", "verified unsigned TCP_NOTSENT_LOWAT and inheritance on private loopback only");
                    output.putString("lutinrs_tcp_keepalive", "verified isolated TCP keepalive policy and nonimplicit enabling on private loopback only");
                    output.putString("lutinrs_tcp_memory", "verified kernel SO_MEMINFO for both app-owned TCP loopback endpoints");
                    output.putString("lutinrs_tcp_queue_depth", "verified nonconsuming TCP receive queue observation on private loopback only");

                }
                result = Activity.RESULT_OK;
            } else {
                output.putInt("lutinrs_network_delivery_failure", status);
            }
        } catch (RuntimeException | LinkageError exception) {
            output.putString("lutinrs_network_delivery_failure", exception.getClass().getSimpleName() + " at " + stage);
        }
        finish(result, output);
    }
}
