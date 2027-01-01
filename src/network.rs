//! Observe the app's default Android network or inspect one TLS or HTTPS endpoint.
//! No scanning, binding or change to system trust settings. In `ui_app!`, keep
//! the subscription in your `App`; use `App::wake` to read a new snapshot.
//! Declare `android.permission.ACCESS_NETWORK_STATE`, optionally
//! `android.permission.ACCESS_WIFI_STATE` for Wi-Fi metrics, and
//! `android.permission.INTERNET` for TLS and HTTPS. No location permission is requested.
//! [`traffic`] reads byte counters without these permissions or a packet capture.
//! HTTPS and traffic counters work from `rust_native_activity!` without `ui`.
//! Activity-bound queries and subscriptions also need the `ui` feature.
//! [`check_https`] samples a GET; [`post_https`] sends a buffered POST.
//! [`HttpRequest`] supports custom methods, streaming uploads and atomic downloads.
//!
//! ```
//! # #[cfg(feature = "ui")]
//! # mod example {
//! use lutin_android_bridge::{network, ui::Ui};
//! fn start(ui: &Ui) -> network::Result<network::NetworkWatch> {
//!     let watch = network::register_default_network_callback(ui)?;
//!     if let Some(link) = network::active_network(ui)? { println!("{:?}", link.dns); }
//!     Ok(watch)
//! }
//! # }
//! ```
#[cfg(feature = "ui")]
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
    /// Called off Android, or before the Android Activity initialized the
    /// library (use an Android `ui_app!`). Not a device limit.
    #[doc(alias = "Unsupported")]
    NoActivity,
    /// Old name of [`Error::NoActivity`]; never returned. Match `NoActivity`.
    #[deprecated(note = "never returned; match network::Error::NoActivity")]
    Unsupported,
    WrongThread,
    Permission(&'static str),
    InvalidEndpoint,
    /// IDN conversion would change or discard input. Supply the exact ASCII A-label instead.
    AmbiguousIdn,
    InvalidUrl,
    /// The media type is empty, has no `/`, or contains control characters
    /// such as CR or LF, which would end the header line.
    InvalidContentType,
    /// Not returned since HTTPS calls may overlap; kept so matches still compile.
    Busy,
    Canceled,
    Timeout,
    InvalidResponse(&'static str),
    Limit(&'static str),
    Platform(String),
    /// [`HttpRequest::header`] got a name that is not an HTTP token, a value
    /// with a line break or control character, or a framing header the
    /// library sets itself.
    InvalidHeader(String),
    /// [`HttpRequest::new`] got a method that is not an HTTP token.
    InvalidMethod,
    /// Reading an upload failed, including EOF before its declared length.
    Input(std::io::Error),
    /// Streaming the response or preparing a file for publication failed.
    Output(std::io::Error),
    /// The download replaced its destination, but directory sync failed.
    PublishedButUnsynced(std::io::Error),
    /// The network failed: no connection could be made (the text starts with
    /// "cannot connect"), or it broke later, reset by the server or a
    /// middlebox, the network changed, or an HTTP/2 stream was reset. The
    /// text carries the platform's reason and, for [`HttpRequest`], how many
    /// body bytes arrived, how long it ran and over how many connections.
    /// A refused certificate is [`Error::Platform`], never this.
    /// [`HttpRequest`] already resumes a GET download where the server allows
    /// it, so this is what was left after that.
    #[doc(alias = "SocketException")]
    #[doc(alias = "connection reset")]
    Connection(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActivity => {
                f.write_str("Use rust_native_activity! or ui_app! after Activity initialization")
            }
            #[allow(deprecated)]
            Self::Unsupported => f.write_str("Old name of NoActivity; match network::Error::NoActivity"),
            Self::WrongThread => {
                f.write_str("Run inspect_tls, check_https, post_https or HttpRequest::send on a worker thread, not the Android UI thread")
            }
            Self::Permission(p) => write!(f, "Declare {p} in the Android manifest"),
            Self::InvalidEndpoint => f.write_str(
                "Supply one DNS name or IP without a scheme, credentials, port or path; pass a nonzero port separately when required",
            ),
            Self::AmbiguousIdn => f.write_str(
                "Cannot convert this IDN unambiguously; enter its exact ASCII A-labels (xn--...) instead",
            ),
            Self::InvalidUrl => f.write_str(
                "Supply one absolute ASCII https:// URL (HttpRequest also takes http://) without credentials, fragments or spaces; percent-encode the path and query",
            ),
            Self::InvalidContentType => f.write_str(
                "Supply a media type like application/json or text/plain; charset=utf-8, without control characters or line breaks",
            ),
            Self::Busy => f.write_str("Wait for the active HTTPS request to finish or cancel it"),
            Self::Canceled => f.write_str("HTTPS request canceled"),
            Self::Timeout => f.write_str("HTTPS request timed out"),
            Self::InvalidResponse(reason) => write!(f, "Invalid HTTP response: {reason}"),
            Self::Limit(what) => write!(f, "Android network data exceeds the limit for {what}"),
            Self::Platform(reason) => f.write_str(reason),
            Self::InvalidHeader(name) => write!(
                f,
                "Header {name:?}: use a token name like X-Api-Key and a value without line breaks or control characters; Content-Length, Transfer-Encoding and Connection are set by the library",
            ),
            Self::InvalidMethod => f.write_str("Supply an HTTP method token like GET, POST, PUT, PATCH or DELETE"),
            Self::Input(error) => write!(f, "Check the upload reader and its declared byte count: {error}"),
            Self::Output(error) => write!(f, "Check the response destination and available space: {error}"),
            Self::PublishedButUnsynced(error) => write!(f, "Download already published; check storage before retrying directory sync: {error}"),
            Self::Connection(reason) => write!(
                f,
                "Connection lost: {reason}. Retry when the network is back; HttpRequest resumes a GET download where the server allows it",
            ),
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
/// link speeds, not measured throughput.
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
///     if let Some(n) = network::active_network(ui)? { println!("{:?}", n.interface); }
///     Ok(())
/// }
/// ```
#[doc(alias = "current")]
#[doc(alias = "getActiveNetwork")]
#[cfg(feature = "ui")]
pub fn active_network(ui: &Ui<'_>) -> Result<Option<NetworkInfo>> {
    ui.0.network_current()
}
/// Renamed to [`active_network`].
#[deprecated(note = "renamed to network::active_network")]
#[cfg(feature = "ui")]
pub fn current(ui: &Ui<'_>) -> Result<Option<NetworkInfo>> {
    active_network(ui)
}

/// Interfaces on which this device shares its connection right now, as Android
/// reports them: Wi-Fi hotspot, USB, Bluetooth or Ethernet tethering. Empty when
/// sharing is off. Names and addresses do not tell: a hotspot may well be `wlan0`
/// and uses a random subnet. No permission is needed.
///
/// Match the names with [`network_interfaces`](crate::native::network_interfaces)
/// for addresses and indices.
/// ```
/// use lutin_android_bridge::{network, ui::Ui};
/// fn hotspot_is_on(ui: &Ui) -> bool {
///     network::shared_interfaces(ui).is_ok_and(|names| !names.is_empty())
/// }
/// ```
#[doc(alias = "tethering")]
#[doc(alias = "hotspot")]
#[cfg(feature = "ui")]
pub fn shared_interfaces(ui: &Ui<'_>) -> Result<Vec<String>> {
    ui.0.network_shared()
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
/// fn subscribe(ui: &Ui) -> network::Result<network::NetworkWatch> { network::register_default_network_callback(ui) }
/// ```
#[doc(alias = "watch")]
#[doc(alias = "registerDefaultNetworkCallback")]
#[cfg(feature = "ui")]
pub fn register_default_network_callback(ui: &Ui<'_>) -> Result<NetworkWatch> {
    ui.0.network_watch()
}
/// Renamed to [`register_default_network_callback`].
#[deprecated(note = "renamed to network::register_default_network_callback")]
#[cfg(feature = "ui")]
pub fn watch(ui: &Ui<'_>) -> Result<NetworkWatch> {
    register_default_network_callback(ui)
}

/// Network-layer bytes reported by Android. `None` means the platform does
/// not support this counter, not zero bytes. Directions are independent.
/// ```
/// use lutin_android_bridge::network::TrafficCounters;
/// fn received(c: TrafficCounters) -> Option<u64> { c.rx_bytes }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrafficCounters {
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
}

/// One set of sequential `TrafficStats` readings, not an atomic snapshot.
/// Counters generally start at boot but can reset, e.g. when interfaces are
/// recreated. The scopes overlap: do not sum them or infer Wi-Fi by subtraction.
/// ```
/// use lutin_android_bridge::network::TrafficSnapshot;
/// fn app_sent(s: &TrafficSnapshot) -> Option<u64> { s.app.tx_bytes }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrafficSnapshot {
    /// Monotonic time since boot at the end of the readings, including sleep.
    pub elapsed_realtime: Duration,
    /// All interfaces reported by the device.
    pub device: TrafficCounters,
    /// All mobile interfaces, not just the default connection.
    pub mobile: TrafficCounters,
    /// All interfaces for the calling UID only. Apps sharing a UID share counters.
    pub app: TrafficCounters,
}

/// A single direction between snapshots. Never turn a missing value or a
/// decrease into zero traffic, an unsigned wrap or a rate spike.
/// ```
/// use lutin_android_bridge::network::TrafficChange;
/// fn rate(change: TrafficChange) -> Option<f64> {
///     match change { TrafficChange::Measured { bytes_per_second, .. } => Some(bytes_per_second), _ => None }
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrafficChange {
    /// Either endpoint lacked this counter.
    Unavailable,
    /// The counter decreased. Use the newer snapshot as the next baseline.
    Reset,
    /// Observed bytes and their average rate over the actual interval.
    Measured { bytes: u64, bytes_per_second: f64 },
}

/// Received and transmitted changes for one traffic scope.
/// ```
/// use lutin_android_bridge::network::{TrafficChange, TrafficRates};
/// fn reset(r: TrafficRates) -> bool { matches!(r.rx, TrafficChange::Reset) }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrafficRates {
    pub rx: TrafficChange,
    pub tx: TrafficChange,
}

/// Changes over one positive elapsed-realtime interval, with no wall clock
/// dependence. Reading the result requires no Android permissions.
/// ```
/// use lutin_android_bridge::network::{TrafficDelta, TrafficRates};
/// fn mobile_rates(d: TrafficDelta) -> TrafficRates { d.mobile }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrafficDelta {
    pub elapsed: Duration,
    pub device: TrafficRates,
    pub mobile: TrafficRates,
    pub app: TrafficRates,
}

impl TrafficSnapshot {
    /// Compare readings from the same boot and UID. `None` means the clock did
    /// not advance; start a new baseline. Discard the baseline across pauses
    /// if the pause should not count. This is local arithmetic, with no I/O.
    /// ```
    /// use lutin_android_bridge::network::{TrafficSnapshot, TrafficChange};
    /// fn device_rx(previous: &TrafficSnapshot, now: &TrafficSnapshot) -> Option<TrafficChange> {
    ///     Some(now.delta_since(previous)?.device.rx)
    /// }
    /// ```
    pub fn delta_since(&self, previous: &Self) -> Option<TrafficDelta> {
        let elapsed = self.elapsed_realtime.checked_sub(previous.elapsed_realtime)?;
        if elapsed.is_zero() {
            return None;
        }
        let change = |old: Option<u64>, new: Option<u64>| {
            let (Some(old), Some(new)) = (old, new) else { return TrafficChange::Unavailable };
            match new.checked_sub(old) {
                Some(bytes) => TrafficChange::Measured {
                    bytes,
                    bytes_per_second: bytes as f64 / elapsed.as_secs_f64(),
                },
                None => TrafficChange::Reset,
            }
        };
        let rates = |old: TrafficCounters, new: TrafficCounters| TrafficRates {
            rx: change(old.rx_bytes, new.rx_bytes),
            tx: change(old.tx_bytes, new.tx_bytes),
        };
        Some(TrafficDelta {
            elapsed,
            device: rates(previous.device, self.device),
            mobile: rates(previous.mobile, self.mobile),
            app: rates(previous.app, self.app),
        })
    }
}

/// Read Android device, mobile and own-UID byte counters once. Requires an
/// initialized `ui_app!`, not INTERNET, usage access or a VPN. Does not inspect
/// packets or query other UIDs. A platform failure is an error; unsupported
/// counters are individually `None`. These are not billing or payload totals.
/// For monitoring, call from a worker periodically while visible and use
/// [`TrafficSnapshot::delta_since`], not an assumed polling period.
/// ```no_run
/// use lutin_android_bridge::network;
/// let sample = network::traffic()?;
/// println!("{:?}", sample.device.rx_bytes);
/// # Ok::<(), network::Error>(())
/// ```
pub fn traffic() -> Result<TrafficSnapshot> {
    #[cfg(target_os = "android")]
    {
        TrafficSnapshot::read_android()
    }
    #[cfg(not(target_os = "android"))]
    {
        Err(Error::NoActivity)
    }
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
fn dns_name(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

// Some system resolvers interpret shortened, octal or hex forms as IP
// addresses. Never let an invalid numeric literal fall back to such a lookup.
fn numeric_alias(host: &str) -> bool {
    host.split('.').all(|part| {
        part.bytes().all(|b| b.is_ascii_digit())
            || part.strip_prefix("0x").or_else(|| part.strip_prefix("0X"))
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    }) && host.parse::<std::net::Ipv4Addr>().is_err()
}

#[cfg(target_os = "android")]
pub(crate) struct IdnName<'a>(pub &'a str);

/// Convert a single host to ASCII locally, without DNS, I/O or permissions.
/// Accepts IPv4 and IPv6 (optionally bracketed), returning a bare IP, or a
/// DNS host with nonempty labels of at most 63 ASCII bytes, 253 bytes total.
/// No scheme, credentials, port, path, trailing root dot or service labels.
/// U+3002, U+FF0E and U+FF61 are recognized as label separators.
///
/// Non-ASCII labels require an initialized Android `ui_app!` and use
/// `java.net.IDN` with STD3 rules. This is safe to call on the UI thread.
/// Only labels that round-trip apart from simple case changes are accepted.
/// For lossy or ambiguous mappings, use the exact ASCII A-label (`xn--...`)
/// obtained from the domain owner. This does not check visual lookalikes.
/// ```
/// use lutin_android_bridge::network::ascii_host;
/// let host = ascii_host("example\u{3002}com")?;
/// assert_eq!(host, "example.com");
/// # Ok::<(), lutin_android_bridge::network::Error>(())
/// ```
pub fn ascii_host(host: &str) -> Result<String> {
    if host.len() > 1024 {
        return Err(Error::InvalidEndpoint);
    }
    let name = host.replace(['\u{3002}', '\u{ff0e}', '\u{ff61}'], ".");
    if let Ok(ip) = name.parse::<IpAddr>() {
        return Ok(ip.to_string());
    }
    if let Some(ip) = name.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>()
            .map(|v| v.to_string())
            .map_err(|_| Error::InvalidEndpoint);
    }
    let ascii = if name.is_ascii() {
        name
    } else {
        // Reject IDNA deviations and Nameprep's mapped-to-nothing characters
        // independently of the platform version. Check other losses on decode.
        if name.chars().any(|c| matches!(c,
            '\u{df}' | '\u{1e9e}' | '\u{3c2}' | '\u{ad}' | '\u{34f}' | '\u{1806}'
            | '\u{180b}'..='\u{180d}' | '\u{200b}'..='\u{200d}' | '\u{2060}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        )) {
            return Err(Error::AmbiguousIdn);
        }
        if name.chars().count() > 253 || name.split('.').any(|label| {
            label.is_empty() || label.chars().count() > 63
                || label.starts_with('-') || label.ends_with('-')
                || label.chars().any(|c| c.is_control() || c.is_whitespace()
                    || (c.is_ascii() && !c.is_ascii_alphanumeric() && c != '-'))
        }) {
            return Err(Error::InvalidEndpoint);
        }
        #[cfg(target_os = "android")]
        {
            IdnName(&name).encode()?
        }
        #[cfg(not(target_os = "android"))]
        {
            return Err(Error::NoActivity);
        }
    };
    if !dns_name(&ascii) || numeric_alias(&ascii) {
        return Err(Error::InvalidEndpoint);
    }
    Ok(ascii)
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
    // Like `check_https`: `127.1` or `0x7f.1` is no DNS name, and the resolver
    // would quietly turn it into an address.
    if port == 0 || (!ip && (!dns_name(host) || numeric_alias(host))) {
        return Err(Error::InvalidEndpoint);
    }
    #[cfg(target_os = "android")]
    {
        crate::raw::android::inspect_tls(host, port, ip)
    }
    #[cfg(not(target_os = "android"))]
    {
        Err(Error::NoActivity)
    }
}

/// Maximum response payload sampled by one [`WebMode::Download`] (bytes).
/// ```
/// use lutin_android_bridge::network::WEB_BYTE_LIMIT;
/// let mebibytes = WEB_BYTE_LIMIT / (1 << 20);
/// ```
pub const WEB_BYTE_LIMIT: u64 = 8 << 20;

/// Overall budget for one [`check_https`] or [`post_https`], including connection setup.
/// ```
/// use lutin_android_bridge::network::WEB_TIME_LIMIT;
/// let seconds = WEB_TIME_LIMIT.as_secs();
/// ```
pub const WEB_TIME_LIMIT: Duration = Duration::from_secs(15);

/// Both modes make one GET (INTERNET). Only choose `Download` on explicit request.
/// ```
/// use lutin_android_bridge::network::WebMode;
/// let headers_only = WebMode::Status;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebMode {
    /// Stop at the response headers; do not consume the body.
    Status,
    /// Sample a successful response up to the byte and time limits, discarding data.
    Download,
}

/// How a requested body sample ended. A limit is not an I/O failure.
/// ```
/// use lutin_android_bridge::network::DownloadStop;
/// let finished = DownloadStop::Complete;
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadStop {
    Complete,
    ByteLimit,
    TimeLimit,
    /// Invalid framing, premature EOF or an I/O failure after the headers.
    Interrupted(String),
}

/// Measured response payload, excluding HTTP headers and chunk framing.
/// The clock runs from sending the GET through the sample, including the wait
/// for the first byte but excluding DNS, TCP and TLS setup. No body is retained.
/// ```
/// use lutin_android_bridge::network::DownloadSample;
/// fn received(s: &DownloadSample) -> u64 { s.bytes }
/// ```
#[derive(Debug, Clone)]
pub struct DownloadSample {
    pub bytes: u64,
    pub elapsed: Duration,
    pub stop: DownloadStop,
}
impl DownloadSample {
    /// Effective payload bytes per second, not a link speed. No estimate for
    /// an empty sample or a zero clock interval. Check `stop` for partial data.
    /// ```
    /// use lutin_android_bridge::network::DownloadSample;
    /// fn kib_per_sec(s: &DownloadSample) -> Option<f64> {
    ///     s.bytes_per_second().map(|n| n / 1024.)
    /// }
    /// ```
    pub fn bytes_per_second(&self) -> Option<f64> {
        (self.bytes != 0 && !self.elapsed.is_zero())
            .then_some(self.bytes as f64 / self.elapsed.as_secs_f64())
    }
}

/// A closed HTTPS exchange. Non-2xx responses are reports, not transport errors.
/// Header values are untrusted text, not instructions to open another address.
/// ```
/// use lutin_android_bridge::network::WebReport;
/// fn successful(r: &WebReport) -> bool { (200..300).contains(&r.status) }
/// ```
#[derive(Debug, Clone)]
pub struct WebReport {
    /// The URL supplied by the caller, including any query string.
    pub url: String,
    pub status: u16,
    /// From the start of the operation through the final response headers.
    pub elapsed: Duration,
    pub content_type: Option<String>,
    /// Declared Content-Length, never used as the number of bytes transferred.
    pub content_length: Option<u64>,
    /// Location as sent, possibly relative. Never followed.
    pub location: Option<String>,
    /// Peer certificates and stage timings from this same verified session.
    /// `None` means session metadata could not be read, not a trust bypass.
    /// Failed TLS verification always prevents the GET and returns an error.
    pub tls: Option<TlsReport>,
    /// Only for `Download` on 2xx responses other than 204 and 205.
    pub download: Option<DownloadSample>,
}

/// A complete response to [`post_https`], including non-2xx responses. The body
/// is dechunked, not interpreted as text, and omitted from debug formatting.
/// Reading an existing response requires no permissions.
/// ```
/// use lutin_android_bridge::network::PostResponse;
/// fn payload(r: &PostResponse) -> &[u8] { &r.body }
/// ```
#[derive(Clone)]
pub struct PostResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}
impl std::fmt::Debug for PostResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostResponse")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

