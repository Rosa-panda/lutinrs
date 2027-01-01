//! Lifetime-bound producer of an app-owned Java SurfaceTexture.
use super::super::{Env, Error, OwnedRef, RawEnv};
use crate::native::{lookup_native_symbol, NativeWindow};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};
use std::sync::OnceLock;
#[repr(C)]
struct Texture {
    _opaque: [u8; 0],
}
type Convert = unsafe extern "C" fn(*mut RawEnv, *mut c_void) -> *mut Texture;
type Release = unsafe extern "C" fn(*mut Texture);
type AcquireWindow = unsafe extern "C" fn(*mut Texture) -> *mut c_void;
struct Api {
    convert: Convert,
    release: Release,
    acquire: AcquireWindow,
}

fn api() -> Result<&'static Api, Error> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let lib = c"libandroid.so";
        let convert = lookup_native_symbol(lib, c"ASurfaceTexture_fromSurfaceTexture")?;
        let release = lookup_native_symbol(lib, c"ASurfaceTexture_release")?;
        let acquire = lookup_native_symbol(lib, c"ASurfaceTexture_acquireANativeWindow")?;
        // SAFETY: exact public API28 signatures, with process-lived symbols.
        Some(unsafe {
            Api {
                convert: core::mem::transmute::<*mut c_void, Convert>(convert.as_ptr()),
                release: core::mem::transmute::<*mut c_void, Release>(release.as_ptr()),
                acquire: core::mem::transmute::<*mut c_void, AcquireWindow>(acquire.as_ptr()),
            }
        })
    })
    .as_ref()
    .ok_or(Error::MissingFunction("NDK SurfaceTexture producer"))
}
struct NativeTexture {
    ptr: NonNull<Texture>,
    release: Release,
}
impl Drop for NativeTexture {
    fn drop(&mut self) {
        // SAFETY: the sole matching ASurfaceTexture reference; app's Java
        // object is still strongly held while this field is released.
        unsafe { (self.release)(self.ptr.as_ptr()) }
    }
}

/// Old name of [`SurfaceTexture`].
#[deprecated(note = "renamed to SurfaceTexture")]
pub type AppSurfaceTextureProducer<'env, 'thread> = SurfaceTexture<'env, 'thread>;

/// Native app producer tied to both the native SurfaceTexture and an owned
/// strong JNI reference to its Java consumer. Does not attach to an EGL
/// context, update/delete a texture, or acquire consumer frames.
#[doc(alias = "android.graphics.SurfaceTexture")]
#[doc(alias = "AppSurfaceTextureProducer")]
pub struct SurfaceTexture<'env, 'thread> {
    // Rust drops fields in declaration order: producer, native wrapper,
    // finally the strong Java reference.
    producer: NativeWindow,
    _native: NativeTexture,
    _java: OwnedRef<'env, 'thread>,
}
impl SurfaceTexture<'_, '_> {
    /// Borrow the native producer without extending its owner lifetime.
    pub fn window(&self) -> &NativeWindow {
        &self.producer
    }
}

impl<'thread> Env<'thread> {
    /// Open the producer of a Java SurfaceTexture explicitly owned by this
    /// app. Rust creates its own JNI, consumer and producer refs.
    /// Dropping this guard does not call SurfaceTexture.release() on Java.
    ///
    /// # Safety
    /// The source is a live strong JNI reference in this VM/frame. Keep its
    /// consumer active while this guard is used; serialize Java release or
    /// producer changes and prevent access by competing producers.
    pub unsafe fn open_app_surface_texture(
        &self,
        surface_texture: NonNull<c_void>,
    ) -> Result<SurfaceTexture<'_, 'thread>, Error> {
        let api = api()?;
        let table = self.ready_table()?;
        let class = self.find_class(c"android/graphics/SurfaceTexture")?;
        if !unsafe { class.is_instance(surface_texture)? } {
            return Err(Error::UnexpectedJavaType("SurfaceTexture"));
        }
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let raw_java = unsafe { new(self.ptr.as_ptr(), surface_texture.as_ptr()) };
        let java = self.owned_ref(raw_java, delete, "SurfaceTexture strong owner")?;
        // SAFETY: correctly typed local owner retained through all native use.
        let raw = unsafe { (api.convert)(self.ptr.as_ptr(), java.ptr.as_ptr()) };
        let native = NonNull::new(raw).map(|ptr| NativeTexture {
            ptr,
            release: api.release,
        });
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let native = native.ok_or(Error::NullResult("ASurfaceTexture_fromSurfaceTexture"))?;
        // SAFETY: Android returns one acquired producer reference, dropped
        // separately from the SurfaceTexture wrapper and Java owner.
        let window = NonNull::new(unsafe { (api.acquire)(native.ptr.as_ptr()) })
            .ok_or(Error::NullResult("ASurfaceTexture_acquireANativeWindow"))?;
        Ok(SurfaceTexture {
            producer: unsafe { NativeWindow::adopt_owned(window) },
            _native: native,
            _java: java,
        })
    }
}
