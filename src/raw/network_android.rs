//! Default network and peer diagnostics for the UI host.
use super::*;
use crate::network::{
    self as net, NetworkInfo, NetworkWatch, Transport, WifiBand, WifiInfo, WifiState,
};
use crate::raw::android::{
    calls::copy_string_bounded, DefaultNetworkRegistration, DefaultNetworkSubscription,
};
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
#[path = "network_tls.rs"]
mod tls;
#[path = "network_web.rs"]
mod web;
#[path = "tls_engine.rs"]
pub(crate) mod tls_engine;
pub(crate) use tls::inspect_tls;

const CM: &CStr = c"android/net/ConnectivityManager";
const CAPS: &CStr = c"android/net/NetworkCapabilities";
const PROPS: &CStr = c"android/net/LinkProperties";
const WIFI: &CStr = c"android/net/wifi/WifiInfo";
const NETWORK_PERMISSION: &str = "android.permission.ACCESS_NETWORK_STATE";

impl From<Error> for net::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::ArrayTooLarge => Self::Limit("network lists or certificate data"),
            Error::StringTooLong => Self::Limit("network text (16 Ki UTF-16 units)"),
            _ => Self::Platform(format!("Android network call failed: {e}")),
        }
    }
}
fn optional<T>(r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(Error::NullResult(_)) => Ok(None),
        Err(e) => Err(e),
    }
}
fn string(value: OwnedRef<'_, '_>) -> Result<String> {
    copy_string_bounded(value, 16 * 1024).map(|x| x.0)
}
fn error_message(env: &Env<'_>) -> Option<String> {
    let message = || -> Result<String> {
        let table = env.table()?;
        // SAFETY: ExceptionOccurred/Clear are valid while an exception is pending.
        let thrown = unsafe {
            let take = addr_of!((*table).exception_occurred)
                .read()
                .ok_or(Error::MissingFunction("ExceptionOccurred"))?;
            let clear = addr_of!((*table).exception_clear)
                .read()
                .ok_or(Error::MissingFunction("ExceptionClear"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let raw = take(env.ptr.as_ptr());
            clear(env.ptr.as_ptr());
            env.owned_ref(raw, delete, "network exception")?
        };
        string(Jni(env).object(
            thrown.ptr,
            c"java/lang/Throwable",
            c"toString",
            c"()Ljava/lang/String;",
        )?)
    };
    let result = message().ok();
    let _ = env.discard_pending_exception();
    result
}
fn checked<T>(env: &Env<'_>, result: net::Result<T>) -> net::Result<T> {
    result.map_err(|err| {
        if env.exception_pending().unwrap_or(false) {
            if let Some(msg) = error_message(env) {
                return net::Error::Platform(msg);
            }
        }
        err
    })
}
impl net::TrafficSnapshot {
    pub(crate) fn read_android() -> net::Result<Self> {
        let vm = VM.get().ok_or(net::Error::Unsupported)?;
        vm.with_attached_env(|env| checked(env, read_traffic(env)))?
    }
}

fn read_traffic(env: &Env<'_>) -> net::Result<net::TrafficSnapshot> {
    let process = env.find_class(c"android/os/Process")?;
    let stats = env.find_class(c"android/net/TrafficStats")?;
    let table = env.ready_table()?;
    let jni = env.ptr.as_ptr();
    // SAFETY: fixed JNI slots for static method lookup and int/long calls.
    let (method, call_int, call_long) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_int_method_a).read(),
            addr_of!((*table).call_static_long_method_a).read(),
        )
    };
    let method = method.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call_int = call_int.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
    let call_long = call_long.ok_or(Error::MissingFunction("CallStaticLongMethodA"))?;
    let process_class = process.0.ptr.as_ptr();
    // SAFETY: Process.myUid() is a public static int. There is no UID input
    // to this API; the only argument to the two UID getters comes from here.
    let own_uid = unsafe {
        let id = env.checked_pointer(
            method(jni, process_class, c"myUid".as_ptr(), c"()I".as_ptr()),
            "Process.myUid",
        )?;
        call_int(jni, process_class, id.as_ptr(), ptr::null())
    };
    if env.exception_pending()? {
        return Err(Error::PendingException.into());
    }
    if own_uid < 0 {
        return Err(net::Error::Platform("Android returned an invalid process UID".into()));
    }
    let read = |name: &CStr, signature: &CStr, args: &[JValue]| -> Result<Option<u64>> {
        let class = stats.0.ptr.as_ptr();
        // SAFETY: the private callers below pair fixed TrafficStats long
        // getters with either no arguments or exactly one int (our own UID).
        let value = unsafe {
            let id = env.checked_pointer(
                method(jni, class, name.as_ptr(), signature.as_ptr()),
                "TrafficStats byte counter",
            )?;
            call_long(jni, class, id.as_ptr(), args.as_ptr())
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        // TrafficStats.UNSUPPORTED is -1. Never reinterpret a negative long
        // as an unsigned total. A real zero remains Some(0).
        Ok(u64::try_from(value).ok())
    };
    let total = |name: &CStr| read(name, c"()J", &[]);
    let app = |name: &CStr| read(name, c"(I)J", &[int(own_uid)]);
    let device = net::TrafficCounters {
        rx_bytes: total(c"getTotalRxBytes")?,
        tx_bytes: total(c"getTotalTxBytes")?,
    };
    let mobile = net::TrafficCounters {
        rx_bytes: total(c"getMobileRxBytes")?,
        tx_bytes: total(c"getMobileTxBytes")?,
    };
    let app = net::TrafficCounters {
        rx_bytes: app(c"getUidRxBytes")?,
        tx_bytes: app(c"getUidTxBytes")?,
    };
    let elapsed_realtime = crate::native::TimerClock::BootTime.now()
        .map_err(|e| net::Error::Platform(format!("Cannot timestamp network counters: {e}")))?;
    Ok(net::TrafficSnapshot { elapsed_realtime, device, mobile, app })
}