pub(crate) const POST_BODY_LIMIT: usize = 1 << 20;

/// `check_https` and `post_https`: one fixed request on one connection.
/// [`HttpRequest`] uses the pooled client in `client`.
#[cfg(target_os = "android")]
pub(crate) enum WebMethod<'a> {
    Get(WebMode),
    Post(&'a [u8]),
}

#[cfg(target_os = "android")]
pub(crate) struct WebRequest<'a> {
    pub url: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub headers: String,
    pub method: WebMethod<'a>,
}

/// What one connection produced: the final response's report and the sink
/// (holding collected bytes).
#[cfg(target_os = "android")]
pub(crate) struct Exchange<'w> {
    pub report: WebReport,
    pub sink: response::Sink<'w>,
}

#[cfg(any(target_os = "android", test))]
pub(crate) mod inflate;
#[cfg(any(target_os = "android", test))]
pub(crate) mod hpack;
#[cfg(any(target_os = "android", test))]
pub(crate) mod response;
#[cfg(any(target_os = "android", test))]
pub(crate) mod h2;
#[cfg(any(target_os = "android", test))]
pub(crate) mod client;
#[cfg(target_os = "android")]
pub(crate) use crate::raw::android::network_client as android_client;
mod cookies;
pub(crate) mod http;
pub use cookies::CookieJar;
pub use http::{HttpRequest, HttpResponse, HTTP_RESPONSE_LIMIT};

