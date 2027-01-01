//! Zero-copy public GPU import of an app-allocated AHardwareBuffer.
//! Does not obtain any display, camera, other-app, or externally owned buffer.
use super::{CurrentEgl, HardwareBuffer, NativeSyncFence};
use core::{
    cell::OnceCell,
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    ptr,
};
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};

type Handle = *mut c_void;
type Proc = unsafe extern "C" fn();
type GetNative = unsafe extern "C" fn(*const c_void) -> Handle;
type CreateImage = unsafe extern "C" fn(Handle, Handle, u32, Handle, *const i32) -> Handle;
type DestroyImage = unsafe extern "C" fn(Handle, Handle) -> u32;
type BindImage = unsafe extern "C" fn(u32, Handle);
type CreateSync = unsafe extern "C" fn(Handle, u32, *const i32) -> Handle;
type DestroySync = unsafe extern "C" fn(Handle, Handle) -> u32;
type DupFence = unsafe extern "C" fn(Handle, Handle) -> i32;
type WaitSync = unsafe extern "C" fn(Handle, Handle, i32) -> i32;
const EGL_SYNC_NATIVE_FENCE_ANDROID: u32 = 0x3144;
const EGL_SYNC_NATIVE_FENCE_FD_ANDROID: i32 = 0x3145;

const EGL_EXTENSIONS: i32 = 0x3055;
const EGL_NATIVE_BUFFER_ANDROID: u32 = 0x3140;
const EGL_IMAGE_PRESERVED_KHR: i32 = 0x30d2;
const EGL_NONE: i32 = 0x3038;
const GL_EXTENSIONS: u32 = 0x1f03;
const GL_TEXTURE_2D: u32 = 0x0de1;
const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_NEAREST: i32 = 0x2600;
const GL_CLAMP_TO_EDGE: i32 = 0x812f;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetProcAddress(name: *const c_char) -> Option<Proc>;
    fn eglQueryString(display: Handle, name: i32) -> *const c_char;
    fn eglGetError() -> i32;
    fn eglGetCurrentContext() -> Handle;
}
#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glGetString(name: u32) -> *const u8;
    fn glGetError() -> u32;
    fn glGetIntegerv(name: u32, value: *mut i32);
    fn glGenTextures(count: i32, names: *mut u32);
    fn glBindTexture(target: u32, name: u32);
    fn glTexParameteri(target: u32, key: u32, value: i32);
    fn glDeleteTextures(count: i32, names: *const u32);
    fn glFinish();
    fn glFlush();
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EglImageError {
    DeviceUnsupported { requires: &'static str },
    InvalidBuffer,
    WrongContext,
    OutstandingTexture,
    DuplicateFence(Option<i32>),
    Egl { operation: &'static str, code: i32 },
    Gl { operation: &'static str, code: u32 },
}
impl core::fmt::Display for EglImageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device's EGL/GLES lacks {requires}; every Android 15 device is expected to have it, so report this device as unsupported"),
            Self::InvalidBuffer => f.write_str("Allocate the HardwareBuffer with GPU_SAMPLED_IMAGE usage so the GPU can import it"),
            Self::WrongContext => f.write_str("Make this EGL context current on the calling thread before the call"),
            Self::OutstandingTexture => f.write_str("Drop the previous imported hardware texture before importing another one on this context"),
            Self::DuplicateFence(Some(code)) => write!(f, "Duplicating the sync fence fd failed (errno {code}); close unused fds and retry"),
            Self::DuplicateFence(None) => f.write_str("Duplicating the sync fence fd failed; close unused fds and retry"),
            Self::Egl { operation, code } => write!(f, "{operation} failed with EGL error 0x{code:04x}; check that the display, context and buffer are still valid"),
            Self::Gl { operation, code } => write!(f, "{operation} failed with GL error 0x{code:04x}; check that this context is current and the texture is still bound"),
        }
    }
}
impl std::error::Error for EglImageError {}
fn egl_error(operation: &'static str) -> EglImageError {
    EglImageError::Egl {
        operation,
        code: unsafe { eglGetError() },
    }
}
fn gl_check(operation: &'static str) -> Result<(), EglImageError> {
    let code = unsafe { glGetError() };
    if code == 0 {
        Ok(())
    } else {
        Err(EglImageError::Gl { operation, code })
    }
}
fn extension(list: &[u8], name: &[u8]) -> bool {
    list.split(|x| *x == b' ').any(|x| x == name)
}

