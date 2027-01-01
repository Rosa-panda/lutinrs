//! Single authorized camera producer for an app-owned recording surface.
use super::{
    CameraAeRateRange, CameraAeTargetAssessment, CameraMetadataError, CameraMetadataRef,
    CameraStreamDirection, CameraStreamMode, NativeWindow, VideoMode,
};
use core::{
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    ptr,
};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};

type Handle = *mut c_void;
type Event = unsafe extern "C" fn(Handle, Handle);
#[repr(C)]
struct DeviceCallbacks {
    context: Handle,
    disconnected: Event,
    error: unsafe extern "C" fn(Handle, Handle, i32),
}
#[repr(C)]
struct SessionCallbacks {
    context: Handle,
    closed: Event,
    ready: Event,
    active: Event,
}
#[link(name = "camera2ndk")]
unsafe extern "C" {
    fn ACameraManager_create() -> Handle;
    fn ACameraManager_delete(manager: Handle);
    fn ACameraManager_openCamera(
        manager: Handle,
        id: *const c_char,
        callbacks: *mut DeviceCallbacks,
        out: *mut Handle,
    ) -> i32;
    fn ACameraDevice_close(device: Handle) -> i32;
    fn ACameraDevice_createCaptureRequest(device: Handle, template: i32, out: *mut Handle) -> i32;
    fn ACameraOutputTarget_create(window: Handle, out: *mut Handle) -> i32;
    fn ACameraOutputTarget_free(target: Handle);
    fn ACaptureRequest_addTarget(request: Handle, target: Handle) -> i32;
    fn ACaptureRequest_setEntry_i32(request: Handle, tag: u32, count: u32, data: *const i32)
        -> i32;
    fn ACaptureRequest_free(request: Handle);
    fn ACaptureSessionOutput_create(window: Handle, out: *mut Handle) -> i32;
    fn ACaptureSessionOutput_free(output: Handle);
    fn ACaptureSessionOutputContainer_create(out: *mut Handle) -> i32;
    fn ACaptureSessionOutputContainer_add(container: Handle, output: Handle) -> i32;
    fn ACaptureSessionOutputContainer_free(container: Handle);
    fn ACameraDevice_createCaptureSession(
        device: Handle,
        outputs: Handle,
        callbacks: *const SessionCallbacks,
        out: *mut Handle,
    ) -> i32;
    fn ACameraCaptureSession_setRepeatingRequest(
        session: Handle,
        callbacks: Handle,
        count: i32,
        requests: *mut Handle,
        sequence: *mut i32,
    ) -> i32;
    fn ACameraCaptureSession_stopRepeating(session: Handle) -> i32;
    fn ACameraCaptureSession_close(session: Handle);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingState {
    Starting,
    Ready,
    Active,
    Disconnected,
    Error(i32),
    Closed,
}

// Android can deliver late callbacks. Pass a never-reused integer token, not
// a Rust pointer. Never hold this lock over a camera call (including close).
static STATES: Mutex<BTreeMap<usize, RecordingState>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicUsize = AtomicUsize::new(1);
fn update(token: Handle, next: RecordingState) {
    if let Some(state) = STATES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&token.addr())
    {
        if matches!(
            state,
            RecordingState::Starting | RecordingState::Ready | RecordingState::Active
        ) {
            *state = next;
        }
    }
}
unsafe extern "C" fn disconnected(token: Handle, _: Handle) {
    update(token, RecordingState::Disconnected)
}
unsafe extern "C" fn error(token: Handle, _: Handle, code: i32) {
    update(token, RecordingState::Error(code))
}
unsafe extern "C" fn active(token: Handle, _: Handle) {
    update(token, RecordingState::Active)
}
unsafe extern "C" fn ready(token: Handle, _: Handle) {
    update(token, RecordingState::Ready)
}
unsafe extern "C" fn closed(token: Handle, _: Handle) {
    update(token, RecordingState::Closed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordingError {
    InvalidConfiguration,
    Unavailable,
    Native {
        operation: &'static str,
        status: i32,
    },
}
impl core::fmt::Display for RecordingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidConfiguration => f.write_str("Pass a nonempty camera ID, a window that is not poisoned, and a frame rate range of 1..=120 fps with minimum <= maximum"),
            Self::Unavailable => f.write_str("Android returned no camera object; check the CAMERA grant, close other apps using the camera, and retry"),
            Self::Native { operation, status } => write!(f, "{operation} returned camera status {status}; check the CAMERA grant and that the camera ID exists, then retry"),
        }
    }
}
impl std::error::Error for RecordingError {}
fn check(operation: &'static str, status: i32) -> Result<(), RecordingError> {
    if status == 0 {
        Ok(())
    } else {
        Err(RecordingError::Native { operation, status })
    }
}
fn acquire(
    operation: &'static str,
    call: impl FnOnce(*mut Handle) -> i32,
) -> Result<Handle, RecordingError> {
    let mut out = ptr::null_mut();
    check(operation, call(&mut out))?;
    if out.is_null() {
        Err(RecordingError::Unavailable)
    } else {
        Ok(out)
    }
}

impl VideoMode {
    /// Conservative single-stream preflight: require an advertised PRIVATE
    /// output size, known minimum frame time, and AE range ending at target fps.
    /// Prefer fixed fps. Missing metadata is not a promise of support.
    pub fn camera_rate(
        self,
        camera: &mut CameraMetadataRef<'_>,
    ) -> Result<Option<CameraAeRateRange>, CameraMetadataError> {
        let (width, height, fps, _) = self.settings();
        let mode = CameraStreamMode {
            format: 0x22,
            width,
            height,
            direction: CameraStreamDirection::Output,
        };
        let Some(timing) = camera.output_timing(mode)? else {
            return Ok(None);
        };
        let Some(rates) = camera.ae_rate_ranges()? else {
            return Ok(None);
        };
        Ok(rates
            .filter(|r| {
                r.maximum_fps == fps
                    && matches!(
                        r.assess_target(fps, &[timing]),
                        CameraAeTargetAssessment::WithinStaticBounds { .. }
                    )
            })
            .max_by_key(|r| r.minimum_fps))
    }
}

