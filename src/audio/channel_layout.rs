//! Android public positional output layouts bounded to the PCM ring's 8 channels.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum OutputChannelLayout {
    Mono,
    Stereo,
    QuadBack,
    Surround51Back,
    Surround51Side,
    Surround71,
}
impl OutputChannelLayout {
    /// Android's interleaved PCM channel count for this positional layout.
    pub const fn channels(self) -> usize {
        self.mask().count_ones() as usize
    }

    /// Positional mask for the framework's `AudioFormat.CHANNEL_OUT_*` constants.
    /// This is neither an AAudio-native bitmask nor a channel index mask.
    pub const fn framework_position_mask(self) -> i32 {
        // Framework output positions start two bits above AAudio positions.
        (self.mask() << 2) as i32
    }

    pub(super) const fn mask(self) -> u32 {
        match self {
            Self::Mono => 0x01,
            Self::Stereo => 0x03,
            Self::QuadBack => 0x33,
            Self::Surround51Back => 0x3f,
            Self::Surround51Side => 0x60f,
            Self::Surround71 => 0x63f,
        }
    }
}

#[cfg(test)]
#[test]
fn layout_never_confuses_equal_channel_counts_or_exceeds_the_ring() {
    use OutputChannelLayout::*;
    assert_eq!(
        [
            Mono,
            Stereo,
            QuadBack,
            Surround51Back,
            Surround51Side,
            Surround71
        ]
        .map(OutputChannelLayout::channels),
        [1, 2, 4, 6, 6, 8]
    );
    assert_ne!(Surround51Back.mask(), Surround51Side.mask());
}
