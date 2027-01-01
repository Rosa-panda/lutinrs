//! Checked snapshot of the app's public predictive BackEvent.
use super::super::{Env, Error, LocalClass, Vm, VmGlobalClass};
use super::{calls::method_id, MainThread};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackSwipeEdge { Left, Right, NonEdge, Unrecognized(i32) }

/// Old name of [`BackEvent`].
#[deprecated(note = "renamed to BackEvent")]
pub type AppBackEventSnapshot = BackEvent;

#[derive(Debug, Clone, Copy, PartialEq)]
#[doc(alias = "android.window.BackEvent")]
#[doc(alias = "AppBackEventSnapshot")]
pub struct BackEvent {
    /// Framework coordinates in absolute pixels; None for absent touch.
    pub touch: Option<[f32; 2]>,
    pub progress: f32,
    pub edge: BackSwipeEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppBackEventError { Bridge(Error), InvalidProgress, InvalidCoordinates }

impl From<Error> for AppBackEventError {
    fn from(value: Error) -> Self { Self::Bridge(value) }
}
impl core::fmt::Display for AppBackEventError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
            Self::InvalidProgress => f.write_str("Android reported back progress outside 0.0..=1.0; ignore this back event"),
            Self::InvalidCoordinates => f.write_str("Android reported a back touch point with one coordinate missing; ignore this back event"),
        }
    }
}
impl std::error::Error for AppBackEventError {}

fn snapshot(x: f32, y: f32, progress: f32, edge: i32) -> Result<BackEvent, AppBackEventError> {
    if !(0.0..=1.0).contains(&progress) { return Err(AppBackEventError::InvalidProgress); }
    let touch = if x.is_finite() && y.is_finite() { Some([x, y]) }
        else if x.is_nan() && y.is_nan() { None }
        else { return Err(AppBackEventError::InvalidCoordinates); };
    Ok(BackEvent {
        touch, progress,
        edge: match edge {
            0 => BackSwipeEdge::Left,
            1 => BackSwipeEdge::Right,
            2 => BackSwipeEdge::NonEdge,
            other => BackSwipeEdge::Unrecognized(other),
        },
    })
}

const BACK_EVENT: &core::ffi::CStr = c"android/window/BackEvent";

struct BackEventGetters {
    x: NonNull<c_void>,
    y: NonNull<c_void>,
    progress: NonNull<c_void>,
    edge: NonNull<c_void>,
}

impl BackEventGetters {
    fn resolve(env: &Env<'_>, class: &LocalClass<'_, '_>) -> Result<Self, Error> {
        Ok(Self {
            x: method_id(env, class, c"getTouchX", c"()F", "BackEvent.getTouchX")?,
            y: method_id(env, class, c"getTouchY", c"()F", "BackEvent.getTouchY")?,
            progress: method_id(env, class, c"getProgress", c"()F", "BackEvent.getProgress")?,
            edge: method_id(env, class, c"getSwipeEdge", c"()I", "BackEvent.getSwipeEdge")?,
        })
    }

    // SAFETY: event must be a live strong reference in the JNI frame.
    unsafe fn read(
        &self, env: &Env<'_>, class: &LocalClass<'_, '_>, event: NonNull<c_void>,
    ) -> Result<BackEvent, AppBackEventError> {
        if !unsafe { class.is_instance(event) }? {
            return Err(Error::UnexpectedJavaType("BackEvent").into());
        }
        let table = env.ready_table()?;
        // SAFETY: exact JNI zero-argument numeric calls on the validated receiver.
        let (float, int) = unsafe {
            (addr_of!((*table).call_float_method_a).read(), addr_of!((*table).call_int_method_a).read())
        };
        let float = float.ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let read = |method: NonNull<c_void>| -> Result<f32, Error> {
            let value = unsafe { float(env.ptr.as_ptr(), event.as_ptr(), method.as_ptr(), ptr::null()) };
            if env.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
        };
        let (x, y, progress) = (read(self.x)?, read(self.y)?, read(self.progress)?);
        let edge = unsafe { int(env.ptr.as_ptr(), event.as_ptr(), self.edge.as_ptr(), ptr::null()) };
        if env.exception_pending()? { return Err(Error::PendingException.into()); }
        snapshot(x, y, progress, edge)
    }
}

/// A checked BackEvent reader for repeated callbacks in the same VM. It holds
/// the boot class and exact method IDs, never an event, Activity or JNIEnv.
pub struct AppBackEventReader<'owner, 'vm> {
    class: VmGlobalClass<'owner, 'vm>,
    getters: BackEventGetters,
}

impl AppBackEventReader<'_, '_> {
    /// Take a snapshot using the cached getter IDs. The current Android
    /// main-thread frame and actual event type are still checked.
    ///
    /// # Safety
    /// The event is a live JNI reference in the supplied frame. Admit it
    /// through the owning window registration before reading real callbacks.
    pub unsafe fn read(
        &self, main: &MainThread<'_, '_>, event: NonNull<c_void>,
    ) -> Result<BackEvent, AppBackEventError> {
        let env = main.env();
        let class = self.class.local(env)?;
        // SAFETY: the class belongs to the same live VM and the caller owns the event.
        unsafe { self.getters.read(env, &class, event) }
    }
}

impl MainThread<'_, '_> {
    /// Resolve BackEvent getter IDs once for a series of callbacks.
    pub fn prepare_back_event_reader<'owner, 'vm>(
        &self, vm: &'owner Vm<'vm>,
    ) -> Result<Option<AppBackEventReader<'owner, 'vm>>, AppBackEventError> {
        let env = self.env();
        vm.check_env(env)?;
        let class = env.find_class(BACK_EVENT)?;
        let getters = BackEventGetters::resolve(env, &class)?;
        Ok(Some(AppBackEventReader { getters, class: vm.keep_class(&class)? }))
    }

    /// Copy one callback payload. No listener is registered and
    /// no gesture is observed outside the supplied callback.
    ///
    /// # Safety
    /// The supplied reference must be live in this JNI frame. For actual
    /// app-window events, use the owning registration's admission gate
    /// before reading this payload.
    pub unsafe fn back_event_snapshot(
        &self, event: NonNull<c_void>,
    ) -> Result<Option<BackEvent>, AppBackEventError> {
        let env = self.env();
        let class = env.find_class(BACK_EVENT)?;
        let getters = BackEventGetters::resolve(env, &class)?;
        unsafe { getters.read(env, &class, event) }.map(Some)
    }
}

#[cfg(test)]
#[test]
fn back_event_snapshot_preserves_absolute_coordinates_and_absent_touch() {
    let valid = snapshot(-2.0, 10.5, 0.75, 1).unwrap();
    assert_eq!(valid.touch, Some([-2.0, 10.5]));
    assert_eq!(valid.edge, BackSwipeEdge::Right);
    assert_eq!(snapshot(f32::NAN, f32::NAN, 0.0, 2).unwrap().touch, None);
    assert_eq!(snapshot(0.0, 0.0, 1.0, 81).unwrap().edge, BackSwipeEdge::Unrecognized(81));
    for progress in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
        assert_eq!(snapshot(0.0, 0.0, progress, 0), Err(AppBackEventError::InvalidProgress));
    }
    assert_eq!(snapshot(f32::NAN, 0.0, 0.5, 0), Err(AppBackEventError::InvalidCoordinates));
    assert_eq!(snapshot(f32::INFINITY, 0.0, 0.5, 0), Err(AppBackEventError::InvalidCoordinates));
}
