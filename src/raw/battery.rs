//! One-shot battery hints from Android's system-only sticky snapshot.
use super::super::{Env, Error, JValue};
use super::{
    calls::method_id,
    intent::{new_key, read_text_metadata, NamedExtras},
};
use core::{ffi::c_void, num::NonZeroU32, ptr::{self, addr_of, NonNull}};

const BATTERY_CHANGED: &str = "android.intent.action.BATTERY_CHANGED";
const MISSING: i32 = i32::MIN;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppBatteryLevel {
    pub level: u32,
    /// Android's raw maximum for this level. It need not be 100.
    pub scale: NonZeroU32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppBatteryChargeStatus {
    Unknown,
    Charging,
    Discharging,
    NotCharging,
    Full,
    Unrecognized(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppBatterySnapshot {
    /// None if Android omitted a level/scale or supplied an invalid pair.
    pub level: Option<AppBatteryLevel>,
    pub charge_status: Option<AppBatteryChargeStatus>,
    /// Framework bit mask. Some(0) means unplugged; None means unavailable.
    /// A nonzero mask does not necessarily mean the battery is charging.
    pub plugged: Option<u32>,
}

impl AppBatterySnapshot {
    fn from_readings(level: i32, scale: i32, status: i32, plugged: i32) -> Self {
        let level = u32::try_from(level).ok().zip(
            u32::try_from(scale).ok().and_then(NonZeroU32::new)
        ).and_then(|(level, scale)| (level <= scale.get()).then_some(AppBatteryLevel { level, scale }));
        let charge_status = match status {
            MISSING => None,
            1 => Some(AppBatteryChargeStatus::Unknown),
            2 => Some(AppBatteryChargeStatus::Charging),
            3 => Some(AppBatteryChargeStatus::Discharging),
            4 => Some(AppBatteryChargeStatus::NotCharging),
            5 => Some(AppBatteryChargeStatus::Full),
            raw => Some(AppBatteryChargeStatus::Unrecognized(raw)),
        };
        Self { level, charge_status, plugged: u32::try_from(plugged).ok() }
    }
}

impl Env<'_> {
    /// Obtain Android's latest system battery announcement once. Android's
    /// null-receiver query does not install a listener or subscribe to updates.
    /// No device settings, hardware controls or battery optimizations change.
    ///
    /// # Safety
    /// `context` is a live strong app Context reference in this JNI frame.
    pub unsafe fn app_battery_snapshot(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<AppBatterySnapshot>, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let filter_class = self.find_class(c"android/content/IntentFilter")?;
        let ctor = method_id(self, &filter_class, c"<init>", c"(Ljava/lang/String;)V", "IntentFilter constructor")?;
        let register = method_id(self, &context_class, c"registerReceiver",
            c"(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;",
            "Context battery sticky query")?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI constructor, object-call and local deletion slots.
        let (new, call, delete) = unsafe { (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let action = new_key(self, BATTERY_CHANGED)?;
        let args = [JValue { object: action.ptr.as_ptr() }];
        // SAFETY: the exact live IntentFilter class and single String constructor.
        let filter = self.owned_ref(
            unsafe { new(self.ptr.as_ptr(), filter_class.0.ptr.as_ptr(), ctor.as_ptr(), args.as_ptr()) },
            delete, "battery IntentFilter"
        )?;
        let args = [JValue { object: ptr::null_mut() }, JValue { object: filter.ptr.as_ptr() }];
        // SAFETY: null receiver is Android's documented synchronous sticky query.
        let raw = unsafe {
            call(self.ptr.as_ptr(), context.as_ptr(), register.as_ptr(), args.as_ptr())
        };
        let intent = match self.owned_ref(raw, delete, "battery sticky Intent") {
            Ok(intent) => intent,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let class = self.find_class(c"android/content/Intent")?;
        let action = unsafe { read_text_metadata(self, intent.ptr, &class, c"getAction") }?;
        if action.as_deref() != Some(BATTERY_CHANGED) {
            return Ok(None);
        }
        // SAFETY: the SDK returned a live Intent kept by the local owner.
        let extras = unsafe { NamedExtras::new(self, intent.ptr, &class) }?;
        Ok(Some(AppBatterySnapshot::from_readings(
            extras.int_extra("level", MISSING)?,
            extras.int_extra("scale", MISSING)?,
            extras.int_extra("status", MISSING)?,
            extras.int_extra("plugged", MISSING)?,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_level_is_a_checked_ratio_not_an_assumed_percentage() {
        let state = AppBatterySnapshot::from_readings(0, 245, 3, 0);
        let level = state.level.unwrap();
        assert_eq!((level.level, level.scale.get()), (0, 245));
        assert_eq!(state.charge_status, Some(AppBatteryChargeStatus::Discharging));
        assert_eq!(state.plugged, Some(0));
        for (current, scale) in [(1, 0), (-1, 100), (101, 100), (0, MISSING)] {
            assert!(AppBatterySnapshot::from_readings(current, scale, MISSING, MISSING).level.is_none());
        }
    }

    #[test]
    fn battery_unknown_state_and_plugged_do_not_imply_charging() {
        let state = AppBatterySnapshot::from_readings(42, 100, 77, 0x104);
        assert_eq!(state.charge_status, Some(AppBatteryChargeStatus::Unrecognized(77)));
        assert_eq!(state.plugged, Some(0x104));
        let absent = AppBatterySnapshot::from_readings(MISSING, MISSING, MISSING, MISSING);
        assert_eq!(absent, AppBatterySnapshot { level: None, charge_status: None, plugged: None });
    }
}
