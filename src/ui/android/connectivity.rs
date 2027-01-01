//! Activity-bound connectivity queries and wake notifications.
use super::*;
use crate::network::{
    self as net, NetworkInfo, NetworkWatch, Transport, WifiBand, WifiInfo, WifiState,
};
use crate::raw::android::{
    network::{checked, optional, string},
    DefaultNetworkRegistration, DefaultNetworkSubscription,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

const CM: &CStr = c"android/net/ConnectivityManager";
const CAPS: &CStr = c"android/net/NetworkCapabilities";
const PROPS: &CStr = c"android/net/LinkProperties";
const WIFI: &CStr = c"android/net/wifi/WifiInfo";
const NETWORK_PERMISSION: &str = "android.permission.ACCESS_NETWORK_STATE";

impl Jni<'_, '_> {
    fn entries(
        &self,
        props: Obj,
        get: &CStr,
        mut use_item: impl FnMut(Obj) -> Result<()>,
    ) -> Result<()> {
        let list = self.object(props, PROPS, get, c"()Ljava/util/List;")?;
        let len = self.list_len(list.ptr)?;
        if !(0..=4096).contains(&len) {
            return Err(Error::ArrayTooLarge);
        }
        for i in 0..len {
            let v = self.list_get(list.ptr, i)?;
            use_item(v.ptr)?;
        }
        Ok(())
    }
}
fn radio(f: u32) -> (Option<WifiBand>, Option<u32>) {
    use WifiBand::*;
    let (band, base, step) = match f {
        2484 => return (Some(Ghz2_4), Some(14)),
        2412..=2472 => (Ghz2_4, 2407, 5),
        4910..=4980 => (Ghz5, 4000, 5),
        5160..=5885 => (Ghz5, 5000, 5),
        5935 => return (Some(Ghz6), Some(2)),
        5955..=7115 => (Ghz6, 5950, 5),
        58320..=69120 => (Ghz60, 56160, 2160),
        _ => return (None, None),
    };
    (
        Some(band),
        (f - base).is_multiple_of(step).then_some((f - base) / step),
    )
}
impl Frame<'_, '_> {
    fn wifi_metrics(&self, caps: Obj) -> Result<WifiState> {
        if !self.granted("android.permission.ACCESS_WIFI_STATE") {
            return Ok(WifiState::PermissionDenied);
        }
        let j = &self.j;
        let info = optional(j.object(
            caps,
            CAPS,
            c"getTransportInfo",
            c"()Landroid/net/TransportInfo;",
        ))?;
        let Some(info) = info else {
            return Ok(WifiState::Unavailable);
        };
        // SAFETY: a live TransportInfo may be e.g. a VPN rather than WifiInfo.
        if !unsafe { j.0.find_class(WIFI)?.is_instance(info.ptr) }? {
            return Ok(WifiState::Unavailable);
        }
        let int = |name: &CStr| j.number(info.ptr, WIFI, name, c"()I", &[]);
        let positive = |name: &CStr| int(name).map(|n| (n > 0).then_some(n as u32));
        let rssi = int(c"getRssi")?;
        let frequency_mhz = positive(c"getFrequency")?;
        let (band, channel) = radio(frequency_mhz.unwrap_or_default());
        Ok(WifiState::Connected(WifiInfo {
            rssi_dbm: (-126..=0).contains(&rssi).then_some(rssi),
            frequency_mhz,
            band,
            channel,
            link_mbps: positive(c"getLinkSpeed")?,
            tx_mbps: positive(c"getTxLinkSpeedMbps")?,
            rx_mbps: positive(c"getRxLinkSpeedMbps")?,
        }))
    }
    /// The tethering state is a sticky broadcast: registering no receiver returns it.
    pub(super) fn shared_interfaces(&self) -> net::Result<Vec<String>> {
        let read = || -> Result<Vec<String>> {
            let j = &self.j;
            let action = new_key(j.0, "android.net.conn.TETHER_STATE_CHANGED")?;
            let filter = j.construct(
                c"android/content/IntentFilter",
                c"(Ljava/lang/String;)V",
                &[obj(action.ptr)],
            )?;
            let state = optional(j.call(
                self.activity,
                c"android/content/Context",
                c"registerReceiver",
                c"(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;",
                &[null(), obj(filter.ptr)],
            ))?;
            // Never sent since the start: nothing has been shared yet.
            let Some(state) = state else {
                return Ok(Vec::new());
            };
            let extra = new_key(j.0, "tetherArray")?;
            let names = optional(j.call(
                state.ptr,
                c"android/content/Intent",
                c"getStringArrayListExtra",
                c"(Ljava/lang/String;)Ljava/util/ArrayList;",
                &[obj(extra.ptr)],
            ))?;
            let Some(names) = names else {
                return Ok(Vec::new());
            };
            (0..j.list_len(names.ptr)?.clamp(0, 64))
                .map(|i| string(j.list_get(names.ptr, i)?))
                .collect()
        };
        checked(self.j.0, read().map_err(Into::into))
    }
    pub(super) fn read_network(&self) -> net::Result<Option<NetworkInfo>> {
        if !self.granted(NETWORK_PERMISSION) {
            return Err(net::Error::Permission(NETWORK_PERMISSION));
        }
        checked(self.j.0, self.snapshot().map_err(Into::into))
    }
    fn snapshot(&self) -> Result<Option<NetworkInfo>> {
        let j = &self.j;
        let cm = j.0.find_class(CM)?;
        let manager = j.activity_object(
            self.activity,
            c"getSystemService",
            c"(Ljava/lang/Class;)Ljava/lang/Object;",
            obj(cm.0.ptr),
        )?;
        // getActiveNetwork is UID-specific: the library's VPN excludes its
        // own app. Do not guess an upstream by picking the first visible link.
        let Some(active) = optional(j.object(
            manager.ptr,
            CM,
            c"getActiveNetwork",
            c"()Landroid/net/Network;",
        ))?
        else {
            return Ok(None);
        };
        let query = |name: &CStr, sig: &CStr| {
            optional(j.call(manager.ptr, CM, name, sig, &[obj(active.ptr)]))
        };
        let Some(caps) = query(
            c"getNetworkCapabilities",
            c"(Landroid/net/Network;)Landroid/net/NetworkCapabilities;",
        )?
        else {
            return Ok(None);
        };
        let Some(props) = query(
            c"getLinkProperties",
            c"(Landroid/net/Network;)Landroid/net/LinkProperties;",
        )?
        else {
            return Ok(None);
        };
        // SAFETY: local returned by getNetworkCapabilities in this JNI frame.
        let flags = unsafe { j.0.network_availability_from_callback(caps.ptr) }?;
        use Transport::*;
        let mut transports = Vec::new();
        for (code, kind) in [
            (0, Cellular),
            (1, Wifi),
            (2, Bluetooth),
            (3, Ethernet),
            (4, Vpn),
            (8, Usb),
            (10, Satellite),
        ] {
            if j.number(caps.ptr, CAPS, c"hasTransport", c"(I)Z", &[int(code)])? != 0 {
                transports.push(kind);
            }
        }
        if transports.is_empty() {
            transports.push(Other);
        }
        let wifi = if transports.contains(&Wifi) {
            self.wifi_metrics(caps.ptr)?
        } else {
            WifiState::NotConnected
        };
        let via_vpn = transports.contains(&Vpn);
        let interface = optional(j.object(
            props.ptr,
            PROPS,
            c"getInterfaceName",
            c"()Ljava/lang/String;",
        ))?
        .map(string)
        .transpose()?;
        let mtu = {
            let n = j.number(props.ptr, PROPS, c"getMtu", c"()I", &[])?;
            (n > 0).then_some(n as u32)
        };
        let mut addresses = vec![];
        let mut dns = vec![];
        let mut gateways = vec![];
        j.entries(props.ptr, c"getLinkAddresses", |p| {
            let link = c"android/net/LinkAddress";
            let addr = j.object(p, link, c"getAddress", c"()Ljava/net/InetAddress;")?;
            let ip = j.ip(addr.ptr)?;
            let bits = j.number(p, link, c"getPrefixLength", c"()I", &[])?;
            if (0..=if ip.is_ipv4() { 32 } else { 128 }).contains(&bits) {
                addresses.push((ip, bits as u8));
            }
            Ok(())
        })?;
        j.entries(props.ptr, c"getDnsServers", |p| {
            dns.push(j.ip(p)?);
            Ok(())
        })?;
        j.entries(props.ptr, c"getRoutes", |p| {
            let route = c"android/net/RouteInfo";
            if j.number(p, route, c"isDefaultRoute", c"()Z", &[])? != 0 {
                if let Some(addr) =
                    optional(j.object(p, route, c"getGateway", c"()Ljava/net/InetAddress;"))?
                {
                    let ip = j.ip(addr.ptr)?;
                    if !ip.is_unspecified() && !gateways.contains(&ip) {
                        gateways.push(ip);
                    }
                }
            }
            Ok(())
        })?;
        Ok(Some(NetworkInfo {
            interface,
            addresses,
            gateways,
            dns,
            mtu,
            transports,
            metered: !flags.not_metered,
            via_vpn,
            validated: flags.validated,
            wifi,
        }))
    }
    pub(super) fn watch_network(&self) -> net::Result<NetworkWatch> {
        if !self.granted(NETWORK_PERMISSION) {
            return Err(net::Error::Permission(NETWORK_PERMISSION));
        }
        checked(self.j.0, self.subscribe())
    }
    fn subscribe(&self) -> net::Result<NetworkWatch> {
        const N: &str = "Landroid/net/Network;";
        let dex = crate::dex::registered_subclass(
            "Ldev/lutinrs/ui/NetworkChange;",
            "Landroid/net/ConnectivityManager$NetworkCallback;",
            &[
                crate::Method {
                    name: "onAvailable",
                    params: &[N],
                    ret: "V",
                },
                crate::Method {
                    name: "onLost",
                    params: &[N],
                    ret: "V",
                },
                crate::Method {
                    name: "onCapabilitiesChanged",
                    params: &[N, "Landroid/net/NetworkCapabilities;"],
                    ret: "V",
                },
                crate::Method {
                    name: "onLinkPropertiesChanged",
                    params: &[N, "Landroid/net/LinkProperties;"],
                    ret: "V",
                },
            ],
        );
        let env = self.j.0;
        let vm = VM.get().ok_or(net::Error::NoActivity)?;
        let method = |name: &'static CStr, sig: &'static CStr, f: *mut c_void| {
            NativeMethod::new(name, sig, NonNull::new(f).unwrap()).ok_or(Error::InvalidClassName)
        };
        // SAFETY: generated class invokes the framework constructor. Native
        // callbacks have the exact respective signatures; all arguments borrowed.
        let class = unsafe {
            let loader = env.activity_class_loader(self.activity)?;
            let class = env.load_embedded_dex_class(
                Some(loader.as_raw()),
                &dex,
                c"dev.lutinrs.ui.NetworkChange",
            )?;
            class.register_natives(&[
                method(
                    c"onAvailable",
                    c"(Landroid/net/Network;)V",
                    changed as *mut c_void,
                )?,
                method(
                    c"onLost",
                    c"(Landroid/net/Network;)V",
                    changed as *mut c_void,
                )?,
                method(
                    c"onCapabilitiesChanged",
                    c"(Landroid/net/Network;Landroid/net/NetworkCapabilities;)V",
                    details as *mut c_void,
                )?,
                method(
                    c"onLinkPropertiesChanged",
                    c"(Landroid/net/Network;Landroid/net/LinkProperties;)V",
                    details as *mut c_void,
                )?,
            ])?;
            class
        };
        // SAFETY: constructor-only subclass above; each registration gets a distinct instance.
        let cb = unsafe { class.construct_no_args() }?;
        let dirty = Arc::new(AtomicBool::new(false));
        let target = Arc::new(Target {
            callback: vm.keep_instance(&cb)?,
            dirty: dirty.clone(),
            wake: self.waker(),
        });
        let mut guard = Subscription {
            target,
            registration: None,
        };
        targets().push(Arc::downgrade(&guard.target));
        // SAFETY: fresh initialized callback, registered in the registry before
        // JNI dispatch. No callback borrows Screen or queries the manager.
        let registration =
            unsafe { vm.register_app_default_network(env, self.activity, cb.0.ptr) }?;
        match registration {
            DefaultNetworkRegistration::Registered(sub) => guard.registration = Some(sub),
            DefaultNetworkRegistration::PermissionUnavailable(_) => {
                return Err(net::Error::Permission(NETWORK_PERMISSION))
            }
            DefaultNetworkRegistration::WrongCallbackType => {
                return Err(Error::InvalidClassName.into())
            }
            DefaultNetworkRegistration::Uncertain {
                subscription,
                error,
            } => {
                guard.registration = Some(subscription);
                return checked(env, Err(error.into()));
            }
        }
        Ok(NetworkWatch {
            changed: dirty,
            _subscription: Box::new(guard),
        })
    }
}
struct Target {
    callback: Global,
    dirty: Arc<AtomicBool>,
    wake: crate::task::Waker,
}
struct Subscription {
    target: Arc<Target>,
    registration: Option<DefaultNetworkSubscription<'static, 'static>>,
}
fn targets() -> std::sync::MutexGuard<'static, Vec<std::sync::Weak<Target>>> {
    static TARGETS: Mutex<Vec<std::sync::Weak<Target>>> = Mutex::new(Vec::new());
    TARGETS.lock().unwrap_or_else(|e| e.into_inner())
}
impl Drop for Subscription {
    fn drop(&mut self) {
        targets().retain(|t| t.as_ptr() != Arc::as_ptr(&self.target));
        if let (Some(vm), Some(reg)) = (VM.get(), self.registration.as_mut()) {
            let _ = vm.with_attached_env(|env| {
                if let Err(e) | Ok(crate::raw::android::DefaultNetworkClose::Uncertain(e)) =
                    reg.unregister(env)
                {
                    report(env, &e);
                }
            });
        }
    }
}
type Raw = *mut c_void;
extern "system" fn details(raw: Raw, receiver: Raw, n: Raw, _: Raw) {
    changed(raw, receiver, n)
}
extern "system" fn changed(raw: Raw, receiver: Raw, _: Raw) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: registered JNI callback and its live receiver, only used in this frame.
        let (Ok(env), Some(receiver)) = (unsafe { Env::from_raw(raw) }, NonNull::new(receiver))
        else {
            return;
        };
        let live = targets()
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .collect::<Vec<_>>();
        for t in live {
            let same = t
                .callback
                .local(&env)
                .and_then(|cb| unsafe { env.is_same_object(cb.0.ptr, receiver) });
            match same {
                Ok(true) => {
                    if !t.dirty.swap(true, Ordering::AcqRel) {
                        t.wake.wake();
                    }
                    break;
                }
                Err(e) => {
                    report(&env, &e);
                    break;
                }
                Ok(false) => {}
            }
        }
    });
}
