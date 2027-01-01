//! Correlate actual app EGL swaps with Android's finite event history.
use super::{
    CurrentEgl, EglBoolean, EglError, EglProc, EglSurfaceKind, EglSwapDamage, Handle, PixelRect,
    check, eglGetProcAddress, has_extension,
};
use crate::native::EglFrameStageTime;
use core::{
    mem::transmute,
    sync::atomic::{AtomicU64, Ordering},
};

const EGL_TIMESTAMPS_ANDROID: i32 = 0x3430;
const STAGE_KEYS: [i32; 4] = [0x3434, 0x3435, 0x3436, 0x343a];
const EGL_BAD_ACCESS: i32 = 0x3002;

type NextId = unsafe extern "C" fn(Handle, Handle, *mut u64) -> EglBoolean;
type Supported = unsafe extern "C" fn(Handle, Handle, i32) -> EglBoolean;
type GetTimes = unsafe extern "C" fn(Handle, Handle, u64, i32, *const i32, *mut i64) -> EglBoolean;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglSurfaceAttrib(display: Handle, surface: Handle, attribute: i32, value: i32)
    -> EglBoolean;
}

struct Api {
    next: NextId,
    support: Supported,
    get: GetTimes,
}
impl Api {
    fn get(display: Handle) -> Option<Self> {
        if !has_extension(display, b"EGL_ANDROID_get_frame_timestamps") {
            return None;
        }
        // SAFETY: each fixed Khronos entry uses the exact NDK function type.
        unsafe {
            Some(Self {
                next: transmute::<EglProc, NextId>(eglGetProcAddress(
                    c"eglGetNextFrameIdANDROID".as_ptr(),
                )?),
                support: transmute::<EglProc, Supported>(eglGetProcAddress(
                    c"eglGetFrameTimestampSupportedANDROID".as_ptr(),
                )?),
                get: transmute::<EglProc, GetTimes>(eglGetProcAddress(
                    c"eglGetFrameTimestampsANDROID".as_ptr(),
                )?),
            })
        }
    }
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

pub(super) struct TimestampState {
    identity: u64,
    api: Api,
    keys: [i32; 4],
    stages: [usize; 4],
    count: usize,
}

/// Opaque ticket for one successful swap on this exact timestamp session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EglFrameTicket {
    identity: u64,
    frame_id: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EglFrameTimes {
    pub requested_present: EglFrameStageTime,
    pub rendering_complete: EglFrameStageTime,
    pub composition_latch: EglFrameStageTime,
    pub display_present: EglFrameStageTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EglFrameTimeReport {
    HistoryExpired,
    Stages(EglFrameTimes),
}

impl CurrentEgl<'_, '_, '_> {
    /// Opt in only on the current app window. A false result means the
    /// extension or all selected stage fields are unavailable. No display
    /// timestamps are collected by this library before opting in.
    pub fn enable_frame_timestamps(&mut self) -> Result<bool, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        if self.surface.timestamps.is_some() {
            return Ok(true);
        }
        let display = self.context.display.raw;
        let surface = self.surface.raw;
        let Some(api) = Api::get(display) else {
            return Ok(false);
        };
        let identity = NEXT_SESSION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| EglError::TimestampSessionExhausted)?;
        let mut state = TimestampState {
            identity,
            api,
            keys: [0; 4],
            stages: [0; 4],
            count: 0,
        };
        check("eglSurfaceAttrib EGL_TIMESTAMPS_ANDROID", unsafe {
            eglSurfaceAttrib(display, surface, EGL_TIMESTAMPS_ANDROID, 1)
        })?;
        for (stage, key) in STAGE_KEYS.into_iter().enumerate() {
            if unsafe { (state.api.support)(display, surface, key) } != 0 {
                state.keys[state.count] = key;
                state.stages[state.count] = stage;
                state.count += 1;
            }
        }
        if state.count == 0 {
            check("eglSurfaceAttrib disable timestamps", unsafe {
                eglSurfaceAttrib(display, surface, EGL_TIMESTAMPS_ANDROID, 0)
            })?;
            return Ok(false);
        }
        self.surface.timestamps = Some(state);
        Ok(true)
    }

    /// Stop collection; tickets from this session cannot be used after restart.
    pub fn disable_frame_timestamps(&mut self) -> Result<(), EglError> {
        if self.surface.timestamps.is_some() {
            check("eglSurfaceAttrib disable timestamps", unsafe {
                eglSurfaceAttrib(
                    self.context.display.raw,
                    self.surface.raw,
                    EGL_TIMESTAMPS_ANDROID,
                    0,
                )
            })?;
            self.surface.timestamps = None;
        }
        Ok(())
    }

    /// Take Android's next frame ID and then swap this app window. No
    /// ticket is minted for a failed swap. Only the existing full/damage
    /// submission contract applies to the optional rectangle list.
    pub fn swap_with_timestamps(
        &mut self,
        damage: &[PixelRect],
    ) -> Result<(EglSwapDamage, EglFrameTicket), EglError> {
        let state = self
            .surface
            .timestamps
            .as_ref()
            .ok_or(EglError::FrameTimestampsDisabled)?;
        let mut frame_id = 0;
        check("eglGetNextFrameIdANDROID", unsafe {
            (state.api.next)(self.context.display.raw, self.surface.raw, &mut frame_id)
        })?;
        let ticket = EglFrameTicket {
            identity: state.identity,
            frame_id,
        };
        Ok((self.swap_with_damage(damage)?, ticket))
    }

    /// Read one frame's supported stages without blocking for presentation.
    /// A retired/foreign session is rejected before the native query.
    pub fn frame_times(&self, ticket: EglFrameTicket) -> Result<EglFrameTimeReport, EglError> {
        let state = self
            .surface
            .timestamps
            .as_ref()
            .filter(|state| state.identity == ticket.identity)
            .ok_or(EglError::WrongTimestampSession)?;
        let mut values = [-1; 4];
        let status = unsafe {
            (state.api.get)(
                self.context.display.raw,
                self.surface.raw,
                ticket.frame_id,
                state.count as i32,
                state.keys.as_ptr(),
                values.as_mut_ptr(),
            )
        };
        match check("eglGetFrameTimestampsANDROID", status) {
            Err(EglError::Native {
                code: EGL_BAD_ACCESS,
                ..
            }) => return Ok(EglFrameTimeReport::HistoryExpired),
            Err(error) => return Err(error),
            Ok(()) => {}
        }
        let mut stages = [EglFrameStageTime::Unsupported; 4];
        for (&stage, value) in state.stages[..state.count].iter().zip(values) {
            stages[stage] =
                EglFrameStageTime::from_native(value).ok_or(EglError::InvalidTimestamp)?;
        }
        Ok(EglFrameTimeReport::Stages(EglFrameTimes {
            requested_present: stages[0],
            rendering_complete: stages[1],
            composition_latch: stages[2],
            display_present: stages[3],
        }))
    }
}