fn extension_mask(list: &[u8], required: u8, classify: impl Fn(&[u8]) -> u8) -> bool {
    let mut seen = 0;
    for token in list.split(|byte| *byte == b' ') {
        seen |= classify(token);
        if seen & required == required {
            return true;
        }
    }
    false
}

fn fence_extensions(list: &[u8], wait: bool) -> bool {
    let required = if wait { 0b111 } else { 0b011 };
    extension_mask(list, required, |token| match token {
        b"EGL_ANDROID_native_fence_sync" => 0b001,
        b"EGL_KHR_fence_sync" => 0b010,
        b"EGL_KHR_wait_sync" => 0b100,
        _ => 0,
    })
}

fn image_extensions(list: &[u8]) -> bool {
    extension_mask(list, 0b111, |token| match token {
        b"EGL_ANDROID_get_native_client_buffer" => 0b001,
        b"EGL_ANDROID_image_native_buffer" => 0b010,
        b"EGL_KHR_image_base" => 0b100,
        _ => 0,
    })
}

fn proc(name: &'static CStr) -> Result<Proc, EglImageError> {
    unsafe { eglGetProcAddress(name.as_ptr()) }.ok_or(EglImageError::DeviceUnsupported {
        requires: name.to_str().unwrap_or("an EGL extension function"),
    })
}
struct SyncGuard {
    display: Handle,
    sync: Handle,
    destroy: DestroySync,
}
impl Drop for SyncGuard {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.display, self.sync);
        }
    }
}

// This typed fence comes from an app graphics API or checked sync-file
// adoption. Only a new duplicate is transferred to EGL; the caller retains
// its original reference.
fn enqueue_sync_wait(
    display: Handle,
    context: Handle,
    fence: &NativeSyncFence,
    cache: &OnceCell<WaitFenceApi>,
) -> Result<(), EglImageError> {
    if context.is_null() || unsafe { eglGetCurrentContext() } != context {
        return Err(EglImageError::WrongContext);
    }
    let egl = unsafe { eglQueryString(display, EGL_EXTENSIONS) };
    let gl = unsafe { glGetString(GL_EXTENSIONS) };
    if egl.is_null() || gl.is_null() {
        return Err(EglImageError::DeviceUnsupported { requires: "EGL_ANDROID_native_fence_sync, EGL_KHR_fence_sync, EGL_KHR_wait_sync and GL_OES_EGL_sync" });
    }
    let egl = unsafe { CStr::from_ptr(egl) }.to_bytes();
    let gl = unsafe { CStr::from_ptr(gl.cast()) }.to_bytes();
    if !fence_extensions(egl, true)
        || !extension(gl, b"GL_OES_EGL_sync")
    {
        return Err(EglImageError::DeviceUnsupported { requires: "EGL_ANDROID_native_fence_sync, EGL_KHR_fence_sync, EGL_KHR_wait_sync and GL_OES_EGL_sync" });
    }
    // Khronos EGL 1.5: a function pointer is not itself proof of extension
    // support. Keep all context/extension checks above on every call, and
    // reuse only the exact successful entry points under this owner.
    let WaitFenceApi { create, destroy, wait } = extension_api_cached(cache, || {
        Ok::<_, EglImageError>(WaitFenceApi {
            create: unsafe { core::mem::transmute::<Proc, CreateSync>(proc(c"eglCreateSyncKHR")?) },
            destroy: unsafe { core::mem::transmute::<Proc, DestroySync>(proc(c"eglDestroySyncKHR")?) },
            wait: unsafe { core::mem::transmute::<Proc, WaitSync>(proc(c"eglWaitSyncKHR")?) },
        })
    })?;
    let fd = fence
        .try_clone()
        .map_err(|e| EglImageError::DuplicateFence(e.raw_os_error()))?;
    // The Android extension transfers descriptor ownership on the EGL call.
    // No Rust owner closes this duplicate afterward, including on EGL error.
    let attributes = [
        EGL_SYNC_NATIVE_FENCE_FD_ANDROID,
        fd.into_fd().into_raw_fd(),
        EGL_NONE,
    ];
    let sync = unsafe { create(display, EGL_SYNC_NATIVE_FENCE_ANDROID, attributes.as_ptr()) };
    if sync.is_null() {
        return Err(egl_error("eglCreateSyncKHR (import fence)"));
    }
    let _sync = SyncGuard {
        display,
        sync,
        destroy,
    };
    // KHR_wait_sync queues a server wait with flags zero, not a client wait.
    // The server retains the synchronization required by the queued command.
    if unsafe { wait(display, sync, 0) } != 1 {
        return Err(egl_error("eglWaitSyncKHR"));
    }
    Ok(())
}