/// The NDK manager, device, single recording session and request are owned
/// together. Keep draining the encoder while the session is active.
pub struct CameraRecording<'window> {
    token: usize,
    manager: Handle,
    device: Handle,
    session: Handle,
    request: Handle,
    target: Handle,
    outputs: Handle,
    output: Handle,
    _window: PhantomData<&'window mut NativeWindow>,
}
impl<'window> CameraRecording<'window> {
    /// Starts live capture immediately. Needs the CAMERA permission granted
    /// (Android checks it while the app is in the foreground or runs a camera
    /// foreground service), a camera id and the input window from
    /// `NativeAvcSurfaceEncoder::split`. Use a worker thread. Does not request
    /// permissions, write a file, record audio or start a service.
    pub fn start(
        camera_id: &CStr,
        window: &'window mut NativeWindow,
        rate: CameraAeRateRange,
    ) -> Result<Self, RecordingError> {
        if camera_id.is_empty()
            || window.is_poisoned()
            || rate.minimum_fps == 0
            || rate.minimum_fps > rate.maximum_fps
            || rate.maximum_fps > 120
        {
            return Err(RecordingError::InvalidConfiguration);
        }
        let token = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| RecordingError::Unavailable)?;
        let null = ptr::null_mut();
        let mut owner = Self {
            token,
            manager: null,
            device: null,
            session: null,
            request: null,
            target: null,
            outputs: null,
            output: null,
            _window: PhantomData,
        };
        STATES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token, RecordingState::Starting);
        let context = ptr::without_provenance_mut(token);
        let mut device_callbacks = DeviceCallbacks {
            context,
            disconnected,
            error,
        };
        let callbacks = SessionCallbacks {
            context,
            closed,
            ready,
            active,
        };
        let surface = window.as_raw().as_ptr();
        let range = [rate.minimum_fps as i32, rate.maximum_fps as i32];
        // SAFETY: NDK copies the callback tables; context is opaque. Each
        // output is checked before use, transferred to owner on success, and
        // released on every error path. The window stays exclusively borrowed.
        unsafe {
            owner.manager = ACameraManager_create();
            if owner.manager.is_null() {
                return Err(RecordingError::Unavailable);
            }
            owner.device = acquire("openCamera", |p| {
                ACameraManager_openCamera(
                    owner.manager,
                    camera_id.as_ptr(),
                    &mut device_callbacks,
                    p,
                )
            })?;
            owner.request = acquire("createCaptureRequest", |p| {
                ACameraDevice_createCaptureRequest(owner.device, 3, p)
            })?; // TEMPLATE_RECORD
            owner.target = acquire("createTarget", |p| ACameraOutputTarget_create(surface, p))?;
            check(
                "addTarget",
                ACaptureRequest_addTarget(owner.request, owner.target),
            )?;
            check(
                "AE_TARGET_FPS_RANGE",
                ACaptureRequest_setEntry_i32(owner.request, 0x0001_0005, 2, range.as_ptr()),
            )?;
            owner.outputs = acquire("createContainer", |p| {
                ACaptureSessionOutputContainer_create(p)
            })?;
            owner.output = acquire("createOutput", |p| ACaptureSessionOutput_create(surface, p))?;
            check(
                "addOutput",
                ACaptureSessionOutputContainer_add(owner.outputs, owner.output),
            )?;
            owner.session = acquire("createCaptureSession", |p| {
                ACameraDevice_createCaptureSession(owner.device, owner.outputs, &callbacks, p)
            })?;
            let mut sequence = 0;
            let mut request = owner.request;
            check(
                "setRepeatingRequest",
                ACameraCaptureSession_setRepeatingRequest(
                    owner.session,
                    null,
                    1,
                    &mut request,
                    &mut sequence,
                ),
            )?;
        }
        Ok(owner)
    }
    pub fn state(&self) -> RecordingState {
        STATES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.token)
            .copied()
            .unwrap_or(RecordingState::Closed)
    }
    /// Closes the camera synchronously. Drop the encoder output borrow before
    /// signalling EOS. To switch cameras, reopen with the other id after close.
    pub fn stop(self) -> Result<(), RecordingError> {
        // SAFETY: successful construction always owns a non-null session.
        check("stopRepeating", unsafe {
            ACameraCaptureSession_stopRepeating(self.session)
        })
    }
}
impl Drop for CameraRecording<'_> {
    fn drop(&mut self) {
        STATES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.token);
        // SAFETY: unique successful allocations; session close stops repeating,
        // synchronous device close completes in-flight work before window reuse.
        unsafe {
            if !self.session.is_null() {
                ACameraCaptureSession_close(self.session);
            }
            if !self.device.is_null() {
                ACameraDevice_close(self.device);
            }
            if !self.request.is_null() {
                ACaptureRequest_free(self.request);
            }
            if !self.target.is_null() {
                ACameraOutputTarget_free(self.target);
            }
            if !self.outputs.is_null() {
                ACaptureSessionOutputContainer_free(self.outputs);
            }
            if !self.output.is_null() {
                ACaptureSessionOutput_free(self.output);
            }
            if !self.manager.is_null() {
                ACameraManager_delete(self.manager);
            }
        }
    }
}
