//! Predicted compositor timing for a current app window, not presentation proof.
use super::{
    CurrentEgl, EglBoolean, EglError, EglProc, EglSurfaceKind, Handle, check, eglGetProcAddress,
    has_extension,
};
use core::{mem::transmute, time::Duration};

type Supported = unsafe extern "C" fn(Handle, Handle, i32) -> EglBoolean;
type GetTiming = unsafe extern "C" fn(Handle, Handle, i32, *const i32, *mut i64) -> EglBoolean;

const NAMES: [i32; 3] = [0x3431, 0x3432, 0x3433];

/// Snapshot of the platform's estimates at the moment of the query. None
/// fields are unsupported or unreported. These are not tied to a frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EglCompositorTiming {
    pub next_composition_deadline: Option<Duration>,
    pub composition_interval: Option<Duration>,
    pub estimated_present_latency: Option<Duration>,
}

impl CurrentEgl<'_, '_, '_> {
    /// Obtain the current window's optional compositor schedule through EGL.
    /// This works independently of per-frame timestamp collection. No wait,
    /// frame request, process-wide display query, or rate change is issued.
    pub fn compositor_timing(&self) -> Result<Option<EglCompositorTiming>, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let display = self.context.display.raw;
        let surface = self.surface.raw;
        let Some((supported, get)) =
            *self.context.display.compositor_timing_api.get_or_init(|| {
                if !has_extension(display, b"EGL_ANDROID_get_frame_timestamps") {
                    return None;
                }
                // SAFETY: both inferred function types use their fixed NDK ABI.
                unsafe {
                    Some((
                        transmute::<EglProc, Supported>(eglGetProcAddress(
                            c"eglGetCompositorTimingSupportedANDROID".as_ptr(),
                        )?),
                        transmute::<EglProc, GetTiming>(eglGetProcAddress(
                            c"eglGetCompositorTimingANDROID".as_ptr(),
                        )?),
                    ))
                }
            })
        else {
            return Ok(None);
        };
        let mut keys = [0; 3];
        let mut slots = [0; 3];
        let mut count = 0;
        for (slot, key) in NAMES.into_iter().enumerate() {
            if unsafe { supported(display, surface, key) } != 0 {
                keys[count] = key;
                slots[count] = slot;
                count += 1;
            }
        }
        if count == 0 {
            return Ok(None);
        }

        let mut raw = [-1; 3];
        check("eglGetCompositorTimingANDROID", unsafe {
            get(
                display,
                surface,
                count as i32,
                keys.as_ptr(),
                raw.as_mut_ptr(),
            )
        })?;
        let mut values = [None; 3];
        for (&slot, value) in slots[..count].iter().zip(raw) {
            // Zero has no useful meaning as a deadline or cadence. An
            // estimated delay can be explicitly zero.
            values[slot] = u64::try_from(value)
                .ok()
                .filter(|&ns| ns > 0 || slot == 2)
                .map(Duration::from_nanos);
        }
        Ok(Some(EglCompositorTiming {
            next_composition_deadline: values[0],
            composition_interval: values[1],
            estimated_present_latency: values[2],
        }))
    }
}

pub(super) type CompositorTimingApi = (Supported, GetTiming);
