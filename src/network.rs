//! Observe the app's default Android network and inspect a single TLS peer.
//! No scanning, binding or change to system trust settings. In `ui_app!`, keep
//! the subscription in your `App`; use `App::wake` to read a new snapshot.
//! Declare `android.permission.ACCESS_NETWORK_STATE`, optionally
//! `android.permission.ACCESS_WIFI_STATE` for Wi-Fi metrics, and
//! `android.permission.INTERNET` for TLS. No location permission is requested.
//!
//! ```
//! use lutin_android_bridge::{network, ui::Ui};
//! fn start(ui: &Ui) -> network::Result<network::NetworkWatch> {
//!     let watch = network::watch(ui)?;
//!     if let Some(link) = network::current(ui)? { println!("{:?}", link.dns); }
//!     Ok(watch)
//! }
//! ```
use crate::ui::Ui;
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

/// Network operation result. Permissions depend on the operation.
/// ```
/// let offline: lutin_android_bridge::network::Result<Option<()>> = Ok(None);
/// ```
pub type Result<T> = std::result::Result<T, Error>;

/// Failure to obtain an observation. `Permission` names the manifest permission.
/// ```
/// use lutin_android_bridge::network::Error;
/// assert!(Error::WrongThread.to_string().contains("worker"));
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Unsupported,
    WrongThread,
    Permission(&'static str),
    InvalidEndpoint,
    Limit(&'static str),
    Platform(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => {
                f.write_str("Use an Android ui_app! after Activity initialization")
            }
            Self::WrongThread => {
                f.write_str("Run inspect_tls on a worker thread, not the Android UI thread")
            }
            Self::Permission(p) => write!(f, "Declare {p} in the Android manifest"),
            Self::InvalidEndpoint => {
                f.write_str("Supply a DNS name or IP without a scheme or path, and a nonzero port")
            }
            Self::Limit(what) => write!(f, "Android network data exceeds the limit for {what}"),
            Self::Platform(reason) => f.write_str(reason),
        }
    }
}
impl std::error::Error for Error {}

/// Android can report multiple transports. Reading requires ACCESS_NETWORK_STATE.
/// ```
/// use lutin_android_bridge::network::Transport;
/// assert_ne!(Transport::Wifi, Transport::Vpn);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Transport {
    Wifi,
    Cellular,
    Ethernet,
    Bluetooth,
    Vpn,
    Usb,
    Satellite,
    Other,
}

/// Wi-Fi frequency band, derived locally from MHz; no extra permission.
/// ```
/// use lutin_android_bridge::network::WifiBand;
/// assert_ne!(WifiBand::Ghz5, WifiBand::Ghz6);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiBand {
    Ghz2_4,
    Ghz5,
    Ghz6,
    Ghz60,
}

/// ACCESS_WIFI_STATE. These link metrics do not require location permission.
/// No SSID, BSSID, scan results or location-bearing identifiers are read.
/// `None` is an unknown value (including device/API limitations); rates are
/// link speeds, not measured throughput. Separate TX/RX require API 29+.
/// ```
/// use lutin_android_bridge::network::WifiInfo;
/// fn signal(w: &WifiInfo) -> Option<i32> { w.rssi_dbm }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiInfo {
    pub rssi_dbm: Option<i32>,
    pub frequency_mhz: Option<u32>,
    pub channel: Option<u32>,
    pub band: Option<WifiBand>,
    pub link_mbps: Option<u32>,
    pub tx_mbps: Option<u32>,
    pub rx_mbps: Option<u32>,
}
/// Status for the selected network only. `PermissionDenied` means missing
/// ACCESS_WIFI_STATE; `Unavailable` means Android supplied no matching WifiInfo.
/// ```
/// use lutin_android_bridge::network::WifiState;
/// assert_ne!(WifiState::PermissionDenied, WifiState::Unavailable);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WifiState {
    NotConnected,
    PermissionDenied,
    Unavailable,
    Connected(WifiInfo),
}

/// Snapshot of this app's route (ACCESS_NETWORK_STATE). `mtu: None` means
/// unavailable (API <30) or system default. `gateways` includes only default
/// routes with a next hop. `validated` is Android's assessment, not a probe.
/// ```
/// use lutin_android_bridge::network::NetworkInfo;
/// fn via_vpn(link: &NetworkInfo) -> bool { link.via_vpn }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkInfo {
    pub interface: Option<String>,
    pub addresses: Vec<(IpAddr, u8)>,
    pub gateways: Vec<IpAddr>,
    pub dns: Vec<IpAddr>,
    pub mtu: Option<u32>,
    pub transports: Vec<Transport>,
    pub metered: bool,
    pub via_vpn: bool,
    pub validated: bool,
    pub wifi: WifiState,
}

