//! Local VPNs started explicitly by a foreground UI. Enable `vpn = true` in
//! `[package.metadata.android]` when packaging with ui-apk. Full package
//! visibility is a separate opt-in (`query_all_packages = true`).
#[cfg(unix)]
use std::os::fd::{BorrowedFd, OwnedFd};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
};

pub use super::ServiceState as VpnState;
pub(crate) static STATE: Mutex<VpnState> = Mutex::new(VpnState::Idle);
pub fn state() -> VpnState {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    /// Empty inherits DNS from the active network.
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
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub uid: u32,
    pub package: String,
    pub label: String,
    pub system: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppOwner {
    pub uid: u32,
    pub package: String,
    pub label: String,
}
pub struct Tunnel {
    /// Non-blocking TUN. Its owner must close it on stop (see `on_stop`).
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
    fn stop(&self);
    fn on_stop(&self, wake: Stop);
}
pub struct TunnelNetwork(pub(crate) Box<dyn Network>);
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
    /// Register one nonblocking wakeup to end the worker and drop its fd. If
    /// already stopped, calls it immediately. Never wait for the worker here.
    pub fn on_stop(&self, wake: Box<dyn FnOnce() + Send>) {
        self.0.on_stop(wake)
    }
}
