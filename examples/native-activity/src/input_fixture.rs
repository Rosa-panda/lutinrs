//! Disposable own-app input fixture. Only validation markers are recorded.
use crate::log;
use lutin_android_bridge::native::{
    BorrowedInputEvent, InputError, MotionAction, MotionAxis, MotionSampleTime,
};
use std::ffi::CString;

pub(crate) fn verify(event: BorrowedInputEvent<'_>, instance: usize) -> bool {
    let proof = event.motion().and_then(|motion| {
        let edge = match motion.action() {
            MotionAction::Down => "down",
            MotionAction::Up => "up",
            _ => return None,
        };
        // Distinguish dispatch from projection in CI diagnostics,
        // without ever writing coordinates or device IDs to logs.
        log(c"LutinRS own native motion edge reached input callback");
        let expected = motion.pointer(0)?;
        let mut axes = [0.0; 3];
        let sample = motion
            .axes_into(
                0,
                MotionSampleTime::Current,
                &[MotionAxis::X, MotionAxis::Y, MotionAxis::Pressure],
                &mut axes,
            )
            .ok()?;
        let mut invalid = [7.0];
        if axes != [expected.x, expected.y, expected.pressure]
            || sample.pointer_id != expected.id
            || sample.event_time_nanos != motion.time_nanos()
            || sample.source & 0x02 == 0
            || !matches!(
                motion.axes_into(
                    usize::MAX,
                    MotionSampleTime::Current,
                    &[MotionAxis::X],
                    &mut invalid
                ),
                Err(InputError::PointerOutOfRange)
            )
            || invalid != [7.0]
        {
            log(c"LutinRS own native motion projection invariant failed");
            return None;
        }
        Some(edge)
    });
    if let Some(edge) = proof {
        if let Ok(message) = CString::new(format!(
            "LutinRS verified own native motion projection {edge} instance={instance}"
        )) {
            log(&message);
        }
        true
    } else {
        false
    }
}