/// Close the idle connections [`HttpRequest`] keeps for reuse, for example
/// after the device changes networks or before the app goes to the
/// background. Requests in flight are not affected. Returns at once: the
/// sockets close on a short-lived thread, so the UI thread may call it. A
/// no-op off Android.
/// ```
/// lutin_android_bridge::network::close_idle_connections();
/// ```
#[doc(alias = "evictAll")]
#[doc(alias = "connection pool")]
pub fn close_idle_connections() {
    #[cfg(target_os = "android")]
    android_client::close_idle();
}

fn web_origin(authority: &str) -> Result<(&str, u16)> {
    web_origin_port(authority, 443)
}

fn web_origin_port(authority: &str, default_port: u16) -> Result<(&str, u16)> {
    let (host, suffix) = if let Some(literal) = authority.strip_prefix('[') {
        let (ip, rest) = literal.split_once(']').ok_or(Error::InvalidUrl)?;
        ip.parse::<std::net::Ipv6Addr>().map_err(|_| Error::InvalidUrl)?;
        (ip, rest)
    } else {
        let (host, rest) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        if !dns_name(host) || numeric_alias(host) {
            return Err(Error::InvalidUrl);
        }
        (host, rest)
    };
    let port = if suffix.is_empty() {
        default_port
    } else {
        suffix.strip_prefix(':')
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or(Error::InvalidUrl)?
    };
    Ok((host, port))
}