// Resolve a fixed API table only on success. The caches never outlive
// the context or texture owner; failed entry queries remain retryable.
fn extension_api_cached<T: Copy, E>(
    cache: &OnceCell<T>,
    resolve: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(&value) = cache.get() {
        return Ok(value);
    }
    let value = resolve()?;
    let _ = cache.set(value);
    Ok(value)
}

#[derive(Clone, Copy)]
pub(super) struct ImageImportApi {
    get_native: GetNative,
    create: CreateImage,
    destroy: DestroyImage,
    bind_image: BindImage,
}

#[derive(Clone, Copy)]
pub(super) struct WaitFenceApi {
    create: CreateSync,
    destroy: DestroySync,
    wait: WaitSync,
}

#[derive(Clone, Copy)]
struct CompletionFenceApi {
    create: CreateSync,
    destroy: DestroySync,
    dup: DupFence,
}
struct Image {
    display: Handle,
    raw: Handle,
    destroy: DestroyImage,
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.display, self.raw);
        }
    }
}
pub(super) struct TextureOwner {
    image: Image,
    context: Handle,
    texture: u32,
    completion_api: OnceCell<CompletionFenceApi>,
    wait_api: OnceCell<WaitFenceApi>,
}
impl TextureOwner {
    fn completion_api(&self) -> Result<CompletionFenceApi, EglImageError> {
        extension_api_cached(&self.completion_api, || {
            let display = self.image.display;
            let extensions = unsafe { eglQueryString(display, EGL_EXTENSIONS) };
            if extensions.is_null() {
                return Err(EglImageError::DeviceUnsupported { requires: "EGL_ANDROID_native_fence_sync and EGL_KHR_fence_sync" });
            }
            let extensions = unsafe { CStr::from_ptr(extensions) }.to_bytes();
            if !fence_extensions(extensions, false)
            {
                return Err(EglImageError::DeviceUnsupported { requires: "EGL_ANDROID_native_fence_sync and EGL_KHR_fence_sync" });
            }
            // SAFETY: fixed Khronos signatures for this initialized display.
            let create =
                unsafe { core::mem::transmute::<Proc, CreateSync>(proc(c"eglCreateSyncKHR")?) };
            let destroy =
                unsafe { core::mem::transmute::<Proc, DestroySync>(proc(c"eglDestroySyncKHR")?) };
            let dup =
                unsafe { core::mem::transmute::<Proc, DupFence>(proc(c"eglDupNativeFenceFDANDROID")?) };
            Ok(CompletionFenceApi { create, destroy, dup })
        })
    }
}
impl Drop for TextureOwner {
    fn drop(&mut self) {
        // A GL texture name is scoped to the current context's share group.
        // Never delete it in a different context. Image then drops on its display.
        if unsafe { eglGetCurrentContext() } == self.context {
            unsafe { glDeleteTextures(1, &self.texture) };
        }
    }
}