/// Read the app's default network, or `None` if disconnected or changing.
/// Requires ACCESS_NETWORK_STATE; Wi-Fi details also use ACCESS_WIFI_STATE.
/// This library's `VpnOptions` always excludes the app itself, so this reads
/// the physical default during its own VPN. Other VPNs may cover the app.
/// ```
/// use lutin_android_bridge::{network, ui::Ui};
/// fn update(ui: &Ui) -> network::Result<()> {
///     if let Some(n) = network::current(ui)? { println!("{:?}", n.interface); }
///     Ok(())
/// }
/// ```
pub fn current(ui: &Ui<'_>) -> Result<Option<NetworkInfo>> {
    ui.0.network_current()
}

/// Subscription to default network, capability and link changes. Keep it in
/// your App, not a static. Drop unregisters it. Requires ACCESS_NETWORK_STATE.
/// ```
/// use lutin_android_bridge::network::NetworkWatch;
/// let mut active: Option<NetworkWatch> = None;
/// drop(active.take());
/// ```
#[must_use = "keep the subscription while observing the network"]
pub struct NetworkWatch {
    pub(crate) changed: Arc<AtomicBool>,
    #[cfg(target_os = "android")]
    pub(crate) _subscription: Box<dyn Send>,
}
impl NetworkWatch {
    /// Consume the coalesced change flag in `App::wake`. No extra permission.
    /// ```
    /// use lutin_android_bridge::network::NetworkWatch;
    /// fn refresh_needed(w: &NetworkWatch) -> bool { w.take_changed() }
    /// ```
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}
/// Wake this UI on default-network changes. Requires ACCESS_NETWORK_STATE.
/// Multiple notifications can coalesce; this does not poll signal strength.
/// ```
/// use lutin_android_bridge::{network, ui::Ui};
/// fn subscribe(ui: &Ui) -> network::Result<network::NetworkWatch> { network::watch(ui) }
/// ```
pub fn watch(ui: &Ui<'_>) -> Result<NetworkWatch> {
    ui.0.network_watch()
}

/// Peer-presented certificate, validity in Unix milliseconds, SHA-256 of DER.
/// SAN entries include their type. Inspecting the stored data needs no permission.
/// ```
/// use lutin_android_bridge::network::Certificate;
/// fn fingerprint(c: &Certificate) -> [u8; 32] { c.sha256 }
/// ```
#[derive(Debug, Clone)]
pub struct Certificate {
    pub subject: String,
    pub issuer: String,
    pub not_before_ms: i64,
    pub not_after_ms: i64,
    pub san: Vec<String>,
    pub sha256: [u8; 32],
    pub der: Vec<u8>,
}
/// Android trust and HTTPS endpoint verification. Reading needs no permission.
/// ```
/// use lutin_android_bridge::network::Validation;
/// assert!(!matches!(Validation::Rejected("expired".into()), Validation::Trusted));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validation {
    Trusted,
    Rejected(String),
}
/// A closed connection's report. Requires INTERNET to obtain. The leaf-first
/// chain contains what the server sent, not an invented root. Negotiation
/// details can be unavailable if Android aborted the handshake early.
/// Both trusted and rejected reports include monotonic timings from this
/// connection. They exclude TLS setup, report construction and socket cleanup.
/// ```
/// use lutin_android_bridge::network::TlsReport;
/// fn leaf(r: &TlsReport) -> Option<&str> { r.chain.first().map(|c| c.subject.as_str()) }
/// ```
#[derive(Debug, Clone)]
pub struct TlsReport {
    /// Remote IP reported by the connected TCP socket, if available.
    pub peer: Option<IpAddr>,
    /// Time to construct Android's `InetSocketAddress` for a host name,
    /// including system resolver cache hits. `None` for IP literals.
    pub resolve_time: Option<Duration>,
    /// Time spent in TCP `Socket.connect` only.
    pub connect_time: Duration,
    /// Time spent in `SSLSocket.startHandshake`, including Android's certificate
    /// and host verification, even when verification rejects the peer.
    pub handshake_time: Duration,
    pub protocol: Option<String>,
    pub cipher_suite: Option<String>,
    pub chain: Vec<Certificate>,
    pub validation: Validation,
}
/// Perform one TLS handshake on a worker thread. Requires INTERNET. Android
/// checks the certificate chain and host; invalid certificates are diagnostic
/// data, never a usable connection. No application data is sent. Connect and
/// socket reads each have a 10 s timeout; DNS uses Android's resolver timeout.
/// Use an ASCII DNS name (IDNs in A-label form) or an unbracketed IP address.
/// Oversized reports fail rather than truncate: at most 32 certificates,
/// 512 KiB DER and 2048 SAN entries per certificate, 2 MiB DER/SAN budget.
/// ```no_run
/// use lutin_android_bridge::network;
/// let task = std::thread::spawn(|| network::inspect_tls("example.com", 443));
/// ```
pub fn inspect_tls(host: &str, port: u16) -> Result<TlsReport> {
    let ip = host.parse::<IpAddr>().is_ok();
    if port == 0
        || (!ip
            && (host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })))
    {
        return Err(Error::InvalidEndpoint);
    }
    #[cfg(target_os = "android")]
    {
        crate::raw::android::inspect_tls(host, port, ip)
    }
    #[cfg(not(target_os = "android"))]
    {
        Err(Error::Unsupported)
    }
}
