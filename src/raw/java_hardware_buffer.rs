//! Native ownership bridge for this app's Java hardware-buffer metadata.
use super::super::{Env, Error, LocalInstance, RawEnv};
use crate::native::{HardwareBuffer, JavaHardwareBuffer};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[link(name = "android")]
unsafe extern "C" {
    fn AHardwareBuffer_fromHardwareBuffer(env: *mut RawEnv, buffer: *mut c_void) -> *mut c_void;
    fn AHardwareBuffer_toHardwareBuffer(env: *mut RawEnv, buffer: *mut c_void) -> *mut c_void;
}

impl<'thread> Env<'thread> {
    /// Acquire a metadata-only native owner of this app's Java hardware buffer.
    /// Android returns a borrowed reference; Rust acquires it before leaving
    /// this frame. This does not lock the allocation or synchronize producers.
    ///
    /// # Safety
    /// `java` must be a live app-supplied JNI strong reference usable on
    /// this thread. The caller must keep the Java buffer open throughout
    /// the call and serialize this handoff against any Java close.
    pub unsafe fn retain_app_hardware_buffer(
        &self,
        java: NonNull<c_void>,
    ) -> Result<JavaHardwareBuffer, Error> {
        self.ready_table()?;
        let class = self.find_class(c"android/hardware/HardwareBuffer")?;
        // SAFETY: exact, live JNI object from this frame.
        if !unsafe { class.is_instance(java)? } {
            return Err(Error::UnexpectedJavaType("HardwareBuffer"));
        }
        // SAFETY: JNI ref and Java buffer stay live during the handoff.
        let raw = unsafe { AHardwareBuffer_fromHardwareBuffer(self.ptr.as_ptr(), java.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let raw =
            NonNull::new(raw).ok_or(Error::NullResult("AHardwareBuffer_fromHardwareBuffer"))?;
        // SAFETY: source remains open through the acquire required above.
        Ok(unsafe { JavaHardwareBuffer::from_borrowed(raw) })
    }

    /// Transfer a Rust app allocation to a local Java HardwareBuffer object.
    /// Android retains its own native reference before Rust drops its owner.
    /// The recipient is responsible for calling HardwareBuffer.close().
    /// Dropping the JNI local reference alone does not close the Java buffer.
    ///
    /// # Safety
    /// Coordinate access with any other existing native/GPU users. Do not
    /// transfer a buffer with in-flight operations without meeting their
    /// synchronization contract. This conversion acquires no pixel lock.
    pub unsafe fn export_app_hardware_buffer(
        &self,
        buffer: HardwareBuffer,
    ) -> Result<LocalInstance<'_, 'thread>, Error> {
        let table = self.ready_table()?;
        let delete = unsafe { addr_of!((*table).delete_local_ref).read() }
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let native = buffer
            .java_export_handle()
            .ok_or(Error::NullResult("available Rust HardwareBuffer handle"))?;
        // SAFETY: exact NDK ABI, live native owner through Java acquisition,
        // which acquires its own strong reference before returning.
        let object =
            unsafe { AHardwareBuffer_toHardwareBuffer(self.ptr.as_ptr(), native.as_ptr()) };
        Ok(LocalInstance(self.owned_ref(
            object,
            delete,
            "AHardwareBuffer_toHardwareBuffer",
        )?))
    }
}
