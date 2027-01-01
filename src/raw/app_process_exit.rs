//! Historical exit diagnostics for one known PID in this app's package.
use super::{calls::{method_id, object_no_args}, communication_audio::object, intent::new_key};
use super::super::{Env, Error, JValue};
use core::{ffi::{c_void, CStr}, num::NonZeroU32, ptr::{addr_of, NonNull}};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppProcessExitReason {
    Unclassified,
    SelfExit,
    Signaled,
    LowMemory,
    JavaCrash,
    NativeCrash,
    NotResponding,
    InitializationFailure,
    PermissionChange,
    ResourceLimit,
    UserRequested,
    UserStopped,
    DependencyDied,
    Other,
    Freezer,
    PackageStateChange,
    PackageUpdated,
    Unknown(i32),
}
impl AppProcessExitReason {
    fn from_platform(raw: i32) -> Self {
        match raw {
            0 => Self::Unclassified, 1 => Self::SelfExit, 2 => Self::Signaled,
            3 => Self::LowMemory, 4 => Self::JavaCrash, 5 => Self::NativeCrash,
            6 => Self::NotResponding, 7 => Self::InitializationFailure,
            8 => Self::PermissionChange, 9 => Self::ResourceLimit,
            10 => Self::UserRequested, 11 => Self::UserStopped, 12 => Self::DependencyDied,
            13 => Self::Other, 14 => Self::Freezer, 15 => Self::PackageStateChange,
            16 => Self::PackageUpdated, n => Self::Unknown(n),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppProcessExitStatus {
    ExitCode(i32),
    Signal(i32),
}

/// Old name of [`ApplicationExitInfo`].
#[deprecated(note = "renamed to ApplicationExitInfo")]
pub type AppProcessExit = ApplicationExitInfo;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[doc(alias = "android.app.ApplicationExitInfo")]
#[doc(alias = "AppProcessExit")]
pub struct ApplicationExitInfo {
    pub reason: AppProcessExitReason,
    /// Android's wall-clock timestamp in milliseconds since Unix epoch.
    /// Not a monotonic timestamp or a guarantee of process identity.
    pub timestamp_ms: u64,
    /// An exit code for explicit exits, or a signal for signaled exits;
    /// other reasons do not interpret this platform field.
    pub status: Option<AppProcessExitStatus>,
}
impl ApplicationExitInfo {
    fn decode(raw: i32, status: i32, timestamp: i64) -> Result<Self, AppProcessExitError> {
        let reason = AppProcessExitReason::from_platform(raw);
        let timestamp_ms = u64::try_from(timestamp).map_err(|_| AppProcessExitError::MalformedRecord)?;
        let status = match reason {
            AppProcessExitReason::SelfExit => Some(AppProcessExitStatus::ExitCode(status)),
            AppProcessExitReason::Signaled if status > 0 => Some(AppProcessExitStatus::Signal(status)),
            AppProcessExitReason::Signaled => return Err(AppProcessExitError::MalformedRecord),
            _ => None,
        };
        Ok(Self { reason, timestamp_ms, status })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppProcessExitQuery {
    NotRecorded,
    Recorded(ApplicationExitInfo),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AppProcessExitError {
    Bridge(Error),
    InvalidPid,
    MalformedRecord,
}
impl From<Error> for AppProcessExitError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for AppProcessExitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::InvalidPid => f.write_str("PID does not fit the Android API"),
            Self::MalformedRecord => f.write_str("malformed Android process exit record"),
        }
    }
}
impl std::error::Error for AppProcessExitError {}

impl Env<'_> {
    /// Read at most one platform record for a specific prior PID of the
    /// supplied app Context. An absent, aged-out, or out-of-package
    /// result is NotRecorded. No enumeration, traces, or free-text data.
    /// Call off the main thread outside of a disposable test. PIDs can be
    /// reused; use the wall-clock timestamp to qualify a stored PID.
    ///
    /// # Safety
    /// Context is a live JNI Context belonging to this app, not a context
    /// created for another package.
    pub unsafe fn previous_app_process_exit(
        &self,
        context: NonNull<c_void>,
        pid: NonZeroU32,
    ) -> Result<AppProcessExitQuery, AppProcessExitError> {
        let pid = i32::try_from(pid.get()).map_err(|_| AppProcessExitError::InvalidPid)?;
        let cls = self.find_class(c"android/content/Context")?;
        let activity_service = new_key(self, "activity")?;
        let service = method_id(self, &cls, c"getSystemService", c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService activity")?;
        let manager = unsafe {
            object(self, context, service, &[JValue { object: activity_service.ptr.as_ptr() }],
                "app ActivityManager service")?
        };
        let package = unsafe {
            object_no_args(self, context, &cls, c"getPackageName", c"()Ljava/lang/String;", "app package name")?
        };
        let manager_cls = self.find_class(c"android/app/ActivityManager")?;
        let get_exits = method_id(self, &manager_cls, c"getHistoricalProcessExitReasons",
            c"(Ljava/lang/String;II)Ljava/util/List;", "app process exit history")?;
        let pid_selector = [
            JValue { object: package.ptr.as_ptr() }, JValue { int: pid }, JValue { int: 1 },
        ];
        let records = unsafe { object(self, manager.ptr, get_exits, &pid_selector, "app exit list")? };
        let table = self.ready_table()?;
        let (read_int, read_long, static_method, static_int) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_long_method_a).read(),
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_int_method_a).read(),
            )
        };
        let read_int = read_int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let read_long = read_long.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let static_method = static_method.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let static_int = static_int.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
        let jni = self.ptr.as_ptr();
        let check = || -> Result<(), Error> {
            if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
        };
        let list = self.find_class(c"java/util/List")?;
        let size = method_id(self, &list, c"size", c"()I", "exit list length")?;
        let count = unsafe { read_int(jni, records.ptr.as_ptr(), size.as_ptr(), core::ptr::null()) };
        check()?;
        match count {
            0 => return Ok(AppProcessExitQuery::NotRecorded),
            1 => {}
            _ => return Err(AppProcessExitError::MalformedRecord),
        }
        let first = method_id(self, &list, c"get", c"(I)Ljava/lang/Object;", "exit record")?;
        let record = unsafe { object(self, records.ptr, first, &[JValue { int: 0 }], "app exit info")? };
        let cls = self.find_class(c"android/app/ApplicationExitInfo")?;
        if !unsafe { cls.is_instance(record.ptr)? } {
            return Err(AppProcessExitError::MalformedRecord);
        }
        let read = |getter: &CStr| -> Result<i32, Error> {
            let id = method_id(self, &cls, getter, c"()I", "app exit record field")?;
            let value = unsafe { read_int(jni, record.ptr.as_ptr(), id.as_ptr(), core::ptr::null()) };
            check()?;
            Ok(value)
        };
        if read(c"getPid")? != pid {
            return Err(AppProcessExitError::MalformedRecord);
        }
        let process = self.find_class(c"android/os/Process")?;
        let id = self.checked_pointer(unsafe {
            static_method(jni, process.0.ptr.as_ptr(), c"myUid".as_ptr(), c"()I".as_ptr())
        }, "Process.myUid")?;
        let own_uid = unsafe { static_int(jni, process.0.ptr.as_ptr(), id.as_ptr(), core::ptr::null()) };
        check()?;
        // Android can include bound external services in package history.
        // Never read diagnostic fields from another defining/package UID.
        if own_uid < 0 || read(c"getDefiningUid")? != own_uid || read(c"getPackageUid")? != own_uid {
            return Ok(AppProcessExitQuery::NotRecorded);
        }
        let time = method_id(self, &cls, c"getTimestamp", c"()J", "app exit timestamp")?;
        let timestamp = unsafe { read_long(jni, record.ptr.as_ptr(), time.as_ptr(), core::ptr::null()) };
        check()?;
        let reason = read(c"getReason")?;
        let status = if reason == 1 || reason == 2 { read(c"getStatus")? } else { 0 };
        Ok(AppProcessExitQuery::Recorded(ApplicationExitInfo::decode(reason, status, timestamp)?))
    }
}

#[cfg(test)]
#[test]
fn reason_status_and_clock_are_not_conflated() {
    assert_eq!(ApplicationExitInfo::decode(1, 0, 7).unwrap().status, Some(AppProcessExitStatus::ExitCode(0)));
    assert_eq!(ApplicationExitInfo::decode(2, 9, 7).unwrap().status, Some(AppProcessExitStatus::Signal(9)));
    assert_eq!(ApplicationExitInfo::decode(3, 9, 7).unwrap().status, None);
    assert_eq!(ApplicationExitInfo::decode(123, 0, 7).unwrap().reason, AppProcessExitReason::Unknown(123));
    assert_eq!(ApplicationExitInfo::decode(2, 0, 7), Err(AppProcessExitError::MalformedRecord));
    assert_eq!(ApplicationExitInfo::decode(1, 0, -1), Err(AppProcessExitError::MalformedRecord));
}
