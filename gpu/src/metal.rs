//! Metal system-framework backend. All Objective-C handles are private.
use crate::{GpuError, GraphicsDeviceInfo, LoaderInfo};
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
use crate::Backend;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod native {
    use crate::{Backend, GpuError, GraphicsDeviceInfo, LoaderInfo, TRIANGLE_METAL_SOURCE};
    use std::ffi::{CString, c_char, c_void};
    use std::ptr::{self, NonNull};

    type Object = *mut c_void;
    type Sel = *mut c_void;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Object;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
    }

    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" { fn MTLCreateSystemDefaultDevice() -> Object; }
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {}

    // Exact function-pointer signatures are essential for ObjC ABI, especially
    // by-value structures on Apple Silicon. Only fixed selectors below exist.
    macro_rules! send {
        ($object:expr, $selector:literal, $result:ty $(, $arg_ty:ty => $arg:expr)*) => {{
            // SAFETY: fixed NUL-terminated selector string.
            let selector = unsafe { sel_registerName($selector.as_ptr()) };
            // SAFETY: Objective-C dispatch is called using the exact native
            // method signature for this fixed selector.
            let method = unsafe { std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(Object, Sel $(, $arg_ty)*) -> $result>(objc_msgSend) };
            // SAFETY: receiver is a live object of the expected interface.
            unsafe { method($object, selector $(, $arg)*) }
        }};
    }

    fn object(raw: Object, name: &'static str) -> Result<NonNull<c_void>, GpuError> {
        NonNull::new(raw).ok_or(GpuError::InvalidNativeHandle(name))
    }

    struct Owned(NonNull<c_void>);
    impl Owned {
        fn new(raw: Object, name: &'static str) -> Result<Self, GpuError> { object(raw, name).map(Self) }
        fn ptr(&self) -> Object { self.0.as_ptr() }
    }
    impl Drop for Owned {
        fn drop(&mut self) { send!(self.ptr(), c"release", ()); }
    }

    struct Pool(NonNull<c_void>);
    impl Pool {
        fn new() -> Result<Self, GpuError> {
            // SAFETY: Foundation exposes NSAutoreleasePool with this fixed class name.
            let class = object(unsafe { objc_getClass(c"NSAutoreleasePool".as_ptr()) }, "NSAutoreleasePool")?;
            let allocated = object(send!(class.as_ptr(), c"alloc", Object), "NSAutoreleasePool alloc")?;
            object(send!(allocated.as_ptr(), c"init", Object), "NSAutoreleasePool init").map(Self)
        }
    }
    impl Drop for Pool {
        fn drop(&mut self) { send!(self.0.as_ptr(), c"drain", ()); }
    }

    fn device() -> Result<Owned, GpuError> {
        // SAFETY: Apple system creates the default Metal device, or returns nil.
        // The Create result is owned and released before the pool drains.
        let ptr = unsafe { MTLCreateSystemDefaultDevice() };
        NonNull::new(ptr).map(Owned).ok_or(GpuError::LoaderUnavailable(Backend::Metal))
    }

    fn queue(device: &Owned) -> Result<Owned, GpuError> {
        Owned::new(send!(device.ptr(), c"newCommandQueue", Object), "newCommandQueue")
    }

    pub(super) fn loader() -> Result<LoaderInfo, GpuError> {
        let _pool = Pool::new()?;
        let _device = device()?;
        // Metal exposes feature families, not a Vulkan-style loader version.
        Ok(LoaderInfo { backend: Backend::Metal, api_version: None })
    }

    fn device_info() -> GraphicsDeviceInfo {
        GraphicsDeviceInfo { backend: Backend::Metal, graphics_queue_family: None }
    }

    pub(super) fn graphics_device() -> Result<GraphicsDeviceInfo, GpuError> {
        let _pool = Pool::new()?;
        let device = device()?;
        let _queue = queue(&device)?;
        Ok(device_info())
    }

    const STORAGE_SHARED: usize = 0;
    const STORAGE_PRIVATE: usize = 2;
    const RGBA8_UNORM: usize = 70;
    const RENDER_TARGET: usize = 4;
    const LOAD_CLEAR: usize = 2;
    const STORE: usize = 1;
    const STATUS_COMPLETED: usize = 4;
    const WIDTH: usize = 8;
    const HEIGHT: usize = 8;
    const ROW_BYTES: usize = WIDTH * 4;
    const PADDED_ROW: usize = 256;
    const READBACK_BYTES: usize = PADDED_ROW * HEIGHT;

    fn new_buffer(device: &Owned, size: usize) -> Result<Owned, GpuError> {
        Owned::new(send!(device.ptr(), c"newBufferWithLength:options:", Object,
            usize => size, usize => STORAGE_SHARED), "newBufferWithLength:options:")
    }

    pub(super) fn buffer_roundtrip(bytes: &[u8]) -> Result<GraphicsDeviceInfo, GpuError> {
        let _pool = Pool::new()?;
        let device = device()?;
        let _queue = queue(&device)?;
        let buffer = new_buffer(&device, bytes.len())?;
        let contents = object(send!(buffer.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
        // SAFETY: owned shared buffer is at least bytes.len() and unused by GPU.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), contents.as_ptr(), bytes.len()) };
        // SAFETY: initialized above with no concurrent access.
        let copied = unsafe { std::slice::from_raw_parts(contents.as_ptr(), bytes.len()) };
        if copied != bytes { return Err(GpuError::BufferRoundtripMismatch); }
        Ok(device_info())
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ClearColor { red: f64, green: f64, blue: f64, alpha: f64 }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Origin { x: usize, y: usize, z: usize }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size { width: usize, height: usize, depth: usize }

    fn class(name: &std::ffi::CStr, label: &'static str) -> Result<Object, GpuError> {
        // SAFETY: fixed class name, Foundation/Metal frameworks linked.
        object(unsafe { objc_getClass(name.as_ptr()) }, label).map(NonNull::as_ptr)
    }

    fn string(bytes: &std::ffi::CStr) -> Result<Object, GpuError> {
        let class = class(c"NSString", "NSString")?;
        object(send!(class, c"stringWithUTF8String:", Object, *const c_char => bytes.as_ptr()),
            "NSString stringWithUTF8String:").map(NonNull::as_ptr)
    }

    fn texture(device: &Owned) -> Result<Owned, GpuError> {
        let class = class(c"MTLTextureDescriptor", "MTLTextureDescriptor")?;
        let desc = object(send!(class, c"texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Object,
            usize => RGBA8_UNORM, usize => WIDTH, usize => HEIGHT, i8 => 0), "MTLTextureDescriptor")?;
        send!(desc.as_ptr(), c"setStorageMode:", (), usize => STORAGE_PRIVATE);
        send!(desc.as_ptr(), c"setUsage:", (), usize => RENDER_TARGET);
        Owned::new(send!(device.ptr(), c"newTextureWithDescriptor:", Object, Object => desc.as_ptr()),
            "newTextureWithDescriptor:")
    }

    fn color_attachment(descriptor: Object) -> Result<Object, GpuError> {
        let array = object(send!(descriptor, c"colorAttachments", Object), "colorAttachments")?;
        object(send!(array.as_ptr(), c"objectAtIndexedSubscript:", Object, usize => 0),
            "colorAttachments[0]").map(NonNull::as_ptr)
    }

    fn render_pass(texture: &Owned, triangle: bool) -> Result<Object, GpuError> {
        let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
        let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
        let attachment = color_attachment(pass.as_ptr())?;
        send!(attachment, c"setTexture:", (), Object => texture.ptr());
        send!(attachment, c"setLoadAction:", (), usize => LOAD_CLEAR);
        send!(attachment, c"setStoreAction:", (), usize => STORE);
        let color = if triangle { ClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 } }
            else { ClearColor { red: 1.0, green: 0.0, blue: 1.0, alpha: 1.0 } };
        send!(attachment, c"setClearColor:", (), ClearColor => color);
        Ok(pass.as_ptr())
    }

    fn pipeline(device: &Owned) -> Result<Owned, GpuError> {
        let source = CString::new(TRIANGLE_METAL_SOURCE).map_err(|_| GpuError::InvalidDescriptor("invalid fixed MSL source"))?;
        let source = string(&source)?;
        let mut error: Object = ptr::null_mut();
        let library = Owned::new(send!(device.ptr(), c"newLibraryWithSource:options:error:", Object,
            Object => source, Object => ptr::null_mut(), *mut Object => &mut error), "newLibraryWithSource:options:error:")?;
        let vertex_name = string(c"gpu_vertex")?;
        let fragment_name = string(c"gpu_fragment")?;
        let vertex = Owned::new(send!(library.ptr(), c"newFunctionWithName:", Object, Object => vertex_name), "gpu_vertex")?;
        let fragment = Owned::new(send!(library.ptr(), c"newFunctionWithName:", Object, Object => fragment_name), "gpu_fragment")?;
        let class = class(c"MTLRenderPipelineDescriptor", "MTLRenderPipelineDescriptor")?;
        let raw = object(send!(class, c"alloc", Object), "MTLRenderPipelineDescriptor alloc")?;
        let descriptor = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLRenderPipelineDescriptor init")?;
        send!(descriptor.ptr(), c"setVertexFunction:", (), Object => vertex.ptr());
        send!(descriptor.ptr(), c"setFragmentFunction:", (), Object => fragment.ptr());
        let color = color_attachment(descriptor.ptr())?;
        send!(color, c"setPixelFormat:", (), usize => RGBA8_UNORM);
        error = ptr::null_mut();
        Owned::new(send!(device.ptr(), c"newRenderPipelineStateWithDescriptor:error:", Object,
            Object => descriptor.ptr(), *mut Object => &mut error), "newRenderPipelineStateWithDescriptor:error:")
    }

    pub(super) fn render(triangle: bool) -> Result<Vec<u8>, GpuError> {
        let _pool = Pool::new()?;
        let device = device()?;
        let queue = queue(&device)?;
        let texture = texture(&device)?;
        let readback = new_buffer(&device, READBACK_BYTES)?;
        let state = if triangle { Some(pipeline(&device)?) } else { None };
        let pass = render_pass(&texture, triangle)?;
        // Convenience-returned objects stay alive in the autorelease pool.
        // commandBuffer retains referenced resources by default.
        let command = object(send!(queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
        let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object,
            Object => pass), "renderCommandEncoderWithDescriptor:")?;
        if let Some(state) = &state {
            send!(encoder.as_ptr(), c"setRenderPipelineState:", (), Object => state.ptr());
            send!(encoder.as_ptr(), c"drawPrimitives:vertexStart:vertexCount:", (),
                usize => 3, usize => 0, usize => 3);
        }
        send!(encoder.as_ptr(), c"endEncoding", ());
        let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
        let origin = Origin { x: 0, y: 0, z: 0 };
        let size = Size { width: WIDTH, height: HEIGHT, depth: 1 };
        send!(blit.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:", (),
            Object => texture.ptr(), usize => 0, usize => 0, Origin => origin, Size => size,
            Object => readback.ptr(), usize => 0, usize => PADDED_ROW, usize => READBACK_BYTES);
        send!(blit.as_ptr(), c"endEncoding", ());
        send!(command.as_ptr(), c"commit", ());
        send!(command.as_ptr(), c"waitUntilCompleted", ());
        let status = send!(command.as_ptr(), c"status", usize);
        if status != STATUS_COMPLETED { return Err(GpuError::MetalCommandFailed(status)); }

        let contents = object(send!(readback.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
        let mut rgba = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for y in 0..HEIGHT {
            // SAFETY: the completed blit initialized exactly ROW_BYTES at each
            // 256-byte-aligned row; avoid reading the unwritten padding.
            let row = unsafe { std::slice::from_raw_parts(contents.as_ptr().add(y * PADDED_ROW), ROW_BYTES) };
            rgba.extend_from_slice(row);
        }
        let matches = if triangle { crate::shader_fixture::matches_triangle_pixels(&rgba) }
            else { rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == [255, 0, 255, 255]) };
        if !matches { return Err(GpuError::OffscreenReadbackMismatch); }
        Ok(rgba)
    }
}

pub(crate) fn loader() -> Result<LoaderInfo, GpuError> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    { native::loader() }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    { Err(GpuError::UnsupportedPlatform(Backend::Metal)) }
}

pub(crate) fn graphics_device() -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    { native::graphics_device() }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    { Err(GpuError::UnsupportedPlatform(Backend::Metal)) }
}

pub(crate) fn buffer_roundtrip(bytes: &[u8]) -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    { native::buffer_roundtrip(bytes) }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    { let _ = bytes; Err(GpuError::UnsupportedPlatform(Backend::Metal)) }
}

pub(crate) fn render(triangle: bool) -> Result<Vec<u8>, GpuError> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    { native::render(triangle) }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    { let _ = triangle; Err(GpuError::UnsupportedPlatform(Backend::Metal)) }
}
