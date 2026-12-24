//! Filesystem capacity hints for only the app's own Android directories.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppStorageArea {
    Files,
    Cache,
    ExternalFiles,
    ExternalCache,
}
/// Filesystem snapshot in bytes, not a guarantee of app quota/allocatable
/// space. Available excludes reserved filesystem blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppStorageCapacity {
    pub available_bytes: u64,
    pub free_bytes: u64,
    pub total_bytes: u64,
}
impl Env<'_> {
    /// Read coarse filesystem capacity using a path Android provides inside
    /// this app's own storage scope. External dirs may be unavailable.
    /// No arbitrary paths, file enumeration, allocation, cache eviction,
    /// broad storage access or content reads are performed.
    /// # Safety
    /// context must be a live app-owned Context in the current JNI frame.
    pub unsafe fn app_storage_capacity(
        &self,
        context: NonNull<c_void>,
        area: AppStorageArea,
    ) -> Result<Option<AppStorageCapacity>, Error> {
        // SAFETY: caller owns app Context; each path getter is app-specific.
        let path = match area {
            AppStorageArea::Files => Some(unsafe { self.app_files_dir(context) }?),
            AppStorageArea::Cache => Some(unsafe { self.app_cache_dir(context) }?),
            AppStorageArea::ExternalFiles => unsafe { self.app_external_files_dir(context) }?,
            AppStorageArea::ExternalCache => unsafe { self.app_external_cache_dir(context) }?,
        };
        let Some(path) = path else {
            return Ok(None);
        };
        let path = path.to_str().ok_or(Error::InvalidDirectoryPath)?;
        let text = new_key(self, path)?;
        let class = self.find_class(c"android/os/StatFs")?;
        let ctor = method_id(
            self,
            &class,
            c"<init>",
            c"(Ljava/lang/String;)V",
            "StatFs constructor",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact constructor, long getter, and ref deletion entries.
        let (new, call, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_long_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: text.ptr.as_ptr(),
        }];
        // SAFETY: exact public StatFs(String) constructor; path derived
        // from the same app Context above, not caller arbitrary path.
        let stat = self.owned_ref(
            unsafe {
                new(
                    self.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "StatFs",
        )?;
        let get = |getter: &CStr| -> Result<u64, Error> {
            let id = method_id(self, &class, getter, c"()J", "StatFs byte capacity")?;
            // SAFETY: fixed StatFs byte count methods and live receiver.
            let result = unsafe {
                call(
                    self.ptr.as_ptr(),
                    stat.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            u64::try_from(result).map_err(|_| Error::InvalidStorageCapacity)
        };
        Ok(Some(AppStorageCapacity {
            available_bytes: get(c"getAvailableBytes")?,
            free_bytes: get(c"getFreeBytes")?,
            total_bytes: get(c"getTotalBytes")?,
        }))
    }
}
