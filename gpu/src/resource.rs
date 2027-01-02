//! Typed opaque resource identities for persistent backend implementations.
//! A key is only a table identity, never a native pointer, and does not by
//! itself retain a GPU allocation. Native command recording must retain the
//! corresponding owners until a completion receipt permits retirement.
use crate::GpuError;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TABLE: AtomicU64 = AtomicU64::new(1);
const MAX_SLOTS: usize = 1 << 20;

pub(crate) fn allocate_id(counter: &AtomicU64) -> Result<u64, GpuError> {
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let next = current.checked_add(1).ok_or(GpuError::SizeOverflow)?;
        match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Ok(current),
            Err(observed) => current = observed,
        }
    }
}

mod sealed { pub trait Sealed {} }
pub trait ResourceKind: sealed::Sealed + Copy {}

macro_rules! kind {
    ($marker:ident, $key:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct $marker;
        impl sealed::Sealed for $marker {}
        impl ResourceKind for $marker {}
        pub type $key = ResourceKey<$marker>;
    };
}
kind!(BufferKind, BufferKey);
kind!(TextureKind, TextureKey);
kind!(TextureViewKind, TextureViewKey);
kind!(SamplerKind, SamplerKey);
kind!(ShaderKind, ShaderKey);
kind!(BindingLayoutKind, BindingLayoutKey);
kind!(BindGroupKind, BindGroupKey);
kind!(RenderPipelineKind, RenderPipelineKey);
kind!(ComputePipelineKind, ComputePipelineKey);
kind!(DepthTargetKind, DepthTargetKey);
kind!(SurfaceKind, SurfaceKey);

/// Opaque, typed key; only its table can create it. Generation checks reject
/// stale keys even when a resource's slot is reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResourceKey<K: ResourceKind> {
    table: u64,
    slot: u32,
    generation: u32,
    marker: PhantomData<fn() -> K>,
}

struct Slot<T> { generation: u32, value: Option<T> }

/// Store concrete resource owner values behind a typed key. Table identity is
/// unique, so keys from another device's table are rejected. This helper does
/// not destroy native resources itself; returned owners can be transferred to
/// a backend's completion-based retirement list.
pub struct ResourceTable<K: ResourceKind, T> {
    table: u64,
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    live: usize,
    marker: PhantomData<fn() -> K>,
}

impl<K: ResourceKind, T> ResourceTable<K, T> {
    pub fn new() -> Result<Self, GpuError> {
        let table = allocate_id(&NEXT_TABLE)?;
        Ok(Self { table, slots: Vec::new(), free: Vec::new(), live: 0, marker: PhantomData })
    }

    pub fn len(&self) -> usize { self.live }
    pub fn is_empty(&self) -> bool { self.live == 0 }

    /// On a bounded-table failure, return the supplied owner intact.
    pub fn insert(&mut self, value: T) -> Result<ResourceKey<K>, (GpuError, T)> {
        let slot = if let Some(slot) = self.free.pop() {
            let entry = &mut self.slots[slot as usize];
            entry.value = Some(value);
            slot
        } else {
            if self.slots.len() >= MAX_SLOTS {
                return Err((GpuError::InvalidDescriptor("resource table slot limit"), value));
            }
            let slot = self.slots.len() as u32;
            self.slots.push(Slot { generation: 1, value: Some(value) });
            slot
        };
        self.live += 1;
        Ok(ResourceKey { table: self.table, slot, generation: self.slots[slot as usize].generation, marker: PhantomData })
    }

    fn index(&self, key: ResourceKey<K>) -> Result<usize, GpuError> {
        let index = key.slot as usize;
        if key.table != self.table || self.slots.get(index)
            .is_none_or(|slot| slot.generation != key.generation || slot.value.is_none()) {
            return Err(GpuError::InvalidDescriptor("foreign or stale graphics resource key"));
        }
        Ok(index)
    }

    pub fn get(&self, key: ResourceKey<K>) -> Result<&T, GpuError> {
        let index = self.index(key)?;
        self.slots[index].value.as_ref().ok_or(GpuError::InvalidDescriptor("empty resource slot"))
    }

    pub fn get_mut(&mut self, key: ResourceKey<K>) -> Result<&mut T, GpuError> {
        let index = self.index(key)?;
        self.slots[index].value.as_mut().ok_or(GpuError::InvalidDescriptor("empty resource slot"))
    }

    /// Remove the owner without destroying it; native callers must retire it
    /// only after pending commands release their references.
    pub fn remove(&mut self, key: ResourceKey<K>) -> Result<T, GpuError> {
        let index = self.index(key)?;
        let slot = &mut self.slots[index];
        let value = slot.value.take().ok_or(GpuError::InvalidDescriptor("empty resource slot"))?;
        self.live -= 1;
        // After generation exhaustion the slot is permanently retired rather
        // than allowing an old key to identify a new native allocation.
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            self.free.push(index as u32);
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_table_rejects_stale_and_other_device_keys() {
        let mut a = ResourceTable::<BufferKind, String>::new().unwrap();
        let mut b = ResourceTable::<BufferKind, String>::new().unwrap();
        let first = a.insert("first".into()).unwrap();
        let other = b.insert("other".into()).unwrap();
        assert_eq!(a.get(first).unwrap(), "first");
        assert!(a.get(other).is_err());
        assert_eq!(a.remove(first).unwrap(), "first");
        let next = a.insert("next".into()).unwrap();
        assert_ne!(first, next);
        assert!(a.get(first).is_err());
        assert_eq!(a.get(next).unwrap(), "next");
        assert_eq!(a.len(), 1);
    }
}
