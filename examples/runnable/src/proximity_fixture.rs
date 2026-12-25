//! Emulator-only native sensor fixtures; never sample a physical device.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::native::{
    MotionReportingMode, NativeLooper, PollEvent, ProximitySample, ProximityWakePolicy, SensorError,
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
        if sensors.proximity_properties_for(ProximityWakePolicy::PlatformDefault).map_err(|_| 24)?
            != Some(properties)
        {
            return Err(25);
        }
        let wake = sensors.proximity_properties_for(ProximityWakePolicy::WakeUpOnly).map_err(|_| 26)?;
        let nonwake = sensors.proximity_properties_for(ProximityWakePolicy::NonWakeUpOnly).map_err(|_| 27)?;
        if wake.is_some_and(|sensor| !sensor.wake_up_sensor)
            || nonwake.is_some_and(|sensor| sensor.wake_up_sensor)
        {
            return Err(28);
        }
        let actual = if properties.wake_up_sensor {
            if wake.is_none() { return Err(29) }
            ProximityWakePolicy::WakeUpOnly
        } else {
            if nonwake.is_none() { return Err(30) }
            ProximityWakePolicy::NonWakeUpOnly
        };
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_proximity(&mut owner).map_err(|_| 9)?;
        let sentinel = ProximitySample { timestamp_nanos: -1, distance_cm: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10) }
        for (policy, available) in [
            (ProximityWakePolicy::WakeUpOnly, wake.is_some()),
            (ProximityWakePolicy::NonWakeUpOnly, nonwake.is_some()),
        ] {
            if !available
                && !matches!(queue.enable_with_wake_policy(policy), Err(SensorError::Unavailable))
            {
                return Err(31);
            }
        }
        queue.enable_with_wake_policy(actual).map_err(|_| 11)?;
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
        log::info!("LutinRS verified explicitly selected proximity wake class with virtual sensor delivery");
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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAmbientLightFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::AmbientLightSample;
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let info = sensors.ambient_light_properties().map_err(|_| 5)?.ok_or(6)?;
        if info.reporting_mode != MotionReportingMode::OnChange { return Err(7); }
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_ambient_light(&mut owner).map_err(|_| 9)?;
        let sentinel = AmbientLightSample { timestamp_nanos: -1, lux: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10); }
        queue.enable().map_err(|_| 11)?;
        if !matches!(queue.enable(), Err(SensorError::AlreadyEnabled)) { return Err(12); }

        log::info!("LutinRS ambient light CI queue ready");
        let mut first = None;
        let mut finished = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && !finished {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 13)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) {
                continue;
            }
            samples.fill(sentinel);
            let batch = queue.read(&mut samples).map_err(|_| 14)?;
            if !samples[batch.samples..].iter().all(|s| *s == sentinel) { return Err(15); }
            for event in &samples[..batch.samples] {
                if first.is_none() && event.lux == 137.25 {
                    first = Some(event.timestamp_nanos);
                    log::info!("LutinRS ambient light CI received first lux sample");
                } else if first.is_some_and(|start| event.timestamp_nanos >= start) && event.lux == 318.5 {
                    finished = true;
                }
            }
        }
        if !finished { return Err(16); }
        if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)? { return Err(19); }
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(20); }
        queue.close().map_err(|_| 21)?;
        if !matches!(queue.read(&mut samples), Err(SensorError::Closed)) { return Err(22); }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 23,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyPressureFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{PressureSample, SensorSampling};
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let properties = sensors.pressure_properties().map_err(|_| 5)?.ok_or(6)?;
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_pressure(&mut owner).map_err(|_| 9)?;
        let sentinel = PressureSample { timestamp_nanos: -1, pressure_hpa: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10); }
        let invalid = SensorSampling { period: Duration::from_millis(1), max_report_latency: Duration::ZERO };
        if !matches!(queue.enable_with_timing(invalid), Err(SensorError::InvalidPeriod)) { return Err(24); }
        if queue.sampling_request().is_some()
            || !matches!(queue.set_streaming_period(Duration::from_millis(30)), Err(SensorError::InactiveSensor))
        {
            return Err(26);
        }
        let request = SensorSampling { period: Duration::from_nanos(5_249_500), max_report_latency: Duration::ZERO };
        let using = queue.enable_with_timing(request).map_err(|_| 11)?;
        let expected = Duration::from_micros(5_250).max(properties.minimum_period.unwrap_or_default());
        if using.period != expected || !using.max_report_latency.is_zero() { return Err(25); }
        if !matches!(queue.enable(), Err(SensorError::AlreadyEnabled)) { return Err(12); }

        log::info!("LutinRS pressure CI queue ready");
        let mut first = None;
        let mut finished = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && !finished {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 13)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) {
                continue;
            }
            samples.fill(sentinel);
            let batch = queue.read(&mut samples).map_err(|_| 14)?;
            if !samples[batch.samples..].iter().all(|s| *s == sentinel) { return Err(15); }
            for event in &samples[..batch.samples] {
                if first.is_none() && event.pressure_hpa == 1005.5 {
                    first = Some(event.timestamp_nanos);
                    let token = queue.token();
                    if !matches!(queue.set_streaming_period(Duration::from_millis(1)), Err(SensorError::InvalidPeriod))
                        || queue.sampling_request() != Some(using)
                    {
                        return Err(27);
                    }
                    let next = queue.set_streaming_period(Duration::from_nanos(70_249_500)).map_err(|_| 28)?;
                    let expected = Duration::from_micros(70_250).max(properties.minimum_period.unwrap_or_default());
                    if next != expected || queue.token() != token
                        || queue.sampling_request() != Some(SensorSampling { period: next, max_report_latency: Duration::ZERO })
                    {
                        return Err(29);
                    }
                    log::info!("LutinRS pressure CI received first pressure_hpa sample");
                } else if first.is_some_and(|start| event.timestamp_nanos >= start) && event.pressure_hpa == 998.25 {
                    finished = true;
                }
            }
        }
        if !finished { return Err(16); }
        if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)? { return Err(19); }
        if queue.sampling_request().is_some()
            || !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor))
        {
            return Err(20);
        }
        queue.close().map_err(|_| 21)?;
        if !matches!(queue.read(&mut samples), Err(SensorError::Closed)) { return Err(22); }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 23,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyHumidityFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::HumiditySample;
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let _properties = sensors.humidity_properties().map_err(|_| 5)?.ok_or(6)?;
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_humidity(&mut owner).map_err(|_| 9)?;
        let sentinel = HumiditySample { timestamp_nanos: -1, relative_percent: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10); }
        queue.enable().map_err(|_| 11)?;
        if !matches!(queue.enable(), Err(SensorError::AlreadyEnabled)) { return Err(12); }

        log::info!("LutinRS humidity CI queue ready");
        let mut first = None;
        let mut finished = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && !finished {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 13)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) {
                continue;
            }
            samples.fill(sentinel);
            let batch = queue.read(&mut samples).map_err(|_| 14)?;
            if !samples[batch.samples..].iter().all(|s| *s == sentinel) { return Err(15); }
            for event in &samples[..batch.samples] {
                if first.is_none() && event.relative_percent == 42.25 {
                    first = Some(event.timestamp_nanos);
                    log::info!("LutinRS humidity CI received first relative_percent sample");
                } else if first.is_some_and(|start| event.timestamp_nanos >= start) && event.relative_percent == 68.5 {
                    finished = true;
                }
            }
        }
        if !finished { return Err(16); }
        if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)? { return Err(19); }
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(20); }
        queue.close().map_err(|_| 21)?;
        if !matches!(queue.read(&mut samples), Err(SensorError::Closed)) { return Err(22); }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 23,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAmbientTemperatureFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::AmbientTemperatureSample;
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let _properties = sensors.ambient_temperature_properties().map_err(|_| 5)?.ok_or(6)?;
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_ambient_temperature(&mut owner).map_err(|_| 9)?;
        let sentinel = AmbientTemperatureSample { timestamp_nanos: -1, celsius: -1.0 };
        let mut samples = [sentinel; 4];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10); }
        queue.enable().map_err(|_| 11)?;
        if !matches!(queue.enable(), Err(SensorError::AlreadyEnabled)) { return Err(12); }

        log::info!("LutinRS ambient temperature CI queue ready");
        let mut first = None;
        let mut finished = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && !finished {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 13)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) {
                continue;
            }
            samples.fill(sentinel);
            let batch = queue.read(&mut samples).map_err(|_| 14)?;
            if !samples[batch.samples..].iter().all(|s| *s == sentinel) { return Err(15); }
            for event in &samples[..batch.samples] {
                if first.is_none() && event.celsius == -5.5 {
                    first = Some(event.timestamp_nanos);
                    log::info!("LutinRS ambient temperature CI received first celsius sample");
                } else if first.is_some_and(|start| event.timestamp_nanos >= start) && event.celsius == 17.25 {
                    finished = true;
                }
            }
        }
        if !finished { return Err(16); }
        if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)? { return Err(19); }
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(20); }
        queue.close().map_err(|_| 21)?;
        if !matches!(queue.read(&mut samples), Err(SensorError::Closed)) { return Err(22); }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 23,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyMagneticFieldFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
    resolution: f32, mode: i32, wake_up: u8, minimum_us: i32,
) -> i32 {
    use lutin_android_bridge::native::{MagneticFieldSample, MotionAccuracy, SensorSampling};
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2 };
    let Some(context) = NonNull::new(context) else { return 3 };
    let Ok(sensors) = (unsafe { env.app_motion_sensors(context) }) else { return 4 };
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let properties = sensors.magnetic_field_properties().map_err(|_| 5)?.ok_or(6)?;
        if properties.resolution_microtesla != (resolution.is_finite() && resolution > 0.0).then_some(resolution)
            || properties.minimum_period != (minimum_us > 0).then(|| Duration::from_micros(minimum_us as u64))
            || properties.reporting_mode != MotionReportingMode::from(mode)
            || properties.wake_up_sensor != (wake_up != 0)
        {
            return Err(7);
        }
        let mut owner = NativeLooper::prepare().map_err(|_| 8)?;
        let mut queue = sensors.open_magnetic_field(&mut owner).map_err(|_| 9)?;
        let sentinel = MagneticFieldSample { timestamp_nanos: -1, xyz_microtesla: [-4000.0; 3],
            accuracy: MotionAccuracy::Unknown(-99) };
        let mut samples = [sentinel; 8];
        if !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor)) { return Err(10); }
        let invalid = SensorSampling { period: Duration::from_millis(1), max_report_latency: Duration::ZERO };
        if !matches!(queue.enable_with_timing(invalid), Err(SensorError::InvalidPeriod)) { return Err(11); }
        let request = SensorSampling { period: Duration::from_millis(20), max_report_latency: Duration::ZERO };
        let receipt = queue.enable_with_timing(request).map_err(|_| 12)?;
        if receipt.period != request.period.max(properties.minimum_period.unwrap_or_default())
            || receipt.max_report_latency != Duration::ZERO
            || !matches!(queue.enable_with_timing(request), Err(SensorError::AlreadyEnabled))
        {
            return Err(13);
        }
        log::info!("LutinRS magnetic CI queue ready");
        let near = |got: [f32; 3], target: [f32; 3]| {
            got.into_iter().zip(target).all(|(a, b)| (a - b).abs() < 0.02)
        };
        let mut first = None;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|_| 14)?;
            if !matches!(poll.event, PollEvent::SensorQueue { token } if token == queue.token()) { continue; }
            samples.fill(sentinel);
            let count = queue.read(&mut samples).map_err(|_| 15)?.samples;
            if samples[count..].iter().any(|sample| *sample != sentinel) { return Err(16); }
            for sample in &samples[..count] {
                if first.is_none() && near(sample.xyz_microtesla, [-11.5, 22.25, 38.0]) {
                    first = Some(sample.timestamp_nanos);
                    log::info!("LutinRS magnetic CI received first vector");
                } else if first.is_some_and(|stamp| sample.timestamp_nanos >= stamp)
                    && near(sample.xyz_microtesla, [18.0, -27.5, 43.25])
                {
                    if !queue.disable().map_err(|_| 17)? || queue.disable().map_err(|_| 18)?
                        || !matches!(queue.read(&mut samples), Err(SensorError::InactiveSensor))
                    {
                        return Err(19);
                    }
                    queue.close().map_err(|_| 20)?;
                    return Ok(());
                }
            }
        }
        Err(21)
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 22,
    }
}
