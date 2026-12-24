//! Compare public native sensor metadata without opening or enabling a queue.
use core::{ffi::c_void, ptr::NonNull, time::Duration};
use lutin_android_bridge::{native::{MotionDirectRate, MotionProbeSelection, MotionSensor}, raw::Env};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkMotionPreflight(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void,
    gyro: u8, selection: i32, max: i32, reserved: i32, minimum: i32, resolution: f32,
    reporting: i32, wake: u8, rate: i32, shared: u8, hardware: u8,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    let kind = if gyro == 0 { MotionSensor::Accelerometer } else { MotionSensor::Gyroscope };
    use MotionProbeSelection::*;
    let selection = match selection {
        0 => PlatformDefault, 1 => WakeUp, 2 => NonWakeUp, _ => return 5,
    };
    let Ok(metadata) = sensors.preflight(kind, selection) else { return 6 };
    let Some(record) = metadata else { return if max == -1 { 0 } else { 7 } };
    let (caps, props) = (record.capabilities, record.properties);
    let highest_rate = match props.highest_direct_rate {
        MotionDirectRate::Unsupported => 0,
        MotionDirectRate::Normal => 1,
        MotionDirectRate::Fast => 2,
        MotionDirectRate::VeryFast => 3,
        MotionDirectRate::Other(raw) => raw,
    };
    if max < 0 || reserved < 0
        || caps.fifo_capacity != max as u32 || caps.fifo_reserved != reserved as u32
        || caps.minimum_period != (minimum > 0).then(|| Duration::from_micros(minimum as u64))
        || props.resolution != (resolution.is_finite() && resolution > 0.0).then_some(resolution)
        || props.reporting_mode != reporting.into()
        || props.wake_up_sensor != (wake != 0) || highest_rate != rate
        || props.shared_memory_direct_channel != (shared != 0)
        || props.hardware_buffer_direct_channel != (hardware != 0) { return 8; }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNativeButtonEdge(
    raw: *mut c_void, _: *mut c_void, event: *mut c_void, is_button: u8,
) -> i32 {
    use lutin_android_bridge::native::{MotionAction, MotionButtonRead};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 821 };
    let Some(event) = NonNull::new(event) else { return 822 };
    let Ok(snapshot) = (unsafe { env.copy_app_motion_event(event) }) else { return 823 };
    let borrowed = snapshot.event();
    let Some(motion) = borrowed.motion() else { return 824 };
    let (action, expected) = if is_button == 0 {
        (MotionAction::Move, MotionButtonRead::NotButtonAction)
    } else {
        (MotionAction::ButtonPress, MotionButtonRead::InvalidActionButton)
    };
    if motion.action() != action || motion.button_edge() != expected { return 825; }
    0
}
