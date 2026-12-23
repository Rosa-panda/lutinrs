//! Emulator-only display proximity fixture; never samples a physical device.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::native::{
    MotionReportingMode, NativeLooper, PollEvent, ProximitySample, SensorError,
};
use lutin_android_bridge::raw::Env;
use std::time::{Duration, Instant};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyProximityFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let properties = sensors.proximity_properties().map_err(|_| 5)?.ok_or(6)?;
        if properties.reporting_mode != MotionReportingMode::OnChange { return Err(7) }
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_proximity(&mut owner).map_err(|_| 9)?;
        let sentinel = ProximitySample { timestamp_nanos: -1, distance_cm: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10) }
        queue.enable().map_err(|_| 11)?;
        if !matches!(queue.enable(), Err(SensorError::AlreadyEnabled)) { return Err(12) }

        log::info!("LutinRS proximity CI queue ready");
        let mut near_at = None;
        let mut finished = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && !finished {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 13)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) {
                continue;
            }
            samples.fill(sentinel);
            let batch = queue.read(&mut samples).map_err(|_| 14)?;
            if !samples[batch.samples..].iter().all(|s| *s == sentinel) { return Err(15) }
            for event in &samples[..batch.samples] {
                if near_at.is_none() && event.distance_cm == 0.0 {
                    near_at = Some(event.timestamp_nanos);
                    log::info!("LutinRS proximity CI received injected zero");
                } else if near_at.is_some_and(|start| event.timestamp_nanos >= start)
                    && event.distance_cm == 1.0 {
                    finished = true;
                }
            }
        }
        if !finished { return Err(16); }
        if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)? {
            return Err(19);
        }
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(20) }
        queue.close().map_err(|_| 21)?;
        if !matches!(queue.read(&mut samples), Err(SensorError::Closed)) { return Err(22) }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 23,
    }
}