/// Validate a URL using the same rules as [`check_https`] and borrow its host
/// without IPv6 brackets. The port defaults to 443. No DNS, I/O or permission.
/// ```
/// use lutin_android_bridge::network::https_endpoint;
/// assert_eq!(https_endpoint("https://[::1]:8443/path").unwrap(), ("::1", 8443));
/// ```
pub fn https_endpoint(url: &str) -> Result<(&str, u16)> {
    let (host, port, ..) = https_parts(url)?;
    Ok((host, port))
}

/// Normalize only the host of an absolute HTTPS URL, without making a request.
/// Use the result for [`https_endpoint`] or [`check_https`]. Only the host may
/// contain non-ASCII input; the port, path and query are preserved byte for byte
/// and the complete result must pass the original strict ASCII URL validation.
/// Credentials and fragments are not accepted. Requires no permission; see
/// [`ascii_host`] for Android requirements and ambiguous IDN mappings.
/// ```
/// use lutin_android_bridge::network::ascii_https_url;
/// let url = ascii_https_url("https://example\u{ff0e}com:8443/a%20b?q=1")?;
/// assert_eq!(url, "https://example.com:8443/a%20b?q=1");
/// # Ok::<(), lutin_android_bridge::network::Error>(())
/// ```
pub fn ascii_https_url(url: &str) -> Result<String> {
    let (authority, _) = https_authority(url)?;
    let mut result = url.to_owned();
    // Never split or rewrite bracketed IPs, and never map port or URL syntax.
    if !authority.is_ascii() && !authority.starts_with('[') {
        let host = authority.split_once(':').map_or(authority, |(host, _)| host);
        let ascii = ascii_host(host).map_err(|e| match e {
            Error::InvalidEndpoint => Error::InvalidUrl,
            other => other,
        })?;
        let start = "https://".len();
        result.replace_range(start..start + host.len(), &ascii);
    }
    https_endpoint(&result)?;
    Ok(result)
}

