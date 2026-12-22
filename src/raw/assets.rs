//! Read-only APK asset access; direct Android NDK, no third-party bridge.
fn valid_path(path: &str, directory: bool) -> bool {
    if path.is_empty() {
        return directory;
    }
    !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && !matches!(part, "." | ".."))
}

#[cfg(target_os = "android")]
mod platform {
    use super::super::super::{Env, Error, OwnedRef, RawEnv};
    use super::super::calls::object_no_args;
    use super::valid_path;
    use core::{
        ffi::{c_char, c_void, CStr},
        marker::PhantomData,
        ptr::NonNull,
    };
    use std::{
        ffi::CString,
        io::{self, Read, Seek, SeekFrom},
        rc::Rc,
    };

    // Public Android NDK <android/asset_manager.h> and asset_manager_jni.h.
    #[link(name = "android")]
    extern "C" {
        fn AAssetManager_fromJava(env: *mut RawEnv, asset_manager: *mut c_void) -> *mut c_void;
        fn AAssetManager_open(
            manager: *mut c_void,
            filename: *const c_char,
            mode: i32,
        ) -> *mut c_void;
        fn AAssetManager_openDir(manager: *mut c_void, dirname: *const c_char) -> *mut c_void;
        fn AAssetDir_getNextFileName(dir: *mut c_void) -> *const c_char;
        fn AAssetDir_close(dir: *mut c_void);
        fn AAsset_read(asset: *mut c_void, buffer: *mut c_void, count: usize) -> i32;
        fn AAsset_seek64(asset: *mut c_void, offset: i64, whence: i32) -> i64;
        fn AAsset_getLength64(asset: *mut c_void) -> i64;
        fn AAsset_close(asset: *mut c_void);
    }

