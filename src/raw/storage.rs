//! Files and cache directories inside the supplied Android Context's app sandbox.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::calls::{copy_string, method_id, object_no_args};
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

    /// App-specific primary external files directory (no media subtype).
    /// None means Android could not provide a directory now, e.g. volume unavailable.
    /// This is not the shared external-storage root.
    /// # Safety
    /// context must be a live app-owned Context in this VM and current thread.
    pub unsafe fn app_external_files_dir(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<PathBuf>, Error> {
        // SAFETY: caller guarantees Context and known nullable File signature.
        unsafe { optional_external(self, context, true) }
    }

    /// App-specific primary external cache path, if currently provided.
    /// # Safety
    /// context must be a live app-owned Context in this VM and current thread.
    pub unsafe fn app_external_cache_dir(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<PathBuf>, Error> {
        // SAFETY: caller guarantees Context and known nullable File signature.
        unsafe { optional_external(self, context, false) }
    }

    /// App-specific files paths across Android's current external volumes.
    /// Preserve the framework's order and unavailable (None) entries.
    /// # Safety
    /// context must be a live app-owned Context in this VM and current thread.
    pub unsafe fn app_external_files_dirs(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Vec<Option<PathBuf>>, Error> {
        // SAFETY: caller guarantees Context and known File[] signature.
        unsafe { external_paths(self, context, true) }
    }

    /// App-specific cache paths across current external volumes.
    /// # Safety
    /// context must be a live app-owned Context in this VM and current thread.
    pub unsafe fn app_external_cache_dirs(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Vec<Option<PathBuf>>, Error> {
        // SAFETY: caller guarantees Context and known File[] signature.
        unsafe { external_paths(self, context, false) }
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
    file_path(env, file, &file_class)
}

fn file_path(
    env: &Env<'_>,
    file: OwnedRef<'_, '_>,
    file_class: &LocalClass<'_, '_>,
) -> Result<PathBuf, Error> {
    // SAFETY: private callers obtain a live File through an exact descriptor.
    let path = unsafe {
        object_no_args(
            env,
            file.ptr,
            file_class,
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

/// Resolve the exact Context File/File[] getter, with null media type for
/// the files methods and no arguments for cache methods.
unsafe fn external_object<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
    files: bool,
    plural: bool,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/content/Context")?;
    let (name, signature) = match (files, plural) {
        (true, false) => (
            c"getExternalFilesDir",
            c"(Ljava/lang/String;)Ljava/io/File;",
        ),
        (false, false) => (c"getExternalCacheDir", c"()Ljava/io/File;"),
        (true, true) => (
            c"getExternalFilesDirs",
            c"(Ljava/lang/String;)[Ljava/io/File;",
        ),
        (false, true) => (c"getExternalCacheDirs", c"()[Ljava/io/File;"),
    };
    let id = method_id(
        env,
        &class,
        name,
        signature,
        "Context external directory method ID",
    )?;
    let table = env.ready_table()?;
    // SAFETY: exact object call and local deletion JNI slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue {
        object: core::ptr::null_mut(),
    }];
    let args_ptr = if files {
        args.as_ptr()
    } else {
        core::ptr::null()
    };
    // SAFETY: context is live; selected signature determines whether it
    // receives the nullable String argument or no arguments.
    let value = unsafe { call(env.ptr.as_ptr(), context.as_ptr(), id.as_ptr(), args_ptr) };
    env.owned_ref(value, delete, "Context external directory")
}

unsafe fn optional_external(
    env: &Env<'_>,
    context: NonNull<c_void>,
    files: bool,
) -> Result<Option<PathBuf>, Error> {
    // SAFETY: known nullable File result and live Context.
    match unsafe { external_object(env, context, files, false) } {
        Ok(file) => {
            let class = env.find_class(c"java/io/File")?;
            file_path(env, file, &class).map(Some)
        }
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

unsafe fn external_paths(
    env: &Env<'_>,
    context: NonNull<c_void>,
    files: bool,
) -> Result<Vec<Option<PathBuf>>, Error> {
    // SAFETY: Context's plural getters return File[].
    let array = unsafe { external_object(env, context, files, true) }?;
    let table = env.ready_table()?;
    // SAFETY: exact GetArrayLength, GetObjectArrayElement and DeleteLocalRef slots.
    let (len, get, delete) = unsafe {
        (
            addr_of!((*table).get_array_length).read(),
            addr_of!((*table).get_object_array_element).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let len = len.ok_or(Error::MissingFunction("GetArrayLength"))?;
    let get = get.ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: array is a live File[] returned by the exact API.
    let count = unsafe { len(env.ptr.as_ptr(), array.ptr.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let count = usize::try_from(count).map_err(|_| Error::InvalidDirectoryPath)?;
    let mut paths = Vec::with_capacity(count);
    let file_class = env.find_class(c"java/io/File")?;
    for index in 0..count {
        // SAFETY: index is less than the Java jint array length.
        let value = unsafe { get(env.ptr.as_ptr(), array.ptr.as_ptr(), index as i32) };
        match env.owned_ref(value, delete, "GetObjectArrayElement") {
            Ok(file) => paths.push(Some(file_path(env, file, &file_class)?)),
            Err(Error::NullResult(_)) => paths.push(None),
            Err(error) => return Err(error),
        }
    }
    Ok(paths)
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
