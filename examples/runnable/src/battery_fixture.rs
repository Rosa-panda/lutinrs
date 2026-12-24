//! Exact SDK comparison on the isolated Android binding probe.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, android::AppBatteryChargeStatus};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkBatterySnapshot(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void,
    level: i32, scale: i32, status: i32, plugged: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(Some(value)) = (unsafe { env.app_battery_snapshot(context) }) else { return 3 };
    let observed_status = match value.charge_status {
        None => i32::MIN,
        Some(AppBatteryChargeStatus::Unknown) => 1,
        Some(AppBatteryChargeStatus::Charging) => 2,
        Some(AppBatteryChargeStatus::Discharging) => 3,
        Some(AppBatteryChargeStatus::NotCharging) => 4,
        Some(AppBatteryChargeStatus::Full) => 5,
        Some(AppBatteryChargeStatus::Unrecognized(raw)) => raw,
    };
    let expected_level = (scale > 0 && level >= 0 && level <= scale).then_some((level as u32, scale as u32));
    let same = value.level.map(|x| (x.level, x.scale.get())) == expected_level
        && observed_status == status
        && value.plugged == u32::try_from(plugged).ok();
    i32::from(!same)
}
