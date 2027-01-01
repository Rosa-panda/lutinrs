//! Read-only scheduling policy hints for the calling Android app.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

/// Old name of [`StandbyBucket`].
#[deprecated(note = "renamed to StandbyBucket")]
pub type AppStandbyBucket = StandbyBucket;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[doc(alias = "UsageStatsManager.getAppStandbyBucket")]
#[doc(alias = "AppStandbyBucket")]
pub enum StandbyBucket {
    Active,
    WorkingSet,
    Frequent,
    Rare,
    Restricted,
    Unrecognized(i32),
}
impl From<i32> for StandbyBucket {
    fn from(raw: i32) -> Self {
        match raw {
            10 => Self::Active,
            20 => Self::WorkingSet,
            30 => Self::Frequent,
            40 => Self::Rare,
            45 => Self::Restricted,
            other => Self::Unrecognized(other),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppBackgroundPolicy {
    pub background_restricted: bool,
    /// Android's own-app standby result, or None if no service exists.
    /// A bucket does not determine all network or job constraints.
    pub standby_bucket: Option<StandbyBucket>,
}

impl Env<'_> {
    /// Read Android's background-restriction and standby hints for the
    /// calling app, not other packages.
    /// These are sequential reads and are not proof a job can run. No
    /// events, global usage history, exemptions or settings are used.
    ///
    /// # Safety
    /// `context` is a live strong app-owned Context in this JNI frame.
    pub unsafe fn app_background_policy(
        &self, context: NonNull<c_void>,
    ) -> Result<Option<AppBackgroundPolicy>, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let service_method = method_id(
            self, &context_class, c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;", "Context.getSystemService",
        )?;
        let table = self.ready_table()?;
        // SAFETY: the four entries have their exact JNI signatures.
        let (call, delete, boolean, int) = unsafe { (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
            addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_int_method_a).read(),
        ) };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let service = |name: &str| {
            let key = new_key(self, name)?;
            let args = [JValue { object: key.ptr.as_ptr() }];
            // SAFETY: the checked Context and exact String getter.
            let raw = unsafe { call(self.ptr.as_ptr(), context.as_ptr(), service_method.as_ptr(), args.as_ptr()) };
            self.owned_ref(raw, delete, "background-policy service")
        };
        let activity = service("activity")?;
        let activity_class = self.find_class(c"android/app/ActivityManager")?;
        if !unsafe { activity_class.is_instance(activity.ptr) }? {
            return Err(Error::UnexpectedJavaType("ActivityManager"));
        }
        let restricted = method_id(
            self, &activity_class, c"isBackgroundRestricted", c"()Z",
            "ActivityManager.isBackgroundRestricted",
        )?;
        // SAFETY: exact no-argument boolean getter on the checked service.
        let background_restricted = unsafe {
            boolean(self.ptr.as_ptr(), activity.ptr.as_ptr(), restricted.as_ptr(), ptr::null())
        } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let standby_bucket = match service("usagestats") {
            Ok(usage) => {
                let class = self.find_class(c"android/app/usage/UsageStatsManager")?;
                if !unsafe { class.is_instance(usage.ptr) }? {
                    return Err(Error::UnexpectedJavaType("UsageStatsManager"));
                }
                let method = method_id(
                    self, &class, c"getAppStandbyBucket", c"()I",
                    "UsageStatsManager.getAppStandbyBucket",
                )?;
                // SAFETY: exact no-argument own-app getter. No package or user
                // can be selected, and the JNI environment stays live.
                let raw = unsafe {
                    int(self.ptr.as_ptr(), usage.ptr.as_ptr(), method.as_ptr(), ptr::null())
                };
                if self.exception_pending()? {
                    return Err(Error::PendingException);
                }
                Some(raw.into())
            }
            Err(Error::NullResult(_)) => None,
            Err(error) => return Err(error),
        };
        Ok(Some(AppBackgroundPolicy { background_restricted, standby_bucket }))
    }
}

#[cfg(test)]
#[test]
fn public_standby_values_do_not_guess_unknown_bucket() {
    use StandbyBucket::*;
    assert_eq!([10, 20, 30, 40, 45, 50, -1].map(StandbyBucket::from),
        [Active, WorkingSet, Frequent, Rare, Restricted, Unrecognized(50), Unrecognized(-1)]);
}