fn https_authority(url: &str) -> Result<(&str, &str)> {
    if url.len() > 8192 {
        return Err(Error::Limit("HTTPS URL (8192 bytes)"));
    }
    let rest = url.split_once("://")
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("https"))
        .map(|(_, rest)| rest)
        .ok_or(Error::InvalidUrl)?;
    Ok(rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len())))
}

fn https_parts(url: &str) -> Result<(&str, u16, &str, &str)> {
    let (authority, resource) = https_authority(url)?;
    let (host, port) = web_origin(authority)?;
    check_resource(resource)?;
    Ok((host, port, authority, resource))
}

/// [`HttpRequest`]'s URL rules: those of [`https_endpoint`], plus `http://`
/// (default port 80). Returns whether it is HTTPS, the host without IPv6
/// brackets, the port, the authority as written and the path with query.
pub(crate) fn url_parts(url: &str) -> Result<(bool, &str, u16, &str, &str)> {
    if url.len() > 8192 {
        return Err(Error::Limit("HTTP URL (8192 bytes)"));
    }
    let (scheme, rest) = url.split_once("://").ok_or(Error::InvalidUrl)?;
    let secure = if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        false
    } else {
        return Err(Error::InvalidUrl);
    };
    let (authority, resource) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let (host, port) = web_origin_port(authority, if secure { 443 } else { 80 })?;
    check_resource(resource)?;
    Ok((secure, host, port, authority, resource))
}

