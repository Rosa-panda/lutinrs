//! Files and cache directories inside the supplied Android Context's app sandbox.
use super::super::{Env, Error, LocalClass, OwnedRef};
use super::calls::{copy_string, method_id};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};
use std::path::PathBuf;

impl Env<'_> {
    /// Resolve the app-internal files directory to an owned absolute path.
    /// The path can change if the app moves; do not persist it as an identifier.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_files_dir(&self, context: NonNull<c_void>) -> Result<PathBuf, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe { read_directory(self, context, &class, c"getFilesDir", "Context.getFilesDir") }
    }

    /// Resolve the app-internal cache directory to an owned absolute path.
    /// Android may evict cache files. This is not an external storage path.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_cache_dir(&self, context: NonNull<c_void>) -> Result<PathBuf, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe { read_directory(self, context, &class, c"getCacheDir", "Context.getCacheDir") }
    }

    /// Resolve the app-private directory excluded from automatic backup.
    /// Available from API 21; the bridge minimum is API 26.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_no_backup_dir(&self, context: NonNull<c_void>) -> Result<PathBuf, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe {
            read_directory(
                self,
                context,
                &class,
                c"getNoBackupFilesDir",
                "Context.getNoBackupFilesDir",
            )
        }
    }

    /// Resolve the app-private cache directory for generated or optimized code.
    /// Android can clear it on app or platform upgrades.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_code_cache_dir(&self, context: NonNull<c_void>) -> Result<PathBuf, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe {
            read_directory(
                self,
                context,
                &class,
                c"getCodeCacheDir",
                "Context.getCodeCacheDir",
            )
        }
    }

    /// Resolve the supplied Context's app data root (API 24+).
    /// The Context determines its credential- or device-protected storage scope.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_data_dir(&self, context: NonNull<c_void>) -> Result<PathBuf, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe { read_directory(self, context, &class, c"getDataDir", "Context.getDataDir") }
    }

    /// Read the Android package name of this Context, not the process name.
    /// No package enumeration or additional permission is involved.
    ///
    /// # Safety
    /// The argument must be a live android.content.Context reference in
    /// this VM, usable on the current thread through this call.
    pub unsafe fn app_package_name(&self, context: NonNull<c_void>) -> Result<String, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the live Context receiver.
        unsafe { read_package_name(self, context, &class) }
    }
}

/// Caller supplies a live instance of class in env and a known File getter.
pub(crate) unsafe fn read_directory(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    getter: &CStr,
    operation: &'static str,
) -> Result<PathBuf, Error> {
    // SAFETY: caller provides the matching class and receiver.
    let file =
        unsafe { object_no_args(env, receiver, class, getter, c"()Ljava/io/File;", operation) }?;
    let file_class = env.find_class(c"java/io/File")?;
    // SAFETY: the exact getter signature guarantees a live File local reference.
    let path = unsafe {
        object_no_args(
            env,
            file.ptr,
            &file_class,
            c"getAbsolutePath",
            c"()Ljava/lang/String;",
            "File.getAbsolutePath",
        )
    }?;
    let path = copy_string(path)?;
    if path.as_bytes().contains(&0) {
        return Err(Error::InvalidDirectoryPath);
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(Error::InvalidDirectoryPath);
    }
    Ok(path)
}

/// Caller supplies a live instance of class with the matching String getter.
pub(crate) unsafe fn read_package_name(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
) -> Result<String, Error> {
    // SAFETY: callers supply a matching class and receiver.
    let value = unsafe {
        object_no_args(
            env,
            receiver,
            class,
            c"getPackageName",
            c"()Ljava/lang/String;",
            "Context.getPackageName",
        )
    }?;
    copy_string(value)
}

unsafe fn object_no_args<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    signature: &CStr,
    operation: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let method = method_id(env, class, name, signature, operation)?;
    let table = env.table()?;
    // SAFETY: read the exact typed JNI slots already checked against the NDK.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: callers supply a live receiver and a known zero-argument object signature.
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            method.as_ptr(),
            core::ptr::null(),
        )
    };
    env.owned_ref(value, delete, operation)
}
