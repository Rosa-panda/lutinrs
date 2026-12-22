use super::{OutputCaptureRestriction, OutputChannelLayout, OutputDeviceId};
use core::num::NonZeroU32;

/// Independent opt-ins for one app-owned AAudio output. Unspecified options
/// do not request Android policy or route changes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AudioOutputOptions {
    pub(super) channel_layout: Option<OutputChannelLayout>,
    pub(super) capture_restriction: Option<OutputCaptureRestriction>,
    pub(super) allocate_effect_session: bool,
    pub(super) notices: bool,
    pub(super) required_output_device: Option<OutputDeviceId>,
    pub(super) fixed_callback_frames: Option<NonZeroU32>,
    pub(super) native_buffer_capacity: Option<NonZeroU32>,
}
impl AudioOutputOptions {
    pub const fn new() -> Self {
        Self {
            channel_layout: None,
            capture_restriction: None,
            allocate_effect_session: false,
            notices: false,
            native_buffer_capacity: None,
            fixed_callback_frames: None,
            required_output_device: None,
        }
    }

    pub const fn with_channel_layout(mut self, layout: OutputChannelLayout) -> Self {
        self.channel_layout = Some(layout);
        self
    }

    pub const fn with_capture_restriction(mut self, restriction: OutputCaptureRestriction) -> Self {
        self.capture_restriction = Some(restriction);
        self
    }

    pub const fn with_effect_session(mut self) -> Self {
        self.allocate_effect_session = true;
        self
    }

    /// Request the native stream's capacity, independently of the Rust PCM ring.
    /// Android may allocate a different capacity; inspect the opened stream.
    pub const fn with_native_buffer_capacity(mut self, frames: NonZeroU32) -> Self {
        self.native_buffer_capacity = Some(frames);
        self
    }

    /// Require an exact output callback quantum for fixed-block DSP.
    /// Leave this unset to let AAudio choose the optimum callback size.
    /// This is not the native buffer capacity or frames per device burst.
    pub const fn with_fixed_callback_frames(mut self, frames: NonZeroU32) -> Self {
        self.fixed_callback_frames = Some(frames);
        self
    }

    /// Request and verify one app-selected Android output. If Android does
    /// not report the exact device, don't open a stream that might start on
    /// the wrong output. This does not modify process- or device-wide policy.
    pub const fn with_required_output_device(mut self, device: OutputDeviceId) -> Self {
        self.required_output_device = Some(device);
        self
    }

    pub const fn with_control_notices(mut self) -> Self {
        self.notices = true;
        self
    }
}

#[cfg(test)]
#[test]
fn options_are_independent_and_only_explicitly_enabled() {
    let default = AudioOutputOptions::new();
    assert_eq!(default, AudioOutputOptions::default());
    assert!(!default.allocate_effect_session && !default.notices);
    assert_eq!(default.channel_layout, None);
    assert_eq!(default.capture_restriction, None);
    assert_eq!(default.native_buffer_capacity, None);
    assert_eq!(default.fixed_callback_frames, None);
    assert_eq!(default.required_output_device, None);
    let options = default
        .with_channel_layout(OutputChannelLayout::Stereo)
        .with_capture_restriction(OutputCaptureRestriction::Disallow)
        .with_effect_session()
        .with_control_notices()
        .with_native_buffer_capacity(NonZeroU32::new(256).unwrap());
    assert_eq!(options.channel_layout, Some(OutputChannelLayout::Stereo));
    assert_eq!(
        options.capture_restriction,
        Some(OutputCaptureRestriction::Disallow)
    );
    assert!(options.allocate_effect_session && options.notices);
    assert_eq!(
        options.native_buffer_capacity.map(NonZeroU32::get),
        Some(256)
    );
    assert_eq!(
        options
            .with_channel_layout(OutputChannelLayout::QuadBack)
            .capture_restriction,
        Some(OutputCaptureRestriction::Disallow)
    );
}