    /// Android access-pattern hints; Stream is the normal default.
    #[repr(i32)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum AssetMode {
        Unknown = 0,
        Random = 1,
        Streaming = 2,
        Buffer = 3,
    }

    /// AssetManager whose Java owner is held in this exact JNI frame.
    /// An opened asset/dir borrows this guard, so it must close first.
    pub struct AppAssets<'env, 'thread> {
        _java: OwnedRef<'env, 'thread>,
        native: NonNull<c_void>,
    }

    /// Open read-only APK asset. Not shared across threads; close on Drop.
    pub struct AppAsset<'manager> {
        native: NonNull<c_void>,
        _manager: PhantomData<&'manager ()>,
        _thread: PhantomData<Rc<()>>,
    }

    /// Iterator over names in an APK asset directory. Names are copied
    /// before the underlying NDK iterator advances.
    pub struct AppAssetDir<'manager> {
        native: NonNull<c_void>,
        _manager: PhantomData<&'manager ()>,
        _thread: PhantomData<Rc<()>>,
    }

    impl<'thread> Env<'thread> {
        /// Obtain the app's packaged asset manager, retaining its Java owner
        /// locally for all uses of the native manager and its children.
        /// # Safety
        /// Context is a live app-owned Android Context in this VM, usable
        /// on the current JNI thread through this call.
        pub unsafe fn app_assets(
            &self,
            context: NonNull<c_void>,
        ) -> Result<AppAssets<'_, 'thread>, Error> {
            let class = self.find_class(c"android/content/Context")?;
            // SAFETY: caller supplies a live Context and exact AssetManager getter.
            let java = unsafe {
                object_no_args(
                    self,
                    context,
                    &class,
                    c"getAssets",
                    c"()Landroid/content/res/AssetManager;",
                    "Context.getAssets",
                )
            }?;
            // SAFETY: NDK receives a live JNIEnv and a Java AssetManager.
            // The local ref is kept by AppAssets, per NDK's lifetime contract.
            let native = unsafe { AAssetManager_fromJava(self.ptr.as_ptr(), java.ptr.as_ptr()) };
            let native = self.checked_pointer(native, "AAssetManager_fromJava")?;
            Ok(AppAssets {
                _java: java,
                native,
            })
        }
    }

    fn name(path: &str, directory: bool) -> io::Result<CString> {
        if !valid_path(path, directory) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a relative APK asset path",
            ));
        }
        CString::new(path)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid asset name"))
    }

    impl AppAssets<'_, '_> {
        pub fn open(&self, path: &str) -> io::Result<AppAsset<'_>> {
            self.open_with_mode(path, AssetMode::Streaming)
        }

        pub fn open_with_mode(&self, path: &str, mode: AssetMode) -> io::Result<AppAsset<'_>> {
            let path = name(path, false)?;
            // SAFETY: native manager remains valid through its held Java
            // owner; path is a live relative C string.
            let native =
                unsafe { AAssetManager_open(self.native.as_ptr(), path.as_ptr(), mode as i32) };
            let native = NonNull::new(native).ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "APK asset could not be opened")
            })?;
            Ok(AppAsset {
                native,
                _manager: PhantomData,
                _thread: PhantomData,
            })
        }

        /// Iterate filenames directly in an asset directory (empty string = root).
        pub fn open_dir(&self, path: &str) -> io::Result<AppAssetDir<'_>> {
            let path = name(path, true)?;
            // SAFETY: held manager and valid C string.
            let native = unsafe { AAssetManager_openDir(self.native.as_ptr(), path.as_ptr()) };
            let native = NonNull::new(native).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "APK asset directory could not be opened",
                )
            })?;
            Ok(AppAssetDir {
                native,
                _manager: PhantomData,
                _thread: PhantomData,
            })
        }
    }

    impl AppAsset<'_> {
        pub fn len(&self) -> io::Result<u64> {
            // SAFETY: this guard owns the live asset.
            u64::try_from(unsafe { AAsset_getLength64(self.native.as_ptr()) })
                .map_err(|_| io::Error::other("invalid APK asset length"))
        }

        pub fn is_empty(&self) -> io::Result<bool> {
            self.len().map(|length| length == 0)
        }
    }

    impl Read for AppAsset<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if buffer.is_empty() {
                return Ok(0);
            }
            let count = buffer.len().min(i32::MAX as usize);
            // SAFETY: exclusive access to the native asset, writable buffer
            // of at least count bytes, count within the NDK int return range.
            let result =
                unsafe { AAsset_read(self.native.as_ptr(), buffer.as_mut_ptr().cast(), count) };
            if result < 0 || result as usize > count {
                Err(io::Error::other("APK asset read failed"))
            } else {
                Ok(result as usize)
            }
        }
    }

    impl Seek for AppAsset<'_> {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            let (offset, whence) = match position {
                SeekFrom::Start(n) => (
                    i64::try_from(n).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidInput, "asset offset exceeds i64")
                    })?,
                    0,
                ),
                SeekFrom::Current(n) => (n, 1),
                SeekFrom::End(n) => (n, 2),
            };
            // SAFETY: exclusive live asset, whence as specified by NDK stdio.
            let result = unsafe { AAsset_seek64(self.native.as_ptr(), offset, whence) };
            u64::try_from(result).map_err(|_| io::Error::other("APK asset seek failed"))
        }
    }

    impl Drop for AppAsset<'_> {
        fn drop(&mut self) {
            // SAFETY: sole owner closes asset before the borrowed manager drops.
            unsafe { AAsset_close(self.native.as_ptr()) };
        }
    }

    impl Iterator for AppAssetDir<'_> {
        type Item = io::Result<String>;
        fn next(&mut self) -> Option<Self::Item> {
            // SAFETY: exclusive iterator; result lives until next operation
            // or close, so copy to owned String before returning.
            let ptr = unsafe { AAssetDir_getNextFileName(self.native.as_ptr()) };
            if ptr.is_null() {
                return None;
            }
            Some(
                unsafe { CStr::from_ptr(ptr) }
                    .to_str()
                    .map(str::to_owned)
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 APK asset name")
                    }),
            )
        }
    }

    impl Drop for AppAssetDir<'_> {
        fn drop(&mut self) {
            // SAFETY: sole owner closes iterator before manager drops.
            unsafe { AAssetDir_close(self.native.as_ptr()) };
        }
    }
}

#[cfg(target_os = "android")]
pub use platform::{AppAsset, AppAssetDir, AppAssets, AssetMode};

#[cfg(test)]
mod tests {
    use super::valid_path;
    #[test]
    fn asset_names_stay_relative() {
        assert!(valid_path("", true));
        for good in ["file.txt", "nested/文件", "a/b/c"] {
            assert!(valid_path(good, false));
        }
        for bad in [
            "", "/a", "../a", "a/../b", "./a", "a//b", "a/", "a\\b", "a\0b",
        ] {
            assert!(!valid_path(bad, false));
        }
    }
}
