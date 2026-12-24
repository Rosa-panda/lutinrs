//! App-local frame scheduling on the verified Android main Looper.
use super::super::{Error, JValue, LocalInstance};
use super::{calls::method_id, MainThread};
use core::{ffi::CStr, ptr::addr_of};

impl MainThread<'_, '_> {
    /// Post one frame callback on this app's main Choreographer. Android
    /// retains the callback until delivery. The bridge does not repeatedly
    /// enqueue frames, run timers or guarantee a particular frame rate.
    /// # Safety
    /// callback must implement android.view.Choreographer.FrameCallback,
    /// with a valid doFrame(long) implementation and app-owned lifetime.
    pub unsafe fn post_frame_callback(
        &self,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<(), Error> {
        // SAFETY: caller guarantees the callback type and ownership.
        unsafe { self.frame_callback(callback, c"postFrameCallback") }
    }

    /// Remove outstanding frame requests for this exact same callback object.
    /// Already-delivered or executing work is not undone. The caller can
    /// use VmGlobalInstance to retain identity between different JNI frames.
    /// # Safety
    /// callback must implement android.view.Choreographer.FrameCallback and
    /// belong to this app. The guard must refer to the same JNI environment.
    pub unsafe fn remove_frame_callback(
        &self,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<(), Error> {
        // SAFETY: caller guarantees matching app callback.
        unsafe { self.frame_callback(callback, c"removeFrameCallback") }
    }

    unsafe fn frame_callback(
        &self,
        callback: &LocalInstance<'_, '_>,
        getter: &CStr,
    ) -> Result<(), Error> {
        let env = self.env();
        if callback.0.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        let class = env.find_class(c"android/view/Choreographer")?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI static object call and void method call slots.
        let (get, call, void, delete) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).call_void_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact zero-argument static method, on verified main Looper.
        let id = unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"getInstance".as_ptr(),
                c"()Landroid/view/Choreographer;".as_ptr(),
            )
        };
        let id = env.checked_pointer(id, "Choreographer.getInstance")?;
        let current = env.owned_ref(
            unsafe {
                call(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            },
            delete,
            "Choreographer.getInstance",
        )?;
        let id = method_id(
            env,
            &class,
            getter,
            c"(Landroid/view/Choreographer$FrameCallback;)V",
            "Choreographer frame callback",
        )?;
        let args = [JValue {
            object: callback.as_raw(),
        }];
        // SAFETY: the private caller selects one of the two documented
        // operations, and caller guarantees the callback implements interface.
        unsafe {
            void(
                env.ptr.as_ptr(),
                current.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}
