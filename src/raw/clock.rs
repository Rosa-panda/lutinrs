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