fn check_resource(resource: &str) -> Result<()> {
    let mut input = resource.bytes();
    while let Some(b) = input.next() {
        if b == b'%' {
            if !(0..2).all(|_| input.next().is_some_and(|c| c.is_ascii_hexdigit())) {
                return Err(Error::InvalidUrl);
            }
        } else if !b.is_ascii_graphic() || b"\"#<>\\^`{|}".contains(&b) {
            return Err(Error::InvalidUrl);
        }
    }
    Ok(())
}

/// Check one user-selected HTTPS URL on a worker thread (INTERNET, Android
/// `ui_app!`). Supply an absolute ASCII URL of at most 8192 bytes with a DNS
/// name (IDNs as A-labels), IPv4 or bracketed IPv6, optional port, and a
/// percent-encoded path/query. No userinfo or fragments. Queries are sent as
/// supplied and are included in the returned report.
///
/// Uses Android's TLS trust and HTTPS host checks before sending a direct
/// HTTP/1.1 GET. No cookies, authentication, redirects, retries, caching or
/// files. `Status` stops at the headers (up to 64 KiB; transport buffers may
/// read ahead). `Download` discards up to [`WEB_BYTE_LIMIT`] payload bytes;
/// transfer framing is bounded separately. No content decoding is performed.
///
/// Calls may run in parallel on several workers, each with its own
/// connection. Set `cancel`
/// (e.g. `TaskContext::cancel_flag`) to stop with [`Error::Canceled`]. The
/// [`WEB_TIME_LIMIT`] deadline covers setup and sampling. Android DNS may
/// return later; no connection is started after cancellation or expiry.
/// ```no_run
/// use lutin_android_bridge::network::{check_https, WebMode};
/// use std::sync::atomic::AtomicBool;
/// let task = std::thread::spawn(|| {
///     check_https("https://example.com/", WebMode::Status, &AtomicBool::new(false))
/// });
/// ```
pub fn check_https(url: &str, mode: WebMode, cancel: &AtomicBool) -> Result<WebReport> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Canceled);
    }
    let (host, port, authority, resource) = https_parts(url)?;
    #[cfg(target_os = "android")]
    {
        let slash = if resource.starts_with('/') { "" } else { "/" };
        let headers = format!(
            "GET {slash}{resource} HTTP/1.1\r\nHost: {authority}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        WebRequest { url, host, port, headers, method: WebMethod::Get(mode) }
            .run(&response::Budget::new(WEB_TIME_LIMIT, cancel), response::Sink::Discard)
            .map(|exchange| exchange.report)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (host, port, authority, resource, mode);
        Err(Error::NoActivity)
    }
}

