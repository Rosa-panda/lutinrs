//! Local VPNs started explicitly by a foreground UI. Enable `vpn = true` in
//! `[package.metadata.android]` when packaging with ui-apk. Full package
//! visibility is a separate opt-in (`query_all_packages = true`).
#[cfg(unix)]
use std::os::fd::{BorrowedFd, OwnedFd};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex, Weak},
};

pub use super::ServiceState as VpnState;
pub(crate) static STATE: Mutex<VpnState> = Mutex::new(VpnState::Idle);
pub fn state() -> VpnState {
    *STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone)]
pub struct VpnOptions {
    pub session: String,
    pub mtu: u16,
    pub ipv4: bool,
    pub ipv6: bool,
    /// Empty selects a private address for each enabled family.
    pub addresses: Vec<(IpAddr, u8)>,
    /// Empty selects the default routes for enabled families.
    pub routes: Vec<(IpAddr, u8)>,
    /// Empty announces [`VpnOptions::TUNNEL_DNS`] for each enabled family, so
    /// DNS goes through the tunnel like any other traffic. A `tun_relay` worker
    /// needs no code for it: the default `RelayHost::connect_to` sends those
    /// queries to [`TunnelNetwork::upstream_dns`], which follows network
    /// changes. A worker that reads the TUN itself answers them the same way.
    /// With custom `routes`, host routes to them are added. Give servers here
    /// only when the worker should not see DNS this way.
    pub dns: Vec<IpAddr>,
    /// Android package allowlist, mutually exclusive with `except_apps`.
    /// Android routes by UID (including shared UIDs), not by packet. Even with
    /// one selected app, interface control packets (e.g. IPv6 MLD/RS) and
    /// system resolver traffic (including DNS-over-TLS) may appear without an
    /// attributable application. Never infer the owner from the selection.
    pub only_apps: Vec<String>,
    /// Package denylist. The VPN app is always excluded. The same UID and
    /// system-traffic caveats as `only_apps` apply; this is not a frame filter.
    pub except_apps: Vec<String>,
    /// What the VPN's notification says, in the app's language. The title
    /// is `session`.
    pub notification: VpnNotification,
}
/// Texts of the VPN's foreground notification. Every one is shown to the
/// user, so set them in the app's language; the defaults are English.
///
/// ```
/// use lutin_android_bridge::ui::{VpnNotification, VpnOptions};
/// let options = VpnOptions {
///     session: "Firewall".into(),
///     notification: VpnNotification {
///         text: "Filtering traffic".into(),
///         ..VpnNotification::default()
///     },
///     ..VpnOptions::default()
/// };
/// assert_eq!(options.notification.stop_label, "Stop");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpnNotification {
    /// While the VPN runs. Default "Local VPN is handling network traffic".
    pub text: String,
    /// After a stop request, while the worker still holds the TUN. Default
    /// "Stopping, waiting for the tunnel to close".
    pub stopping: String,
    /// After the worker confirmed the TUN closed, during the cleanup window
    /// of up to five seconds. Default "VPN tunnel closed, finishing up".
    pub closing: String,
    /// A stop that came before Android started the service. Default
    /// "VPN start canceled".
    pub canceled: String,
    /// The Stop button. Default "Stop". Must not be empty.
    pub stop_label: String,
    /// The name of the VPN's notification channel in the app's system
    /// settings. Default "VPN". Must not be empty.
    pub channel: String,
}
impl Default for VpnNotification {
    fn default() -> Self {
        Self {
            text: "Local VPN is handling network traffic".into(),
            stopping: "Stopping, waiting for the tunnel to close".into(),
            closing: "VPN tunnel closed, finishing up".into(),
            canceled: "VPN start canceled".into(),
            stop_label: "Stop".into(),
            channel: "VPN".into(),
        }
    }
}
impl VpnOptions {
    /// The resolvers announced when `dns` is empty: one per family, inside the
    /// tunnel, next to the default addresses 10.111.0.1 and fd67:7601::1.
    pub const TUNNEL_DNS: [IpAddr; 2] = [
        IpAddr::V4(Ipv4Addr::new(10, 111, 0, 2)),
        IpAddr::V6(Ipv6Addr::new(0xfd67, 0x7601, 0, 0, 0, 0, 0, 2)),
    ];
}
impl Default for VpnOptions {
    fn default() -> Self {
        Self {
            session: "VPN".into(),
            mtu: 1500,
            ipv4: true,
            ipv6: true,
            addresses: Vec::new(),
            routes: Vec::new(),
            dns: Vec::new(),
            only_apps: Vec::new(),
            except_apps: Vec::new(),
            notification: VpnNotification::default(),
        }
    }
}
// Keep the original paths for callers that imported these from ui::vpn.
#[allow(deprecated)]
pub use super::{AppOwner, ApplicationInfo, InstalledApp};
pub struct Tunnel {
    /// Non-blocking TUN. The VPN lasts while this or any duplicate is open,
    /// and only its owner can close it: do so on stop (see `on_stop` and
    /// `TunnelNetwork::stopped`). Returning from the worker tells the service
    /// the TUN is released, so keep the worker running while it is open.
    #[cfg(unix)]
    pub fd: OwnedFd,
    pub mtu: u16,
    pub network: Arc<TunnelNetwork>,
}
pub(crate) type Worker = Box<dyn FnOnce(Tunnel) + Send>;
pub(crate) type Stop = Box<dyn FnOnce() + Send>;
pub(crate) trait Network: Send + Sync {
    #[cfg(unix)]
    fn protect(&self, fd: BorrowedFd<'_>) -> bool;
    fn owner(&self, protocol: u8, local: SocketAddr, remote: SocketAddr) -> Option<AppOwner>;
    fn stopped(&self) -> bool;
    fn stop(&self);
    fn on_stop(&self, wake: Stop, cleanup: bool);
    fn tun_closed(&self) -> Option<std::time::Duration>;
    fn upstream_dns(&self) -> Vec<IpAddr>;
}
pub struct TunnelNetwork(pub(crate) Box<dyn Network>);
/// The running tunnel, set when it is established. It lets
/// `RelayHost::connect_to`'s default answer [`VpnOptions::TUNNEL_DNS`]
/// without code in the worker.
pub(crate) static CURRENT: Mutex<Option<Weak<TunnelNetwork>>> = Mutex::new(None);
/// Port 53 of a [`VpnOptions::TUNNEL_DNS`] address goes to the running
/// tunnel's [`TunnelNetwork::upstream_dns`], the same family first. Anything
/// else, or no tunnel or no upstream, stays as it is. This is what
/// `RelayHost::connect_to` does by default; an override can call it.
pub fn tunnel_dns_target(remote: SocketAddr) -> SocketAddr {
    if remote.port() != 53 || !VpnOptions::TUNNEL_DNS.contains(&remote.ip()) {
        return remote;
    }
    let network = CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(Weak::upgrade);
    let Some(network) = network else { return remote };
    let servers = network.upstream_dns();
    servers
        .iter()
        .find(|ip| ip.is_ipv4() == remote.is_ipv4())
        .or(servers.first())
        .map_or(remote, |&ip| SocketAddr::new(ip, 53))
}
impl TunnelNetwork {
    #[cfg(unix)]
    pub fn protect(&self, fd: BorrowedFd<'_>) -> bool {
        self.0.protect(fd)
    }
    /// TCP (6) or UDP (17). Android 10+ only. Shared UIDs may name several apps.
    pub fn owner(&self, protocol: u8, local: SocketAddr, remote: SocketAddr) -> Option<AppOwner> {
        self.0.owner(protocol, local, remote)
    }
    pub fn stop(&self) {
        self.0.stop()
    }
    /// True once a stop was requested (UI, notification or `stop`) or Android
    /// revoked or destroyed the VPN service. Close the TUN and return then.
    /// For workers that poll; `on_stop` wakes a blocked one instead.
    pub fn stopped(&self) -> bool {
        self.0.stopped()
    }
    /// Register one nonblocking wakeup to end the worker and drop its fd. If
    /// already stopped, calls it immediately. Never wait for the worker here.
    /// Without one, a user stop keeps the service and its notification until
    /// the worker returns, since only the worker can close the TUN.
    pub fn on_stop(&self, wake: Box<dyn FnOnce() + Send>) {
        self.0.on_stop(wake, false)
    }
    /// Like `on_stop`, replacing the same wakeup, but opt this tunnel into
    /// brief foreground cleanup on user stop (UI or notification). Stop all
    /// forwarding and release the TUN immediately; never wait in `wake`.
    /// Return from the original worker promptly. Its return, system teardown
    /// or five seconds from the stop request ends the window, whichever is
    /// first. This does not guarantee execution or extend VPN authorization.
    pub fn on_stop_with_cleanup(&self, wake: Box<dyn FnOnce() + Send>) {
        self.0.on_stop(wake, true)
    }
    /// DNS servers of the network the tunnel's own sockets use now, read from
    /// Android each call, so after a move from Wi-Fi to mobile data it gives
    /// the new ones. Empty when offline or stopped. A `tun_relay` worker gets
    /// this for [`VpnOptions::TUNNEL_DNS`] from the default
    /// `RelayHost::connect_to`; a worker of its own answers those queries with
    /// these servers. Any thread; a Binder call each time.
    pub fn upstream_dns(&self) -> Vec<IpAddr> {
        self.0.upstream_dns()
    }
    /// Call only AFTER closing the TUN and any duplicates. Updates the
    /// notification once and returns the remaining user-stop cleanup budget.
    /// Rechecking never extends it. `None` means no protected time remains;
    /// do not wait for cleanup on revocation, destruction or worker failure.
    pub fn tun_closed(&self) -> Option<std::time::Duration> {
        self.0.tun_closed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(Vec<IpAddr>);
    impl Network for Fake {
        #[cfg(unix)]
        fn protect(&self, _: BorrowedFd<'_>) -> bool {
            true
        }
        fn owner(&self, _: u8, _: SocketAddr, _: SocketAddr) -> Option<AppOwner> {
            None
        }
        fn stopped(&self) -> bool {
            false
        }
        fn stop(&self) {}
        fn on_stop(&self, _: Stop, _: bool) {}
        fn tun_closed(&self) -> Option<std::time::Duration> {
            None
        }
        fn upstream_dns(&self) -> Vec<IpAddr> {
            self.0.clone()
        }
    }

    /// One test, since `CURRENT` is shared by the process.
    #[test]
    fn tunnel_dns_goes_to_the_running_tunnels_upstream() {
        let [v4, v6] = VpnOptions::TUNNEL_DNS;
        let dns4 = SocketAddr::new(v4, 53);
        let dns6 = SocketAddr::new(v6, 53);
        // No tunnel: unchanged.
        *CURRENT.lock().unwrap() = None;
        assert_eq!(tunnel_dns_target(dns4), dns4);
        let up4: IpAddr = "192.0.2.53".parse().unwrap();
        let up6: IpAddr = "2001:db8::53".parse().unwrap();
        let network = Arc::new(TunnelNetwork(Box::new(Fake(vec![up6, up4]))));
        *CURRENT.lock().unwrap() = Some(Arc::downgrade(&network));
        assert_eq!(tunnel_dns_target(dns4), SocketAddr::new(up4, 53), "same family first");
        assert_eq!(tunnel_dns_target(dns6), SocketAddr::new(up6, 53));
        let other = SocketAddr::new(v4, 853);
        assert_eq!(tunnel_dns_target(other), other, "only port 53");
        let elsewhere: SocketAddr = "198.51.100.1:53".parse().unwrap();
        assert_eq!(tunnel_dns_target(elsewhere), elsewhere);
        // An IPv6-only upstream still answers an IPv4 query.
        let only6 = Arc::new(TunnelNetwork(Box::new(Fake(vec![up6]))));
        *CURRENT.lock().unwrap() = Some(Arc::downgrade(&only6));
        assert_eq!(tunnel_dns_target(dns4), SocketAddr::new(up6, 53));
        // Offline, or the tunnel is gone: unchanged.
        let offline = Arc::new(TunnelNetwork(Box::new(Fake(Vec::new()))));
        *CURRENT.lock().unwrap() = Some(Arc::downgrade(&offline));
        assert_eq!(tunnel_dns_target(dns4), dns4);
        drop(offline);
        assert_eq!(tunnel_dns_target(dns4), dns4);
        *CURRENT.lock().unwrap() = None;
    }
}
