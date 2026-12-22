//! Narrow Android framework operations. Calls that resolve Android platform
//! classes require Android; building the API on a host does not execute them.

#[path = "android_calls.rs"]
mod calls;
#[path = "intent.rs"]
pub(crate) mod intent;
#[path = "storage.rs"]
pub(crate) mod storage;
use super::{Env, Error, JValue, LocalInstance, OwnedRef};
use core::{ffi::c_void, ptr::NonNull};
/// An Android Activity’s frame-local launch Intent.
pub type ActivityIntent<'env, 'thread> = intent::ActivityIntent<'env, 'thread>;

/// A frame-local ClassLoader returned by an Android Activity.
pub struct ActivityLoader<'env, 'thread>(OwnedRef<'env, 'thread>);

impl ActivityLoader<'_, '_> {
    /// Borrow this loader. Do not retain the pointer beyond this guard.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.0.ptr
    }
}

impl<'thread> Env<'thread> {
    /// Read Android's running framework API level (Build.VERSION.SDK_INT).
    /// This is the device SDK level, not the app target SDK or a feature
    /// probe for optional vendor APIs.
    pub fn android_api_level(&self) -> Result<i32, Error> {
        self.find_class(c"android/os/Build$VERSION")?
            .static_int(c"SDK_INT")
    }

    /// Obtain the application's visible loader from the specified Activity.
    ///
    /// # Safety
    /// The Activity must be a live JNI reference to an android.app.Activity
    /// in this VM and usable on the calling thread through this call.
    pub unsafe fn activity_class_loader(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<ActivityLoader<'_, 'thread>, Error> {
        let class = self.find_class(c"android/app/Activity")?;
        let table = self.ready_table()?;
        // SAFETY: stable JNI slots; only typed entries are read.
        let (get, call, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).call_object_method_a).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let env = self.ptr.as_ptr();
        // SAFETY: query a known Java declaration on the live platform class.
        let method = unsafe {
            get(
                env,
                class.0.ptr.as_ptr(),
                c"getClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            )
        };
        let method = self.checked_pointer(method, "Activity.getClassLoader method ID")?;
        // SAFETY: caller supplies the receiver and the method takes no args.
        let loader = unsafe { call(env, activity.as_ptr(), method.as_ptr(), core::ptr::null()) };
        self.owned_ref(loader, delete, "Activity.getClassLoader")
            .map(ActivityLoader)
    }

    /// Hand off a generated Runnable to Activity.runOnUiThread. Android
    /// calls it immediately on the UI thread or keeps it queued otherwise.
    ///
    /// # Safety
    /// The Activity must be a live reference to android.app.Activity in
    /// the same VM and usable on this thread; callback must be a live
    /// java.lang.Runnable usable in this environment.
    pub unsafe fn activity_run_on_ui_thread(
        &self,
        activity: NonNull<c_void>,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<(), Error> {
        let class = self.find_class(c"android/app/Activity")?;
        let table = self.ready_table()?;
        // SAFETY: stable JNI slots; only typed entries are read.
        let (get, call) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).call_void_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let env = self.ptr.as_ptr();
        // SAFETY: match the exact API signature for Activity.runOnUiThread.
        let method = unsafe {
            get(
                env,
                class.0.ptr.as_ptr(),
                c"runOnUiThread".as_ptr(),
                c"(Ljava/lang/Runnable;)V".as_ptr(),
            )
        };
        let method = self.checked_pointer(method, "Activity.runOnUiThread method ID")?;
        let args = [JValue {
            object: callback.as_raw(),
        }];
        // SAFETY: caller supplies live references of the required types.
        unsafe { call(env, activity.as_ptr(), method.as_ptr(), args.as_ptr()) };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}