/// Send one POST on a worker thread (Android `ui_app!`, INTERNET). The URL
/// uses the [`https_endpoint`] rules. `content_type` is any media type, with
/// parameters if needed (`application/json`, `text/plain; charset=utf-8`,
/// `application/x-www-form-urlencoded`); it is sent as given. Supply the final
/// bytes: no serialization, newline conversion or logging. Content-Length is
/// the byte count, including for an empty body.
///
/// A direct JSSE connection verifies the server certificate and hostname
/// before sending. Not implemented yet: other headers, cookies, credentials,
/// following redirects, retries and proxies. A redirect is returned as a
/// response. The server may already have processed the request on
/// cancellation, timeout or read failure, so a retry may repeat it.
///
/// Request and response bodies are each limited to 1 MiB. Fixed-length,
/// chunked and EOF-delimited responses are supported. Unsupported encodings,
/// ambiguous framing, incomplete bodies and limit violations return errors,
/// not partial data. Headers are limited to 64 KiB, chunk metadata to 256 KiB
/// and individual lines to 16 KiB. Same parallelism, cancellation flag
/// semantics and [`WEB_TIME_LIMIT`] (including setup) as [`check_https`].
/// ```no_run
/// use lutin_android_bridge::network;
/// use std::sync::atomic::AtomicBool;
/// fn send_confirmed(url: &str, edited: &str, cancel: &AtomicBool)
///     -> network::Result<network::PostResponse>
/// {
///     network::post_https(url, "text/plain", edited.as_bytes(), cancel)
/// }
/// ```
pub fn post_https(
    url: &str,
    content_type: &str,
    body: &[u8],
    cancel: &AtomicBool,
) -> Result<PostResponse> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Canceled);
    }
    if body.len() > POST_BODY_LIMIT {
        return Err(Error::Limit("POST request body (1 MiB)"));
    }
    let media = media_type(content_type)?;
    let (host, port, authority, resource) = https_parts(url)?;
    #[cfg(target_os = "android")]
    {
        let slash = if resource.starts_with('/') { "" } else { "/" };
        let headers = format!(
            "POST {slash}{resource} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: {media}\r\nContent-Length: {}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            body.len(),
        );
        let exchange = WebRequest { url, host, port, headers, method: WebMethod::Post(body) }
            .run(&response::Budget::new(WEB_TIME_LIMIT, cancel), response::Sink::Collect(Vec::with_capacity(16 << 10)))?;
        let response::Sink::Collect(body) = exchange.sink else { unreachable!("POST collects its body") };
        Ok(PostResponse { status: exchange.report.status, content_type: exchange.report.content_type, body })
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (host, port, authority, resource, media);
        Err(Error::NoActivity)
    }
}

