//! Android's three documented time bases for local app measurement.
use super::super::{Env, Error};
use core::{ffi::CStr, ptr::addr_of};

/// Sequential clock readings, not an atomic snapshot or wall clock.
/// Elapsed realtime includes deep sleep; uptime excludes it; thread CPU
/// measures only the calling thread. Never compare different time bases
/// as if they were equivalent time intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AndroidClockSnapshot {
    pub elapsed_realtime_nanos: u64,
    pub uptime_millis: u64,
    pub current_thread_cpu_millis: u64,
}
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
impl AndroidClockSnapshot {
    /// Read the same three clock domains and units as SystemClock without
    /// using JNI or attaching a Java thread. The readings are separate,
    /// not an atomic snapshot. Thread CPU time belongs only to the caller.
    pub fn native() -> std::io::Result<Self> {
        use crate::native::{current_thread_cpu_time, TimerClock};
        Self::from_native(
            TimerClock::BootTime.now()?,
            TimerClock::Monotonic.now()?,
            current_thread_cpu_time()?,
        )
    }

    fn from_native(
        boot: std::time::Duration, uptime: std::time::Duration, thread: std::time::Duration,
    ) -> std::io::Result<Self> {
        fn units(value: u128) -> std::io::Result<u64> {
            u64::try_from(value)
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "native clock exceeds Android units"))
        }
        Ok(Self {
            elapsed_realtime_nanos: units(boot.as_nanos())?,
            uptime_millis: units(uptime.as_millis())?,
            current_thread_cpu_millis: units(thread.as_millis())?,
        })
    }
}

#[cfg(all(test, target_os = "linux", target_pointer_width = "64"))]
mod native_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn native_android_clock_units_preserve_nanos_and_floor_millis() {
        let sample = AndroidClockSnapshot::from_native(Duration::from_nanos(3_500_007),
            Duration::from_nanos(2_999_999), Duration::from_nanos(1_999_999)).unwrap();
        assert_eq!(sample.elapsed_realtime_nanos, 3_500_007);
        assert_eq!(sample.uptime_millis, 2);
        assert_eq!(sample.current_thread_cpu_millis, 1);
        assert!(AndroidClockSnapshot::from_native(Duration::MAX, Duration::ZERO, Duration::ZERO).is_err());
        let before = AndroidClockSnapshot::native().unwrap();
        let after = AndroidClockSnapshot::native().unwrap();
        assert!(after.elapsed_realtime_nanos >= before.elapsed_realtime_nanos);
        assert!(after.uptime_millis >= before.uptime_millis);
        assert!(after.current_thread_cpu_millis >= before.current_thread_cpu_millis);
    }
}

impl Env<'_> {
    pub fn android_clocks(&self) -> Result<AndroidClockSnapshot, Error> {
        let class = self.find_class(c"android/os/SystemClock")?;
        let table = self.ready_table()?;
        // SAFETY: exact static JNI long call and method identifier slots.
        let (get, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_long_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticLongMethodA"))?;
        let read = |name: &CStr| -> Result<u64, Error> {
            // SAFETY: private caller names known no-arg static long methods.
            let id = unsafe {
                get(
                    self.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    name.as_ptr(),
                    c"()J".as_ptr(),
                )
            };
            let id = self.checked_pointer(id, "SystemClock getter")?;
            let result = unsafe {
                call(
                    self.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            u64::try_from(result).map_err(|_| Error::InvalidClockValue)
        };
        Ok(AndroidClockSnapshot {
            elapsed_realtime_nanos: read(c"elapsedRealtimeNanos")?,
            uptime_millis: read(c"uptimeMillis")?,
            current_thread_cpu_millis: read(c"currentThreadTimeMillis")?,
        })
    }
}
