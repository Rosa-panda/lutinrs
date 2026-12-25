//! Checked snapshot of the app's public predictive BackEvent.
use super::super::Error;
use super::{calls::method_id, MainThread};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackSwipeEdge { Left, Right, NonEdge, Unrecognized(i32) }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppBackEventSnapshot {
    /// Framework coordinates in absolute pixels; None for absent touch.
    pub touch: Option<[f32; 2]>,
    pub progress: f32,
    pub edge: BackSwipeEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppBackEventError { Bridge(Error), InvalidProgress, InvalidCoordinates }

impl From<Error> for AppBackEventError {
    fn from(value: Error) -> Self { Self::Bridge(value) }
}
impl core::fmt::Display for AppBackEventError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { write!(f, "{self:?}") }
}
impl std::error::Error for AppBackEventError {}

fn snapshot(x: f32, y: f32, progress: f32, edge: i32) -> Result<AppBackEventSnapshot, AppBackEventError> {
    if !(0.0..=1.0).contains(&progress) { return Err(AppBackEventError::InvalidProgress); }
    let touch = if x.is_finite() && y.is_finite() { Some([x, y]) }
        else if x.is_nan() && y.is_nan() { None }
        else { return Err(AppBackEventError::InvalidCoordinates); };
    Ok(AppBackEventSnapshot {
        touch, progress,
        edge: match edge {
            0 => BackSwipeEdge::Left,
            1 => BackSwipeEdge::Right,
            2 => BackSwipeEdge::NonEdge,
            other => BackSwipeEdge::Unrecognized(other),
        },
    })
}

impl MainThread<'_, '_> {
    /// Copy one API 34+ callback payload. No listener is registered and
    /// no gesture is observed outside the supplied callback. On API < 34
    /// return None before attempting to resolve BackEvent.
    ///
    /// # Safety
    /// The supplied reference must be live in this JNI frame. For actual
    /// app-window events, use the owning registration's admission gate
    /// before reading this payload.
    pub unsafe fn back_event_snapshot(
        &self, event: NonNull<c_void>,
    ) -> Result<Option<AppBackEventSnapshot>, AppBackEventError> {
        let env = self.env();
        if env.android_api_level()? < 34 { return Ok(None); }
        let class = env.find_class(c"android/window/BackEvent")?;
        if !unsafe { class.is_instance(event) }? {
            return Err(Error::UnexpectedJavaType("BackEvent").into());
        }
        let x = method_id(env, &class, c"getTouchX", c"()F", "BackEvent.getTouchX")?;
        let y = method_id(env, &class, c"getTouchY", c"()F", "BackEvent.getTouchY")?;
        let progress = method_id(env, &class, c"getProgress", c"()F", "BackEvent.getProgress")?;
        let edge = method_id(env, &class, c"getSwipeEdge", c"()I", "BackEvent.getSwipeEdge")?;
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
        let (x, y, progress) = (read(x)?, read(y)?, read(progress)?);
        let edge = unsafe { int(env.ptr.as_ptr(), event.as_ptr(), edge.as_ptr(), ptr::null()) };
        if env.exception_pending()? { return Err(Error::PendingException.into()); }
        snapshot(x, y, progress, edge).map(Some)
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
