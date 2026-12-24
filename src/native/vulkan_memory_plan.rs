//! Select only memory both the buffer and its own device accept.
pub(super) fn readback_memory_type(
    allowed_mask: u32,
    heap_count: u32,
    types: impl Iterator<Item = (u32, u32)> + Clone,
    allow_invalidation: bool,
) -> Option<(u32, bool)> {
    const VISIBLE: u32 = 0x2;
    const COHERENT: u32 = 0x4;
    let candidates = types.take(32).enumerate().filter(|&(index, (flags, heap))| {
        allowed_mask & (1 << index) != 0 && flags & VISIBLE != 0 && heap < heap_count
    });
    if let Some((index, _)) = candidates.clone().find(|&(_, (flags, _))| flags & COHERENT != 0) {
        return Some((index as u32, false));
    }
    if allow_invalidation {
        candidates.map(|(index, _)| (index as u32, true)).next()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_coherent_and_never_crosses_memory_mask_or_heap_bounds() {
        // Host-visible, incoherent; compatible coherent; invalid heap;
        // coherent without host visibility and hence not mappable.
        let types = [(2, 0), (6, 1), (6, 3), (4, 0)];
        assert_eq!(readback_memory_type(0b1111, 2, types.into_iter(), true), Some((1, false)));
        assert_eq!(readback_memory_type(0b1101, 2, types.into_iter(), true), Some((0, true)));
        assert_eq!(readback_memory_type(0b1101, 2, types.into_iter(), false), None);
        assert_eq!(readback_memory_type(0b1100, 2, types.into_iter(), true), None);
        assert_eq!(readback_memory_type(0, 2, types.into_iter(), true), None);
    }
}
