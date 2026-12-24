//! Retained metadata from the exact Vulkan queue family selected by the bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VulkanQueueFamilyProperties {
    pub(super) flags: u32,
    pub(super) queues: u32,
    pub(super) timestamp_bits: u32,
    pub(super) granularity: [u32; 3],
}

impl VulkanQueueFamilyProperties {
    /// Exact VkQueueFlags, preserving bits not known to this version.
    pub const fn flags(self) -> u32 { self.flags }

    /// Total physical queue count in this family, not how many this app owns.
    pub const fn available_queues(self) -> u32 { self.queues }

    /// Timestamp result width reported by the device. Zero means unsupported.
    pub const fn timestamp_valid_bits(self) -> u32 { self.timestamp_bits }

    /// Vulkan image transfer granularity. [0, 0, 0] means whole mip levels
    /// only. For compressed images these units are texel blocks, not pixels.
    pub const fn min_image_transfer_granularity(self) -> [u32; 3] { self.granularity }

    /// Difference modulo this family's valid timestamp width. Call only
    /// with results from the same time domain in submission order, with
    /// fewer than one full wrap between them. This returns ticks, never
    /// nanoseconds, and does not check timestamp query availability.
    pub fn elapsed_timestamp_ticks(self, earlier: u64, later: u64) -> Option<u64> {
        // Vulkan specifies zero or 36..=64. Only low valid bits matter.
        let mask = match self.timestamp_bits {
            64 => u64::MAX,
            bits @ 36..=63 => (1_u64 << bits) - 1,
            _ => return None,
        };
        Some(later.wrapping_sub(earlier) & mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_only_within_the_reported_timestamp_width() {
        let mut properties = VulkanQueueFamilyProperties {
            flags: 0x8000_0001, queues: 2, timestamp_bits: 36, granularity: [0; 3],
        };
        let earlier = (1_u64 << 36) - 2;
        assert_eq!(properties.elapsed_timestamp_ticks(earlier, 3), Some(5));
        assert_eq!(properties.elapsed_timestamp_ticks(earlier | (1 << 62), 3 | (1 << 60)), Some(5));
        assert_eq!(properties.flags(), 0x8000_0001);
        assert_eq!(properties.min_image_transfer_granularity(), [0; 3]);
        properties.timestamp_bits = 64;
        assert_eq!(properties.elapsed_timestamp_ticks(u64::MAX, 3), Some(4));
        for width in [0, 35, 65] {
            properties.timestamp_bits = width;
            assert_eq!(properties.elapsed_timestamp_ticks(1, 2), None);
        }
    }
}
