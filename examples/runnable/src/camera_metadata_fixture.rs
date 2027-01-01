//! CI fixture for static metadata from an explicitly configured virtual camera.
use core::ffi::c_void;
use lutin_android_bridge::native::{
    CameraCharacteristicsSource, CameraDynamicRangeCatalog, CameraDynamicRangeProfile, CameraLegacyBrownConrady, CameraLensIntrinsics, CameraManualPreflight, CameraManualSensorAssessment, CameraManualSensorTarget, CameraMetadataError, CameraSensorArrays, CameraStreamDirection, CameraStreamMode,
};

fn check_readiness_fd(id: std::ffi::CString) -> Result<(), i32> {
    use lutin_android_bridge::native::{CameraAvailabilityStatus, FdInterest, NativeLooper, PollEvent};
    use std::time::Duration;

    // Never poll an existing Android or instrumentation thread's Looper.
    std::thread::spawn(move || -> Result<(), i32> {
        let source = CameraCharacteristicsSource::new().map_err(|_| 66)?;
        let mut availability = source.subscribe_availability_with_events(id.as_c_str()).map_err(|_| 67)?;
        let mut looper = NativeLooper::prepare().map_err(|_| 68)?;
        let fd = availability.try_clone_poll_fd().map_err(|_| 69)?.ok_or(69)?;
        let token = looper.register(fd, FdInterest::Read).map_err(|_| 70)?;
        let mut delivered = false;
        for _ in 0..20 {
            if matches!(looper.poll_once(Duration::from_millis(100)).map_err(|_| 71)?.event,
                PollEvent::Ready { token: actual, events } if actual == token && events.readable())
            {
                delivered = availability.take_status_change().map_err(|_| 72)?
                    == Some(CameraAvailabilityStatus::Available);
                break;
            }
        }
        looper.remove(token).map_err(|_| 73)?;
        availability.close().map_err(|_| 74)?;
        if delivered { Ok(()) } else { Err(75) }
    }).join().map_err(|_| 76)?
}

fn check_extended_readiness(id: std::ffi::CString) -> Result<(), i32> {
    use lutin_android_bridge::native::{CameraAvailabilityStatus, FdInterest, NativeLooper, PollEvent};
    use std::time::Duration;
    std::thread::spawn(move || -> Result<(), i32> {
        let source = CameraCharacteristicsSource::new().map_err(|_| 101)?;
        let mut looper = NativeLooper::prepare().map_err(|_| 102)?;
        for _ in 0..2 {
            let mut availability = source.subscribe_availability_with_priority_events(id.as_c_str())
                .map_err(|_| 103)?.ok_or(104)?;
            let fd = availability.try_clone_poll_fd().map_err(|_| 105)?.ok_or(106)?;
            let token = looper.register(fd, FdInterest::Read).map_err(|_| 107)?;
            let mut matched = false;
            for _ in 0..20 {
                if matches!(looper.poll_once(Duration::from_millis(100)).map_err(|_| 108)?.event,
                    PollEvent::Ready { token: actual, events } if actual == token && events.readable())
                {
                    let changes = availability.take_changes().map_err(|_| 109)?;
                    matched = changes.and_then(|x| x.readiness) == Some(CameraAvailabilityStatus::Available);
                    if matched { break; }
                }
            }
            looper.remove(token).map_err(|_| 110)?;
            availability.close().map_err(|_| 111)?;
            if !matched { return Err(112); }
        }
        Ok(())
    }).join().map_err(|_| 113)?
}

