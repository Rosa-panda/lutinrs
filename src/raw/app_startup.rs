//! Bounded snapshots of Android's current app-process startup timings.
use super::{calls::method_id, communication_audio::object, intent::new_key};
use super::super::{Env, Error, JValue};
use core::{ffi::c_void, ptr::{addr_of, NonNull}, time::Duration};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppStartupTiming {
    /// CLOCK_MONOTONIC timestamp as reported by Android.
    pub launch: Duration,
    pub first_frame: Option<Duration>,
    pub fully_drawn: Option<Duration>,
}
impl AppStartupTiming {
    /// Startup to the platform-reported first frame. No value if the
    /// marker is absent or its timestamps cannot form an interval.
    pub fn time_to_first_frame(self) -> Option<Duration> {
        self.first_frame?.checked_sub(self.launch)
    }

    /// Startup to the app-declared fully-drawn marker if it was reported.
    pub fn time_to_fully_drawn(self) -> Option<Duration> {
        self.fully_drawn?.checked_sub(self.launch)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppStartupQuery {
    UnsupportedApi,
    NotRecorded,
    Recorded(AppStartupTiming),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppStartupError {
    Bridge(Error),
    MalformedRecord,
}
impl From<Error> for AppStartupError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for AppStartupError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::MalformedRecord => f.write_str("malformed Android startup timing record"),
        }
    }
}
impl std::error::Error for AppStartupError {}

#[link(name = "c")]
unsafe extern "C" {
    fn getuid() -> u32;
}

