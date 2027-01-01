//! Scoped JNI access to an existing app-owned direct ByteBuffer.
use super::calls::method_id;
use super::super::{Env, Error};
use core::{ffi::c_void, ops::Range, ptr::{addr_of, NonNull}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DirectBytesError {
    Jni(Error),
    /// The VM reports this byte buffer has no supported JNI direct backing.
    Unavailable,
    InvalidWindow,
    ByteBudget,
    MissingAddress,
    ReadOnly,
}

impl From<Error> for DirectBytesError {
    fn from(error: Error) -> Self { Self::Jni(error) }
}

impl core::fmt::Display for DirectBytesError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::Unavailable => f.write_str("JNI direct ByteBuffer backing unavailable"),
            Self::InvalidWindow => f.write_str("invalid direct ByteBuffer position, limit or capacity"),
            Self::ByteBudget => f.write_str("direct ByteBuffer window exceeds caller budget"),
            Self::MissingAddress => f.write_str("nonempty direct ByteBuffer has no native address"),
            Self::ReadOnly => f.write_str("direct ByteBuffer is read-only"),
        }
    }
}
impl std::error::Error for DirectBytesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Jni(error) = self { Some(error) } else { None }
    }
}

fn checked_range(capacity: i64, position: i32, limit: i32, maximum: usize)
    -> Result<Range<usize>, DirectBytesError>
{
    if capacity < 0 {
        return Err(DirectBytesError::Unavailable);
    }
    let capacity = usize::try_from(capacity).map_err(|_| DirectBytesError::InvalidWindow)?;
    if capacity > isize::MAX as usize || position < 0 || limit < position || limit as usize > capacity {
        return Err(DirectBytesError::InvalidWindow);
    }
    let (position, limit) = (position as usize, limit as usize);
    if limit - position > maximum {
        return Err(DirectBytesError::ByteBudget);
    }
    Ok(position..limit)
}