/// A header value that stays one header: `type/subtype` plus optional
/// parameters, no control characters (CR, LF, NUL) and no non-ASCII bytes.
fn media_type(value: &str) -> Result<&str> {
    let value = value.trim_matches([' ', '\t']);
    let essence = value.split(';').next().unwrap_or("").trim_end_matches([' ', '\t']);
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b));
    let valid = essence.split_once('/').is_some_and(|(kind, sub)| token(kind) && token(sub))
        && value.bytes().all(|b| b == b'\t' || (b' '..=b'~').contains(&b));
    if valid { Ok(value) } else { Err(Error::InvalidContentType) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_accepts_any_well_formed_media_type_and_refuses_header_breaks() {
        for ok in ["application/json", "TEXT/PLAIN", "text/plain; charset=utf-8", "application/x-www-form-urlencoded", "application/vnd.api+json", " image/png "] {
            assert!(media_type(ok).is_ok(), "{ok}");
        }
        for bad in ["", "json", "/json", "text/", "text/plain\r\nX-Evil: 1", "text/plain\n", "a b/c", "text/plain\0", "text/плейн"] {
            assert!(matches!(media_type(bad), Err(Error::InvalidContentType)), "{bad:?}");
        }
    }

    #[test]
    fn inspect_tls_refuses_numeric_aliases_like_check_https() {
        for host in ["127.1", "0x7f.1", "0x7f000001", "123", "1.2.3"] {
            assert!(matches!(inspect_tls(host, 443), Err(Error::InvalidEndpoint)), "{host}");
            assert!(matches!(check_https(&format!("https://{host}/"), WebMode::Status, &AtomicBool::new(false)), Err(Error::InvalidUrl)), "{host}");
        }
        // Real addresses and names still reach the platform (absent on the host).
        for host in ["127.0.0.1", "::1", "example.com", "1.example"] {
            assert!(matches!(inspect_tls(host, 443), Err(Error::NoActivity)), "{host}");
        }
    }
}