impl Env<'_> {
    /// Read at most eight application startup records and project the newest
    /// launch time for this app PID and UID. API 35+. Other processes are
    /// skipped before reading timestamps. No Intent, name or tracing setup.
    /// Best called off the UI thread once the app has a use for the result.
    /// A record can be incomplete. This is not a display-present timestamp.
    ///
    /// # Safety
    /// The Context belongs to this app and is a live object in this JNI frame.
    pub unsafe fn app_startup_timing(
        &self,
        context: NonNull<c_void>,
    ) -> Result<AppStartupQuery, AppStartupError> {
        if self.android_api_level()? < 35 {
            return Ok(AppStartupQuery::UnsupportedApi);
        }
        const LIMIT: i32 = 8;
        let pid = i32::try_from(std::process::id()).map_err(|_| AppStartupError::MalformedRecord)?;
        let uid = i32::try_from(unsafe { getuid() }).map_err(|_| AppStartupError::MalformedRecord)?;
        let context_cls = self.find_class(c"android/content/Context")?;
        let manager = method_id(self, &context_cls, c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;", "startup ActivityManager")?;
        let service = new_key(self, "activity")?;
        let service = unsafe {
            object(self, context, manager, &[JValue { object: service.ptr.as_ptr() }], "startup ActivityManager")?
        };
        let manager_cls = self.find_class(c"android/app/ActivityManager")?;
        let query = method_id(self, &manager_cls, c"getHistoricalProcessStartReasons",
            c"(I)Ljava/util/List;", "app startup history")?;
        let records = unsafe { object(self, service.ptr, query, &[JValue { int: LIMIT }], "app startup records")? };
        let list = self.find_class(c"java/util/List")?;
        let size = method_id(self, &list, c"size", c"()I", "startup list length")?;
        let at = method_id(self, &list, c"get", c"(I)Ljava/lang/Object;", "startup record")?;
        let info = self.find_class(c"android/app/ApplicationStartInfo")?;
        let read_pid = method_id(self, &info, c"getPid", c"()I", "startup pid")?;
        let read_real_uid = method_id(self, &info, c"getRealUid", c"()I", "startup real UID")?;
        let read_package_uid = method_id(self, &info, c"getPackageUid", c"()I", "startup package UID")?;
        let map_getter = method_id(self, &info, c"getStartupTimestamps", c"()Ljava/util/Map;", "startup clock markers")?;
        let map_cls = self.find_class(c"java/util/Map")?;
        let map_get = method_id(self, &map_cls, c"get", c"(Ljava/lang/Object;)Ljava/lang/Object;", "startup marker")?;
        let integer = self.find_class(c"java/lang/Integer")?;
        let long_type = self.find_class(c"java/lang/Long")?;
        let long_value = method_id(self, &long_type, c"longValue", c"()J", "startup nanoseconds")?;

        let table = self.ready_table()?;
        let (int, long, static_id, static_object, delete) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_long_method_a).read(),
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let long = long.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let static_id = static_id.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let box_int = static_object.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let jni = self.ptr.as_ptr();
        let value_of = self.checked_pointer(unsafe {
            static_id(jni, integer.0.ptr.as_ptr(), c"valueOf".as_ptr(), c"(I)Ljava/lang/Integer;".as_ptr())
        }, "Integer.valueOf")?;
        let box_key = |value| {
            let args = [JValue { int: value }];
            let raw = unsafe { box_int(jni, integer.0.ptr.as_ptr(), value_of.as_ptr(), args.as_ptr()) };
            self.owned_ref(raw, delete, "startup marker key")
        };
        // Android API 35 START_TIMESTAMP_LAUNCH / FIRST_FRAME / FULLY_DRAWN.
        let (launch_key, frame_key, drawn_key) = (box_key(0)?, box_key(4)?, box_key(5)?);
        let read_int = |receiver: NonNull<c_void>, method: NonNull<c_void>| {
            let value = unsafe { int(jni, receiver.as_ptr(), method.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
        };
        let count = read_int(records.ptr, size)?;
        if !(0..=LIMIT).contains(&count) {
            return Err(AppStartupError::MalformedRecord);
        }
        let read_time = |map: NonNull<c_void>, key: NonNull<c_void>| -> Result<Option<Duration>, AppStartupError> {
            let args = [JValue { object: key.as_ptr() }];
            let value = match unsafe { object(self, map, map_get, &args, "startup marker value") } {
                Ok(value) => value,
                Err(Error::NullResult(_)) => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            if !unsafe { long_type.is_instance(value.ptr)? } {
                return Err(AppStartupError::MalformedRecord);
            }
            let time = unsafe { long(jni, value.ptr.as_ptr(), long_value.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            let nanos = u64::try_from(time).map_err(|_| AppStartupError::MalformedRecord)?;
            Ok(Some(Duration::from_nanos(nanos)))
        };
        let mut newest: Option<AppStartupTiming> = None;
        for index in 0..count {
            let row = unsafe { object(self, records.ptr, at, &[JValue { int: index }], "startup record")? };
            if !unsafe { info.is_instance(row.ptr)? } {
                return Err(AppStartupError::MalformedRecord);
            }
            if read_int(row.ptr, read_pid)? != pid || read_int(row.ptr, read_real_uid)? != uid
                || read_int(row.ptr, read_package_uid)? != uid
            {
                continue;
            }
            let map = unsafe { object(self, row.ptr, map_getter, &[], "startup timestamps")? };
            let Some(launch) = read_time(map.ptr, launch_key.ptr)? else { continue };
            if newest.is_some_and(|current| current.launch >= launch) {
                continue;
            }
            newest = Some(AppStartupTiming {
                launch,
                first_frame: read_time(map.ptr, frame_key.ptr)?,
                fully_drawn: read_time(map.ptr, drawn_key.ptr)?,
            });
        }
        Ok(newest.map_or(AppStartupQuery::NotRecorded, AppStartupQuery::Recorded))
    }
}

#[cfg(test)]
#[test]
fn startup_deltas_do_not_invent_a_marker_or_underflow() {
    let nanoseconds = Duration::from_nanos;
    let timing = AppStartupTiming {
        launch: nanoseconds(8),
        first_frame: Some(nanoseconds(21)),
        fully_drawn: None,
    };
    assert_eq!(timing.time_to_first_frame(), Some(nanoseconds(13)));
    assert_eq!(timing.time_to_fully_drawn(), None);
    assert_eq!(AppStartupTiming { first_frame: Some(nanoseconds(7)), ..timing }.time_to_first_frame(), None);
}
