//! Read-only Android memory sizing signals for app caches and resource policy.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// Old name of [`MemoryInfo`].
#[deprecated(note = "renamed to MemoryInfo")]
pub type AppMemoryInfo = MemoryInfo;

/// A snapshot of Android's approximate app heap size classes and coarse
/// system memory pressure. These are hints, not guarantees of allocatable
/// Rust/native memory. No process list or other app's memory usage is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[doc(alias = "ActivityManager.MemoryInfo")]
#[doc(alias = "AppMemoryInfo")]
pub struct MemoryInfo {
    pub memory_class_mb: u32,
    pub large_memory_class_mb: u32,
    pub low_ram_device: bool,
    pub available_bytes: u64,
    pub total_bytes: u64,
    pub low_memory_threshold_bytes: u64,
    pub low_memory: bool,
}
impl Env<'_> {
    /// Query ActivityManager using the supplied app Context. No permissions,
    /// polling or background service registration.
    /// # Safety
    /// Context must be a live, app-owned android.content.Context in this
    /// VM and usable on the current thread throughout this call.
    pub unsafe fn app_memory_info(&self, context: NonNull<c_void>) -> Result<MemoryInfo, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        let service = method_id(
            self,
            &context_class,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService",
        )?;
        let key = new_key(self, "activity")?;
        let manager_class = self.find_class(c"android/app/ActivityManager")?;
        let info_class = self.find_class(c"android/app/ActivityManager$MemoryInfo")?;
        let ctor = method_id(
            self,
            &info_class,
            c"<init>",
            c"()V",
            "MemoryInfo constructor",
        )?;
        let fill = method_id(
            self,
            &manager_class,
            c"getMemoryInfo",
            c"(Landroid/app/ActivityManager$MemoryInfo;)V",
            "ActivityManager.getMemoryInfo",
        )?;
        let table = self.ready_table()?;
        // SAFETY: read exact JNI entries verified against the NDK.
        let (call, new, delete, int, boolean, void, field, long_field, bool_field) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).delete_local_ref).read(),
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).call_void_method_a).read(),
                addr_of!((*table).get_field_id).read(),
                addr_of!((*table).get_long_field).read(),
                addr_of!((*table).get_boolean_field).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let field = field.ok_or(Error::MissingFunction("GetFieldID"))?;
        let long_field = long_field.ok_or(Error::MissingFunction("GetLongField"))?;
        let bool_field = bool_field.ok_or(Error::MissingFunction("GetBooleanField"))?;
        let args = [JValue {
            object: key.ptr.as_ptr(),
        }];
        // SAFETY: caller guarantees Context. Android's public "activity"
        // service is documented to return ActivityManager.
        let manager = self.owned_ref(
            unsafe {
                call(
                    self.ptr.as_ptr(),
                    context.as_ptr(),
                    service.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "ActivityManager service",
        )?;
        let read_class = |getter: &CStr| -> Result<u32, Error> {
            let id = method_id(
                self,
                &manager_class,
                getter,
                c"()I",
                "ActivityManager memory class",
            )?;
            // SAFETY: both private getter names have exact no-argument int signatures.
            let result = unsafe {
                int(
                    self.ptr.as_ptr(),
                    manager.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            let result = u32::try_from(result).map_err(|_| Error::InvalidMemoryInfo)?;
            if result == 0 {
                return Err(Error::InvalidMemoryInfo);
            }
            Ok(result)
        };
        let memory_class_mb = read_class(c"getMemoryClass")?;
        let large_memory_class_mb = read_class(c"getLargeMemoryClass")?;
        let low_ram = method_id(
            self,
            &manager_class,
            c"isLowRamDevice",
            c"()Z",
            "ActivityManager.isLowRamDevice",
        )?;
        // SAFETY: exact boolean getter on the ActivityManager.
        let low_ram_device = unsafe {
            boolean(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                low_ram.as_ptr(),
                core::ptr::null(),
            )
        } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        // SAFETY: exact public zero-argument MemoryInfo constructor.
        let info = self.owned_ref(
            unsafe {
                new(
                    self.ptr.as_ptr(),
                    info_class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    core::ptr::null(),
                )
            },
            delete,
            "MemoryInfo",
        )?;
        let args = [JValue {
            object: info.ptr.as_ptr(),
        }];
        // SAFETY: exact output parameter and live matching objects.
        unsafe {
            void(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                fill.as_ptr(),
                args.as_ptr(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let read_bytes = |name: &CStr| -> Result<u64, Error> {
            // SAFETY: private callers select only documented MemoryInfo long fields.
            let id = unsafe {
                field(
                    self.ptr.as_ptr(),
                    info_class.0.ptr.as_ptr(),
                    name.as_ptr(),
                    c"J".as_ptr(),
                )
            };
            let id = self.checked_pointer(id, "MemoryInfo byte field")?;
            let result = unsafe { long_field(self.ptr.as_ptr(), info.ptr.as_ptr(), id.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            u64::try_from(result).map_err(|_| Error::InvalidMemoryInfo)
        };
        let available_bytes = read_bytes(c"availMem")?;
        let total_bytes = read_bytes(c"totalMem")?;
        let low_memory_threshold_bytes = read_bytes(c"threshold")?;
        // SAFETY: exact public boolean field on the owned MemoryInfo.
        let id = unsafe {
            field(
                self.ptr.as_ptr(),
                info_class.0.ptr.as_ptr(),
                c"lowMemory".as_ptr(),
                c"Z".as_ptr(),
            )
        };
        let id = self.checked_pointer(id, "MemoryInfo.lowMemory")?;
        let low_memory =
            unsafe { bool_field(self.ptr.as_ptr(), info.ptr.as_ptr(), id.as_ptr()) } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(MemoryInfo {
            memory_class_mb,
            large_memory_class_mb,
            low_ram_device,
            available_bytes,
            total_bytes,
            low_memory_threshold_bytes,
            low_memory,
        })
    }
}