// Compare one code point at a time: case is insignificant, but ignored
// characters, expansions, compatibility folding and new separators are not.
fn same_idn_label(input: &str, decoded: &str) -> bool {
    let mut back = decoded.chars();
    input.chars().all(|a| {
        back.next().is_some_and(|b| {
            a == b || (a.is_ascii() == b.is_ascii() && a.to_lowercase().eq(b.to_lowercase()))
        })
    }) && back.next().is_none()
}

impl net::IdnName<'_> {
    pub(crate) fn encode(self) -> net::Result<String> {
        let vm = VM.get().ok_or(net::Error::Unsupported)?;
        vm.with_attached_env(|env| checked(env, self.labels(&Jni(env))))?
    }

    fn labels(self, j: &Jni<'_, '_>) -> net::Result<String> {
        const USE_STD3_ASCII_RULES: i32 = 2;
        let convert = |method: &CStr, input: Obj| {
            match j.static_call(
                c"java/net/IDN",
                method,
                c"(Ljava/lang/String;I)Ljava/lang/String;",
                &[obj(input), int(USE_STD3_ASCII_RULES)],
            ) {
                // IDN.toASCII rejects prohibited or unsupported labels. Do not
                // echo an exception containing the input or retry with looser flags.
                Err(Error::PendingException) => {
                    j.0.discard_pending_exception()?;
                    Err(net::Error::AmbiguousIdn)
                }
                result => result.map_err(net::Error::from),
            }
        };
        let mut out = String::new();
        for label in self.0.split('.') {
            if !out.is_empty() {
                out.push('.');
            }
            if label.is_ascii() {
                // Preserve explicit A-labels even if this platform's older
                // IDNA version cannot decode them.
                out.push_str(label);
            } else {
                let input = new_key(j.0, label)?;
                let encoded = convert(c"toASCII", input.ptr)?;
                let decoded = string(convert(c"toUnicode", encoded.ptr)?)?;
                let ascii = string(encoded)?;
                if !ascii.starts_with("xn--") || ascii.contains('.') || !same_idn_label(label, &decoded) {
                    return Err(net::Error::AmbiguousIdn);
                }
                out.push_str(&ascii);
            }
            if out.len() > 253 {
                return Err(net::Error::InvalidEndpoint);
            }
        }
        Ok(out)
    }
}