impl Env<'_> {
    /// Borrow exactly position..limit from an existing direct ByteBuffer,
    /// read-only, with an explicit byte budget. Leaves both indices intact
    /// and never constructs a new Java buffer or retains a native pointer.
    /// Non-direct buffers are not implicitly copied.
    ///
    /// # Safety
    /// The supplied strong JNI reference belongs to this app and is usable
    /// in the current frame. Position/limit must not change while sampled.
    /// Its backing for this window is live, initialized, and must not be
    /// mutated, recycled or unmapped through any alias for the entire
    /// call, including during and through actions taken by `use_bytes`.
    pub unsafe fn with_app_direct_bytes<R>(
        &self,
        buffer: NonNull<c_void>,
        maximum: usize,
        use_bytes: impl for<'bytes> FnOnce(&'bytes [u8]) -> R,
    ) -> Result<R, DirectBytesError> {
        // SAFETY: caller keeps the app buffer live and consistent.
        let window = unsafe { self.direct_window(buffer, maximum, false) }?;
        let Some((base, len)) = window else { return Ok(use_bytes(&[])); };
        // SAFETY: caller guarantees this exact buffer window is
        // initialized, stable and not mutated even inside the closure.
        let bytes = unsafe { core::slice::from_raw_parts(base.as_ptr(), len) };
        Ok(use_bytes(bytes))
    }

    /// Exclusively borrow position..limit from an app-owned, writable
    /// direct ByteBuffer within one callback. Refuses read-only views,
    /// including empty ones, and does not modify Java indices.
    ///
    /// # Safety
    /// The caller must supply a live strong app reference valid on this
    /// thread and keep the current window initialized and writable.
    /// No other pointer or Java alias may read or write the window or
    /// change its indices, recycle or unmap the buffer during the call.
    /// This includes any actions taken by `use_bytes`.
    pub unsafe fn with_app_direct_bytes_mut<R>(
        &self,
        buffer: NonNull<c_void>,
        maximum: usize,
        use_bytes: impl for<'bytes> FnOnce(&'bytes mut [u8]) -> R,
    ) -> Result<R, DirectBytesError> {
        // SAFETY: caller holds the required exclusive stable window.
        let window = unsafe { self.direct_window(buffer, maximum, true) }?;
        let Some((base, len)) = window else { return Ok(use_bytes(&mut [])); };
        // SAFETY: caller guarantees this exact window is initialized
        // and exclusively accessible for this short Rust borrow.
        let bytes = unsafe { core::slice::from_raw_parts_mut(base.as_ptr(), len) };
        Ok(use_bytes(bytes))
    }

    unsafe fn direct_window(
        &self, buffer: NonNull<c_void>, maximum: usize, writable: bool,
    ) -> Result<Option<(NonNull<u8>, usize)>, DirectBytesError> {
        let class = self.find_class(c"java/nio/ByteBuffer")?;
        // SAFETY: current app frame and live reference required by caller.
        if !unsafe { class.is_instance(buffer)? } {
            return Err(Error::UnexpectedJavaType("ByteBuffer").into());
        }
        let table = self.ready_table()?;
        // SAFETY: the JNI byte-buffer slots and signatures are checked.
        let (capacity, address, call_int) = unsafe {
            (
                addr_of!((*table).get_direct_buffer_capacity).read(),
                addr_of!((*table).get_direct_buffer_address).read(),
                addr_of!((*table).call_int_method_a).read(),
            )
        };
        let capacity = capacity.ok_or(Error::MissingFunction("GetDirectBufferCapacity"))?;
        let address = address.ok_or(Error::MissingFunction("GetDirectBufferAddress"))?;
        let call_int = call_int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: instance type and required JNI lifetime checked.
        let capacity = unsafe { capacity(self.ptr.as_ptr(), buffer.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if capacity < 0 {
            return Err(DirectBytesError::Unavailable);
        }
        let index = |name| {
            let id = method_id(self, &class, name, c"()I", "ByteBuffer index getter")?;
            // SAFETY: fixed no-argument int getter on the exact checked buffer.
            let value = unsafe { call_int(self.ptr.as_ptr(), buffer.as_ptr(), id.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
        };
        let range = checked_range(capacity, index(c"position")?, index(c"limit")?, maximum)?;
        if writable {
            let method = method_id(self, &class, c"isReadOnly", c"()Z", "ByteBuffer.isReadOnly")?;
            let table = self.ready_table()?;
            // SAFETY: checked JNI slot, exact readonly query and receiver.
            let test = unsafe { addr_of!((*table).call_boolean_method_a).read() }
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            let read_only = unsafe { test(self.ptr.as_ptr(), buffer.as_ptr(), method.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            if read_only != 0 {
                return Err(DirectBytesError::ReadOnly);
            }
        }
        if range.is_empty() {
            return Ok(None);
        }
        // SAFETY: live, validated java.nio.ByteBuffer.
        let address = unsafe { address(self.ptr.as_ptr(), buffer.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let base = NonNull::new(address.cast::<u8>()).ok_or(DirectBytesError::MissingAddress)?;
        // SAFETY: checked indices within the known live JNI buffer region.
        let first = unsafe { base.add(range.start) };
        Ok(Some((first, range.len())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_remaining_bytes_respect_jni_and_caller_bounds() {
        assert_eq!(checked_range(12, 2, 9, 7), Ok(2..9));
        assert_eq!(checked_range(12, 9, 9, 0), Ok(9..9));
        assert_eq!(checked_range(0, 0, 0, 0), Ok(0..0));
        assert_eq!(checked_range(-1, 0, 0, 0), Err(DirectBytesError::Unavailable));
        assert_eq!(checked_range(12, 2, 9, 6), Err(DirectBytesError::ByteBudget));
        for (position, limit) in [(4, 1), (-1, 4), (0, 13)] {
            assert_eq!(checked_range(12, position, limit, 12), Err(DirectBytesError::InvalidWindow));
        }
    }
}