/// An EGLImage-backed GLES2 texture in this app's current context. Retains
/// exclusive Rust borrows of the original buffer and the bound context.
/// Externally submitted GPU operations still require explicit synchronization.
pub struct EglHardwareTexture<'current, 'buffer> {
    owner: &'current mut Option<TextureOwner>,
    _buffer: PhantomData<&'buffer mut HardwareBuffer>,
}
impl CurrentEgl<'_, '_, '_> {
    /// Release an import whose borrow guard was forgotten. A live guard
    /// prevents this exclusive call. This does not wait for GPU completion.
    pub fn reclaim_unclaimed_texture(&mut self) -> Result<bool, EglImageError> {
        let (_, context, _) = self.raw_handles();
        if unsafe { eglGetCurrentContext() } != context {
            return Err(EglImageError::WrongContext);
        }
        Ok(self.hardware_texture_slot().take().is_some())
    }

    /// Enqueue a GPU-side dependency on the current app GLES context.
    /// The caller's typed fence is retained. No client-side wait is issued;
    /// the app still coordinates the actual resources that the fence guards.
    pub fn enqueue_sync_wait(&mut self, fence: &NativeSyncFence) -> Result<(), EglImageError> {
        let (display, context, _) = self.raw_handles();
        enqueue_sync_wait(display, context, fence, self.sync_wait_api_cache())
    }

    /// Check advertised public EGL and GLES extension availability for this
    /// current context, without allocating or importing any buffer.
    pub fn supports_hardware_texture(&self) -> Result<bool, EglImageError> {
        let (display, context, _) = self.raw_handles();
        if unsafe { eglGetCurrentContext() } != context {
            return Err(EglImageError::WrongContext);
        }
        let egl_extensions = unsafe { eglQueryString(display, EGL_EXTENSIONS) };
        let gl_extensions = unsafe { glGetString(GL_EXTENSIONS) };
        if egl_extensions.is_null() || gl_extensions.is_null() {
            return Ok(false);
        }
        let egl_extensions = unsafe { CStr::from_ptr(egl_extensions) }.to_bytes();
        let gl_extensions = unsafe { CStr::from_ptr(gl_extensions.cast()) }.to_bytes();
        Ok(
            image_extensions(egl_extensions)
                && extension(gl_extensions, b"GL_OES_EGL_image"),
        )
    }

    /// Import an application-owned sampled HardwareBuffer without copying
    /// its contents. Requires all public extension tokens and procedures.
    /// # Safety
    /// Caller has exclusive CPU/GPU producer ownership and has completed
    /// every previous native write/fence. Do not externally rebind/destroy
    /// this context, texture, image, or buffer while the guard is held.
    pub unsafe fn import_hardware_texture<'current, 'buffer>(
        &'current mut self,
        buffer: &'buffer mut HardwareBuffer,
    ) -> Result<EglHardwareTexture<'current, 'buffer>, EglImageError> {
        let (display, context, _) = self.raw_handles();
        if unsafe { eglGetCurrentContext() } != context {
            return Err(EglImageError::WrongContext);
        }
        if self.hardware_texture_slot().is_some() {
            return Err(EglImageError::OutstandingTexture);
        }
        if !buffer.gpu_importable() {
            return Err(EglImageError::InvalidBuffer);
        }
        if !self.supports_hardware_texture()? {
            return Err(EglImageError::DeviceUnsupported {
                requires: "EGL_ANDROID_get_native_client_buffer, EGL_ANDROID_image_native_buffer, EGL_KHR_image_base and GL_OES_EGL_image",
            });
        }
        // As with wait imports, check current context and advertised
        // extensions above on every call. Reuse only the successful exact
        // public Khronos entry points under the owned context.
        let ImageImportApi { get_native, create, destroy, bind_image } =
            extension_api_cached(self.image_import_api_cache(), || {
                Ok::<_, EglImageError>(ImageImportApi {
                    get_native: unsafe { core::mem::transmute::<Proc, GetNative>(proc(c"eglGetNativeClientBufferANDROID")?) },
                    create: unsafe { core::mem::transmute::<Proc, CreateImage>(proc(c"eglCreateImageKHR")?) },
                    destroy: unsafe { core::mem::transmute::<Proc, DestroyImage>(proc(c"eglDestroyImageKHR")?) },
                    bind_image: unsafe { core::mem::transmute::<Proc, BindImage>(proc(c"glEGLImageTargetTexture2DOES")?) },
                })
            })?;
        let native = unsafe { get_native(buffer.as_raw().as_ptr().cast_const()) };
        if native.is_null() {
            return Err(egl_error("eglGetNativeClientBufferANDROID"));
        }
        let attrs = [EGL_IMAGE_PRESERVED_KHR, 1, EGL_NONE];
        let raw = unsafe {
            create(
                display,
                ptr::null_mut(),
                EGL_NATIVE_BUFFER_ANDROID,
                native,
                attrs.as_ptr(),
            )
        };
        if raw.is_null() {
            return Err(egl_error("eglCreateImageKHR"));
        }
        let image = Image {
            display,
            raw,
            destroy,
        };
        gl_check("existing GL error")?;
        let mut previous = 0;
        unsafe {
            glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut previous);
        }
        gl_check("glGetIntegerv texture binding")?;
        let mut texture = 0;
        unsafe {
            glGenTextures(1, &mut texture);
        }
        if let Err(error) = gl_check("glGenTextures") {
            if texture != 0 {
                unsafe {
                    glDeleteTextures(1, &texture);
                }
            }
            return Err(error);
        }
        if texture == 0 {
            return Err(EglImageError::InvalidBuffer);
        }
        unsafe {
            glBindTexture(GL_TEXTURE_2D, texture);
            bind_image(GL_TEXTURE_2D, image.raw);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        }
        let result = gl_check("bind EGL image texture");
        unsafe {
            glBindTexture(GL_TEXTURE_2D, previous as u32);
        }
        let restore = gl_check("restore previous GL binding");
        if let Err(error) = result.and(restore) {
            unsafe {
                glDeleteTextures(1, &texture);
            }
            return Err(error);
        }
        let owner = self.hardware_texture_slot();
        *owner = Some(TextureOwner {
            image, context, texture, completion_api: OnceCell::new(), wait_api: OnceCell::new(),
        });
        Ok(EglHardwareTexture {
            owner,
            _buffer: PhantomData,
        })
    }
}
impl EglHardwareTexture<'_, '_> {
    fn owner(&self) -> &TextureOwner {
        self.owner.as_ref().expect("live EGL texture guard")
    }