impl<'a, 't> Jni<'a, 't> {
    fn array_size(&self, array: Obj, max: usize) -> Result<usize> {
        let table = self.0.ready_table()?;
        // SAFETY: the only callers supply Java arrays from fixed SDK signatures.
        let size = unsafe {
            let get = addr_of!((*table).get_array_length)
                .read()
                .ok_or(Error::MissingFunction("GetArrayLength"))?;
            get(self.0.ptr.as_ptr(), array.as_ptr())
        };
        if self.0.exception_pending()? {
            return Err(Error::PendingException);
        }
        if size < 0 || size as usize > max {
            return Err(Error::ArrayTooLarge);
        }
        Ok(size as usize)
    }
    fn bytes(&self, array: Obj, max: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0; self.array_size(array, max)?];
        // SAFETY: this getter also checks the byte[] type and length.
        unsafe {
            self.0.byte_array_region_into(array, 0, &mut buf)?;
        }
        Ok(buf)
    }
    fn ip(&self, p: Obj) -> Result<IpAddr> {
        let data = self.object(p, c"java/net/InetAddress", c"getAddress", c"()[B")?;
        match self.bytes(data.ptr, 16)?.as_slice() {
            [a, b, c, d] => Ok(IpAddr::from([*a, *b, *c, *d])),
            bytes => Ok(IpAddr::from(
                <[u8; 16]>::try_from(bytes).map_err(|_| Error::UnexpectedJavaType("IP address"))?,
            )),
        }
    }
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
    fn wifi_metrics(&self, caps: Obj, api: i32) -> Result<WifiState> {
        if !self.granted("android.permission.ACCESS_WIFI_STATE") {
            return Ok(WifiState::PermissionDenied);
        }
        let j = &self.j;
        let info = if api >= 31 {
            optional(j.object(
                caps,
                CAPS,
                c"getTransportInfo",
                c"()Landroid/net/TransportInfo;",
            ))?
        } else {
            let class = j.0.find_class(c"android/net/wifi/WifiManager")?;
            let Some(wm) = optional(j.activity_object(
                self.activity,
                c"getSystemService",
                c"(Ljava/lang/Class;)Ljava/lang/Object;",
                obj(class.0.ptr),
            ))?
            else {
                return Ok(WifiState::Unavailable);
            };
            optional(j.object(
                wm.ptr,
                c"android/net/wifi/WifiManager",
                c"getConnectionInfo",
                c"()Landroid/net/wifi/WifiInfo;",
            ))?
        };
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
        if rssi == -127 && api < 31 {
            return Ok(WifiState::Unavailable);
        }
        let frequency_mhz = positive(c"getFrequency")?;
        let (band, channel) = radio(frequency_mhz.unwrap_or_default());
        Ok(WifiState::Connected(WifiInfo {
            rssi_dbm: (-126..=0).contains(&rssi).then_some(rssi),
            frequency_mhz,
            band,
            channel,
            link_mbps: positive(c"getLinkSpeed")?,
            tx_mbps: if api >= 29 {
                positive(c"getTxLinkSpeedMbps")?
            } else {
                None
            },
            rx_mbps: if api >= 29 {
                positive(c"getRxLinkSpeedMbps")?
            } else {
                None
            },
        }))
    }
    /// The tethering state is a sticky broadcast: registering no receiver returns it.
    pub(super) fn shared_interfaces(&self) -> net::Result<Vec<String>> {
        let read = || -> Result<Vec<String>> {
            let j = &self.j;
            let action = new_key(j.0, "android.net.conn.TETHER_STATE_CHANGED")?;
            let filter = j.construct(c"android/content/IntentFilter", c"(Ljava/lang/String;)V", &[obj(action.ptr)])?;
            let state = optional(j.call(
                self.activity,
                c"android/content/Context",
                c"registerReceiver",
                c"(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;",
                &[null(), obj(filter.ptr)],
            ))?;
            // Never sent since the start: nothing has been shared yet.
            let Some(state) = state else { return Ok(Vec::new()) };
            let extra = new_key(j.0, "tetherArray")?;
            let names = optional(j.call(
                state.ptr,
                c"android/content/Intent",
                c"getStringArrayListExtra",
                c"(Ljava/lang/String;)Ljava/util/ArrayList;",
                &[obj(extra.ptr)],
            ))?;
            let Some(names) = names else { return Ok(Vec::new()) };
            (0..j.list_len(names.ptr)?.clamp(0, 64)).map(|i| string(j.list_get(names.ptr, i)?)).collect()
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
        let api = j.0.android_api_level()?;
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
        for (code, kind, min) in [
            (0, Cellular, 26),
            (1, Wifi, 26),
            (2, Bluetooth, 26),
            (3, Ethernet, 26),
            (4, Vpn, 26),
            (8, Usb, 31),
            (10, Satellite, 35),
        ] {
            if api >= min && j.number(caps.ptr, CAPS, c"hasTransport", c"(I)Z", &[int(code)])? != 0
            {
                transports.push(kind);
            }
        }
        if transports.is_empty() {
            transports.push(Other);
        }
        let wifi = if transports.contains(&Wifi) {
            self.wifi_metrics(caps.ptr, api)?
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
        let mtu = if api >= 30 {
            let n = j.number(props.ptr, PROPS, c"getMtu", c"()I", &[])?;
            (n > 0).then_some(n as u32)
        } else {
            None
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
        let vm = VM.get().ok_or(net::Error::Unsupported)?;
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
