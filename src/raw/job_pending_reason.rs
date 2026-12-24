//! Single-job, read-only JobScheduler diagnostics.
use super::super::{Env, Error, JValue};
use super::calls::method_id;
use core::{ffi::c_void, ptr::{addr_of, NonNull}};

/// One reason reported by Android, not a complete constraint inventory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppJobPendingReason {
    Missing,
    Executing,
    Undefined,
    /// A public Android 14 pending-reason constant (1 through 15).
    Pending(i32),
    /// A value not in the Android 14 baseline, retained verbatim.
    Unrecognized(i32),
}

impl AppJobPendingReason {
    pub fn from_raw(value: i32) -> Self {
        match value {
            -2 => Self::Missing,
            -1 => Self::Executing,
            0 => Self::Undefined,
            1..=15 => Self::Pending(value),
            _ => Self::Unrecognized(value),
        }
    }

    pub fn raw(self) -> i32 {
        match self {
            Self::Missing => -2,
            Self::Executing => -1,
            Self::Undefined => 0,
            Self::Pending(value) | Self::Unrecognized(value) => value,
        }
    }
}

impl Env<'_> {
    /// Query one existing app job in the exact supplied JobScheduler namespace.
    /// Below API 34 returns None, without resolving JobScheduler methods.
    /// No enumeration, scheduling, cancellation, or policy change occurs.
    /// The platform result is a snapshot, not a prediction of when work runs.
    ///
    /// # Safety
    /// `scheduler` is a live strong reference for the calling app in this
    /// JNI frame and on the Env's thread for the duration of the call.
    pub unsafe fn app_job_pending_reason(
        &self, scheduler: NonNull<c_void>, id: i32,
    ) -> Result<Option<AppJobPendingReason>, Error> {
        if self.android_api_level()? < 34 {
            return Ok(None);
        }
        let class = self.find_class(c"android/app/job/JobScheduler")?;
        if !unsafe { class.is_instance(scheduler) }? {
            return Err(Error::UnexpectedJavaType("JobScheduler"));
        }
        let method = method_id(self, &class, c"getPendingJobReason", c"(I)I",
            "JobScheduler.getPendingJobReason")?;
        let table = self.ready_table()?;
        // SAFETY: exact CallIntMethodA entry of the live JNI table.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [JValue { int: id }];
        // SAFETY: checked receiver and one jint matching (I)I.
        let value = unsafe {
            call(self.ptr.as_ptr(), scheduler.as_ptr(), method.as_ptr(), args.as_ptr())
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(Some(AppJobPendingReason::from_raw(value)))
    }
}

#[cfg(test)]
#[test]
fn job_reason_sentinels_and_future_values_are_distinct() {
    use AppJobPendingReason::*;
    for (raw, expected) in [
        (-2, Missing), (-1, Executing), (0, Undefined), (1, Pending(1)),
        (15, Pending(15)), (16, Unrecognized(16)), (-5, Unrecognized(-5)),
        (i32::MAX, Unrecognized(i32::MAX)),
    ] {
        assert_eq!(AppJobPendingReason::from_raw(raw), expected);
        assert_eq!(expected.raw(), raw);
    }
}