    pub fn texture_name(&self) -> u32 {
        self.owner().texture
    }
    /// Borrow the image handle; do not destroy or import it elsewhere without
    /// implementing the corresponding ownership and synchronization protocol.
    pub fn image_handle(&self) -> *mut c_void {
        self.owner().image.raw
    }
    /// Export a newly duplicated native completion-fence FD, without
    /// blocking the rendering thread. The caller owns it and can integrate
    /// it into its own Looper before CPU access. No external FD is imported.
    pub fn completion_fence(&mut self) -> Result<OwnedFd, EglImageError> {
        if unsafe { eglGetCurrentContext() } != self.owner().context {
            return Err(EglImageError::WrongContext);
        }
        let display = self.owner().image.display;
        let CompletionFenceApi { create, destroy, dup } = self.owner().completion_api()?;
        gl_check("existing GL error")?;
        // EGL_NONE uses the default no-input-fence attribute. A following
        // client flush materializes the new native fence for duplication.
        let sync = unsafe { create(display, EGL_SYNC_NATIVE_FENCE_ANDROID, [EGL_NONE].as_ptr()) };
        if sync.is_null() {
            return Err(egl_error("eglCreateSyncKHR"));
        }
        let _guard = SyncGuard {
            display,
            sync,
            destroy,
        };
        unsafe {
            glFlush();
        }
        gl_check("glFlush native fence")?;
        let fd = unsafe { dup(display, sync) };
        if fd < 0 {
            return Err(egl_error("eglDupNativeFenceFDANDROID"));
        }
        // SAFETY: extension transfers ownership of the newly duplicated fd.
        // Destruction of the original EGLSync does not close this duplicate.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
    /// Create a typed, app-owned native GPU completion fence that can be
    /// queried for successful signal independently of readiness.
    pub fn completion_sync_fence(&mut self) -> Result<super::NativeSyncFence, EglImageError> {
        self.completion_fence()
            .map(super::NativeSyncFence::from_native_owned)
    }

    /// Enqueue an app-owned fence dependency on this texture's bound GLES
    /// context. Later GPU commands observe it without a CPU fence wait.
    pub fn enqueue_sync_wait(&mut self, fence: &NativeSyncFence) -> Result<(), EglImageError> {
        let owner = self.owner();
        enqueue_sync_wait(owner.image.display, owner.context, fence, &owner.wait_api)
    }

    /// Explicit synchronous GPU completion for CPU handoff. No implicit
    /// per-frame stall; applications should prefer native fences where useful.
    pub fn finish_gpu(&mut self) -> Result<(), EglImageError> {
        if unsafe { eglGetCurrentContext() } != self.owner().context {
            return Err(EglImageError::WrongContext);
        }
        unsafe {
            glFinish();
        }
        gl_check("glFinish")
    }
}
impl Drop for EglHardwareTexture<'_, '_> {
    fn drop(&mut self) {
        drop(self.owner.take());
    }
}

#[cfg(test)]
#[test]
fn completion_fence_api_retries_failures_and_reuses_complete_tuple_per_texture() {
    use core::cell::Cell;
    let cache = OnceCell::new();
    let queries = Cell::new(0);
    let resolves = Cell::new(0);
    let attempt = |entries: usize| {
        extension_api_cached(&cache, || {
            queries.set(queries.get()+1);
            if entries==0 { return Err("extension"); }
            for _ in 0..entries { resolves.set(resolves.get()+1); }
            if entries<3 { return Err("entry"); }
            Ok((1,2,3))
        })
    };
    assert_eq!(attempt(0), Err("extension"));
    assert_eq!(attempt(2), Err("entry"));
    assert!(cache.get().is_none());
    for _ in 0..1_000 {
        assert_eq!(attempt(3), Ok((1,2,3)));
    }
    assert_eq!((queries.get(),resolves.get()),(3,5));
    let second = OnceCell::new();
    assert_eq!(extension_api_cached(&second, || Ok::<_,()>( (4,5,6) )),Ok((4,5,6)));
    assert_eq!(extension_api_cached(&cache, || Err::<(i32,i32,i32),_>("unused")),Ok((1,2,3)));
}

#[cfg(test)]
#[test]
fn required_egl_extension_masks_keep_exact_token_semantics() {
    let tokens = [b"".as_slice(), b"EGL_ANDROID_native_fence_sync", b"EGL_KHR_fence_sync", b"EGL_KHR_wait_sync",
        b"EGL_ANDROID_get_native_client_buffer", b"EGL_ANDROID_image_native_buffer", b"EGL_KHR_image_base",
        b"EGL_KHR_wait_sync_extra", b"EGL_KHR_fence_sync\t", b"egl_KHR_image_base", b"\xff"];
    for a in tokens {
        for b in tokens {
            for c in tokens {
                for d in tokens {
                    let list = [a, b, c, d].join(&b' ');
                    let export = extension(&list, b"EGL_ANDROID_native_fence_sync") && extension(&list, b"EGL_KHR_fence_sync");
                    assert_eq!(fence_extensions(&list, false), export);
                    assert_eq!(fence_extensions(&list, true), export && extension(&list, b"EGL_KHR_wait_sync"));
                    assert_eq!(image_extensions(&list), extension(&list, b"EGL_ANDROID_get_native_client_buffer")
                        && extension(&list, b"EGL_ANDROID_image_native_buffer") && extension(&list, b"EGL_KHR_image_base"));
                }
            }
        }
    }
}
