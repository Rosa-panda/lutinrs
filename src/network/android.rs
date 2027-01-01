//! Worker-side Android networking. No window or UI host is required.
use super::{calls::{copy_string_bounded, method_id}, framework::*, intent::new_key};
use crate::network as net;
use crate::raw::{Env, Error, JValue, LocalClass, LocalInstance, NativeMethod, OwnedRef};
use core::{ffi::{c_void, CStr}, ptr::{self, addr_of, NonNull}};
type Result<T> = std::result::Result<T, Error>;
type Raw = *mut c_void;
use std::{
    cell::RefCell,
    net::IpAddr,
    sync::{atomic::Ordering, Mutex},
};
#[path = "android_tls.rs"]
mod tls;
#[path = "android_web.rs"]
mod web;
#[path = "android_client.rs"]
pub(crate) mod client;
#[path = "../tls/engine.rs"]
pub(crate) mod tls_engine;
pub(crate) use tls::inspect_tls;

impl From<Error> for net::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::ArrayTooLarge => Self::Limit("network lists or certificate data"),
            Error::StringTooLong => Self::Limit("network text (16 Ki UTF-16 units)"),
            _ => Self::Platform(format!("Android network call failed: {e}")),
        }
    }
}
pub(super) fn optional<T>(r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(Error::NullResult(_)) => Ok(None),
        Err(e) => Err(e),
    }
}
pub(super) fn string(value: OwnedRef<'_, '_>) -> Result<String> {
    copy_string_bounded(value, 16 * 1024).map(|x| x.0)
}
fn error_message(env: &Env<'_>) -> Option<String> {
    let message = || -> Result<String> {
        let thrown = env.take_pending_exception()?.ok_or(Error::NullResult("network exception"))?;
        string(Jni(env).object(
            thrown.0.ptr,
            c"java/lang/Throwable",
            c"toString",
            c"()Ljava/lang/String;",
        )?)
    };
    let result = message().ok();
    let _ = env.discard_pending_exception();
    result
}
pub(super) fn checked<T>(env: &Env<'_>, result: net::Result<T>) -> net::Result<T> {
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
        let vm = VM.get().ok_or(net::Error::NoActivity)?;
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
        let vm = VM.get().ok_or(net::Error::NoActivity)?;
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
    pub(super) fn ip(&self, p: Obj) -> Result<IpAddr> {
        let data = self.object(p, c"java/net/InetAddress", c"getAddress", c"()[B")?;
        match self.bytes(data.ptr, 16)?.as_slice() {
            [a, b, c, d] => Ok(IpAddr::from([*a, *b, *c, *d])),
            bytes => Ok(IpAddr::from(
                <[u8; 16]>::try_from(bytes).map_err(|_| Error::UnexpectedJavaType("IP address"))?,
            )),
        }
    }
}