fn profile_summary(catalog: CameraDynamicRangeCatalog<'_>) -> (u64, u64) {
    let mut supported = 0;
    let mut latency = 0;
    for bit in 0..63 {
        let value = 1u64 << bit;
        let Some(profile) = CameraDynamicRangeProfile::from_raw(value) else {
            continue;
        };
        if catalog.supports(profile) {
            supported |= value;
        }
        if catalog.has_extra_latency(profile) == Some(true) {
            latency |= value;
        }
    }
    (supported, latency)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyExposureCompensation(
    _: *mut c_void,
    _: *mut c_void,
    fixture_id: i32,
    min: i32,
    max: i32,
    numerator: i32,
    denominator: i32,
) -> i32 {
    use lutin_android_bridge::native::CameraRational;
    if !(0..=65_535).contains(&fixture_id) {
        return 140;
    }
    let checked = || -> Result<i32, CameraMetadataError> {
        let selected = std::ffi::CString::new(fixture_id.to_string())
            .map_err(|_| CameraMetadataError::InvalidCameraId)?;
        let mut source = CameraCharacteristicsSource::new()?;
        let mut catalog = source.characteristics(&selected)?;
        let limits = catalog.view().ae_compensation()?;
        if min > max {
            return Ok(if limits.is_none() { 0 } else { 141 });
        }
        let Some(limits) = limits else { return Ok(142) };
        if limits.index_bounds() != [min, max] {
            return Ok(143);
        }
        let zero = CameraRational { numerator: 0, denominator: 1 };
        if min == 0 && max == 0 {
            return Ok(if limits.ev_step().is_none() && limits.index_for_ev(zero) == Some(0) {
                0
            } else {
                144
            });
        }
        let step = CameraRational { numerator, denominator };
        if limits.ev_step() != Some(step)
            || ((min..=max).contains(&0) && limits.index_for_ev(zero) != Some(0))
            || ((min..=max).contains(&1) && limits.index_for_ev(step) != Some(1))
        {
            return Ok(145);
        }
        Ok(0)
    };
    checked().unwrap_or(146)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyStaticCameraMetadata(
    _: *mut c_void,
    _: *mut c_void,
    fixture_id: i32,
    sdk_exposure: i32,
    sdk_white_balance: i32,
    sdk_focus: i32,
) -> i32 {
    let checked = || -> Result<i32, CameraMetadataError> {
        let mut source = CameraCharacteristicsSource::new()?;
        // The test controller selected its sole emulated camera through public
        // enumeration. Do not assume an ordinal or log a camera identifier.
        if !(0..=65_535).contains(&fixture_id) {
            return Ok(10);
        }
        let selected = std::ffi::CString::new(fixture_id.to_string())
            .map_err(|_| CameraMetadataError::InvalidCameraId)?;
        for _ in 0..2 {
            let Ok(subscription) = source.subscribe_availability(selected.as_c_str()) else {
                return Ok(64);
            };
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while subscription.latest() == lutin_android_bridge::native::CameraAvailabilityStatus::Unknown
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if subscription.latest() != lutin_android_bridge::native::CameraAvailabilityStatus::Available
                || subscription.close().is_err()
            {
                return Ok(65);
            }
        }
        if let Err(status) = check_readiness_fd(selected.clone()) {
            return Ok(status);
        }
        if let Err(status) = check_extended_readiness(selected.clone()) {
            return Ok(status);
        }
        let visible = source.visible_ids()?;
        let mut catalog = source.characteristics(&selected)?;
        drop(source);
        // The virtual camera is known independently. Don't log its ID or
        // assume an ordering; the native list must survive manager teardown.
        if visible.iter().filter(|id| *id == selected.as_c_str()).count() != 1
            || visible.get(visible.len()).is_some()
        {
            return Ok(62);
        }
        drop(visible);
        let mut view = catalog.view();
        let tags = view.tags()?;
        if tags.is_empty() {
            return Ok(2);
        }
        let Some(modes) = view.stream_catalog()? else {
            return Ok(3);
        };
        let expected: Vec<CameraStreamMode> = modes.collect();
        if !expected
            .iter()
            .any(|mode| mode.direction == CameraStreamDirection::Output)
        {
            return Ok(4);
        }
        let placement = view.placement()?;
        if placement.facing.is_none() || placement.sensor_orientation.is_none() || placement.hardware_level.is_none() {
            return Ok(20);
        }
        let orientation = view.orientation_for_device_state(0)?;
        let Some(timestamp_source) = view.timestamp_source()? else {
            return Ok(24);
        };
        let Some(synthetic) = CameraLensIntrinsics::from_parameters([480.0, 512.0, 352.0, 260.0, 4.0]) else {
            return Ok(48);
        };
        if synthetic.project_normalized([0.125, -0.25]) != Some([411.0, 132.0])
            || synthetic.unproject_pixel([411.0, 132.0]) != Some([0.125, -0.25])
        {
            return Ok(48);
        }
        let calibration = view.lens_intrinsics()?;
        if let Some(known) = calibration {
            let [_, _, cx, cy, _] = known.parameters();
            let optical_axis = [f64::from(cx), f64::from(cy)];
            if known.project_normalized([0.0, 0.0]) != Some(optical_axis)
                || known.unproject_pixel(optical_axis) != Some([0.0, 0.0])
            {
                return Ok(49);
            }
        }
        let Some(synthetic_fit) = CameraLegacyBrownConrady::from_coefficients([0.125, 0.25, 0.5, 0.25, -0.125]) else {
            return Ok(55);
        };
        if synthetic_fit.corrected_to_source([0.5, -0.5]) != Some([0.34375, -0.28125]) {
            return Ok(55);
        }
        let legacy_fit = view.legacy_lens_distortion()?;
        if legacy_fit.is_some_and(|fit| fit.corrected_to_source([0.0, 0.0]) != Some([0.0, 0.0])) {
            return Ok(56);
        }
        let arrays = view.sensor_arrays()?;
        let (Some((width, height)), Some(active)) = (arrays.full_pixel_size, arrays.corrected_active) else {
            return Ok(37);
        };
        let ((left, top), (active_width, active_height)) = (active.origin(), active.size());
        if active.to_local(left + active_width - 1, top + active_height - 1)
            != Some((active_width - 1, active_height - 1))
            || active.to_local(left + active_width, top).is_some()
            || active.to_local(width, height).is_some()
        {
            return Ok(38);
        }
        // Combine known virtual sensor bounds with synthetic intrinsics.
        // This is not a claim that the permission-free app can read a real lens.
        let geometry = CameraSensorArrays { pre_correction_active: Some(active), ..arrays };
        let intrinsics = CameraLensIntrinsics::from_parameters([4.0, 4.0, 0.5, 0.5, 2.0])
            .expect("fixed fixture intrinsics");
        if geometry.unproject_pre_correction_pixel_center(intrinsics, (left, top)) != Some([0.0, 0.0])
            || geometry.project_pre_correction_sensor(intrinsics, [0.0, 0.0])
                != Some([f64::from(left) + 0.5, f64::from(top) + 0.5])
            || geometry.unproject_pre_correction_pixel_center(intrinsics, (left + active_width, top)).is_some()
        {
            return Ok(59);
        }
        use lutin_android_bridge::native::{
            CameraMeteringControl as Meter, CameraMeteringError, CameraMeteringRegion,
        };
        let Some(metering) = view.metering_limits()? else { return Ok(118); };
        let edge = CameraMeteringRegion {
            bounds: [active_width - 1, active_height - 1, active_width, active_height],
            weight: 1000,
        };
        for (control, sdk_count) in [
            (Meter::Exposure, sdk_exposure),
            (Meter::WhiteBalance, sdk_white_balance),
            (Meter::Focus, sdk_focus),
        ] {
            let count = metering.max_regions(control);
            if usize::try_from(sdk_count) != Ok(count) {
                return Ok(119);
            }
            let mut storage = [-1; 6];
            let encoded = metering.encode_regions(control, active.size(), &[edge], &mut storage);
            if count == 0 {
                if encoded != Err(CameraMeteringError::TooManyRegions) || storage != [-1; 6] {
                    return Ok(120);
                }
            } else {
                let expected = [
                    (active_width - 1) as i32, (active_height - 1) as i32,
                    active_width as i32, active_height as i32, 1000,
                ];
                if !matches!(encoded, Ok(words) if &*words == expected.as_slice())
                    || storage[5] != -1
                {
                    return Ok(121);
                }
            }
        }
        let zoom = view.zoom_capabilities()?;
        let Some(max_digital) = zoom.maximum_digital_crop() else { return Ok(114); };
        use lutin_android_bridge::native::{CameraZoomPlan, CameraZoomPlanError};
        let neutral = if zoom.zoom_ratio_range().is_some() {
            CameraZoomPlan::ZoomRatio(1.0)
        } else {
            CameraZoomPlan::CenteredDigitalCrop([0, 0, active_width, active_height])
        };
        if zoom.plan_centered(1.0, active) != Ok(neutral)
            || zoom.plan_centered(0.0, active) != Err(CameraZoomPlanError::InvalidRatio)
            || !(1.0..=max_digital).contains(&1.0)
        {
            return Ok(115);
        }
        let limits = view.manual_sensor_limits()?;
        if limits.exposure.is_none() && limits.sensitivity_iso.is_none()
            && limits.maximum_analog_iso.is_none() && limits.maximum_frame_duration.is_none()
        {
            return Ok(41);
        }
        let Some(manual) = view.has_manual_sensor_control()? else {
            return Ok(44);
        };
        let Some(ae_rates) = view.ae_rate_ranges()? else {
            return Ok(27);
        };
        let expected_ae_rates: Vec<_> = ae_rates.collect();
        let Some(capacity) = view.output_capacity()? else {
            return Ok(30);
        };
        if !capacity.check_output_counts(capacity).within_counts() {
            return Ok(31);
        }
        let profiles = view.dynamic_range_profiles()?.map(profile_summary);
        let pipeline = view.request_pipeline()?;
        if pipeline.maximum_depth.is_none() || pipeline.control_sync_latency.is_none() {
            return Ok(34);
        }
        let mut known_timing = None;
        for mode in expected
            .iter()
            .copied()
            .filter(|mode| mode.direction == CameraStreamDirection::Output)
        {
            if let Some(timing) = view.output_timing(mode)? {
                if timing.minimum_frame.is_some() {
                    known_timing = Some((mode, timing));
                    break;
                }
            }
        }
        let Some((mode, timing)) = known_timing else {
            return Ok(7);
        };
        let target = CameraManualSensorTarget {
            exposure: core::time::Duration::ZERO,
            sensitivity_iso: 100,
            frame_duration: timing.minimum_frame.unwrap_or(core::time::Duration::from_millis(33)),
        };
        let expected_preflight = if manual {
            CameraManualPreflight::Assessed {
                limits: CameraManualSensorAssessment::ExposureOutsideRange,
                has_stream_minimum: timing.minimum_frame.is_some(),
            }
        } else {
            CameraManualPreflight::ManualControlNotAdvertised
        };
        if view.preflight_manual_sensor(mode, target)? != expected_preflight {
            return Ok(45);
        }
        let mut copied = view.try_snapshot()?;
        drop(catalog);
        let mut second = copied.view();
        let Some(modes) = second.stream_catalog()? else {
            return Ok(5);
        };
        if !modes.eq(expected) {
            return Ok(6);
        }
        if second.placement()? != placement || second.orientation_for_device_state(0)? != orientation {
            return Ok(21);
        }
        if second.has_manual_sensor_control()? != Some(manual)
            || second.preflight_manual_sensor(mode, target)? != expected_preflight
        {
            return Ok(46);
        }
        if second.manual_sensor_limits()? != limits {
            return Ok(42);
        }
        if second.lens_intrinsics()? != calibration {
            return Ok(50);
        }
        if second.legacy_lens_distortion()? != legacy_fit {
            return Ok(57);
        }
        if second.zoom_capabilities()? != zoom { return Ok(116); }
        if second.metering_limits()? != Some(metering) { return Ok(122); }
        if second.sensor_arrays()? != arrays {
            return Ok(39);
        }
        if second.timestamp_source()? != Some(timestamp_source) {
            return Ok(25);
        }
        if !second.ae_rate_ranges()?.is_some_and(|rates| rates.eq(expected_ae_rates)) {
            return Ok(28);
        }
        if second.output_capacity()? != Some(capacity) {
            return Ok(32);
        }
        if second.dynamic_range_profiles()?.map(profile_summary) != profiles {
            return Ok(60);
        }
        if second.request_pipeline()? != pipeline {
            return Ok(35);
        }
        if second.output_timing(mode)? != Some(timing) {
            return Ok(8);
        }
        let input = CameraStreamMode {
            direction: CameraStreamDirection::Input,
            ..mode
        };
        if second.output_timing(input)?.is_some() {
            return Ok(9);
        }
        // Preserve 0 for both optional tags present; other success
        // codes explicitly carry which native metadata was unavailable.
        Ok(match (calibration.is_some(), legacy_fit.is_some()) {
            (true, true) => 0,
            (false, true) => 52,
            (true, false) => 53,
            (false, false) => 54,
        })
    };
    match checked() {
        Ok(status) => status,
        Err(CameraMetadataError::Platform(code)) => code,
        Err(CameraMetadataError::ManagerUnavailable) => 11,
        Err(CameraMetadataError::MissingOutput) => 12,
        Err(CameraMetadataError::CopyFailed) => 13,
        Err(CameraMetadataError::InconsistentTag) => 14,
        Err(CameraMetadataError::UnknownType(_)) => 15,
        Err(CameraMetadataError::InvalidStorage) => 16,
        Err(CameraMetadataError::MalformedStreamCatalog) => 17,
        Err(CameraMetadataError::InvalidCameraId) => 18,
        Err(CameraMetadataError::MalformedOutputTiming) => 19,
        Err(CameraMetadataError::MalformedPlacement) => 22,
        Err(CameraMetadataError::MalformedOrientationMap) => 23,
        Err(CameraMetadataError::MalformedTimestampSource) => 26,
        Err(CameraMetadataError::MalformedLensIntrinsics) => 51,
        Err(CameraMetadataError::MalformedLegacyLensDistortion) => 58,
        Err(CameraMetadataError::MalformedZoomCapabilities) => 117,
        Err(CameraMetadataError::MalformedMeteringLimits) => 123,
        Err(CameraMetadataError::MalformedAeRates) => 29,
        Err(CameraMetadataError::MalformedOutputCapacity) => 33,
        Err(CameraMetadataError::MalformedDynamicRangeProfiles) => 61,
        Err(CameraMetadataError::MalformedIdList) => 63,
        Err(CameraMetadataError::MalformedPipelineMetadata) => 36,
        Err(CameraMetadataError::MalformedSensorArrays) => 40,
        Err(CameraMetadataError::MalformedManualSensorLimits) => 43,
        Err(CameraMetadataError::MalformedRequestCapabilities) => 47,
        Err(CameraMetadataError::MalformedAeCompensation) => 146,
        Err(CameraMetadataError::MalformedAutoLockAvailability) => 154,
        Err(CameraMetadataError::MalformedStabilizationModes) => 164,
        Err(CameraMetadataError::MalformedFocusLimits) => 174,
        Err(CameraMetadataError::MalformedRawStaticLevels) => 184,
        Err(CameraMetadataError::MalformedTestPatternModes) => 191,
        Err(CameraMetadataError::MalformedLensPose) => 808,
        // A variant added after this fixture was written.
        Err(_) => 809,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyLogicalCamera(
    _: *mut c_void, _: *mut c_void, camera: i32, sdk_members: i32,
) -> i32 {
    use lutin_android_bridge::native::CameraLogicalTopology as T;
    let Ok(expected) = usize::try_from(sdk_members) else { return 81 };
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 82 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 83 };
    if !matches!(source.logical_topology(c""), Err(CameraMetadataError::InvalidCameraId)) {
        return 84;
    }
    match source.logical_topology(id.as_c_str()) {
        Ok(T::NotLogical) if expected == 0 => 0,
        Ok(T::Logical(members)) if members.len() == expected => {
            // Rust already owns the ID copies when the manager is released.
            drop(source);
            if members.iter().all(|id| !id.is_empty()) { 0 } else { 85 }
        }
        _ => 86,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNativeCameraPair(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, first_id: i32, advertised: u8,
) -> i32 {
    use core::ptr::NonNull;
    use lutin_android_bridge::raw::{android::CameraPairAdvertisement as A, Env};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 87 };
    let Some(context) = NonNull::new(context) else { return 88 };
    let expected = if advertised != 0 { A::AdvertisedTogether } else { A::NotAdvertisedTogether };
    match unsafe { env.camera_pair_advertisement(context, &first_id.to_string(), "lutinrs-absent-camera") } {
        Ok(status) if status == expected => 0,
        _ => 89,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyMandatoryCameraStreams(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, camera_id: i32, row_count: i32,
) -> i32 {
    use core::ptr::NonNull;
    use lutin_android_bridge::raw::{android::ConcurrentStreamCatalogQuery as Q, Env};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 91 };
    let Some(context) = NonNull::new(context) else { return 92 };
    match unsafe { env.mandatory_concurrent_camera_streams(context, &camera_id.to_string()) } {
        Ok(Q::NotListed) if row_count == -1 => 0,
        Ok(Q::Listed(catalog)) if i32::try_from(catalog.rows().len()) == Ok(row_count) => 0,
        _ => 93,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAutoLocks(
    _: *mut c_void, _: *mut c_void, camera: i32, sdk_ae: i32, sdk_awb: i32,
) -> i32 {
    use lutin_android_bridge::native::{CameraAutoLockControl, CameraAutoLockRequest};
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 151 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 152 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 153 };
    let Ok(support) = metadata.view().auto_lock_capabilities() else { return 154 };
    let to_sdk = |value: Option<bool>| value.map_or(-1, i32::from);
    if to_sdk(support.exposure) != sdk_ae || to_sdk(support.white_balance) != sdk_awb { return 155; }
    let Ok(plan) = support.plan(CameraAutoLockRequest {
        exposure: (sdk_ae == 1).then_some(true),
        white_balance: (sdk_awb == 1).then_some(false),
    }) else { return 156 };
    let mut items = plan.entries();
    if sdk_ae == 1 && items.next().is_none_or(|entry| {
        entry.control != CameraAutoLockControl::Exposure || entry.control.request_tag() != 0x0001_0002 || entry.value != 1
    }) { return 157; }
    if sdk_awb == 1 && items.next().is_none_or(|entry| {
        entry.control != CameraAutoLockControl::WhiteBalance || entry.control.request_tag() != 0x0001_000a || entry.value != 0
    }) { return 158; }
    if items.next().is_some() { return 159; }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyStabilization(
    _: *mut c_void, _: *mut c_void, camera: i32, sdk_video_count: i32, sdk_video_bits: i64,
    sdk_optical_count: i32, sdk_optical_bits: i64,
) -> i32 {
    use lutin_android_bridge::native::{
        AdvertisedStabilizationModes, CameraOpticalStabilization, CameraStabilizationRequest,
        CameraVideoStabilization,
    };
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 161 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 162 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 163 };
    let Ok(known) = metadata.view().stabilization() else { return 164 };
    let pack = |list: Option<AdvertisedStabilizationModes>| {
        list.map_or((-1, 0), |list| {
            let bits = list.raw_modes().iter().enumerate().fold(0_u64, |bits, (i, &raw)| {
                bits | (u64::from(raw) << (i * 8))
            });
            (list.raw_modes().len() as i32, bits as i64)
        })
    };
    if pack(known.video) != (sdk_video_count, sdk_video_bits)
        || pack(known.optical) != (sdk_optical_count, sdk_optical_bits) { return 165; }
    let video_off = known.video.is_some_and(|list| list.raw_modes().contains(&0));
    let optical_off = known.optical.is_some_and(|list| list.raw_modes().contains(&0));
    let Ok(plan) = known.plan(CameraStabilizationRequest {
        video: video_off.then_some(CameraVideoStabilization::Off),
        optical: optical_off.then_some(CameraOpticalStabilization::Off),
    }) else { return 166 };
    let mut items = plan.entries();
    if video_off && items.next().is_none_or(|entry| entry.tag != 0x0001_0011 || entry.value != 0) {
        return 167;
    }
    if optical_off && items.next().is_none_or(|entry| entry.tag != 0x0008_0004 || entry.value != 0) {
        return 168;
    }
    if items.next().is_some() { return 169; }
    0
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyFocusLimits(
    _: *mut c_void,
    _: *mut c_void,
    camera: i32,
    sdk_minimum: f32,
    sdk_hyperfocal: f32,
    sdk_calibration: i32,
) -> i32 {
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 171 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 172 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 173 };
    let Ok(known) = metadata.view().focus_limits() else { return 174 };
    let sdk_value = |n: f32| (!n.is_nan()).then_some(n.to_bits());
    if known.minimum_focus_control().map(f32::to_bits) != sdk_value(sdk_minimum)
        || known.hyperfocal_control().map(f32::to_bits) != sdk_value(sdk_hyperfocal)
        || known.calibration().map_or(-1, |n| i32::from(n.raw())) != sdk_calibration
    {
        return 175;
    }
    let expected_diopters = if matches!(sdk_calibration, 1 | 2) {
        sdk_value(sdk_minimum)
    } else {
        None
    };
    if known.nearest_focus_diopters().map(f32::to_bits) != expected_diopters
        || known.is_fixed_focus() != sdk_value(sdk_minimum).map(|_| sdk_minimum == 0.0)
        || known.contains_focus_control(f32::INFINITY) != Some(false)
    {
        return 176;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyRawStaticLevels(
    _: *mut c_void, _: *mut c_void, camera: i32, filter: i32, white: i32,
    a: i32, b: i32, c: i32, d: i32,
) -> i32 {
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 181 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 182 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 183 };
    let Ok(levels) = metadata.view().raw_static_levels() else { return 184 };
    let black = [a, b, c, d];
    let expected_black = if black == [-1; 4] {
        None
    } else if black.iter().all(|&n| n >= 0) {
        Some(black.map(|n| n as u32))
    } else {
        return 185;
    };
    if levels.color_filter_arrangement.map_or(-1, i32::from) != filter
        || levels.white_level.map_or(-1, |level| level as i32) != white
        || levels.black_offsets != expected_black
    {
        return 186;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyStaticBayerRange(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{CameraBayerRangeError, CameraRawStaticLevels};
    let levels = CameraRawStaticLevels {
        color_filter_arrangement: Some(0), black_offsets: Some([53, 64, 127, 200]), white_level: Some(4095),
    };
    let Ok(range) = levels.bayer_code_range() else { return 1 };
    if [(5, 4), (6, 4), (5, 5), (6, 5)].map(|(x, y)| range.at(x, y))
        != [(64, 4095), (53, 4095), (200, 4095), (127, 4095)]
    {
        return 2;
    }
    if (CameraRawStaticLevels { white_level: Some(200), ..levels }).bayer_code_range()
        != Err(CameraBayerRangeError::EmptyChannelRange)
    {
        return 3;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifySensorTestPattern(
    _: *mut c_void, _: *mut c_void, camera: i32, count: i32, index: i32, value: i32,
) -> i32 {
    use lutin_android_bridge::native::CameraSensorTestPattern;
    let Ok(id) = std::ffi::CString::new(camera.to_string()) else { return 191 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 192 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 193 };
    let mut view = metadata.view();
    match view.sensor_test_patterns() {
        Ok(None) if count == -1 => 0,
        Ok(Some(list)) if usize::try_from(count).ok() == Some(list.iter().len())
            && list.contains(CameraSensorTestPattern::Off)
            && usize::try_from(index).ok().and_then(|i| list.iter().nth(i)).map(CameraSensorTestPattern::raw) == Some(value) => 0,
        _ => 194,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifySolidColorMetadataWords(
    _: *mut c_void, _: *mut c_void, red: i32, green_even: i32, green_odd: i32, blue: i32,
) -> i32 {
    use lutin_android_bridge::native::{CameraSolidColorError, CameraSolidColorTestPixel};
    let Ok(pixel) = CameraSolidColorTestPixel::encode(10, [3, 341, 512, 1023]) else { return 1 };
    if pixel.metadata_words() != [red, green_even, green_odd, blue] {
        return 2;
    }
    if CameraSolidColorTestPixel::encode(10, [1024, 0, 0, 0])
        != Err(CameraSolidColorError::ChannelOutOfRange { index: 0 })
    {
        return 3;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyLensPose(
    _: *mut c_void, _: *mut c_void, id: i32, reference: i32,
    rotation_len: i32, x: f32, y: f32, z: f32, w: f32,
    center_len: i32, cx: f32, cy: f32, cz: f32,
) -> i32 {
    let Ok(id) = std::ffi::CString::new(id.to_string()) else { return 801 };
    let Ok(mut source) = CameraCharacteristicsSource::new() else { return 802 };
    let Ok(mut metadata) = source.characteristics(&id) else { return 803 };
    let Ok(pose) = metadata.view().lens_pose() else { return 804 };
    if (rotation_len != 0 && rotation_len != 4) || (center_len != 0 && center_len != 3) {
        return 805;
    }
    let expected_rotation = (rotation_len == 4).then(|| [x, y, z, w].map(f32::to_bits));
    let expected_center = (center_len == 3).then(|| [cx, cy, cz].map(f32::to_bits));
    if expected_rotation != pose.rotation_xyzw.map(|terms| terms.map(f32::to_bits))
        || expected_center != pose.optical_center_meters.map(|terms| terms.map(f32::to_bits))
        || reference != pose.reference.map_or(-1, |origin| i32::from(origin.raw()))
    {
        return 806;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyLensPoseTransform(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{CameraLensPose, CameraPoseReference};
    let pose = CameraLensPose {
        rotation_xyzw: Some([0.0, 0.0, 0.25, 0.25]),
        optical_center_meters: Some([0.25, -0.5, 0.125]),
        reference: Some(CameraPoseReference::PrimaryCamera),
    };
    let Some(transform) = pose.sensor_pose_transform() else { return 811 };
    let Some(camera) = transform.reference_to_camera([0.25, 0.5, 2.125]) else { return 812 };
    if (camera[0] + 1.0).abs() > 1e-12 || camera[1].abs() > 1e-12 || camera[2] != 2.0 {
        return 813;
    }
    let Some(reference) = transform.camera_to_reference(camera) else { return 814 };
    if (reference[0] - 0.25).abs() > 1e-12 || (reference[1] - 0.5).abs() > 1e-12 || reference[2] != 2.125 {
        return 815;
    }
    if (CameraLensPose { reference: Some(CameraPoseReference::Undefined), ..pose }).sensor_pose_transform().is_some() {
        return 816;
    }
    0
}
