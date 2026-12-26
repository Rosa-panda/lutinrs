use lutin_android_bridge::raw::{android::NotificationChannelGroupState, Env, Error};
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicI32, Ordering},
};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeNotificationChannel(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    present: u8,
    expected_importance: i32,
    expected_app_enabled: u8,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    if !matches!(
        unsafe { main.app_notification_channel_policy(context, "") },
        Err(Error::InvalidNotification)
    ) {
        return 3;
    }
    let Ok(policy) = (unsafe {
        main.app_notification_channel_policy(context, "lutinrs-native-channel-policy-fixture")
    }) else {
        return 4;
    };
    let expected = (present != 0).then_some(expected_importance);
    if policy.channel_importance.map(|value| value.raw()) != expected
        || policy.app_notifications_enabled != (expected_app_enabled != 0)
        || policy.channel_group
            != if present == 0 {
                NotificationChannelGroupState::MissingChannel
            } else {
                NotificationChannelGroupState::Ungrouped
            }
    {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeNotificationGroup(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    present: u8,
    blocked: u8,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let Ok(policy) = (unsafe {
        main.app_notification_channel_policy(context, "lutinrs-native-grouped-channel-fixture")
    }) else {
        return 3;
    };
    let expected = match (present != 0, blocked != 0) {
        (false, _) => NotificationChannelGroupState::MissingChannel,
        (true, true) => NotificationChannelGroupState::Blocked,
        (true, false) => NotificationChannelGroupState::NotBlocked,
    };
    if policy.app_notifications_enabled
        || policy.channel_importance.is_some() != (present != 0)
        || policy.channel_group != expected
    {
        return 4;
    }
    0
}

const TEST_PERMISSION: &str = "android.permission.POST_NOTIFICATIONS";

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_AudioFocusFixtureActivity_requestAlreadyGrantedNotification(
    raw: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PermissionState;
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    // Only re-request an existing grant in the disposable emulator; never interact with a prompt.
    if unsafe { env.self_permission(activity, TEST_PERMISSION) } != Ok(PermissionState::Granted) {
        return 3;
    }
    if unsafe { main.request_permissions(activity, &[TEST_PERMISSION], i32::MAX) }.is_err() {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_AudioFocusFixtureActivity_decodeNotificationPermission(
    raw: *mut c_void,
    _: *mut c_void,
    code: i32,
    names: *mut c_void,
    states: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PermissionState;
    let (Ok(env), Some(names), Some(states)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(names),
        NonNull::new(states),
    ) else {
        return 1;
    };
    let Ok(result) = (unsafe { env.borrow_platform_permission_results(code, names, states, 1) })
    else {
        return 2;
    };
    if result.request_code != i32::MAX
        || !matches!(
            result.decisions.as_slice(),
            [entry] if entry.permission == TEST_PERMISSION && entry.state == PermissionState::Granted
        )
    {
        return 3;
    }
    0
}

// Opt-in photo permissions use separate codes/state from notification overlap.
const PHOTO_FIRST: i32 = 0x3fed_0201;
const PHOTO_SECOND: i32 = 0x3fed_0202;
const IMAGE_PERMISSION: &str = "android.permission.READ_MEDIA_IMAGES";
const PARTIAL_PERMISSION: &str = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED";
const PHOTO_PERMISSIONS: [&str; 2] = [IMAGE_PERMISSION, PARTIAL_PERMISSION];
static PHOTO_STAGE: AtomicI32 = AtomicI32::new(0);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_request(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, stage: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{PendingPermissionRequest, PermissionState};
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    let Ok(Some(main)) = env.android_main_thread() else { return 2; };
    let (expect, waiting, code, partial) = match stage {
        1 => (0, 1, PHOTO_FIRST, PermissionState::Denied),
        2 => (2, 3, PHOTO_SECOND, PermissionState::Granted),
        _ => return 3,
    };
    if unsafe { env.self_permission(activity, IMAGE_PERMISSION) } != Ok(PermissionState::Denied)
        || unsafe { env.self_permission(activity, PARTIAL_PERMISSION) } != Ok(partial)
    {
        return 4;
    }
    let Ok(pending) = PendingPermissionRequest::new(code, &PHOTO_PERMISSIONS) else { return 5; };
    // Android can re-enter the generated callback during the request.
    if PHOTO_STAGE.compare_exchange(expect, waiting, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return 6;
    }
    if unsafe { main.request_pending_permissions(activity, &pending) }.is_err() {
        PHOTO_STAGE.store(-1, Ordering::Release);
        return 7;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_stage(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    PHOTO_STAGE.load(Ordering::Acquire)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_readVisualSnapshot(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{PermissionState, VisualMediaPermissions};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return -1; };
    match unsafe { env.self_visual_media_permissions(context) } {
        Ok(Some(VisualMediaPermissions { images, video, user_selected }))
            if images == PermissionState::Denied && video == PermissionState::Denied => {
                match user_selected {
                    Some(PermissionState::Denied) => 0,
                    Some(PermissionState::Granted) => 1,
                    _ => -2,
                }
            }
        _ => -3,
    }
}

// This test-only receipt distinguishes a Rust error from returning a value
// with a pending exception (which would also throw at the Java boundary).
static VISUAL_PERMISSION_EXCEPTION_RECEIPT: AtomicI32 = AtomicI32::new(0);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyVisualPermissionAbi(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, mode: i32,
) -> i32 {
    use lutin_android_bridge::raw::{
        android::{PermissionState, VisualMediaPermissions},
        Error,
    };
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    match mode {
        0 => {
            let expected = VisualMediaPermissions {
                images: PermissionState::Granted,
                video: PermissionState::Denied,
                user_selected: Some(PermissionState::Other(7)),
            };
            if unsafe { env.self_visual_media_permissions(context) } == Ok(Some(expected)) { 0 } else { 2 }
        }
        1 => {
            VISUAL_PERMISSION_EXCEPTION_RECEIPT.store(0, Ordering::Release);
            if unsafe { env.self_visual_media_permissions(context) } == Err(Error::PendingException)
                && env.exception_pending().unwrap_or(false)
            {
                VISUAL_PERMISSION_EXCEPTION_RECEIPT.store(1, Ordering::Release);
                0
            } else { 3 }
        }
        2 => {
            if unsafe { env.self_permission(context, "invalid-name") } != Err(Error::InvalidPermissionRequest) {
                return 4;
            }
            if unsafe { env.self_permission(context, IMAGE_PERMISSION) } == Ok(PermissionState::Granted) {
                0
            } else { 5 }
        }
        _ => 6,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_visualPermissionAbiExceptionalReturn(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    VISUAL_PERMISSION_EXCEPTION_RECEIPT.load(Ordering::Acquire)
}

fn complete_photo_request(raw: *mut c_void, code: i32, names: *mut c_void, states: *mut c_void) {
    use lutin_android_bridge::raw::android::{PendingPermissionRequest, PermissionRequestMatch};
    let waiting = if code == PHOTO_FIRST { 1 } else { 3 };
    let exact = (|| {
        let env = unsafe { Env::from_raw(raw) }.ok()?;
        let result = unsafe {
            env.borrow_platform_permission_results(code, NonNull::new(names)?, NonNull::new(states)?, 2)
        }.ok()?;
        let pending = PendingPermissionRequest::new(code, &PHOTO_PERMISSIONS).ok()?;
        Some(pending.classify(&result) == PermissionRequestMatch::Exact)
    })() == Some(true);
    if !exact || PHOTO_STAGE.compare_exchange(waiting, waiting + 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        PHOTO_STAGE.store(-1, Ordering::Release);
    }
}

const GENERATED_PERMISSION_REQUEST: i32 = 0x3fed_0102;
const OVERLAPPING_PERMISSION_REQUEST: i32 = GENERATED_PERMISSION_REQUEST + 1;
const PERMISSION_STARTED: i32 = 1;
const PERMISSION_GRANTED: i32 = 2;
const PERMISSION_NO_DECISION: i32 = 4;
const PERMISSION_INVALID: i32 = 8;
static GENERATED_PERMISSION_STATE: AtomicI32 = AtomicI32::new(0);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_beginGeneratedPermissionFixture(
    raw: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PermissionState;
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    if unsafe { env.self_permission(activity, TEST_PERMISSION) } != Ok(PermissionState::Granted) {
        return 3;
    }
    if GENERATED_PERMISSION_STATE
        .compare_exchange(0, PERMISSION_STARTED, Ordering::Release, Ordering::Relaxed)
        .is_err()
    {
        return 4;
    }
    let requested = [TEST_PERMISSION];
    let Ok(first) = lutin_android_bridge::raw::android::PendingPermissionRequest::new(
        GENERATED_PERMISSION_REQUEST,
        &requested,
    ) else {
        return 5;
    };
    let Ok(second) = lutin_android_bridge::raw::android::PendingPermissionRequest::new(
        OVERLAPPING_PERMISSION_REQUEST,
        &requested,
    ) else {
        return 5;
    };
    if unsafe { main.request_pending_permissions(activity, &first) }.is_err()
    {
        GENERATED_PERMISSION_STATE.fetch_or(PERMISSION_INVALID, Ordering::Release);
        return 5;
    }
    // Same main-thread stack: the first asynchronous result cannot dispatch yet.
    // Android should re-enter the Rust callback with empty arrays for the second request.
    let overlapping = unsafe { main.request_pending_permissions(activity, &second) };
    if overlapping.is_err()
        || GENERATED_PERMISSION_STATE.load(Ordering::Acquire)
            != (PERMISSION_STARTED | PERMISSION_NO_DECISION)
    {
        GENERATED_PERMISSION_STATE.fetch_or(PERMISSION_INVALID, Ordering::Release);
        return 6;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_CloudPermissionActivity_onRequestPermissionsResult(
    raw: *mut c_void,
    _: *mut c_void,
    code: i32,
    names: *mut c_void,
    states: *mut c_void,
) {
    if matches!(code, PHOTO_FIRST | PHOTO_SECOND) {
        complete_photo_request(raw, code, names, states);
        return;
    }
    use lutin_android_bridge::raw::android::PermissionState;
    use lutin_android_bridge::raw::android::{PendingPermissionRequest, PermissionRequestMatch};
    let outcome = (|| {
        let env = unsafe { Env::from_raw(raw) }.ok()?;
        let names = NonNull::new(names)?;
        let states = NonNull::new(states)?;
        let result = unsafe { env.borrow_platform_permission_results(code, names, states, 1) }.ok()?;
        let requested = [TEST_PERMISSION];
        let first = PendingPermissionRequest::new(GENERATED_PERMISSION_REQUEST, &requested).ok()?;
        let second = PendingPermissionRequest::new(OVERLAPPING_PERMISSION_REQUEST, &requested).ok()?;
        match (
            first.classify(&result),
            second.classify(&result),
            result.decisions.as_slice(),
        ) {
            (PermissionRequestMatch::Exact, PermissionRequestMatch::Unrelated, [entry])
                if entry.state == PermissionState::Granted =>
            {
                Some(PERMISSION_GRANTED)
            }
            (PermissionRequestMatch::Unrelated, PermissionRequestMatch::NoDecision, []) =>
                Some(PERMISSION_NO_DECISION),
            _ => None,
        }
    })()
    .unwrap_or(PERMISSION_INVALID);
    let previous = GENERATED_PERMISSION_STATE.fetch_or(outcome, Ordering::AcqRel);
    if previous & PERMISSION_STARTED == 0 || previous & outcome != 0 {
        GENERATED_PERMISSION_STATE.fetch_or(PERMISSION_INVALID, Ordering::Release);
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_generatedPermissionFixtureStatus(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    GENERATED_PERMISSION_STATE.load(Ordering::Acquire)
}

static WARM_NOTIFICATION_ROUTE: AtomicI32 = AtomicI32::new(0);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_CloudPermissionActivity_onNewIntent(
    raw: *mut c_void,
    activity: *mut c_void,
    intent: *mut c_void,
) {
    let received = (|| {
        let env = unsafe { Env::from_raw(raw) }.ok()?;
        let main = env.android_main_thread().ok()??;
        let activity = NonNull::new(activity)?;
        let intent = unsafe { env.borrow_intent(NonNull::new(intent)?) }.ok()?;
        let old = unsafe { env.activity_intent(activity) }.ok()??;
        const ROUTE_EXTRA: &str = "lutinrs.ci.warm_route";
        if intent.int_extra(ROUTE_EXTRA, -1).ok()? != 0x1234
            || old.int_extra(ROUTE_EXTRA, -1).ok()? != 7
        {
            return None;
        }
        unsafe { main.replace_activity_intent(activity, &intent) }.ok()?;
        match unsafe { main.replace_activity_intent_with_current_caller(activity, &intent) } {
            Ok(true) => Some(()),
            _ => None,
        }
    })()
    .is_some();
    if WARM_NOTIFICATION_ROUTE
        .compare_exchange(0, if received { 1 } else { -1 }, Ordering::Release, Ordering::Relaxed)
        .is_err()
    {
        WARM_NOTIFICATION_ROUTE.store(-2, Ordering::Release);
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_warmNotificationRouteStatus(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    WARM_NOTIFICATION_ROUTE.load(Ordering::Acquire)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_attemptCallerRetentionOutsideCallback(
    raw: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    alternate: *mut c_void,
) -> i32 {
    let (Ok(env), Some(activity), Some(alternate)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(activity),
        NonNull::new(alternate),
    ) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let Ok(intent) = (unsafe { env.borrow_intent(alternate) }) else {
        return 3;
    };
    if unsafe { main.replace_activity_intent_with_current_caller(activity, &intent) }
        != Err(Error::PendingException)
    {
        return 4;
    }
    // Leave the original IllegalStateException pending for the Java verifier.
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_visibleRustIds(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, first: i64, second: i64,
) -> i32 {
    use lutin_android_bridge::raw::android::{VisibleVisualMediaError, VisualMediaCollection};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return -1; };
    let mut continuation = None;
    let mut bits = 0;
    for _ in 0..32 {
        let Ok(page) = (unsafe {
            env.visible_visual_media_page(context, VisualMediaCollection::Images, continuation, 1)
        }) else { return -2; };
        if let Some(&id) = page.ids().first() {
            let bit = if id == first { 1 } else if id == second { 2 } else { 0 };
            if bits & bit != 0 { return -3; }
            bits |= bit;
        }
        continuation = page.continuation();
        if let Some(token) = continuation {
            if unsafe { env.visible_visual_media_page(context, VisualMediaCollection::Videos, Some(token), 1) }
                != Err(VisibleVisualMediaError::WrongCollection)
            {
                return -4;
            }
        } else {
            return bits;
        }
    }
    -5
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_readPrimaryMediaStoreGeneration(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, expected: *mut c_void,
) -> i64 {
    let (Ok(env), Some(context), Some(expected)) =
        (unsafe { Env::from_raw(raw) }, NonNull::new(context), NonNull::new(expected))
    else { return -1; };
    let Ok(intent) = (unsafe { env.borrow_intent(expected) }) else { return -2; };
    let Ok(Some(version)) = intent.string_extra("mediaStoreVersion") else { return -3; };
    let Ok(revision) = (unsafe { env.primary_media_store_revision(context) }) else { return -4; };
    if revision.version() != version {
        return -5;
    }
    i64::try_from(revision.generation()).unwrap_or(-6)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_readListedFixture(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, target: i64,
    reference: *mut c_void, length: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        DocumentOpenCancellation, DocumentOpenCancelRequest, DocumentSliceError, VisualMediaCollection,
    };
    let (Ok(env), Some(context), Some(reference)) =
        (unsafe { Env::from_raw(raw) }, NonNull::new(context), NonNull::new(reference))
    else { return -1; };
    if !(1..=4096).contains(&length) { return -2; }
    let length = length as usize;
    let mut expected = [0; 4096];
    if unsafe { env.byte_array_region_into(reference, 0, &mut expected[..length]) }.is_err() {
        return -3;
    }

    let mut continuation = None;
    for _ in 0..32 {
        let Ok(page) = (unsafe {
            env.visible_visual_media_page(context, VisualMediaCollection::Images, continuation, 1)
        }) else { return -4; };
        if let Some(entry) = page.entry(0).filter(|entry| entry.id() == target) {
            let mut entered = false;
            let too_small = unsafe {
                env.read_listed_visual_media_slice(context, &entry, length as u64 - 1, |_| {
                    entered = true;
                    Ok(())
                })
            };
            if entered || !matches!(too_small, Err(DocumentSliceError::ByteLimit)) { return -5; }
            let Ok(vm) = env.java_vm() else { return -9; };
            let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return -10; };
            let result = unsafe {
                env.read_listed_visual_media_slice_cancellable(context, &entry, length as u64, &signal, |slice| {
                    if slice.len() != length as u64 {
                        return Ok(false);
                    }
                    let mut output = [0xA5; 4097];
                    let mut read = 0;
                    while read < length {
                        let count = slice.read_at(read as u64, &mut output[read..=length])?;
                        if count == 0 { return Ok(false); }
                        read += count;
                    }
                    let eof = slice.read_at(length as u64, &mut output[length..=length])?;
                    Ok(eof == 0 && output[length] == 0xA5 && output[..length] == expected[..length])
                })
            };
            if !matches!(result, Ok(Some(true))) { return -6; }
            if signal.request_cancel() != Ok(DocumentOpenCancelRequest::OpenFinished) { return -11; }
            return if matches!(unsafe {
                env.read_listed_visual_media_slice_cancellable(context, &entry, length as u64, &signal, |_| Ok(()))
            }, Err(DocumentSliceError::OpenSignalAlreadyUsed)) { 0 } else { -12 };
        }
        continuation = page.continuation();
        if continuation.is_none() { return -7; }
    }
    -8
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_readListedThumbnail(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, target: i64,
    width: i32, height: i32, argb: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        AppBitmapError, VisualMediaCollection, VisualMediaThumbnailCancelRequest,
        VisualMediaThumbnailCancellation, VisualMediaThumbnailError,
    };
    let (Ok(env), Some(context), Ok(width), Ok(height)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(context), u32::try_from(width), u32::try_from(height),
    ) else { return -1; };
    let [alpha, red, green, blue] = argb.to_be_bytes();
    let mut continuation = None;
    for _ in 0..32 {
        let Ok(page) = (unsafe {
            env.visible_visual_media_page(context, VisualMediaCollection::Images, continuation, 1)
        }) else { return -2; };
        if let Some(entry) = page.entry(0).filter(|entry| entry.id() == target) {
            let mut entered = false;
            let too_small = unsafe {
                env.with_listed_visual_media_thumbnail_rgba(context, &entry, (16, 16), 1, |_| {
                    entered = true;
                })
            };
            if entered || !matches!(too_small, Err(VisualMediaThumbnailError::Bitmap(AppBitmapError::ByteLimit))) {
                return -3;
            }
            let Ok(vm) = env.java_vm() else { return -7; };
            let Ok(signal) = VisualMediaThumbnailCancellation::new(&env, &vm) else { return -8; };
            let result = unsafe {
                env.with_listed_visual_media_thumbnail_rgba_cancellable(context, &entry, (16, 16), 128 * 1024, &signal, |rows| {
                    if width == 0 || height == 0 || rows.width() != width || rows.height() != height
                        || rows.row(height).is_some()
                    {
                        return false;
                    }
                    let offset = (width / 2) as usize * 4;
                    rows.row(height / 2).and_then(|row| row.get(offset..offset + 4))
                        == Some(&[red, green, blue, alpha])
                })
            };
            if !matches!(result, Ok(true)) { return -4; }
            if signal.request_cancel() != Ok(VisualMediaThumbnailCancelRequest::LoadFinished) {
                return -9;
            }
            return if matches!(unsafe {
                env.with_listed_visual_media_thumbnail_rgba_cancellable(context, &entry, (16, 16), 128 * 1024, &signal, |_| ())
            }, Err(VisualMediaThumbnailError::SignalAlreadyUsed)) { 0 } else { -10 };
        }
        continuation = page.continuation();
        if continuation.is_none() { return -5; }
    }
    -6
}

thread_local! {
    static PRE_CANCELLED_THUMBNAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_preCancelThumbnail(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, id: i64,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        VisualMediaCollection, VisualMediaThumbnailCancelRequest, VisualMediaThumbnailCancellation,
        VisualMediaThumbnailError,
    };
    PRE_CANCELLED_THUMBNAIL.set(false);
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -1; };
    let Ok(page) = (unsafe {
        env.visible_visual_media_page(context, VisualMediaCollection::Images, None, 64)
    }) else { return -2; };
    let Some(entry) = page.ids().iter().position(|value| *value == id).and_then(|i| page.entry(i))
    else { return -3; };
    let Ok(vm) = env.java_vm() else { return -4; };
    let Ok(signal) = VisualMediaThumbnailCancellation::new(&env, &vm) else { return -5; };
    if signal.request_cancel() != Ok(VisualMediaThumbnailCancelRequest::Requested) { return -6; }
    let mut entered = false;
    let err = unsafe {
        env.with_listed_visual_media_thumbnail_rgba_cancellable(
            context, &entry, (16, 16), 128 * 1024, &signal, |_| { entered = true; },
        )
    };
    let observed = !entered && matches!(err, Err(VisualMediaThumbnailError::Bridge(Error::PendingException)))
        && signal.request_cancel() == Ok(VisualMediaThumbnailCancelRequest::LoadFinished)
        && env.exception_pending() == Ok(true);
    PRE_CANCELLED_THUMBNAIL.set(observed);
    if observed { 0 } else { -7 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_takeThumbnailCancellationReceipt(
    _: *mut c_void, _: *mut c_void,
) -> u8 {
    u8::from(PRE_CANCELLED_THUMBNAIL.replace(false))
}

thread_local! {
    static FIXTURE_MEDIA_GENERATIONS: std::cell::RefCell<[
        Option<lutin_android_bridge::raw::android::PrimaryMediaStoreRevision>; 4
    ]> = const { std::cell::RefCell::new([None, None, None, None]) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_rememberMediaGeneration(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, stage: i32,
) -> i32 {
    if !(0..=3).contains(&stage) { return -1; }
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -2; };
    let Ok(value) = (unsafe { env.primary_media_store_revision(context) }) else { return -3; };
    FIXTURE_MEDIA_GENERATIONS.with(|snapshots| {
        let mut pair = snapshots.borrow_mut();
        if stage == 0 { *pair = [None, None, None, None]; }
        pair[stage as usize] = Some(value);
    });
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_visibleRustChanges(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, first: i64, second: i64, later: u8,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        PrimaryVisualMediaChangeWindow, VisibleVisualMediaError, VisualMediaCollection,
    };
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -1; };
    FIXTURE_MEDIA_GENERATIONS.with(|snapshots| {
        let snapshots = snapshots.borrow();
        let start = if later != 0 { 2 } else { 0 };
        let (Some(before), Some(after)) = (&snapshots[start], &snapshots[start + 1])
        else { return -2; };
        if after.generation() <= before.generation() { return -3; }
        let Ok(window) = PrimaryVisualMediaChangeWindow::new(before, after) else { return -4; };
        let Ok(empty) = PrimaryVisualMediaChangeWindow::new(after, after) else { return -5; };
        let Ok(empty_page) = (unsafe {
            env.primary_visual_media_change_page(context, VisualMediaCollection::Images, empty, None, 1)
        }) else { return -6; };
        if !empty_page.ids().is_empty() || empty_page.continuation().is_some() { return -7; }

        let mut continuation = None;
        let mut bits = 0;
        let mut paged = false;
        for _ in 0..32 {
            let Ok(page) = (unsafe {
                env.primary_visual_media_change_page(context, VisualMediaCollection::Images, window, continuation, 1)
            }) else { return -8; };
            if let Some(&id) = page.ids().first() {
                let bit = if id == first { 1 } else if id == second { 2 } else { 0 };
                if bits & bit != 0 { return -9; }
                bits |= bit;
            }
            continuation = page.continuation();
            if let Some(token) = continuation {
                paged = true;
                if !matches!(unsafe {
                    env.primary_visual_media_change_page(context, VisualMediaCollection::Images, empty, Some(token), 1)
                }, Err(VisibleVisualMediaError::WrongChangeWindow)) { return -10; }
                if !matches!(unsafe {
                    env.primary_visual_media_change_page(context, VisualMediaCollection::Videos, window, Some(token), 1)
                }, Err(VisibleVisualMediaError::WrongCollection)) { return -11; }
            } else {
                return if bits == 3 && !paged { -12 } else { bits };
            }
        }
        -13
    })
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_clearMediaGenerations(
    _: *mut c_void, _: *mut c_void,
) {
    FIXTURE_MEDIA_GENERATIONS.with(|snapshots| *snapshots.borrow_mut() = [None, None, None, None]);
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_readListedIndexedSize(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, id: i64,
    bytes: i64, width: i64, height: i64,
) -> i32 {
    use lutin_android_bridge::raw::android::{VisualMediaCollection, VisualMediaIndexedSize};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -1; };
    let Ok(page) = (unsafe {
        env.visible_visual_media_page(context, VisualMediaCollection::Images, None, 64)
    }) else { return -2; };
    let Some(row) = page.ids().iter().position(|value| *value == id).and_then(|i| page.entry(i))
    else { return -3; };
    let expected = VisualMediaIndexedSize {
        byte_size: u64::try_from(bytes).ok(),
        width: u32::try_from(width).ok().filter(|n| *n != 0),
        height: u32::try_from(height).ok().filter(|n| *n != 0),
    };
    match unsafe { env.listed_visual_media_indexed_size(context, &row) } {
        Ok(Some(observed)) if observed == expected => 0,
        _ => -4,
    }
}

thread_local! {
    static PRE_CANCELLED_MEDIA_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_preCancelListedOpen(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, id: i64,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        DocumentOpenCancelRequest, DocumentOpenCancellation, DocumentSliceError, VisualMediaCollection,
    };
    PRE_CANCELLED_MEDIA_OPEN.set(false);
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
    else { return -1; };
    let Ok(page) = (unsafe {
        env.visible_visual_media_page(context, VisualMediaCollection::Images, None, 64)
    }) else { return -2; };
    let Some(entry) = page.ids().iter().position(|n| *n == id).and_then(|i| page.entry(i))
    else { return -3; };
    let Ok(vm) = env.java_vm() else { return -4; };
    let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return -5; };
    if signal.request_cancel() != Ok(DocumentOpenCancelRequest::Requested) { return -6; }
    let mut entered = false;
    let result = unsafe {
        env.read_listed_visual_media_slice_cancellable(context, &entry, 4096, &signal, |_| {
            entered = true;
            Ok(())
        })
    };
    let observed = !entered && matches!(result, Err(DocumentSliceError::Bridge(Error::PendingException)))
        && signal.request_cancel() == Ok(DocumentOpenCancelRequest::OpenFinished)
        && env.exception_pending() == Ok(true);
    PRE_CANCELLED_MEDIA_OPEN.set(observed);
    if observed { 0 } else { -7 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_PhotoReselectionFixture_takeListedOpenCancellationReceipt(
    _: *mut c_void, _: *mut c_void,
) -> u8 {
    u8::from(PRE_CANCELLED_MEDIA_OPEN.replace(false))
}
