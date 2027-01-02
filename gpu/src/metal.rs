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
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> Object;
        #[cfg(target_os = "macos")]
        fn MTLCopyAllDevices() -> Object;
    }
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "QuartzCore", kind = "framework")]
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

    fn metal_supports_depth24_stencil8(device: Object) -> bool {
        // SAFETY: fixed static NUL-terminated documented property selector.
        let selector = unsafe { sel_registerName(c"isDepth24Stencil8PixelFormatSupported".as_ptr()) };
        send!(device, c"respondsToSelector:", i8, Sel => selector) != 0
            && send!(device, c"isDepth24Stencil8PixelFormatSupported", i8) != 0
    }

    fn metal_supports_family(device: Object, family: isize) -> bool {
        // SAFETY: fixed static NUL-terminated Objective-C selector.
        let selector = unsafe { sel_registerName(c"supportsFamily:".as_ptr()) };
        send!(device, c"respondsToSelector:", i8, Sel => selector) != 0
            && send!(device, c"supportsFamily:", i8, isize => family) != 0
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

    fn selected_device(choice: crate::native_device::AdapterChoice) -> Result<Owned, GpuError> {
        use crate::native_device::AdapterChoice;
        match choice {
            AdapterChoice::Default => device(),
            AdapterChoice::Ordinal(index) => {
                #[cfg(target_os = "macos")]
                {
                    // SAFETY: fixed documented Metal adapter-array factory.
                    let devices = Owned::new(unsafe { MTLCopyAllDevices() }, "MTLCopyAllDevices")?;
                    let count = send!(devices.ptr(), c"count", usize);
                    if count > 64 { return Err(GpuError::EnumerationLimit); }
                    if index as usize >= count { return Err(GpuError::InvalidDescriptor("Metal adapter ordinal outside enumeration")); }
                    let selected = object(send!(devices.ptr(), c"objectAtIndex:", Object, usize => index as usize), "Metal adapter")?;
                    // The array borrows its element; retain the device before array owner drops.
                    Owned::new(send!(selected.as_ptr(), c"retain", Object), "retain Metal adapter")
                }
                #[cfg(target_os = "ios")]
                {
                    if index == 0 { device() } else { Err(GpuError::InvalidDescriptor("iOS uses its default Metal adapter")) }
                }
            }
        }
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
    struct ShapedTransfer { size: Size, rows: usize, row: usize, padded: usize, slice: usize, total: usize }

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

    fn color_attachment(descriptor: Object) -> Result<Object, GpuError> { color_attachment_at(descriptor, 0) }
    fn color_attachment_at(descriptor: Object, index: usize) -> Result<Object, GpuError> {
        let array = object(send!(descriptor, c"colorAttachments", Object), "colorAttachments")?;
        object(send!(array.as_ptr(), c"objectAtIndexedSubscript:", Object, usize => index), "color attachment slot").map(NonNull::as_ptr)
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
            Object => readback.ptr(), usize => 0, usize => PADDED_ROW, usize => 0);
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
    // General, reusable Metal resource owners. No public method returns an
    // Objective-C pointer. Rc intentionally keeps initial adapters thread-local;
    // future command owners will retain these same resources until completion.
    use std::rc::Rc;
    use std::cell::{Cell, RefCell};
    use crate::{BufferDescriptor, TextureDescriptor, TextureFormat, TextureUsage};
    use crate::api::{AddressMode, FilterMode, SamplerDescriptor, CompareFunction, TextureViewDescriptor};

    struct Context {
        queue: Owned,
        device: Owned,
        quarantined: Cell<bool>,
        busy:Cell<bool>,
        presentation_leases:Cell<u32>,
    }

    struct HostBufferBorrow<'a>(&'a Cell<bool>);
    impl Drop for HostBufferBorrow<'_>{fn drop(&mut self){self.0.set(false);}}
    type StagingCache = Rc<RefCell<Option<(usize, Rc<PersistentResource>)>>>;
    #[derive(Clone)]
    pub(crate) struct PersistentDevice(Rc<Context>, StagingCache);

    /// Retained native Metal command buffer plus owned graph resources.
    pub(crate) struct PersistentBufferCopySubmission{
        context:Rc<Context>,command:Option<Owned>,resources:Option<Vec<Rc<PersistentResource>>>,error:Option<GpuError>,profiled:bool,timing:Option<Result<crate::native_device::NativeGpuTiming,GpuError>>
    }
    impl PersistentBufferCopySubmission{
        fn finish_status(&mut self,status:usize,waited:bool)->Result<bool,GpuError>{
            if status==STATUS_COMPLETED||status==5{
                if self.profiled{
                    self.timing=Some(if status==STATUS_COMPLETED{
                        let command=self.command.as_ref().expect("profiled command retained");
                        let start=send!(command.ptr(),c"GPUStartTime",f64);let end=send!(command.ptr(),c"GPUEndTime",f64);
                        if start.is_finite()&&end.is_finite()&&start>0.0&&end>=start{Ok(crate::native_device::NativeGpuTiming::MetalSeconds(end-start))}else{Err(GpuError::NotImplemented(Backend::Metal))}
                    }else{Err(GpuError::MetalCommandFailed(status))});
                }
                self.context.busy.set(false);
                drop(self.command.take());drop(self.resources.take());
                if status==5{let error=GpuError::MetalCommandFailed(status);self.error=Some(error);return Err(error);}
                return Ok(true);
            }
            if waited||status>5{
                // A conforming wait terminates in Completed/Error. Otherwise
                // retain every potentially live resource, context and command.
                self.context.quarantined.set(true);self.context.busy.set(false);
                if let Some(command)=self.command.take(){std::mem::forget(command);}
                if let Some(resources)=self.resources.take(){std::mem::forget(resources);}
                std::mem::forget(Rc::clone(&self.context));
                let error=GpuError::MetalCommandFailed(status);self.error=Some(error);if self.profiled{self.timing=Some(Err(error));}Err(error)
            }else{Ok(false)}
        }
        fn poll_native(&mut self)->Result<bool,GpuError>{
            if let Some(error)=self.error{return Err(error);}
            let Some(command)=self.command.as_ref()else{return Ok(true);};
            let status=send!(command.ptr(),c"status",usize);
            self.finish_status(status,false)
        }
        pub(crate) fn gpu_timing(&self)->Option<Result<crate::native_device::NativeGpuTiming,GpuError>>{self.timing}
        pub(crate) fn wait(&mut self,timeout_ns:u64)->Result<bool,GpuError>{
            if timeout_ns==0{return self.poll_native();}
            // Metal exposes status and an unbounded wait, not a timed wait.
            // Poll native status with a bounded sleep; no callback worker.
            let start=std::time::Instant::now();let timeout=std::time::Duration::from_nanos(timeout_ns);
            loop{
                if self.poll_native()?{return Ok(true);}
                let remaining=timeout.saturating_sub(start.elapsed());
                if remaining.is_zero(){return Ok(false);}
                std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
            }
        }
    }
    impl Drop for PersistentBufferCopySubmission{
        fn drop(&mut self){
            if let Some(command)=self.command.as_ref(){
                let _pool=Pool::new().ok();
                send!(command.ptr(),c"waitUntilCompleted",());
                let status=send!(command.ptr(),c"status",usize);
                let _=self.finish_status(status,true);
            }
        }
    }

    pub(crate) type MetalSequenceDraw<'a> = crate::render_plan::PreparedDraw<'a, PersistentResource, PersistentResource, PersistentResource, PersistentResource, PersistentResource, PersistentResource>;
    pub(crate) type MetalPipelineDraw<'a> = (&'a Rc<PersistentGraphPipeline>, &'a crate::render_plan::RenderPlan, MetalSequenceDraw<'a>);
    pub(crate) struct PersistentGraphPipeline {
        pipeline: Rc<PersistentResource>,
        depth: Option<Rc<PersistentResource>>,
    }

    pub(crate) struct PersistentResource {
        // Lazily populated only by storage-image mip dispatch. Child view
        // owners drop before the parent native texture; one-level aliases never enter this cache.
        storage_views:RefCell<std::collections::BTreeMap<u32,Rc<PersistentResource>>>,
        object: Owned,
        context: Rc<Context>,
        initialized_mips: Cell<u32>,
    }

    impl PersistentResource {
        fn ptr(&self) -> Object { self.object.ptr() }
    }
    type DepthResolvePair<'a>=(&'a Rc<PersistentResource>,&'a Rc<PersistentResource>,u32,crate::native_device::DepthResolveMode);


    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Range { location: usize, length: usize }

    fn shaped_format(format: crate::image::ImageFormat) -> Result<usize, GpuError> {
        use crate::image::ImageFormat::*;
        Ok(match format {
                R8Unorm => 10, R8Snorm => 12, Rg8Unorm => 30, Rg8Snorm => 32, Rgba8Unorm => 70, Rgba8Srgb => 71, Rgba8Snorm => 72, Bgra8Unorm => 80, Bgra8Srgb => 81,
                R16Unorm => 20, R16Snorm => 22, R16Float => 25, Rg16Unorm => 60, Rg16Snorm => 62, Rg16Float => 65, Rgba16Unorm => 110, Rgba16Snorm => 112, Rgba16Float => 115, R32Float => 55, Rg32Float => 105, Rgba32Float => 125, Rgb10a2Unorm => 90, Rg11b10Float => 92,Depth16Unorm=>250,Depth32Float=>252,Depth24Stencil8=>255,Depth32Stencil8=>260,
                Bc1Unorm => 130, Bc1Srgb => 131, Bc2Unorm => 132, Bc2Srgb => 133, Bc3Unorm => 134, Bc3Srgb => 135, Bc4Unorm => 140, Bc4Snorm => 141, Bc5Unorm => 142, Bc5Snorm => 143, Bc6hSfloat => 150, Bc6hUfloat => 151, Bc7Unorm => 152, Bc7Srgb => 153,
                EacR11Unorm => 170, EacR11Snorm => 172, EacRg11Unorm => 174, EacRg11Snorm => 176, Etc2Rgba8Unorm => 178, Etc2Rgba8Srgb => 179, Etc2Rgb8Unorm => 180, Etc2Rgb8Srgb => 181, Etc2Rgb8A1Unorm => 182, Etc2Rgb8A1Srgb => 183,
                Astc4x4Unorm => 204, Astc4x4Srgb => 186,
                Astc5x4Unorm => 205, Astc5x4Srgb => 187,
                Astc5x5Unorm => 206, Astc5x5Srgb => 188,
                Astc6x5Unorm => 207, Astc6x5Srgb => 189,
                Astc6x6Unorm => 208, Astc6x6Srgb => 190,
                Astc8x5Unorm => 210, Astc8x5Srgb => 192,
                Astc8x6Unorm => 211, Astc8x6Srgb => 193,
                Astc8x8Unorm => 212, Astc8x8Srgb => 194,
                Astc10x5Unorm => 213, Astc10x5Srgb => 195,
                Astc10x6Unorm => 214, Astc10x6Srgb => 196,
                Astc10x8Unorm => 215, Astc10x8Srgb => 197,
                Astc10x10Unorm => 216, Astc10x10Srgb => 198,
                Astc12x10Unorm => 217, Astc12x10Srgb => 199,
                Astc12x12Unorm => 218, Astc12x12Srgb => 200,
                _ => return Err(GpuError::InvalidDescriptor("unsupported Metal shaped-image format")),
        })
    }

    fn format(format: TextureFormat) -> usize {
        match format {
            TextureFormat::R8Unorm=>10,TextureFormat::R8Snorm=>12,
            TextureFormat::Rg8Unorm=>30,TextureFormat::Rg8Snorm=>32,
            TextureFormat::R16Unorm=>20,TextureFormat::R16Snorm=>22,TextureFormat::R16Float=>25,
            TextureFormat::Rg16Unorm=>60,TextureFormat::Rg16Snorm=>62,TextureFormat::Rg16Float=>65,
            TextureFormat::R32Float => 55,
            TextureFormat::Rg32Float => 105,
            TextureFormat::Rgba32Float => 125,
            TextureFormat::Rgba8Unorm=>70,TextureFormat::Rgba8Snorm=>72,
            TextureFormat::Rgba8Srgb => 71,
            TextureFormat::Bgra8Unorm => 80,
            TextureFormat::Bgra8Srgb => 81,
            TextureFormat::Rgba16Unorm=>110,TextureFormat::Rgba16Snorm=>112,TextureFormat::Rgba16Float=>115,
            TextureFormat::Rgb10a2Unorm => 90,
            TextureFormat::Rg11b10Float => 92,
            TextureFormat::Depth16Unorm => 250,
            TextureFormat::Depth24Stencil8 => 255,
            TextureFormat::Depth32Float => 252,
            TextureFormat::Depth32FloatStencil8 => 260,
        }
    }

    /// Feature tables admit these normalized render formats from Apple2 /
    /// Mac2; 16-bit normalized multisample resolve needs Apple4 or Mac2.
    fn require_normalized_format(device:Object,format:TextureFormat,samples:u32)->Result<(),GpuError>{
        let normalized16=matches!(format,TextureFormat::R16Unorm|TextureFormat::R16Snorm|TextureFormat::Rg16Unorm|TextureFormat::Rg16Snorm|TextureFormat::Rgba16Unorm|TextureFormat::Rgba16Snorm);
        if normalized16||matches!(format,TextureFormat::R8Snorm|TextureFormat::Rg8Snorm|TextureFormat::Rgba8Snorm){
            let mac=metal_supports_family(device,2002);
            if !mac&&!metal_supports_family(device,1002){return Err(GpuError::NotImplemented(Backend::Metal));}
            if normalized16&&samples>1&&!mac&&!metal_supports_family(device,1004){return Err(GpuError::NotImplemented(Backend::Metal));}
        }
        Ok(())
    }

    fn address(mode: AddressMode) -> usize {
        match mode { AddressMode::ClampToEdge => 0, AddressMode::Repeat => 2, AddressMode::MirrorRepeat => 3, AddressMode::ClampToBorder => 5 }
    }

    fn compare(mode: CompareFunction) -> usize {
        match mode {
            CompareFunction::Never => 0, CompareFunction::Less => 1, CompareFunction::Equal => 2,
            CompareFunction::LessEqual => 3, CompareFunction::Greater => 4, CompareFunction::NotEqual => 5,
            CompareFunction::GreaterEqual => 6, CompareFunction::Always => 7,
        }
    }

    impl PersistentDevice {
        pub(crate) fn trim_caches(&self)->Result<(),GpuError>{
            self.active()?;
            drop(self.1.borrow_mut().take());
            Ok(())
        }

        pub(crate) fn trim_texture_caches(&self,texture:&Rc<PersistentResource>)->Result<(),GpuError>{
            self.same(texture)?;
            texture.storage_views.borrow_mut().clear();
            Ok(())
        }

        // Metal uses directly bound resources rather than retained descriptor
        // pools; the cross-backend trim still validates the actual owner.
        pub(crate) fn trim_render_pipeline_caches(&self,pipeline:&Rc<PersistentGraphPipeline>)->Result<(),GpuError>{
            self.same(&pipeline.pipeline)
        }
        pub(crate) fn trim_compute_pipeline_caches(&self,pipeline:&Rc<PersistentResource>)->Result<(),GpuError>{
            self.same(pipeline)
        }

        pub(crate) fn open(choice: crate::native_device::AdapterChoice) -> Result<Self, GpuError> {
            let _pool = Pool::new()?;
            let device = selected_device(choice)?;
            let queue = queue(&device)?;
            Ok(Self(Rc::new(Context { queue, device, quarantined: Cell::new(false),busy:Cell::new(false),presentation_leases:Cell::new(0) }), Rc::new(RefCell::new(None))))
        }

        pub(crate) fn check_active(&self)->Result<(),GpuError>{self.active()}
        pub(crate) fn native_limits(&self)->Result<crate::native_device::MetalDeviceLimits,GpuError>{
            self.active()?;
            let device=self.0.device.ptr();
            let has=|name:&std::ffi::CStr|{
                // SAFETY: caller below supplies only fixed documented
                // MTLDevice scalar-property selectors.
                let selector=unsafe{sel_registerName(name.as_ptr())};
                send!(device,c"respondsToSelector:",i8,Sel=>selector)!=0
            };
            Ok(crate::native_device::MetalDeviceLimits{
                max_buffer_length:if has(c"maxBufferLength"){Some(send!(device,c"maxBufferLength",usize) as u64)}else{None},
                max_threadgroup_memory_length:if has(c"maxThreadgroupMemoryLength"){Some(send!(device,c"maxThreadgroupMemoryLength",usize) as u64)}else{None},
                recommended_working_set_size:if has(c"recommendedMaxWorkingSetSize"){Some(send!(device,c"recommendedMaxWorkingSetSize",u64))}else{None},
                read_write_texture_tier:if has(c"readWriteTextureSupport"){u32::try_from(send!(device,c"readWriteTextureSupport",usize)).ok()}else{None},
                argument_buffers_tier:if has(c"argumentBuffersSupport"){u32::try_from(send!(device,c"argumentBuffersSupport",usize)).ok()}else{None},
                has_unified_memory:if has(c"hasUnifiedMemory"){Some(send!(device,c"hasUnifiedMemory",i8)!=0)}else{None},
            })
        }

        fn active(&self) -> Result<(), GpuError> {
            if self.0.quarantined.get(){Err(GpuError::DeviceQuarantined)}else if self.0.busy.get(){Err(GpuError::DeviceBusy)}else{Ok(())}
        }

        fn own(&self, object: Owned) -> Rc<PersistentResource> {
            Rc::new(PersistentResource { storage_views:RefCell::new(std::collections::BTreeMap::new()), object, context: Rc::clone(&self.0), initialized_mips: Cell::new(0) })
        }

        pub(crate) fn validate_index_buffer_owner(&self, buffer: &PersistentResource) -> Result<(), GpuError> { self.same(buffer) }

        pub(crate) fn owns_texture(&self,resource:&PersistentResource)->Result<bool,GpuError>{
            self.active()?;Ok(Rc::ptr_eq(&self.0,&resource.context))
        }
        pub(crate) fn discard_texture_for_pool(&self,resource:&Rc<PersistentResource>)->Result<bool,GpuError>{
            self.same(resource)?;if Rc::strong_count(resource)!=1{return Ok(false);}
            resource.initialized_mips.set(0);Ok(true)
        }

        fn same(&self, resource: &PersistentResource) -> Result<(), GpuError> {
            self.active()?;
            if !Rc::ptr_eq(&self.0, &resource.context) {
                return Err(GpuError::InvalidDescriptor("resource belongs to another Metal device owner"));
            }
            Ok(())
        }

        pub(crate) fn create_buffer(&self, descriptor: BufferDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            let _pool = Pool::new()?;
            let size = usize::try_from(descriptor.size()).map_err(|_| GpuError::SizeOverflow)?;
            if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            // The native device may reject allocation even for a valid descriptor.
            new_buffer(&self.0.device, size).map(|object| self.own(object))
        }

        pub(crate) fn create_host_buffer_with_preference(&self,descriptor:BufferDescriptor,preference:crate::native_device::HostBufferPreference)->Result<(Rc<PersistentResource>,crate::native_device::HostBufferCacheMode),GpuError>{
            use crate::native_device::HostBufferPreference as Preference;
            self.active()?;
            let _pool=Pool::new()?;
            let size=usize::try_from(descriptor.size()).map_err(|_|GpuError::SizeOverflow)?;
            if size>isize::MAX as usize{return Err(GpuError::SizeOverflow);}
            let options=if preference==Preference::PreferUpload{STORAGE_SHARED|1}else{STORAGE_SHARED};
            let buffer=Owned::new(send!(self.0.device.ptr(),c"newBufferWithLength:options:",Object,usize=>size,usize=>options),"preferred host MTLBuffer")?;
            let buffer=self.own(buffer);
            let mode=self.host_buffer_cache_mode(&buffer)?;
            Ok((buffer,mode))
        }

        pub(crate) fn host_buffer_cache_mode(&self,buffer:&PersistentResource)->Result<crate::native_device::HostBufferCacheMode,GpuError>{
            use crate::native_device::HostBufferCacheMode as Cache;
            self.same(buffer)?;
            // SAFETY: fixed documented native resource CPU cache mode selector.
            let selector=unsafe{sel_registerName(c"cpuCacheMode".as_ptr())};
            let mode=if send!(buffer.ptr(),c"respondsToSelector:",i8,Sel=>selector)==0{Cache::Unknown}else{
                match send!(buffer.ptr(),c"cpuCacheMode",usize){0=>Cache::MetalDefaultCache,1=>Cache::MetalWriteCombined,_=>Cache::Unknown}
            };
            Ok(mode)
        }
        pub(crate) fn create_device_buffer(&self, descriptor: BufferDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            let size = usize::try_from(descriptor.size()).map_err(|_| GpuError::SizeOverflow)?;
            if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            let _pool = Pool::new()?;
            let buffer = self.own(Owned::new(send!(self.0.device.ptr(), c"newBufferWithLength:options:", Object,
                usize => size, usize => STORAGE_PRIVATE << 4), "private MTLBuffer")?);
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            send!(blit.as_ptr(), c"fillBuffer:range:value:", (), Object => buffer.ptr(), Range => Range { location: 0, length: size }, u8 => 0);
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[&buffer])?;
            Ok(buffer)
        }

        pub(crate) fn write_buffer(&self, buffer: &PersistentResource, offset: u64, bytes: &[u8]) -> Result<(), GpuError> {
            self.same(buffer)?;
            let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
            let _pool = Pool::new()?;
            let contents = object(send!(buffer.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            // SAFETY: public owner checked buffer descriptor's complete range;
            // the shared buffer is owned and normal submissions are synchronous.
            unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), contents.as_ptr().add(offset), bytes.len()) };
            Ok(())
        }

        pub(crate) fn check_host_borrow_allowed(&self)->Result<(),GpuError>{
            self.active()?;
            if self.0.presentation_leases.get()!=0{return Err(GpuError::DeviceBusy);}
            Ok(())
        }
        fn host_buffer_contents(&self,buffer:&PersistentResource,offset:u64,length:usize)->Result<(NonNull<u8>,usize),GpuError>{
            self.check_host_borrow_allowed()?;self.same(buffer)?;
            let offset=usize::try_from(offset).map_err(|_|GpuError::SizeOverflow)?;
            let size=send!(buffer.ptr(),c"length",usize);
            if offset.checked_add(length).is_none_or(|end|end>size||end>isize::MAX as usize){return Err(GpuError::InvalidDescriptor("Metal host buffer borrow outside native range"));}
            let contents=object(send!(buffer.ptr(),c"contents",Object),"MTLBuffer contents")?.cast::<u8>();
            Ok((contents,offset))
        }
        pub(crate) fn with_host_buffer_bytes<R,F>(&self,buffer:&PersistentResource,offset:u64,length:usize,callback:F)->Result<R,GpuError>
        where F:for<'a> FnOnce(&'a [u8])->R{
            let _pool=Pool::new()?;
            let (contents,offset)=self.host_buffer_contents(buffer,offset,length)?;
            self.0.busy.set(true);let _borrow=HostBufferBorrow(&self.0.busy);
            // SAFETY: shared owner and native length checked; same-owner
            // native operations cannot run while this slice is live.
            let bytes=unsafe{std::slice::from_raw_parts(contents.as_ptr().add(offset),length)};
            Ok(callback(bytes))
        }
        pub(crate) fn with_host_buffer_bytes_mut<R,F>(&self,buffer:&PersistentResource,offset:u64,length:usize,callback:F)->Result<R,GpuError>
        where F:for<'a> FnOnce(&'a mut [u8])->R{
            let _pool=Pool::new()?;
            let (contents,offset)=self.host_buffer_contents(buffer,offset,length)?;
            self.0.busy.set(true);let _borrow=HostBufferBorrow(&self.0.busy);
            // SAFETY: checked owned initialized range; guard blocks aliases
            // and nested native work until the nonescaping callback returns.
            let bytes=unsafe{std::slice::from_raw_parts_mut(contents.as_ptr().add(offset),length)};
            Ok(callback(bytes))
        }

        pub(crate) fn read_buffer(&self, buffer: &PersistentResource, offset: u64, output: &mut [u8]) -> Result<(), GpuError> {
            self.same(buffer)?;
            let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
            let _pool = Pool::new()?;
            let contents = object(send!(buffer.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            // SAFETY: buffers are initialized on creation; range was checked by
            // the public owner and no pending normal GPU work accesses them.
            unsafe { ptr::copy_nonoverlapping(contents.as_ptr().add(offset), output.as_mut_ptr(), output.len()) };
            Ok(())
        }

        pub(crate) fn initialize_buffer(&self, buffer: &PersistentResource, size: u64) -> Result<(), GpuError> {
            self.same(buffer)?;
            let size = usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?;
            let _pool = Pool::new()?;
            let contents = object(send!(buffer.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            // SAFETY: new or exclusively recycled idle CPU-visible owned allocation of this size.
            unsafe { ptr::write_bytes(contents.as_ptr(), 0, size) };
            Ok(())
        }

        pub(crate) fn create_texture(&self, descriptor: TextureDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            require_normalized_format(self.0.device.ptr(),descriptor.format(),descriptor.samples())?;
            if descriptor.format() == TextureFormat::Depth24Stencil8 && !metal_supports_depth24_stencil8(self.0.device.ptr()) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            if descriptor.usage().contains(TextureUsage::STORAGE) && !metal_supports_family(self.0.device.ptr(), 1002) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            // Apple2 packed RGB formats lack shader-write support; Apple3/Mac2 support it.
            if descriptor.usage().contains(TextureUsage::STORAGE) && matches!(descriptor.format(),TextureFormat::Rgb10a2Unorm|TextureFormat::Rg11b10Float) && !metal_supports_family(self.0.device.ptr(),1003) && !metal_supports_family(self.0.device.ptr(),2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            if descriptor.format() == TextureFormat::Depth16Unorm && !metal_supports_family(self.0.device.ptr(), 1002) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let _pool = Pool::new()?;
            let supported = send!(self.0.device.ptr(), c"supportsTextureSampleCount:", i8, usize => descriptor.samples() as usize);
            if supported == 0 { return Err(GpuError::InvalidDescriptor("Metal sample count not supported")); }
            let class = class(c"MTLTextureDescriptor", "MTLTextureDescriptor")?;
            let raw = object(send!(class, c"alloc", Object), "MTLTextureDescriptor alloc")?;
            let desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLTextureDescriptor init")?;
            let extent = descriptor.extent();
            send!(desc.ptr(), c"setTextureType:", (), usize => if descriptor.samples() == 1 { 2 } else { 4 });
            send!(desc.ptr(), c"setPixelFormat:", (), usize => format(descriptor.format()));
            send!(desc.ptr(), c"setWidth:", (), usize => extent.width() as usize);
            send!(desc.ptr(), c"setHeight:", (), usize => extent.height() as usize);
            send!(desc.ptr(), c"setDepth:", (), usize => 1);
            send!(desc.ptr(), c"setArrayLength:", (), usize => 1);
            send!(desc.ptr(), c"setMipmapLevelCount:", (), usize => descriptor.mip_levels() as usize);
            send!(desc.ptr(), c"setSampleCount:", (), usize => descriptor.samples() as usize);
            send!(desc.ptr(), c"setStorageMode:", (), usize => STORAGE_PRIVATE);
            let mut usage = 0usize;
            if descriptor.usage().contains(TextureUsage::SAMPLED) { usage |= 1; }
            if descriptor.usage().contains(TextureUsage::STORAGE) { usage |= 1 | 2; } // independent shaderRead/shaderWrite
            if descriptor.usage().contains(TextureUsage::RENDER_ATTACHMENT) { usage |= RENDER_TARGET; }
            send!(desc.ptr(), c"setUsage:", (), usize => usage);
            Owned::new(send!(self.0.device.ptr(), c"newTextureWithDescriptor:", Object, Object => desc.ptr()),
                "newTextureWithDescriptor:").map(|object| self.own(object))
        }

        pub(crate) fn create_shaped_image(&self, descriptor: crate::image::ImageDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            use crate::image::{CompressionFamily, ImageFormat::*, ImageShape, ImageUsage};
            self.active()?;
            descriptor.validate_native_baseline()?;
            // Apple documents layered MSAA, but the selected multisample-array-to-2D view cast is not listed. Use explicit backend rejection until a native slice render path is connected.
            if descriptor.samples()!=1{return Err(GpuError::NotImplemented(Backend::Metal));}
            if descriptor.usage().contains(ImageUsage::STORAGE){
                let device=self.0.device.ptr();
                if !metal_supports_family(device,1002)&&!metal_supports_family(device,2002){return Err(GpuError::NotImplemented(Backend::Metal));}
                if matches!(descriptor.format(),Rgb10a2Unorm|Rg11b10Float)&&!metal_supports_family(device,1003)&&!metal_supports_family(device,2002){return Err(GpuError::NotImplemented(Backend::Metal));}
            }
            if descriptor.format()==Depth24Stencil8&&!metal_supports_depth24_stencil8(self.0.device.ptr()){return Err(GpuError::NotImplemented(Backend::Metal));}
            if descriptor.format()==Depth16Unorm&&!metal_supports_family(self.0.device.ptr(),1002)&&!metal_supports_family(self.0.device.ptr(),2002){return Err(GpuError::NotImplemented(Backend::Metal));}
            // Metal BC1 is RGBA; do not reinterpret opaque RGB blocks. Plain RGB8
            // availability is not proven across the admitted Metal families.
            if matches!(descriptor.format(), Bc1RgbUnorm | Bc1RgbSrgb | Rgb8Unorm | Rgb8Srgb) { return Err(GpuError::NotImplemented(Backend::Metal)); }
            // The feature tables guarantee these additional normalized color formats for Apple2/Mac2.
            if matches!(descriptor.format(), R8Snorm | Rg8Snorm | Rgba8Snorm | R16Unorm | R16Snorm | Rg16Unorm | Rg16Snorm | Rgba16Unorm | Rgba16Snorm)
                && !metal_supports_family(self.0.device.ptr(), 1002) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            if let Some(compression) = descriptor.format().compression_family() {
                let device = self.0.device.ptr();
                if compression == CompressionFamily::Bc {
                    // Fixed documented property, guarded for older Metal runtimes.
                    // https://developer.apple.com/documentation/metal/mtldevice/supportsbctexturecompression
                    // SAFETY: fixed static NUL-terminated Objective-C selector.
                    let selector = unsafe { sel_registerName(c"supportsBCTextureCompression".as_ptr()) };
                    if send!(device, c"respondsToSelector:", i8, Sel => selector) == 0
                        || send!(device, c"supportsBCTextureCompression", i8) == 0 {
                        return Err(GpuError::NotImplemented(Backend::Metal));
                    }
                } else {
                    // Keep compressed cube-array combinations conservative pending
                    // format-specific validation. 2D arrays and single cubes are supported.
                    if matches!(descriptor.shape(), ImageShape::Cube { cubes, .. } if cubes > 1) { return Err(GpuError::NotImplemented(Backend::Metal)); }
                    // Apple's Metal Feature Set Tables list ETC2/EAC and ASTC LDR from Apple family 2.
                    // https://developer.apple.com/metal/Metal-Feature-Set-Tables.pdf
                    // SAFETY: fixed static NUL-terminated Objective-C selector.
                    let selector = unsafe { sel_registerName(c"supportsFamily:".as_ptr()) };
                    let family = 1002; // MTLGPUFamilyApple2
                    if send!(device, c"respondsToSelector:", i8, Sel => selector) == 0
                        || send!(device, c"supportsFamily:", i8, isize => family) == 0 {
                        return Err(GpuError::NotImplemented(Backend::Metal));
                    }
                }
            }
            let (ty, array_length) = match descriptor.shape() {
                ImageShape::D1 { layers, .. } => (if layers == 1 { 0 } else { 1 }, layers),
                ImageShape::D2 { layers, .. } => (if layers == 1 { 2 } else { 3 }, layers),
                ImageShape::D3(_) => (7, 1),
                ImageShape::Cube { cubes, .. } => (if cubes == 1 { 5 } else { 6 }, cubes),
            };
            if matches!(descriptor.shape(), ImageShape::D1 { .. }) && descriptor.mips() != 1 {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let pixel = shaped_format(descriptor.format())?;
            let _pool = Pool::new()?;
            let class = class(c"MTLTextureDescriptor", "MTLTextureDescriptor")?;
            let raw = object(send!(class, c"alloc", Object), "MTLTextureDescriptor alloc")?;
            let desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLTextureDescriptor init")?;
            let extent = descriptor.extent();
            send!(desc.ptr(), c"setTextureType:", (), usize => ty);
            send!(desc.ptr(), c"setPixelFormat:", (), usize => pixel);
            send!(desc.ptr(), c"setWidth:", (), usize => extent.width() as usize);
            send!(desc.ptr(), c"setHeight:", (), usize => extent.height() as usize);
            send!(desc.ptr(), c"setDepth:", (), usize => extent.depth() as usize);
            send!(desc.ptr(), c"setArrayLength:", (), usize => array_length as usize);
            send!(desc.ptr(), c"setMipmapLevelCount:", (), usize => descriptor.mips() as usize);
            send!(desc.ptr(), c"setSampleCount:", (), usize => 1);
            send!(desc.ptr(), c"setStorageMode:", (), usize => STORAGE_PRIVATE);
            // No channel layout change is exposed. Apple does not require (and
            // advises against) PixelFormatView usage for linear/sRGB pairs.
            let usage=(if descriptor.usage().contains(ImageUsage::STORAGE){3}else if descriptor.usage().contains(ImageUsage::SAMPLED){1}else{0}) | (if descriptor.usage().contains(ImageUsage::DEPTH_STENCIL_ATTACHMENT)||descriptor.usage().contains(ImageUsage::COLOR_ATTACHMENT){4}else{0});
            send!(desc.ptr(), c"setUsage:", (), usize => usage);
            Owned::new(send!(self.0.device.ptr(), c"newTextureWithDescriptor:", Object, Object => desc.ptr()),
                "newTextureWithDescriptor shaped image").map(|object| self.own(object))
        }

        fn shaped_transfer(descriptor: crate::image::ImageDescriptor, region: crate::image::ImageRegion) -> Result<ShapedTransfer, GpuError> {
            // Metal's blit contract permits a partial final compressed block
            // only where the requested region reaches the mip edge.
            region.validate(descriptor)?;
            let extent = region.extent;
            let size = Size { width: extent.width() as usize, height: extent.height() as usize, depth: extent.depth() as usize };
            let block = descriptor.format().block();
            let rows = extent.height().div_ceil(block.height) as usize;
            let row = (extent.width().div_ceil(block.width) as usize).checked_mul(block.bytes as usize).ok_or(GpuError::SizeOverflow)?;
            let padded = row.checked_add(255).ok_or(GpuError::SizeOverflow)? & !255;
            let slice = padded.checked_mul(rows).ok_or(GpuError::SizeOverflow)?;
            let total = slice.checked_mul(size.depth).ok_or(GpuError::SizeOverflow)?;
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            Ok(ShapedTransfer { size, rows, row, padded, slice, total })
        }

        pub(crate) fn upload_shaped_images(&self, image: &Rc<PersistentResource>, descriptor: crate::image::ImageDescriptor,
            uploads: &[crate::native_device::ImageUpload<'_>]) -> Result<(), GpuError> {
            self.same(image)?;
            let mut regions = Vec::with_capacity(uploads.len());
            let mut total = 0usize;
            for upload in uploads {
                let layout = Self::shaped_transfer(descriptor, upload.region)?;
                let start = total;
                total = total.checked_add(layout.total.checked_mul(upload.region.layer_count as usize).ok_or(GpuError::SizeOverflow)?).ok_or(GpuError::SizeOverflow)?;
                let tight = layout.row.checked_mul(layout.rows).and_then(|n| n.checked_mul(layout.size.depth)).ok_or(GpuError::SizeOverflow)?;
                regions.push((start, tight, layout));
            }
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            let _pool = Pool::new()?;
            let staging = self.staging(total)?;
            let contents = object(send!(staging.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            for (upload, (start, tight, layout)) in uploads.iter().zip(&regions) {
                for layer in 0..upload.region.layer_count as usize {
                    for z in 0..layout.size.depth {
                        for y in 0..layout.rows {
                            // SAFETY: exact tight caller sizes and checked private staging ranges.
                            unsafe { ptr::copy_nonoverlapping(upload.bytes.as_ptr().add(layer * tight + (z * layout.rows + y) * layout.row),
                                contents.as_ptr().add(start + layer * layout.total + z * layout.slice + y * layout.padded), layout.row) };
                        }
                    }
                }
            }
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for (upload, (start, _, layout)) in uploads.iter().zip(&regions) {
                let region = upload.region;
                let origin = Origin { x: region.origin.x as usize, y: region.origin.y as usize, z: region.origin.z as usize };
                for layer in 0..region.layer_count as usize {
                    send!(blit.as_ptr(), c"copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                        Object => staging.ptr(), usize => start + layer * layout.total, usize => layout.padded, usize => if matches!(descriptor.shape(), crate::image::ImageShape::D3(_)) { layout.slice } else { 0 }, Size => layout.size,
                        Object => image.ptr(), usize => region.base_layer as usize + layer, usize => region.mip as usize, Origin => origin);
                }
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[image, &staging])
        }

        pub(crate) fn clear_shaped_color_layers(&self,targets:&[crate::native_device::PreparedShapedColorClear<'_,PersistentResource>])->Result<(),GpuError>{
            for &(image,_,_,_,_) in targets{self.same(image)?;}
            let owners:Vec<_>=targets.iter().map(|target|target.0).collect();let _pool=Pool::new()?;let class=class(c"MTLRenderPassDescriptor","MTLRenderPassDescriptor")?;let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            for &(image,_,mip,layer,color) in targets{
                let pass=object(send!(class,c"renderPassDescriptor",Object),"renderPassDescriptor")?;let attachment=color_attachment(pass.as_ptr())?;
                send!(attachment,c"setTexture:",(),Object=>image.ptr());send!(attachment,c"setLevel:",(),usize=>mip as usize);send!(attachment,c"setSlice:",(),usize=>layer as usize);
                send!(attachment,c"setLoadAction:",(),usize=>LOAD_CLEAR);send!(attachment,c"setStoreAction:",(),usize=>STORE);
                send!(attachment,c"setClearColor:",(),ClearColor=>ClearColor{red:f64::from(color[0]),green:f64::from(color[1]),blue:f64::from(color[2]),alpha:f64::from(color[3])});
                let encoder=object(send!(command.as_ptr(),c"renderCommandEncoderWithDescriptor:",Object,Object=>pass.as_ptr()),"color image clear encoder")?;send!(encoder.as_ptr(),c"endEncoding",());
            }
            self.complete(command,&owners)
        }

        pub(crate) fn clear_shaped_depth_layers(&self,targets:&[crate::native_device::PreparedShapedDepthClear<'_,PersistentResource>])->Result<(),GpuError>{
            for &(image,_,_,_,_) in targets{self.same(image)?;}
            let owners:Vec<_>=targets.iter().map(|target|target.0).collect();
            let _pool=Pool::new()?;let class=class(c"MTLRenderPassDescriptor","MTLRenderPassDescriptor")?;let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            for &(image,_,mip,layer,depth) in targets{
                let pass=object(send!(class,c"renderPassDescriptor",Object),"renderPassDescriptor")?;let attachment=object(send!(pass.as_ptr(),c"depthAttachment",Object),"depthAttachment")?;
                send!(attachment.as_ptr(),c"setTexture:",(),Object=>image.ptr());send!(attachment.as_ptr(),c"setLevel:",(),usize=>mip as usize);send!(attachment.as_ptr(),c"setSlice:",(),usize=>layer as usize);
                send!(attachment.as_ptr(),c"setLoadAction:",(),usize=>LOAD_CLEAR);send!(attachment.as_ptr(),c"setStoreAction:",(),usize=>STORE);send!(attachment.as_ptr(),c"setClearDepth:",(),f64=>f64::from(depth));
                let encoder=object(send!(command.as_ptr(),c"renderCommandEncoderWithDescriptor:",Object,Object=>pass.as_ptr()),"depth image clear encoder")?;send!(encoder.as_ptr(),c"endEncoding",());
            }
            self.complete(command,&owners)
        }

        pub(crate) fn copy_texture_shaped_batch(&self,copies:&[crate::native_device::PreparedTextureImageCopy<'_,Rc<PersistentResource>,Rc<PersistentResource>>])->Result<(),GpuError>{
            let mut owners=Vec::with_capacity(copies.len()*2);
            for c in copies {
                self.same(c.texture)?;self.same(c.image)?;
                if Rc::ptr_eq(c.texture,c.image) || (c.to_image||!c.full_texture)&&c.texture.initialized_mips.get()&(1<<c.texture_mip)==0 {return Err(GpuError::InvalidDescriptor("texture/image transfer requires distinct resources and initialized source"));}
                owners.push(c.texture);owners.push(c.image);
            }
            let _pool=Pool::new()?;
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            let blit=object(send!(command.as_ptr(),c"blitCommandEncoder",Object),"blitCommandEncoder")?;
            for c in copies {
                let (source,destination,src_level,dst_level,src_slice,dst_slice)=if c.to_image {(c.texture,c.image,c.texture_mip,c.image_mip,0,c.layer)}else{(c.image,c.texture,c.image_mip,c.texture_mip,c.layer,0)};
                let tex_origin=Origin{x:c.texture_origin[0] as usize,y:c.texture_origin[1] as usize,z:0};let img_origin=Origin{x:c.image_origin[0] as usize,y:c.image_origin[1] as usize,z:0};let (src_origin,dst_origin)=if c.to_image{(tex_origin,img_origin)}else{(img_origin,tex_origin)};
                let size=Size{width:c.extent.width() as usize,height:c.extent.height() as usize,depth:1};
                send!(blit.as_ptr(),c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:",(),Object=>source.ptr(),usize=>src_slice as usize,usize=>src_level as usize,Origin=>src_origin,Size=>size,Object=>destination.ptr(),usize=>dst_slice as usize,usize=>dst_level as usize,Origin=>dst_origin);
            }
            send!(blit.as_ptr(),c"endEncoding",());let completed=self.complete(command,&owners);
            for c in copies {if !c.to_image{Self::set_initialized(c.texture,c.texture_mip,completed.is_ok());}}
            completed
        }

        pub(crate) fn copy_shaped_images(&self, source: &Rc<PersistentResource>, destination: &Rc<PersistentResource>,
            copies: &[crate::native_device::ImageCopyRegion]) -> Result<(), GpuError> {
            self.same(source)?; self.same(destination)?;
            // Same texture is admitted only for the disjoint mip/layer sets
            // validated by NativeDevice; overlapping Metal blits are forbidden.
            let origin = |region: crate::image::ImageRegion| Origin { x: region.origin.x as usize, y: region.origin.y as usize, z: region.origin.z as usize };
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for copy in copies {
                let (src, dst) = (copy.source, copy.destination);
                let extent = src.extent;
                let size = Size { width: extent.width() as usize, height: extent.height() as usize, depth: extent.depth() as usize };
                for layer in 0..src.layer_count as usize {
                    send!(blit.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                        Object => source.ptr(), usize => src.base_layer as usize + layer, usize => src.mip as usize, Origin => origin(src), Size => size,
                        Object => destination.ptr(), usize => dst.base_layer as usize + layer, usize => dst.mip as usize, Origin => origin(dst));
                }
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[source, destination])
        }

        pub(crate) fn generate_shaped_mips(&self, image: &Rc<PersistentResource>, descriptor: crate::image::ImageDescriptor) -> Result<(), GpuError> {
            use crate::image::ImageFormat::*;
            self.same(image)?;
            // Keep the portable Metal filterable subset explicit; high-precision
            // 32-bit float filter support varies by GPU family.
            if matches!(descriptor.format(), R32Float | Rg32Float | Rgba32Float) && !self.supports_float32_filtering() {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            send!(blit.as_ptr(), c"generateMipmapsForTexture:", (), Object => image.ptr());
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[image])
        }

        pub(crate) fn read_shaped_images(&self, image: &Rc<PersistentResource>, descriptor: crate::image::ImageDescriptor,
            reads: &mut [crate::native_device::ImageRead<'_>]) -> Result<(), GpuError> {
            self.same(image)?;
            let mut regions = Vec::with_capacity(reads.len());
            let mut total = 0usize;
            for read in reads.iter() {
                let layout = Self::shaped_transfer(descriptor, read.region)?;
                let start = total;
                total = total.checked_add(layout.total.checked_mul(read.region.layer_count as usize).ok_or(GpuError::SizeOverflow)?).ok_or(GpuError::SizeOverflow)?;
                let tight = layout.row.checked_mul(layout.rows).and_then(|n| n.checked_mul(layout.size.depth)).ok_or(GpuError::SizeOverflow)?;
                regions.push((start, tight, layout));
            }
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            let _pool = Pool::new()?;
            let staging = self.staging(total)?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for (read, (start, _, layout)) in reads.iter().zip(&regions) {
                let region = read.region;
                let origin = Origin { x: region.origin.x as usize, y: region.origin.y as usize, z: region.origin.z as usize };
                for layer in 0..region.layer_count as usize {
                    send!(blit.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:", (),
                        Object => image.ptr(), usize => region.base_layer as usize + layer, usize => region.mip as usize, Origin => origin, Size => layout.size,
                        Object => staging.ptr(), usize => start + layer * layout.total, usize => layout.padded, usize => if matches!(descriptor.shape(), crate::image::ImageShape::D3(_)) { layout.slice } else { 0 });
                }
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[image, &staging])?;
            let contents = object(send!(staging.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            for (read, (start, tight, layout)) in reads.iter_mut().zip(&regions) {
                for layer in 0..read.region.layer_count as usize {
                    for z in 0..layout.size.depth {
                        for y in 0..layout.rows {
                            // SAFETY: native completion, checked tight caller ranges; row padding remains private.
                            unsafe { ptr::copy_nonoverlapping(contents.as_ptr().add(start + layer * layout.total + z * layout.slice + y * layout.padded),
                                read.output.as_mut_ptr().add(layer * tight + (z * layout.rows + y) * layout.row), layout.row) };
                        }
                    }
                }
            }
            Ok(())
        }

        pub(crate) fn create_shaped_view(&self, image: &Rc<PersistentResource>, source: crate::image::ImageDescriptor,
            descriptor: crate::image::ImageViewDescriptor, format: crate::image::ImageFormat, swizzle: crate::image::ViewSwizzle) -> Result<Rc<PersistentResource>, GpuError> {
            use crate::image::{ImageAspect, ImageShape, ImageUsage, ViewDimension};
            self.same(image)?;
            descriptor.validate(source)?;
            source.validate_view_format(format)?;
            let depth=source.format().depth_texture_format().is_some();
            if descriptor.aspect!=if depth{ImageAspect::Depth}else{ImageAspect::Color} || !source.usage().contains(ImageUsage::SAMPLED)||depth&&!swizzle.is_identity(){return Err(GpuError::InvalidDescriptor("native shaped view requires sampled color/depth aspect"));}
            let natural = match source.shape() {
                ImageShape::D1 { layers: 1, .. } => ViewDimension::D1,
                ImageShape::D1 { .. } => ViewDimension::D1Array,
                ImageShape::D2 { layers: 1, .. } => ViewDimension::D2,
                ImageShape::D2 { .. } => ViewDimension::D2Array,
                ImageShape::D3(_) => ViewDimension::D3,
                ImageShape::Cube { cubes: 1, .. } => ViewDimension::Cube,
                ImageShape::Cube { .. } => ViewDimension::CubeArray,
            };
            if swizzle.is_identity() && format == source.format() && descriptor.dimension == natural && descriptor.base_mip == 0 && descriptor.mip_count == source.mips()
                && descriptor.base_layer == 0 && descriptor.layer_count == source.layers() { return Ok(Rc::clone(image)); }
            // Metal's documented texture-view casts include 3D->3D and
            // cube/cube-array/2D-array compatible faces, with six slices per cube.
            // https://developer.apple.com/documentation/metal/mtltexture/newtextureviewwithpixelformat:texturetype:levels:slices:
            if matches!(source.shape(), ImageShape::D1 { layers, .. } if layers > 1) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let ty = match descriptor.dimension {
                ViewDimension::D1 => 0, ViewDimension::D2 => 2, ViewDimension::D2Array => 3,
                ViewDimension::D3 => 7, ViewDimension::Cube => 5, ViewDimension::CubeArray => 6,
                ViewDimension::D1Array => return Err(GpuError::NotImplemented(Backend::Metal)),
            };
            let _pool = Pool::new()?;
            // The base allocation already checks the native compression family; the
            // descriptor admits only exact linear/sRGB partners with equal storage layout.
            let pixel = if format == source.format() { send!(image.ptr(), c"pixelFormat", usize) } else { shaped_format(format)? };
            let levels = Range { location: descriptor.base_mip as usize, length: descriptor.mip_count as usize };
            let slices = Range { location: descriptor.base_layer as usize, length: descriptor.layer_count as usize };
            let view = if swizzle.is_identity() {
                send!(image.ptr(), c"newTextureViewWithPixelFormat:textureType:levels:slices:", Object,
                    usize => pixel, usize => ty, Range => levels, Range => slices)
            } else {
                // Apple feature tables: texture swizzle from Apple2 or Mac2.
                // Fixed public selector and exact four-byte MTLTextureSwizzleChannels ABI.
                let device = self.0.device.ptr();
                if !metal_supports_family(device, 1002) && !metal_supports_family(device, 2002) { return Err(GpuError::NotImplemented(Backend::Metal)); }
                // SAFETY: static NUL-terminated Objective-C selector string.
                let selector = unsafe { sel_registerName(c"newTextureViewWithPixelFormat:textureType:levels:slices:swizzle:".as_ptr()) };
                if send!(image.ptr(), c"respondsToSelector:", i8, Sel => selector) == 0 { return Err(GpuError::NotImplemented(Backend::Metal)); }
                #[repr(C)]
                #[derive(Clone, Copy)]
                struct SwizzleChannels { red: u8, green: u8, blue: u8, alpha: u8 }
                use crate::image::ViewChannel::*;
                let [red, green, blue, alpha] = swizzle.0.map(|channel| match channel {
                    Zero => 0, One => 1, Red => 2, Green => 3, Blue => 4, Alpha => 5,
                });
                send!(image.ptr(), c"newTextureViewWithPixelFormat:textureType:levels:slices:swizzle:", Object,
                    usize => pixel, usize => ty, Range => levels, Range => slices, SwizzleChannels => SwizzleChannels { red, green, blue, alpha })
            };
            Owned::new(view, "native shaped image view").map(|object| self.own(object))
        }

        pub(crate) fn shaped_subresource_proxy(&self,image:&Rc<PersistentResource>,mip:u32,layer:u32,descriptor:TextureDescriptor,initialized:bool)->Result<Rc<PersistentResource>,GpuError>{
            self.same(image)?;let _pool=Pool::new()?;
            let levels=Range{location:mip as usize,length:1};let slices=Range{location:layer as usize,length:1};
            let proxy=self.own(Owned::new(send!(image.ptr(),c"newTextureViewWithPixelFormat:textureType:levels:slices:",Object,usize=>format(descriptor.format()),usize=>2,Range=>levels,Range=>slices),"shaped attachment 2D view")?);
            Self::set_initialized(&proxy,0,initialized);Ok(proxy)
        }

        pub(crate) fn create_view(&self, texture: &Rc<PersistentResource>, source: TextureDescriptor, view: TextureViewDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            self.create_view_format(texture,source,view,source.format(),crate::image::ViewSwizzle::IDENTITY)
        }
        pub(crate) fn create_view_format(&self,texture:&Rc<PersistentResource>,source:TextureDescriptor,view:TextureViewDescriptor,view_format:crate::TextureFormat,swizzle:crate::image::ViewSwizzle)->Result<Rc<PersistentResource>,GpuError>{
            self.same(texture)?;
            view.validate(source)?;source.validate_view_format(view_format)?;
            if !swizzle.is_identity()&&(view.aspect!=crate::api::TextureAspect::Color||source.samples()!=1||!source.usage().contains(crate::TextureUsage::SAMPLED)){return Err(GpuError::InvalidDescriptor("swizzle requires sampled single-sample color view"));}
            if swizzle.is_identity() && view_format==source.format() && view.base_mip == 0 && view.mip_count == source.mip_levels() { return Ok(Rc::clone(texture)); }
            let _pool = Pool::new()?;
            let levels = Range { location: view.base_mip as usize, length: view.mip_count as usize };
            let slices = Range { location: 0, length: 1 };
            let texture_type = if source.samples() == 1 { 2 } else { 4 };
            let native=if swizzle.is_identity(){send!(texture.ptr(),c"newTextureViewWithPixelFormat:textureType:levels:slices:",Object,usize=>format(view_format),usize=>texture_type,Range=>levels,Range=>slices)}else{
                let device=self.0.device.ptr();if !metal_supports_family(device,1002)&&!metal_supports_family(device,2002){return Err(GpuError::NotImplemented(Backend::Metal));}
                // SAFETY: static selector and exact four-byte MTLTextureSwizzleChannels ABI.
                let selector=unsafe{sel_registerName(c"newTextureViewWithPixelFormat:textureType:levels:slices:swizzle:".as_ptr())};
                if send!(texture.ptr(),c"respondsToSelector:",i8,Sel=>selector)==0{return Err(GpuError::NotImplemented(Backend::Metal));}
                #[repr(C)] #[derive(Clone,Copy)] struct SwizzleChannels {red:u8,green:u8,blue:u8,alpha:u8}
                use crate::image::ViewChannel::*;
                let [red,green,blue,alpha]=swizzle.0.map(|channel|match channel{Zero=>0,One=>1,Red=>2,Green=>3,Blue=>4,Alpha=>5});
                send!(texture.ptr(),c"newTextureViewWithPixelFormat:textureType:levels:slices:swizzle:",Object,usize=>format(view_format),usize=>texture_type,Range=>levels,Range=>slices,SwizzleChannels=>SwizzleChannels{red,green,blue,alpha})
            };
            Owned::new(native,"native texture view").map(|object|self.own(object))
        }

        pub(crate) fn create_sampler(&self, descriptor: SamplerDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            descriptor.validate()?;
            if descriptor.uses_border() && (!cfg!(target_os = "macos") || !metal_supports_family(self.0.device.ptr(), 2002)) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let _pool = Pool::new()?;
            let class = class(c"MTLSamplerDescriptor", "MTLSamplerDescriptor")?;
            let raw = object(send!(class, c"alloc", Object), "MTLSamplerDescriptor alloc")?;
            let desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLSamplerDescriptor init")?;
            send!(desc.ptr(), c"setSAddressMode:", (), usize => address(descriptor.address_u));
            send!(desc.ptr(), c"setTAddressMode:", (), usize => address(descriptor.address_v));
            send!(desc.ptr(), c"setRAddressMode:", (), usize => address(descriptor.address_w));
            if descriptor.uses_border() {
                let border = match descriptor.border_color { crate::api::BorderColor::TransparentBlack => 0, crate::api::BorderColor::OpaqueBlack => 1, crate::api::BorderColor::OpaqueWhite => 2 };
                send!(desc.ptr(), c"setBorderColor:", (), usize => border);
            }
            send!(desc.ptr(), c"setMinFilter:", (), usize => if descriptor.min_filter == FilterMode::Linear { 1 } else { 0 });
            send!(desc.ptr(), c"setMagFilter:", (), usize => if descriptor.mag_filter == FilterMode::Linear { 1 } else { 0 });
            send!(desc.ptr(), c"setMipFilter:", (), usize => if descriptor.mip_filter == FilterMode::Linear { 2 } else { 1 });
            send!(desc.ptr(), c"setLodMinClamp:", (), f32 => descriptor.min_lod);
            send!(desc.ptr(), c"setLodMaxClamp:", (), f32 => descriptor.max_lod);
            send!(desc.ptr(), c"setMaxAnisotropy:", (), usize => descriptor.anisotropy as usize);
            if let Some(mode) = descriptor.compare { send!(desc.ptr(), c"setCompareFunction:", (), usize => compare(mode)); }
            Owned::new(send!(self.0.device.ptr(), c"newSamplerStateWithDescriptor:", Object, Object => desc.ptr()),
                "newSamplerStateWithDescriptor:").map(|object| self.own(object))
        }

        pub(crate) fn fill_buffer_regions(&self, buffer: &Rc<PersistentResource>, regions: &[crate::native_device::BufferFillRegion]) -> Result<(), GpuError> {
            self.same(buffer)?;
            let native: Vec<_> = regions.iter().map(|region| Ok((Range {
                location: usize::try_from(region.offset).map_err(|_| GpuError::SizeOverflow)?,
                length: usize::try_from(region.size).map_err(|_| GpuError::SizeOverflow)?,
            }, region.value))).collect::<Result<_, GpuError>>()?;
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for (range, value) in native {
                send!(blit.as_ptr(), c"fillBuffer:range:value:", (), Object => buffer.ptr(), Range => range, u8 => value);
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[buffer])
        }

        pub(crate) fn copy_buffer_batch(&self, source: &Rc<PersistentResource>, destination: &Rc<PersistentResource>,
            regions: &[crate::native_device::BufferCopyRegion]) -> Result<(), GpuError> {
            self.same(source)?; self.same(destination)?;
                let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for region in regions {
                send!(blit.as_ptr(), c"copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:", (),
                    Object => source.ptr(), usize => usize::try_from(region.source_offset).map_err(|_| GpuError::SizeOverflow)?,
                    Object => destination.ptr(), usize => usize::try_from(region.destination_offset).map_err(|_| GpuError::SizeOverflow)?,
                    usize => usize::try_from(region.size).map_err(|_| GpuError::SizeOverflow)?);
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[source, destination])
        }

        pub(crate) fn copy_buffer_async(&self,source:&Rc<PersistentResource>,source_offset:u64,destination:&Rc<PersistentResource>,destination_offset:u64,size:u64)->Result<PersistentBufferCopySubmission,GpuError>{
            self.copy_buffer_batch_async(source,destination,&[crate::native_device::BufferCopyRegion{source_offset,destination_offset,size}])
        }

        pub(crate) fn copy_buffer_batch_async(&self,source:&Rc<PersistentResource>,destination:&Rc<PersistentResource>,regions:&[crate::native_device::BufferCopyRegion])->Result<PersistentBufferCopySubmission,GpuError>{
            self.same(source)?;self.same(destination)?;
            if self.0.presentation_leases.get()!=0{return Err(GpuError::DeviceBusy);}
            if regions.is_empty()||regions.len()>4096{return Err(GpuError::InvalidDescriptor("async copy batch count"));}
            let spans:Vec<_>=regions.iter().map(|region|Ok::<_,GpuError>((usize::try_from(region.source_offset).map_err(|_|GpuError::SizeOverflow)?,usize::try_from(region.destination_offset).map_err(|_|GpuError::SizeOverflow)?,usize::try_from(region.size).map_err(|_|GpuError::SizeOverflow)?))).collect::<Result<_,_>>()?;
            let _pool=Pool::new()?;
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"async commandBuffer")?;
            let command=Owned::new(send!(command.as_ptr(),c"retain",Object),"retain async command buffer")?;
            let blit=object(send!(command.ptr(),c"blitCommandEncoder",Object),"async blitCommandEncoder")?;
            for (source_offset,destination_offset,size) in spans{
                send!(blit.as_ptr(),c"copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:",(),Object=>source.ptr(),usize=>source_offset,Object=>destination.ptr(),usize=>destination_offset,usize=>size);
            }
            send!(blit.as_ptr(),c"endEncoding",());
            let resources=vec![Rc::clone(source),Rc::clone(destination)];
            self.0.busy.set(true);
            send!(command.ptr(),c"commit",());
            Ok(PersistentBufferCopySubmission{context:Rc::clone(&self.0),command:Some(command),resources:Some(resources),error:None,profiled:false,timing:None})
        }
        pub(crate) fn copy_buffer(&self, source: &Rc<PersistentResource>, source_offset: u64,
            destination: &Rc<PersistentResource>, destination_offset: u64, size: u64) -> Result<(), GpuError> {
            self.same(source)?;
            self.same(destination)?;
            let source_offset = usize::try_from(source_offset).map_err(|_| GpuError::SizeOverflow)?;
            let destination_offset = usize::try_from(destination_offset).map_err(|_| GpuError::SizeOverflow)?;
            let size = usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?;
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            // Public portable copy validation checked the complete ranges and
            // rejected overlapping same-buffer regions. Metal retains the
            // resources referenced by the command buffer by default.
            send!(blit.as_ptr(), c"copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:", (),
                Object => source.ptr(), usize => source_offset, Object => destination.ptr(),
                usize => destination_offset, usize => size);
            send!(blit.as_ptr(), c"endEncoding", ());
            self.complete(command, &[source, destination])
        }


        fn complete(&self, command: NonNull<c_void>, resources: &[&Rc<PersistentResource>]) -> Result<(), GpuError> {
            send!(command.as_ptr(), c"commit", ());
            send!(command.as_ptr(), c"waitUntilCompleted", ());
            let status = send!(command.as_ptr(), c"status", usize);
            if status == STATUS_COMPLETED { return Ok(()); }
            if status != 5 {
                // A conforming wait yields Completed or Error. Otherwise hold
                // the command, referenced resources and context indefinitely.
                self.0.quarantined.set(true);
                if let Some(retained) = NonNull::new(send!(command.as_ptr(), c"retain", Object)) {
                    std::mem::forget(Owned(retained));
                }
                for resource in resources { std::mem::forget(Rc::clone(resource)); }
                std::mem::forget(Rc::clone(&self.0));
            }
            Err(GpuError::MetalCommandFailed(status))
        }

        fn texture_rows(descriptor: TextureDescriptor, extent: crate::Extent2d) -> Result<(usize, usize, usize, usize, usize), GpuError> {
            let width = extent.width() as usize;
            let height = extent.height() as usize;
            let row = width.checked_mul(descriptor.format().bytes_per_texel() as usize).ok_or(GpuError::SizeOverflow)?;
            let padded = row.checked_add(255).ok_or(GpuError::SizeOverflow)? & !255;
            let total = padded.checked_mul(height).ok_or(GpuError::SizeOverflow)?;
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            Ok((width, height, row, padded, total))
        }

        pub(crate) fn staging(&self, size: usize) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            const LIMIT: usize = 32 * 1024 * 1024;
            let mut cache = self.1.borrow_mut();
            if let Some((capacity, buffer)) = cache.as_ref() {
                if Rc::strong_count(buffer) == 1 && *capacity >= size && size != 0 { return Ok(Rc::clone(buffer)); }
            }
            let reusable = size != 0 && size <= LIMIT && cache.as_ref().is_none_or(|(_, buffer)| Rc::strong_count(buffer) == 1);
            let capacity = if reusable { size.max(4096).next_power_of_two() } else { size };
            let resource = new_buffer(&self.0.device, capacity)?;
            let resource = self.own(resource);
            self.initialize_buffer(&resource, capacity as u64)?;
            if reusable { *cache = Some((capacity, Rc::clone(&resource))); }
            Ok(resource)
        }

        fn set_initialized(texture: &PersistentResource, mip: u32, success: bool) {
            let mask = 1u32 << mip;
            let old = texture.initialized_mips.get();
            texture.initialized_mips.set(if success { old | mask } else { old & !mask });
        }

        pub(crate) fn upload_texture_regions(&self, texture: &Rc<PersistentResource>, descriptor: TextureDescriptor, uploads: &[crate::native_device::ColorUpload<'_>]) -> Result<(), GpuError> {
            self.same(texture)?;
            let mut layouts = Vec::with_capacity(uploads.len());
            let mut total = 0usize;
            for upload in uploads {
                let region = upload.region;
                if !region.validate(descriptor)? && texture.initialized_mips.get() & (1u32 << region.mip) == 0 {
                    return Err(GpuError::InvalidDescriptor("partial upload requires initialized Metal texture mip"));
                }
                let (width, height, row, padded, bytes) = Self::texture_rows(descriptor, region.extent)?;
                // Each padded image occupies a multiple of 256 bytes.
                layouts.push((total, width, height, row, padded));
                total = total.checked_add(bytes).ok_or(GpuError::SizeOverflow)?;
            }
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            let _pool = Pool::new()?;
            let staging = self.staging(total)?;
            let contents = object(send!(staging.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            for (upload, &(offset, _, height, row, padded)) in uploads.iter().zip(&layouts) {
                for y in 0..height {
                    // SAFETY: tightly packed input and disjoint checked aligned staging ranges.
                    unsafe { ptr::copy_nonoverlapping(upload.bytes.as_ptr().add(y * row), contents.as_ptr().add(offset + y * padded), row) };
                }
            }
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for (upload, &(offset, width, height, _, padded)) in uploads.iter().zip(&layouts) {
                let region = upload.region;
                let origin = Origin { x: region.x as usize, y: region.y as usize, z: 0 };
                let size = Size { width, height, depth: 1 };
                send!(blit.as_ptr(), c"copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                    Object => staging.ptr(), usize => offset, usize => padded, usize => 0, Size => size,
                    Object => texture.ptr(), usize => 0, usize => region.mip as usize, Origin => origin);
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &[texture, &staging]);
            for upload in uploads { Self::set_initialized(texture, upload.region.mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn read_texture_regions(&self, texture: &Rc<PersistentResource>, descriptor: TextureDescriptor, reads: &mut [crate::native_device::ColorRead<'_>]) -> Result<(), GpuError> {
            self.same(texture)?;
            let mut layouts = Vec::with_capacity(reads.len());
            let mut total = 0usize;
            for read in reads.iter() {
                let region = read.region;
                if texture.initialized_mips.get() & (1u32 << region.mip) == 0 {
                    return Err(GpuError::InvalidDescriptor("cannot read uninitialized Metal texture mip"));
                }
                let (width, height, row, padded, bytes) = Self::texture_rows(descriptor, region.extent)?;
                layouts.push((total, width, height, row, padded));
                total = total.checked_add(bytes).ok_or(GpuError::SizeOverflow)?;
            }
            if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
            let _pool = Pool::new()?;
            let staging = self.staging(total)?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for (read, &(offset, width, height, _, padded)) in reads.iter().zip(&layouts) {
                let region = read.region;
                let origin = Origin { x: region.x as usize, y: region.y as usize, z: 0 };
                let size = Size { width, height, depth: 1 };
                send!(blit.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:", (),
                    Object => texture.ptr(), usize => 0, usize => region.mip as usize, Origin => origin, Size => size,
                    Object => staging.ptr(), usize => offset, usize => padded, usize => 0);
            }
            send!(blit.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &[texture, &staging]);
            if completed.is_err() { for read in reads.iter() { Self::set_initialized(texture, read.region.mip, false); } }
            completed?;
            let contents = object(send!(staging.ptr(), c"contents", Object), "MTLBuffer contents")?.cast::<u8>();
            for (read, &(offset, _, height, row, padded)) in reads.iter_mut().zip(&layouts) {
                for y in 0..height {
                    // SAFETY: synchronized initialized staging rows; caller output lengths are exact; padding is not exposed.
                    unsafe { ptr::copy_nonoverlapping(contents.as_ptr().add(offset + y * padded), read.output.as_mut_ptr().add(y * row), row) };
                }
            }
            Ok(())
        }

        pub(crate) fn clear_textures(&self, clears: &[(&Rc<PersistentResource>, u32, [f32;4])]) -> Result<(), GpuError> {
            for (texture, _, _) in clears { self.same(texture)?; }
            let _pool = Pool::new()?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            for &(texture, mip, color) in clears {
                let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
                let attachment = color_attachment(pass.as_ptr())?;
                send!(attachment, c"setTexture:", (), Object => texture.ptr());
                send!(attachment, c"setLevel:", (), usize => mip as usize);
                send!(attachment, c"setLoadAction:", (), usize => LOAD_CLEAR);
                send!(attachment, c"setStoreAction:", (), usize => STORE);
                let color = ClearColor { red: f64::from(color[0]), green: f64::from(color[1]), blue: f64::from(color[2]), alpha: f64::from(color[3]) };
                send!(attachment, c"setClearColor:", (), ClearColor => color);
                let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object, Object => pass.as_ptr()), "renderCommandEncoderWithDescriptor")?;
                send!(encoder.as_ptr(), c"endEncoding", ());
            }
            let owners: Vec<_> = clears.iter().map(|(texture, _, _)| *texture).collect();
            let completed = self.complete(command, &owners);
            for &(texture, mip, _) in clears { Self::set_initialized(texture, mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn supports_color_resolve(&self)->bool{
            metal_supports_family(self.0.device.ptr(),1003)||metal_supports_family(self.0.device.ptr(),2002)
        }
        pub(crate) fn resolve_color_attachments(&self,pairs:&[crate::native_device::PreparedColorResolve<'_,PersistentResource>])->Result<(),GpuError>{
            if !self.supports_color_resolve(){return Err(GpuError::NotImplemented(Backend::Metal));}
            let mut owners=Vec::with_capacity(pairs.len()*2);
            for &(source,src_mip,destination,_) in pairs{
                self.same(source)?;self.same(destination)?;
                if Rc::ptr_eq(source,destination)||source.initialized_mips.get()&(1<<src_mip)==0{return Err(GpuError::InvalidDescriptor("native color resolve requires initialized source and distinct destination"));}
                owners.push(source);owners.push(destination);
            }
            let _pool=Pool::new()?;let class=class(c"MTLRenderPassDescriptor","MTLRenderPassDescriptor")?;
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            for &(source,src_mip,destination,dst_mip) in pairs{
                let pass=object(send!(class,c"renderPassDescriptor",Object),"renderPassDescriptor")?;
                let attachment=color_attachment(pass.as_ptr())?;
                send!(attachment,c"setTexture:",(),Object=>source.ptr());send!(attachment,c"setLevel:",(),usize=>src_mip as usize);
                send!(attachment,c"setLoadAction:",(),usize=>1);send!(attachment,c"setStoreAction:",(),usize=>3);
                send!(attachment,c"setResolveTexture:",(),Object=>destination.ptr());send!(attachment,c"setResolveLevel:",(),usize=>dst_mip as usize);
                let encoder=object(send!(command.as_ptr(),c"renderCommandEncoderWithDescriptor:",Object,Object=>pass.as_ptr()),"color resolve encoder")?;
                send!(encoder.as_ptr(),c"endEncoding",());
            }
            let completed=self.complete(command,&owners);
            for &(source,src_mip,destination,dst_mip) in pairs{Self::set_initialized(destination,dst_mip,completed.is_ok());if completed.is_err(){Self::set_initialized(source,src_mip,false);}}
            completed
        }

        pub(crate) fn supports_depth_resolve(&self)->bool{
            // Apple's family table guarantees depth resolve and combined store/resolve from Apple3/Mac2.
            metal_supports_family(self.0.device.ptr(),1003)||metal_supports_family(self.0.device.ptr(),2002)
        }

        pub(crate) fn resolve_depth_textures(&self,resolves:&[DepthResolvePair<'_>])->Result<(),GpuError>{
            if !self.supports_depth_resolve(){return Err(GpuError::NotImplemented(Backend::Metal));}
            let mut owners=Vec::with_capacity(resolves.len()*2);
            for &(source,destination,_,_) in resolves{
                self.same(source)?;self.same(destination)?;
                if Rc::ptr_eq(source,destination)||source.initialized_mips.get()&1==0{return Err(GpuError::InvalidDescriptor("depth resolve requires initialized distinct native source"));}
                owners.push(source);owners.push(destination);
            }
            let _pool=Pool::new()?;let class=class(c"MTLRenderPassDescriptor","MTLRenderPassDescriptor")?;
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            for &(source,destination,mip,mode) in resolves{
                use crate::native_device::DepthResolveMode;
                let pass=object(send!(class,c"renderPassDescriptor",Object),"renderPassDescriptor")?;
                let attachment=object(send!(pass.as_ptr(),c"depthAttachment",Object),"depthAttachment")?;
                // SAFETY: fixed documented selector and admitted GPU family.
                let selector=unsafe{sel_registerName(c"setDepthResolveFilter:".as_ptr())};
                if send!(attachment.as_ptr(),c"respondsToSelector:",i8,Sel=>selector)==0{return Err(GpuError::NotImplemented(Backend::Metal));}
                send!(attachment.as_ptr(),c"setTexture:",(),Object=>source.ptr());
                send!(attachment.as_ptr(),c"setLevel:",(),usize=>0);
                send!(attachment.as_ptr(),c"setLoadAction:",(),usize=>1); // Load existing samples
                send!(attachment.as_ptr(),c"setStoreAction:",(),usize=>3); // StoreAndMultisampleResolve
                send!(attachment.as_ptr(),c"setResolveTexture:",(),Object=>destination.ptr());
                send!(attachment.as_ptr(),c"setResolveLevel:",(),usize=>mip as usize);
                send!(attachment.as_ptr(),c"setDepthResolveFilter:",(),usize=>match mode{DepthResolveMode::SampleZero=>0,DepthResolveMode::Minimum=>1,DepthResolveMode::Maximum=>2});
                let encoder=object(send!(command.as_ptr(),c"renderCommandEncoderWithDescriptor:",Object,Object=>pass.as_ptr()),"depth resolve encoder")?;
                send!(encoder.as_ptr(),c"endEncoding",());
            }
            let completed=self.complete(command,&owners);
            for &(source,destination,mip,_) in resolves{Self::set_initialized(destination,mip,completed.is_ok());if completed.is_err(){Self::set_initialized(source,0,false);}}
            completed
        }

        pub(crate) fn clear_depth_textures(&self, targets: &[crate::render_plan::PreparedDepthClear<'_, PersistentResource>]) -> Result<(), GpuError> {
            for &(texture, _, _, _, _) in targets { self.same(texture)?; }
            let owners: Vec<_> = targets.iter().map(|target| target.0).collect();
            let _pool = Pool::new()?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            for &(texture, descriptor, mip, depth, stencil) in targets {
                let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
                let attachment = object(send!(pass.as_ptr(), c"depthAttachment", Object), "depthAttachment")?;
                send!(attachment.as_ptr(), c"setTexture:", (), Object => texture.ptr());
                send!(attachment.as_ptr(), c"setLevel:", (), usize => mip as usize);
                send!(attachment.as_ptr(), c"setLoadAction:", (), usize => LOAD_CLEAR);
                send!(attachment.as_ptr(), c"setStoreAction:", (), usize => STORE);
                send!(attachment.as_ptr(), c"setClearDepth:", (), f64 => f64::from(depth));
                if descriptor.format().has_stencil() {
                    let attachment = object(send!(pass.as_ptr(), c"stencilAttachment", Object), "stencilAttachment")?;
                    send!(attachment.as_ptr(), c"setTexture:", (), Object => texture.ptr());
                    send!(attachment.as_ptr(), c"setLevel:", (), usize => mip as usize);
                    send!(attachment.as_ptr(), c"setLoadAction:", (), usize => LOAD_CLEAR);
                    send!(attachment.as_ptr(), c"setStoreAction:", (), usize => STORE);
                    send!(attachment.as_ptr(), c"setClearStencil:", (), u32 => u32::from(stencil));
                }
                let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object, Object => pass.as_ptr()), "depth clear encoder")?;
                send!(encoder.as_ptr(), c"endEncoding", ());
            }
            let completed = self.complete(command, &owners);
            for &(texture, _, mip, _, _) in targets { Self::set_initialized(texture, mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn copy_textures(&self, copies: &[crate::render_plan::PreparedColorCopy<'_, PersistentResource>]) -> Result<(), GpuError> {
            let mut owners = Vec::with_capacity(copies.len() * 2);
            for &(source, src, destination, dst, whole_destination) in copies {
                self.same(source)?;
                self.same(destination)?;
                if (Rc::ptr_eq(source, destination) && src.mip==dst.mip) || source.initialized_mips.get() & (1 << src.mip) == 0
                    || !whole_destination && destination.initialized_mips.get() & (1 << dst.mip) == 0 {
                    return Err(GpuError::InvalidDescriptor("texture copy requires distinct subresources and initialized read/partial destination"));
                }
                owners.push(source); owners.push(destination);
            }
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let encoder = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            for &(source, src, destination, dst, _) in copies {
                let src_origin = Origin { x: src.x as usize, y: src.y as usize, z: 0 };
                let dst_origin = Origin { x: dst.x as usize, y: dst.y as usize, z: 0 };
                let size = Size { width: src.extent.width() as usize, height: src.extent.height() as usize, depth: 1 };
                send!(encoder.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                    Object => source.ptr(), usize => 0, usize => src.mip as usize, Origin => src_origin, Size => size,
                    Object => destination.ptr(), usize => 0, usize => dst.mip as usize, Origin => dst_origin);
            }
            send!(encoder.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &owners);
            for &(_, _, destination, dst, _) in copies { Self::set_initialized(destination, dst.mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn execute_transfer_commands(&self,commands:&[crate::render_plan::PreparedTransferCommand<'_,PersistentResource,PersistentResource>])->Result<(),GpuError>{
            self.execute_transfer_commands_inner(commands,false,false).map(|_|())
        }
        pub(crate) fn execute_buffer_commands_async(&self,commands:&[crate::render_plan::PreparedTransferCommand<'_,PersistentResource,PersistentResource>],profiled:bool)->Result<PersistentBufferCopySubmission,GpuError>{
            self.execute_transfer_commands_inner(commands,true,profiled)?.ok_or(GpuError::InvalidNativeHandle("async Metal buffer ticket"))
        }
        fn execute_transfer_commands_inner(&self, commands: &[crate::render_plan::PreparedTransferCommand<'_, PersistentResource, PersistentResource>],deferred:bool,profiled:bool) -> Result<Option<PersistentBufferCopySubmission>, GpuError> {
            use crate::render_plan::{PreparedTransferCommand as Transfer, PreparedColorCommand as Color, PreparedBufferCommand as Buffer};
            use crate::native_device::ColorRegion;
            if deferred{
                if commands.is_empty()||commands.len()>64||commands.iter().any(|command|!matches!(command,Transfer::Buffer(_))){return Err(GpuError::InvalidDescriptor("async command list limited to ordinary buffer operations"));}
                if self.0.presentation_leases.get()!=0{return Err(GpuError::DeviceBusy);}
            }
            enum Recorded<'a> {
                Clear(&'a Rc<PersistentResource>, u32, [f32;4]),
                Copy(&'a Rc<PersistentResource>, ColorRegion, &'a Rc<PersistentResource>, ColorRegion),
                Fill(&'a Rc<PersistentResource>, Range, u8),
                BufferCopy(&'a Rc<PersistentResource>, usize, &'a Rc<PersistentResource>, usize, usize),
                BufferTexture(&'a Rc<PersistentResource>, usize, usize, usize, &'a Rc<PersistentResource>, ColorRegion, bool),
            }
            let mut writes: Vec<(&Rc<PersistentResource>, u32)> = Vec::with_capacity(commands.len());
            let mut owners: Vec<&Rc<PersistentResource>> = Vec::with_capacity(commands.len() * 2);
            let mut prepared = Vec::with_capacity(commands.len());
            let size = |v| usize::try_from(v).map_err(|_| GpuError::SizeOverflow);
            let initialized = |writes: &[(&Rc<PersistentResource>, u32)], texture: &Rc<PersistentResource>, mip: u32| {
                texture.initialized_mips.get() & (1u32 << mip) != 0 || writes.iter().any(|(prior, level)| Rc::ptr_eq(prior, texture) && *level == mip)
            };
            // Validate full resource ownership, predicted image initialization
            // and all native integer conversions before recording.
            for command in commands {
                match command {
                    Transfer::Color(Color::Clear(texture, mip, color)) => {
                        self.same(texture)?;
                        owners.push(*texture); writes.push((*texture, *mip));
                        prepared.push(Recorded::Clear(texture, *mip, *color));
                    }
                    Transfer::Color(Color::Copy((source, src, destination, dst, whole))) => {
                        self.same(source)?; self.same(destination)?;
                        if (Rc::ptr_eq(source, destination) && src.mip==dst.mip) || !initialized(&writes, source, src.mip)
                            || !whole && !initialized(&writes, destination, dst.mip) {
                            return Err(GpuError::InvalidDescriptor("ordered copy aliases source or requires initialized mip"));
                        }
                        owners.push(*source); owners.push(*destination); writes.push((*destination, dst.mip));
                        prepared.push(Recorded::Copy(source, *src, destination, *dst));
                    }
                    Transfer::Buffer(Buffer::Fill(buffer, region)) => {
                        self.same(buffer)?;
                        owners.push(*buffer);
                        prepared.push(Recorded::Fill(buffer, Range { location: size(region.offset)?, length: size(region.size)? }, region.value));
                    }
                    Transfer::Buffer(Buffer::Copy(source, destination, region)) => {
                        self.same(source)?; self.same(destination)?;
                        if Rc::ptr_eq(source, destination) { return Err(GpuError::InvalidDescriptor("ordered buffer copy aliases source")); }
                        owners.push(*source); owners.push(*destination);
                        prepared.push(Recorded::BufferCopy(source, size(region.source_offset)?, destination, size(region.destination_offset)?, size(region.size)?));
                    }
                    Transfer::BufferTexture(buffer, layout, texture, descriptor, region, bytes, upload) => {
                        self.same(buffer)?; self.same(texture)?;
                        if (!upload || !region.validate(*descriptor)?) && !initialized(&writes, texture, region.mip) {
                            return Err(GpuError::InvalidDescriptor("buffer texture copy requires initialized read or partial destination"));
                        }
                        owners.push(*buffer); owners.push(*texture);
                        if *upload { writes.push((*texture, region.mip)); }
                        prepared.push(Recorded::BufferTexture(buffer, size(layout.offset)?, size(u64::from(layout.row_pitch))?, size(*bytes)?, texture, *region, *upload));
                    }
                }
            }
            let _pool = Pool::new()?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            // Native command buffer executes these tracked encoders in order.
            for operation in prepared {
                match operation {
                    Recorded::Clear(texture, mip, color) => {
                        let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
                        let attachment = color_attachment(pass.as_ptr())?;
                        send!(attachment, c"setTexture:", (), Object => texture.ptr());
                        send!(attachment, c"setLevel:", (), usize => mip as usize);
                        send!(attachment, c"setLoadAction:", (), usize => LOAD_CLEAR);
                        send!(attachment, c"setStoreAction:", (), usize => STORE);
                        let color = ClearColor { red: f64::from(color[0]), green: f64::from(color[1]), blue: f64::from(color[2]), alpha: f64::from(color[3]) };
                        send!(attachment, c"setClearColor:", (), ClearColor => color);
                        let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object, Object => pass.as_ptr()), "renderCommandEncoderWithDescriptor")?;
                        send!(encoder.as_ptr(), c"endEncoding", ());
                    }
                    other => {
                        let encoder = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
                        match other {
                            Recorded::Copy(source, src, destination, dst) => {
                                let src_origin = Origin { x: src.x as usize, y: src.y as usize, z: 0 };
                                let dst_origin = Origin { x: dst.x as usize, y: dst.y as usize, z: 0 };
                                let size = Size { width: src.extent.width() as usize, height: src.extent.height() as usize, depth: 1 };
                                send!(encoder.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                                    Object => source.ptr(), usize => 0, usize => src.mip as usize, Origin => src_origin, Size => size,
                                    Object => destination.ptr(), usize => 0, usize => dst.mip as usize, Origin => dst_origin);
                            }
                            Recorded::Fill(buffer, range, value) =>
                                send!(encoder.as_ptr(), c"fillBuffer:range:value:", (), Object => buffer.ptr(), Range => range, u8 => value),
                            Recorded::BufferCopy(source, src, destination, dst, size) =>
                                send!(encoder.as_ptr(), c"copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:", (), Object => source.ptr(), usize => src, Object => destination.ptr(), usize => dst, usize => size),
                            Recorded::BufferTexture(buffer, offset, pitch, span, texture, region, upload) => {
                                let origin = Origin { x: region.x as usize, y: region.y as usize, z: 0 };
                                let size = Size { width: region.extent.width() as usize, height: region.extent.height() as usize, depth: 1 };
                                if upload {
                                    send!(encoder.as_ptr(), c"copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                                        Object => buffer.ptr(), usize => offset, usize => pitch, usize => span, Size => size,
                                        Object => texture.ptr(), usize => 0, usize => region.mip as usize, Origin => origin);
                                } else {
                                    send!(encoder.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:", (),
                                        Object => texture.ptr(), usize => 0, usize => region.mip as usize, Origin => origin, Size => size,
                                        Object => buffer.ptr(), usize => offset, usize => pitch, usize => span);
                                }
                            }
                            Recorded::Clear(..) => unreachable!("clear uses render encoder"),
                        }
                        send!(encoder.as_ptr(), c"endEncoding", ());
                    }
                }
            }
            if deferred{
                let command=Owned::new(send!(command.as_ptr(),c"retain",Object),"retain ordered async command")?;
                if profiled{
                    // SAFETY: fixed public MTLCommandBuffer timestamp selectors.
                    let start=unsafe{sel_registerName(c"GPUStartTime".as_ptr())};let end=unsafe{sel_registerName(c"GPUEndTime".as_ptr())};
                    if send!(command.ptr(),c"respondsToSelector:",i8,Sel=>start)==0||send!(command.ptr(),c"respondsToSelector:",i8,Sel=>end)==0{return Err(GpuError::NotImplemented(Backend::Metal));}
                }
                let resources=owners.into_iter().cloned().collect();
                self.0.busy.set(true);send!(command.ptr(),c"commit",());
                return Ok(Some(PersistentBufferCopySubmission{context:Rc::clone(&self.0),command:Some(command),resources:Some(resources),error:None,profiled,timing:None}));
            }
            let completed = self.complete(command, &owners);
            for (texture, mip) in writes { Self::set_initialized(texture, mip, completed.is_ok()); }
            completed.map(|_|None)
        }

        pub(crate) fn supports_float32_filtering(&self) -> bool {
            // Fixed documented hardware capability; guard older runtimes.
            // https://developer.apple.com/documentation/metal/mtldevice/supports32bitfloatfiltering
            // SAFETY: fixed static NUL-terminated Objective-C selector.
            let selector = unsafe { sel_registerName(c"supports32BitFloatFiltering".as_ptr()) };
            let device = self.0.device.ptr();
            send!(device, c"respondsToSelector:", i8, Sel => selector) != 0
                && send!(device, c"supports32BitFloatFiltering", i8) != 0
        }

        pub(crate) fn generate_mips(&self, texture: &Rc<PersistentResource>, descriptor: TextureDescriptor) -> Result<(), GpuError> {
            self.same(texture)?;
            if matches!(descriptor.format(), TextureFormat::R32Float | TextureFormat::Rg32Float | TextureFormat::Rgba32Float) && !self.supports_float32_filtering() { return Err(GpuError::NotImplemented(Backend::Metal)); }
            if texture.initialized_mips.get() & 1 == 0 {
                return Err(GpuError::InvalidDescriptor("mip generation requires initialized base level"));
            }
            let _pool = Pool::new()?;
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let encoder = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder")?;
            send!(encoder.as_ptr(), c"generateMipmapsForTexture:", (), Object => texture.ptr());
            send!(encoder.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &[texture]);
            for mip in 1..descriptor.mip_levels() { Self::set_initialized(texture, mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn create_compute_pipeline(&self, shader: &crate::shader::ComputeMapShader) -> Result<Rc<PersistentResource>, GpuError> {
            self.create_compute_pipeline_source(shader.metal(), shader.workgroup_size() as usize)
        }

        pub(crate) fn create_image_compute_pipeline(&self, shader: &crate::shader::ComputeImageMapShader) -> Result<Rc<PersistentResource>, GpuError> {
            self.create_compute_pipeline_source(shader.metal(), 64)
        }

        fn create_compute_pipeline_source(&self, source: &str, threads: usize) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            let _pool = Pool::new()?;
            let library = self.create_shader(source)?;
            let name = string(c"gpu_compute")?;
            let function = Owned::new(send!(library.ptr(), c"newFunctionWithName:", Object, Object => name), "gpu_compute")?;
            let mut error: Object = ptr::null_mut();
            let pipeline = self.own(Owned::new(send!(self.0.device.ptr(), c"newComputePipelineStateWithFunction:error:", Object,
                Object => function.ptr(), *mut Object => &mut error), "newComputePipelineStateWithFunction:error:")?);
            let limit = send!(pipeline.ptr(), c"maxTotalThreadsPerThreadgroup", usize);
            if threads > limit { return Err(GpuError::InvalidDescriptor("Metal compute workgroup exceeds native pipeline limit")); }
            Ok(pipeline)
        }

        fn cached_storage_view(&self,texture:&Rc<PersistentResource>,descriptor:TextureDescriptor,level:u32) -> Result<Rc<PersistentResource>,GpuError> {
            if descriptor.mip_levels()==1 && level==0 { return Ok(Rc::clone(texture)); }
            if let Some(view)=texture.storage_views.borrow().get(&level) { return Ok(Rc::clone(view)); }
            let view=self.create_view(texture,descriptor,TextureViewDescriptor { base_mip:level,mip_count:1,aspect:crate::api::TextureAspect::Color })?;
            if Rc::ptr_eq(texture,&view) { return Err(GpuError::InvalidDescriptor("Metal cached storage view must not alias its owner")); }
            texture.storage_views.borrow_mut().insert(level,Rc::clone(&view));
            Ok(view)
        }

        pub(crate) fn dispatch_image_compute_passes(&self,passes:&[crate::native_device::PreparedImageComputePass<'_,PersistentResource,PersistentResource,PersistentResource>]) -> Result<(),GpuError> {
            self.active()?;
            let _pool=Pool::new()?;
            let mut written=std::collections::BTreeSet::new();
            let mut prepared=Vec::with_capacity(passes.len());
            for pass in passes {
                self.same(pass.pipeline)?;self.same(pass.bounds)?;
                if send!(pass.bounds.ptr(),c"length",usize)<32{return Err(GpuError::InvalidDescriptor("image bounds uniform too short"));}
                let (source,source_descriptor,source_mip)=pass.source;
                let (destination,destination_descriptor,destination_mip)=pass.destination;
                let second=pass.second;
                self.same(source)?;self.same(destination)?;
                if let Some((second,_,_))=second { self.same(second)?; }
                for ((texture,descriptor,level),expected) in [((source,source_descriptor,source_mip),pass.formats[0]),((destination,destination_descriptor,destination_mip),pass.formats[1])].into_iter().chain(second.map(|entry|(entry,pass.formats[2]))) {
                    let expected=expected.ok_or(GpuError::InvalidDescriptor("missing declared storage image format"))?;
                    if level>=descriptor.mip_levels() || descriptor.format()!=expected || !descriptor.usage().contains(TextureUsage::STORAGE) || descriptor.samples()!=1 || send!(texture.ptr(),c"pixelFormat",usize)!=format(expected) {
                        return Err(GpuError::InvalidDescriptor("Metal exact storage mip descriptor mismatch"));
                    }
                }
                let initialized=|texture:&Rc<PersistentResource>,level:u32| texture.initialized_mips.get() & (1<<level)!=0 || written.contains(&(Rc::as_ptr(texture),level));
                if (Rc::ptr_eq(source,destination)&&source_mip==destination_mip) || !initialized(source,source_mip) || pass.partial&&!initialized(destination,destination_mip) || second.is_some_and(|(second,_,level)| (Rc::ptr_eq(second,source)&&source_mip==level)||(Rc::ptr_eq(second,destination)&&destination_mip==level)||!initialized(second,level)) {
                    return Err(GpuError::InvalidDescriptor("Metal image sequence source mip must be initialized and distinct"));
                }
                let source_view=self.cached_storage_view(source,source_descriptor,source_mip)?;
                let destination_view=self.cached_storage_view(destination,destination_descriptor,destination_mip)?;
                let second_view=second.map(|(texture,descriptor,level)|self.cached_storage_view(texture,descriptor,level)).transpose()?;
                written.insert((Rc::as_ptr(destination),destination_mip));
                prepared.push((pass.pipeline,source,destination,destination_mip,second,source_view,destination_view,second_view,pass.groups,pass.bounds));
            }
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            let mut owners=Vec::with_capacity(prepared.len()*8);
            for (pipeline,source,destination,_,second,source_view,destination_view,second_view,groups,bounds) in &prepared {
                // Serial encoders on one command buffer with default tracked
                // resource hazard handling; prior encoded stores feed later reads.
                let encoder=object(send!(command.as_ptr(),c"computeCommandEncoder",Object),"compute image encoder")?;
                send!(encoder.as_ptr(),c"setComputePipelineState:",(),Object=>pipeline.ptr());
                send!(encoder.as_ptr(),c"setTexture:atIndex:",(),Object=>source_view.ptr(),usize=>0);
                send!(encoder.as_ptr(),c"setTexture:atIndex:",(),Object=>destination_view.ptr(),usize=>1);
                send!(encoder.as_ptr(),c"setBuffer:offset:atIndex:",(),Object=>bounds.ptr(),usize=>0,usize=>0);
                if let Some(second)=second_view { send!(encoder.as_ptr(),c"setTexture:atIndex:",(),Object=>second.ptr(),usize=>2); }
                let group_size=Size { width:groups[0] as usize,height:groups[1] as usize,depth:1 };
                let threads=Size { width:8,height:8,depth:1 };
                send!(encoder.as_ptr(),c"dispatchThreadgroups:threadsPerThreadgroup:",(),Size=>group_size,Size=>threads);
                send!(encoder.as_ptr(),c"endEncoding",());
                owners.extend([*pipeline,*source,*destination,source_view,destination_view,*bounds]);
                if let Some((second,_,_))=second { owners.push(*second); }
                if let Some(second)=second_view { owners.push(second); }
            }
            let completed=self.complete(command,&owners);
            for (_,_,destination,mip,_,_,_,_,_,_) in &prepared { Self::set_initialized(destination,*mip,completed.is_ok()); }
            completed
        }

        pub(crate) fn dispatch_compute_passes(&self,passes:&[crate::native_device::PreparedBufferComputePass<'_,PersistentResource,PersistentResource>]) -> Result<(),GpuError> {
            self.active()?;
            let mut owners=Vec::with_capacity(passes.len()*5);
            for pass in passes {
                self.same(pass.pipeline)?;self.same(pass.source)?;self.same(pass.destination)?;self.same(pass.count)?;
                if let Some(second)=pass.second { self.same(second)?; }
                let bytes=std::array::from_fn::<_,3,_>(|i|pass.offsets[i]+u64::from(pass.elements)*pass.strides[i]);
                if pass.threads==0 || pass.groups[0]!=pass.elements.div_ceil(pass.threads) || [pass.source,pass.destination].into_iter().chain(pass.second).zip(bytes).any(|(buffer,size)|(send!(buffer.ptr(),c"length",usize) as u64)<size) || send!(pass.count.ptr(),c"length",usize)<16 {
                    return Err(GpuError::InvalidDescriptor("Metal buffer compute sequence binding range or groups"));
                }
                owners.extend([pass.pipeline,pass.source,pass.destination,pass.count]);
                if let Some(second)=pass.second { owners.push(second); }
            }
            let _pool=Pool::new()?;
            let command=object(send!(self.0.queue.ptr(),c"commandBuffer",Object),"commandBuffer")?;
            for pass in passes {
                let encoder=object(send!(command.as_ptr(),c"computeCommandEncoder",Object),"computeCommandEncoder")?;
                send!(encoder.as_ptr(),c"setComputePipelineState:",(),Object=>pass.pipeline.ptr());
                send!(encoder.as_ptr(),c"setBuffer:offset:atIndex:",(),Object=>pass.source.ptr(),usize=>pass.offsets[0] as usize,usize=>0);
                send!(encoder.as_ptr(),c"setBuffer:offset:atIndex:",(),Object=>pass.destination.ptr(),usize=>pass.offsets[1] as usize,usize=>1);
                send!(encoder.as_ptr(),c"setBuffer:offset:atIndex:",(),Object=>pass.count.ptr(),usize=>0,usize=>2);
                if let Some(second)=pass.second { send!(encoder.as_ptr(),c"setBuffer:offset:atIndex:",(),Object=>second.ptr(),usize=>pass.offsets[2] as usize,usize=>3); }
                let group_size=Size { width:pass.groups[0] as usize,height:1,depth:1 };
                let threads_per_group=Size { width:pass.threads as usize,height:1,depth:1 };
                send!(encoder.as_ptr(),c"dispatchThreadgroups:threadsPerThreadgroup:",(),Size=>group_size,Size=>threads_per_group);
                send!(encoder.as_ptr(),c"endEncoding",());
            }
            self.complete(command,&owners)
        }

        pub(crate) fn depth_raster_support(&self)->crate::api::DepthRasterSupport{
            crate::api::DepthRasterSupport{clamp_depth:metal_supports_family(self.0.device.ptr(),1007)||metal_supports_family(self.0.device.ptr(),2002),bounds:false,bias_clamp:true}
        }
        fn apply_depth_clip_mode(&self,encoder:NonNull<c_void>,clamp:bool)->Result<(),GpuError>{
            // SAFETY: fixed documented native selector, queried before use.
            let selector=unsafe{sel_registerName(c"setDepthClipMode:".as_ptr())};
            if send!(encoder.as_ptr(),c"respondsToSelector:",i8,Sel=>selector)!=0{
                send!(encoder.as_ptr(),c"setDepthClipMode:",(),usize=>usize::from(clamp));
            }else if clamp{return Err(GpuError::NotImplemented(Backend::Metal));}
            Ok(())
        }

        pub(crate) fn supports_fragment_sample_index(&self)->bool{metal_supports_family(self.0.device.ptr(),1002)||metal_supports_family(self.0.device.ptr(),2002)}
        pub(crate) fn multisample_raster_support(&self)->crate::api::MultisampleRasterSupport{
            crate::api::MultisampleRasterSupport{alpha_to_one:metal_supports_family(self.0.device.ptr(),1002)||metal_supports_family(self.0.device.ptr(),2002),sample_shading:false}
        }
        pub(crate) fn supports_dual_source_blend(&self)->bool{
            metal_supports_family(self.0.device.ptr(),1002)||metal_supports_family(self.0.device.ptr(),2002)
        }

        pub(crate) fn create_graph_pipeline(&self, descriptor: crate::render_plan::GraphRenderDescriptor<'_>,
            plan: &crate::render_plan::RenderPlan) -> Result<Rc<PersistentGraphPipeline>, GpuError> {
            use crate::api::{VertexFormat, VertexStepMode, BlendFactor, BlendOperation};
            self.active()?;
            let options=plan.depth_raster_options();
            if options.bounds.is_some()||options.clamp_depth&&!self.depth_raster_support().clamp_depth||plan.logic_operation().is_some(){return Err(GpuError::NotImplemented(Backend::Metal));}
            let raster=plan.multisample_raster();
            if raster.minimum_sample_shading.is_some()||raster.alpha_to_one&&!self.multisample_raster_support().alpha_to_one||plan.requires_sample_shading()&&!self.supports_fragment_sample_index(){return Err(GpuError::NotImplemented(Backend::Metal));}
            if plan.retain_multisample_color()&&!self.supports_color_resolve(){return Err(GpuError::NotImplemented(Backend::Metal));}
            if plan.uses_dual_source_blend()&&!self.supports_dual_source_blend(){return Err(GpuError::NotImplemented(Backend::Metal));}
            for color in plan.color().into_iter().chain(plan.second_color()).chain(plan.additional_colors().iter().copied()) { require_normalized_format(self.0.device.ptr(),color.format,plan.samples())?; }
            if (plan.polygon_mode() == crate::api::PolygonMode::Line || plan.point_size().is_some_and(|size| size > 1)) && !metal_supports_family(self.0.device.ptr(), 1002) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            if plan.depth().is_some_and(|depth| depth.format == TextureFormat::Depth24Stencil8) && !metal_supports_depth24_stencil8(self.0.device.ptr()) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            if plan.depth().is_some_and(|depth| depth.format == TextureFormat::Depth16Unorm)
                && !metal_supports_family(self.0.device.ptr(), 1002) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            // Apple's Depth16Unorm documentation flags incorrect depth-bias
            // results on A8 and earlier. Keep bias off that family.
            if plan.depth_bias().is_some() && plan.depth().is_some_and(|depth| depth.format == TextureFormat::Depth16Unorm)
                && !metal_supports_family(self.0.device.ptr(), 1003) && !metal_supports_family(self.0.device.ptr(), 2002) {
                return Err(GpuError::NotImplemented(Backend::Metal));
            }
            let _pool = Pool::new()?;
            let vertex_library = self.create_shader(descriptor.vertex.metal())?;
            let vertex_name = string(c"gpu_vertex")?;
            let vertex = Owned::new(send!(vertex_library.ptr(), c"newFunctionWithName:", Object, Object => vertex_name), "gpu_vertex")?;
            let fragment = if !plan.is_depth_only() || descriptor.fragment.color_outputs() == 0 {
                let library = self.create_shader(descriptor.fragment.metal())?;
                let name = string(c"gpu_fragment")?;
                Some(Owned::new(send!(library.ptr(), c"newFunctionWithName:", Object, Object => name), "gpu_fragment")?)
            } else { None };
            let pipeline_class = class(c"MTLRenderPipelineDescriptor", "MTLRenderPipelineDescriptor")?;
            let raw = object(send!(pipeline_class, c"alloc", Object), "MTLRenderPipelineDescriptor alloc")?;
            let desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLRenderPipelineDescriptor init")?;
            send!(desc.ptr(), c"setVertexFunction:", (), Object => vertex.ptr());
            if let Some(fragment) = &fragment { send!(desc.ptr(), c"setFragmentFunction:", (), Object => fragment.ptr()); }
            if send!(self.0.device.ptr(), c"supportsTextureSampleCount:", i8, usize => plan.samples() as usize) == 0 {
                return Err(GpuError::InvalidDescriptor("Metal graph sample count unsupported"));
            }
            send!(desc.ptr(), c"setRasterSampleCount:", (), usize => plan.samples() as usize);
            if plan.alpha_to_coverage() { send!(desc.ptr(), c"setAlphaToCoverageEnabled:", (), i8 => 1); }
            if plan.multisample_raster().alpha_to_one{
                let selector=unsafe{sel_registerName(c"setAlphaToOneEnabled:".as_ptr())};
                if send!(desc.ptr(),c"respondsToSelector:",i8,Sel=>selector)==0{return Err(GpuError::NotImplemented(Backend::Metal));}
                send!(desc.ptr(),c"setAlphaToOneEnabled:",(),i8=>1);
            }
            if let Some(depth) = plan.depth() {
                send!(desc.ptr(), c"setDepthAttachmentPixelFormat:", (), usize => format(depth.format));
                if depth.format.has_stencil() { send!(desc.ptr(), c"setStencilAttachmentPixelFormat:", (), usize => format(depth.format)); }
            }
            for (slot, state) in plan.colors().enumerate() {
            let color = color_attachment_at(desc.ptr(), slot)?;
            send!(color, c"setPixelFormat:", (), usize => format(state.format));
            // Metal's RGBA write-mask bits are reversed relative to Vulkan.
            send!(color, c"setWriteMask:", (), usize => usize::from(state.write_mask.reverse_bits() >> 4));
            if let Some(blend) = state.blend {
                let factor = |f| match f {
                    BlendFactor::Zero => 0, BlendFactor::One => 1, BlendFactor::SrcColor => 2,
                    BlendFactor::OneMinusSrcColor => 3, BlendFactor::SrcAlpha => 4, BlendFactor::OneMinusSrcAlpha => 5,
                    BlendFactor::DstColor => 6, BlendFactor::OneMinusDstColor => 7, BlendFactor::DstAlpha => 8,
                    BlendFactor::OneMinusDstAlpha => 9,
                    BlendFactor::ConstantColor => 11, BlendFactor::OneMinusConstantColor => 12,
                    BlendFactor::ConstantAlpha => 13, BlendFactor::OneMinusConstantAlpha => 14,
                    BlendFactor::SrcAlphaSaturated=>10,BlendFactor::Src1Color=>15,BlendFactor::OneMinusSrc1Color=>16,BlendFactor::Src1Alpha=>17,BlendFactor::OneMinusSrc1Alpha=>18,
                };
                let operation = |op| match op {
                    BlendOperation::Add => 0, BlendOperation::Subtract => 1, BlendOperation::ReverseSubtract => 2,
                    BlendOperation::Min => 3, BlendOperation::Max => 4,
                };
                send!(color, c"setBlendingEnabled:", (), i8 => 1);
                send!(color, c"setSourceRGBBlendFactor:", (), usize => factor(blend.color.source));
                send!(color, c"setDestinationRGBBlendFactor:", (), usize => factor(blend.color.destination));
                send!(color, c"setRgbBlendOperation:", (), usize => operation(blend.color.operation));
                send!(color, c"setSourceAlphaBlendFactor:", (), usize => factor(blend.alpha.source));
                send!(color, c"setDestinationAlphaBlendFactor:", (), usize => factor(blend.alpha.destination));
                send!(color, c"setAlphaBlendOperation:", (), usize => operation(blend.alpha.operation));
            }
            }
            if !plan.vertex_buffers.is_empty() {
                let class = class(c"MTLVertexDescriptor", "MTLVertexDescriptor")?;
                let vert = object(send!(class, c"vertexDescriptor", Object), "vertexDescriptor")?;
                let attributes = object(send!(vert.as_ptr(), c"attributes", Object), "vertex attributes")?;
                let layouts = object(send!(vert.as_ptr(), c"layouts", Object), "vertex layouts")?;
                for (slot, layout) in plan.vertex_buffers.iter().enumerate() {
                    let native_layout = object(send!(layouts.as_ptr(), c"objectAtIndexedSubscript:", Object, usize => slot), "vertex layout slot")?;
                    send!(native_layout.as_ptr(), c"setStride:", (), usize => layout.stride as usize);
                    send!(native_layout.as_ptr(), c"setStepFunction:", (), usize => if layout.step == VertexStepMode::Vertex { 1 } else { 2 });
                    send!(native_layout.as_ptr(), c"setStepRate:", (), usize => 1);
                    for attribute in &layout.attributes {
                        let native_attr = object(send!(attributes.as_ptr(), c"objectAtIndexedSubscript:", Object,
                            usize => attribute.location as usize), "vertex attribute location")?;
                        let format = match attribute.format {
                            VertexFormat::Float32 => 28, VertexFormat::Float32x2 => 29,
                            VertexFormat::Float32x3 => 30, VertexFormat::Float32x4 => 31,
                            VertexFormat::Unorm8x4 => 9, VertexFormat::Snorm8x4 => 12,
                            VertexFormat::Uint32 => 36, VertexFormat::Uint32x2 => 37, VertexFormat::Uint32x3=>38, VertexFormat::Uint32x4 => 39,
                            VertexFormat::Uint8x4 => 3, VertexFormat::Uint16x4 => 15,
                            VertexFormat::Sint32=>32,VertexFormat::Sint32x2=>33,VertexFormat::Sint32x3=>34,VertexFormat::Sint32x4=>35,VertexFormat::Sint8x4=>6,VertexFormat::Sint16x4=>18,
                            VertexFormat::Uint8x2=>1,VertexFormat::Sint8x2=>4,VertexFormat::Unorm8x2=>7,VertexFormat::Snorm8x2=>10,VertexFormat::Uint16x2=>13,VertexFormat::Sint16x2=>16,VertexFormat::Unorm16x2=>19,VertexFormat::Snorm16x2=>22,
                            VertexFormat::Uint8x3=>2,VertexFormat::Sint8x3=>5,VertexFormat::Unorm8x3=>8,VertexFormat::Snorm8x3=>11,VertexFormat::Uint16x3=>14,VertexFormat::Sint16x3=>17,VertexFormat::Unorm16x3=>20,VertexFormat::Snorm16x3=>23,VertexFormat::Float16x3=>26,
                            VertexFormat::Unorm16x4 => 21, VertexFormat::Snorm16x4 => 24,
                            VertexFormat::Float16x2 => 25, VertexFormat::Float16x4 => 27,
                        };
                        send!(native_attr.as_ptr(), c"setFormat:", (), usize => format);
                        send!(native_attr.as_ptr(), c"setOffset:", (), usize => attribute.offset as usize);
                        send!(native_attr.as_ptr(), c"setBufferIndex:", (), usize => slot);
                    }
                }
                send!(desc.ptr(), c"setVertexDescriptor:", (), Object => vert.as_ptr());
            }
            let mut error: Object = ptr::null_mut();
            let pipeline = self.own(Owned::new(send!(self.0.device.ptr(), c"newRenderPipelineStateWithDescriptor:error:", Object,
                Object => desc.ptr(), *mut Object => &mut error), "native graph render pipeline")?);
            let depth = if let Some(state) = plan.depth() {
                let depth_class = class(c"MTLDepthStencilDescriptor", "MTLDepthStencilDescriptor")?;
                let raw = object(send!(depth_class, c"alloc", Object), "MTLDepthStencilDescriptor alloc")?;
                let desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLDepthStencilDescriptor init")?;
                send!(desc.ptr(), c"setDepthCompareFunction:", (), usize => compare(state.compare));
                send!(desc.ptr(), c"setDepthWriteEnabled:", (), i8 => if state.write { 1 } else { 0 });
                if let Some(stencil) = plan.stencil() {
                    use crate::api::StencilOperation::*;
                    let op = |value| match value { Keep => 0, Zero => 1, Replace => 2, IncrementClamp => 3, DecrementClamp => 4,
                        Invert => 5, IncrementWrap => 6, DecrementWrap => 7 };
                    let make_face = |face: crate::api::StencilFace, masks: crate::api::StencilMasks| -> Result<Owned, GpuError> {
                        let class = class(c"MTLStencilDescriptor", "MTLStencilDescriptor")?;
                        let raw = object(send!(class, c"alloc", Object), "MTLStencilDescriptor alloc")?;
                        let face_desc = Owned::new(send!(raw.as_ptr(), c"init", Object), "MTLStencilDescriptor init")?;
                        send!(face_desc.ptr(), c"setStencilCompareFunction:", (), usize => compare(face.compare));
                        send!(face_desc.ptr(), c"setStencilFailureOperation:", (), usize => op(face.fail));
                        send!(face_desc.ptr(), c"setDepthFailureOperation:", (), usize => op(face.depth_fail));
                        send!(face_desc.ptr(), c"setDepthStencilPassOperation:", (), usize => op(face.pass));
                        send!(face_desc.ptr(), c"setReadMask:", (), u32 => u32::from(masks.read_mask));
                        send!(face_desc.ptr(), c"setWriteMask:", (), u32 => u32::from(masks.write_mask));
                        Ok(face_desc)
                    };
                    let front = make_face(stencil.front, stencil.front_masks())?;
                    let back = make_face(stencil.back, stencil.effective_back_masks())?;
                    send!(desc.ptr(), c"setFrontFaceStencil:", (), Object => front.ptr());
                    send!(desc.ptr(), c"setBackFaceStencil:", (), Object => back.ptr());
                }
                Some(self.own(Owned::new(send!(self.0.device.ptr(), c"newDepthStencilStateWithDescriptor:", Object,
                    Object => desc.ptr()), "newDepthStencilStateWithDescriptor:")?))
            } else { None };
            Ok(Rc::new(PersistentGraphPipeline { pipeline, depth }))
        }

        /// Compatible single-color pipeline switches in one Metal render encoder.
        pub(crate) fn draw_graph_sequence(&self, draws: &[MetalPipelineDraw<'_>]) -> Result<(), GpuError> {
            use crate::api::{CullMode, FrontFace, IndexFormat, PrimitiveTopology, ShaderStages, PolygonMode};
            use crate::render_plan::PreparedResource;
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct NativeViewport { x: f64, y: f64, width: f64, height: f64, near: f64, far: f64 }
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct NativeRect { x: usize, y: usize, width: usize, height: usize }
            let (_, first_plan, first) = draws.first().ok_or(GpuError::InvalidDescriptor("empty graph sequence"))?;
            self.same(first.target)?;
            let depth_only = first_plan.is_depth_only();
            let samples = first_plan.samples();
            let preserve_color = first_plan.preserve_color();let retain_msaa=first_plan.retain_multisample_color();
            let preserve_depth = first_plan.preserve_depth();
            if preserve_color && first.target.initialized_mips.get() & (1 << first.mip) == 0 {
                return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized Metal sequence color attachment"));
            }
            let uses_stencil = first_plan.stencil().is_some();
            let mut owners = vec![first.target];
            for color in first.second_color.iter().chain(&first.additional_colors) {
                self.same(color.texture)?;
                if preserve_color && color.texture.initialized_mips.get() & (1 << color.mip) == 0 { return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized Metal sequence extra color")); }
                owners.push(color.texture);
                if let Some((resolve,_)) = color.resolve { self.same(resolve)?; owners.push(resolve); }
            }
            if let Some((resolve, _)) = first.resolve { self.same(resolve)?; owners.push(resolve); }
            if let Some(depth) = &first.depth {
                self.same(depth.texture)?;
                if preserve_depth && depth.texture.initialized_mips.get() & (1 << depth.mip) == 0 {
                    return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized Metal sequence depth attachment"));
                }
                owners.push(depth.texture);
            }
            for (pipeline, plan, draw) in draws {
                self.same(&pipeline.pipeline)?;
                if !Rc::ptr_eq(draw.target, first.target) || draw.mip != first.mip || draw.extent != first.extent
                    || plan.preserve_depth() != preserve_depth || plan.stencil().is_some() != uses_stencil || plan.samples() != samples || plan.is_depth_only() != depth_only || plan.preserve_color() != preserve_color
                    || (!draw.additional.is_empty() && draw.indirect.is_none()) {
                    return Err(GpuError::InvalidDescriptor("incompatible Metal color graph sequence"));
                }
                let first_colors = first.second_color.iter().chain(&first.additional_colors);
                let next_colors = draw.second_color.iter().chain(&draw.additional_colors);
                let same_extra = first_colors.clone().count() == next_colors.clone().count() && first_colors.zip(next_colors).all(|(a,b)| {
                    Rc::ptr_eq(a.texture,b.texture) && a.mip == b.mip && a.clear.map(f32::to_bits) == b.clear.map(f32::to_bits)
                        && match (a.resolve,b.resolve) { (None,None) => true, (Some((a,am)),Some((b,bm))) => Rc::ptr_eq(a,b) && am == bm, _ => false }
                });
                if !same_extra { return Err(GpuError::InvalidDescriptor("incompatible extra sequence color attachments")); }
                let shared_resolve = match (first.resolve, draw.resolve) {
                    (None, None) => depth_only || samples == 1,
                    (Some((first, first_mip)), Some((resolve, level))) => samples > 1 && Rc::ptr_eq(first, resolve) && first_mip == level,
                    _ => false,
                };
                if !shared_resolve { return Err(GpuError::InvalidDescriptor("incompatible Metal graph sequence resolve attachment")); }
                let shared_depth = match (&first.depth, &draw.depth, &pipeline.depth) {
                    (None, None, None) => !uses_stencil,
                    (Some(first), Some(depth), Some(state)) => {
                        self.same(state)?;
                        owners.push(state);
                        Rc::ptr_eq(first.texture, depth.texture) && first.mip == depth.mip
                            && first.clear.to_bits() == depth.clear.to_bits() && first.stencil_clear == depth.stencil_clear && (uses_stencil || depth.stencil_clear == 0) 
                            && plan.depth().is_some_and(|state| state.format.has_stencil() == uses_stencil && send!(depth.texture.ptr(), c"pixelFormat", usize) == format(state.format))
                    }
                    _ => false,
                };
                if !shared_depth { return Err(GpuError::InvalidDescriptor("incompatible Metal graph sequence depth attachment")); }
                owners.push(&pipeline.pipeline);
                if let Some((buffer,stride)) = draw.indirect {
                    self.same(buffer)?;
                    let expected=if draw.index.is_some(){20}else{16};
                    if stride!=expected || send!(buffer.ptr(),c"length",usize)<(draw.additional.len()+1).checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)? { return Err(GpuError::InvalidDescriptor("Metal sequence indirect buffer size or stride")); }
                    owners.push(buffer);
                }
                for (buffer, _) in &draw.vertices { self.same(buffer)?; owners.push(*buffer); }
                if let Some((buffer, _, _)) = draw.index { self.same(buffer)?; owners.push(buffer); }
                for binding in &draw.bindings {
                    match &binding.resource {
                        PreparedResource::Uniform { buffer, .. } => { self.same(buffer)?; owners.push(*buffer); }
                        PreparedResource::Sampler { sampler, descriptor } => { descriptor.validate()?; self.same(sampler)?; owners.push(*sampler); }
                        PreparedResource::ShapedTexture { image, view, descriptor, format } => {
                            self.same(image)?; self.same(view)?;
                            if descriptor.aspect!=if format.depth_texture_format().is_some(){crate::image::ImageAspect::Depth}else{crate::image::ImageAspect::Color} || format.has_stencil() {
                                return Err(GpuError::InvalidDescriptor("invalid shaped sample aspect"));
                            }
                            owners.push(*image); owners.push(*view);
                        }
                        PreparedResource::Texture { texture, view, descriptor,format:sampled_format } => {
                            self.same(texture)?;self.same(view)?;
                            if send!(view.ptr(),c"pixelFormat",usize)!=format(*sampled_format){return Err(GpuError::InvalidDescriptor("sampled view format mismatch"));}
                            if (Rc::ptr_eq(texture,first.target)&&descriptor.contains_mip(first.mip)) || first.resolve.is_some_and(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip)) || first.depth.as_ref().is_some_and(|depth|Rc::ptr_eq(texture,depth.texture)&&descriptor.contains_mip(depth.mip)) || first.second_color.iter().chain(&first.additional_colors).any(|color|(Rc::ptr_eq(texture,color.texture)&&descriptor.contains_mip(color.mip))||color.resolve.is_some_and(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip))) { return Err(GpuError::InvalidDescriptor("graph sequence feedback loop")); }
                            let mask = if descriptor.mip_count == 32 { u32::MAX }
                                else { ((1u32 << descriptor.mip_count) - 1) << descriptor.base_mip };
                            if texture.initialized_mips.get() & mask != mask { return Err(GpuError::InvalidDescriptor("sampling uninitialized Metal texture mip range")); }
                            owners.push(*texture); owners.push(*view);
                        }
                    }
                }
            }
            let _pool = Pool::new()?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
            let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
            if !depth_only {
            let attachment = color_attachment(pass.as_ptr())?;
            send!(attachment, c"setTexture:", (), Object => first.target.ptr());
            send!(attachment, c"setLevel:", (), usize => first.mip as usize);
            send!(attachment, c"setLoadAction:", (), usize => if preserve_color { 1 } else { LOAD_CLEAR });
            if let Some((resolve, level)) = first.resolve {
                send!(attachment, c"setResolveTexture:", (), Object => resolve.ptr());
                send!(attachment, c"setResolveLevel:", (), usize => level as usize);
                send!(attachment,c"setStoreAction:",(),usize=>if retain_msaa{3}else{2});
            } else { send!(attachment, c"setStoreAction:", (), usize => STORE); }
            let clear = ClearColor { red: f64::from(first.clear[0]), green: f64::from(first.clear[1]), blue: f64::from(first.clear[2]), alpha: f64::from(first.clear[3]) };
            send!(attachment, c"setClearColor:", (), ClearColor => clear);
            for (slot,color) in first.second_color.iter().chain(&first.additional_colors).enumerate() {
                let attachment = color_attachment_at(pass.as_ptr(),slot+1)?;
                send!(attachment, c"setTexture:", (), Object => color.texture.ptr());
                send!(attachment, c"setLevel:", (), usize => color.mip as usize);
                send!(attachment, c"setLoadAction:", (), usize => if preserve_color { 1 } else { LOAD_CLEAR });
                if let Some((resolve,mip)) = color.resolve {
                    send!(attachment, c"setResolveTexture:", (), Object => resolve.ptr());
                    send!(attachment, c"setResolveLevel:", (), usize => mip as usize);
                    send!(attachment,c"setStoreAction:",(),usize=>if retain_msaa{3}else{2});
                } else { send!(attachment,c"setStoreAction:", (), usize => STORE); }
                let clear=ClearColor { red:f64::from(color.clear[0]),green:f64::from(color.clear[1]),blue:f64::from(color.clear[2]),alpha:f64::from(color.clear[3]) };
                send!(attachment,c"setClearColor:", (), ClearColor => clear);
            }
            }
            if let Some(depth) = &first.depth {
                let attachment = object(send!(pass.as_ptr(), c"depthAttachment", Object), "sequence depth attachment")?;
                send!(attachment.as_ptr(), c"setTexture:", (), Object => depth.texture.ptr());
                send!(attachment.as_ptr(), c"setLevel:", (), usize => depth.mip as usize);
                send!(attachment.as_ptr(), c"setLoadAction:", (), usize => if preserve_depth { 1 } else { LOAD_CLEAR });
                send!(attachment.as_ptr(), c"setStoreAction:", (), usize => STORE);
                send!(attachment.as_ptr(), c"setClearDepth:", (), f64 => f64::from(depth.clear));
                if uses_stencil {
                    let stencil = object(send!(pass.as_ptr(), c"stencilAttachment", Object), "sequence stencil attachment")?;
                    send!(stencil.as_ptr(), c"setTexture:", (), Object => depth.texture.ptr());
                    send!(stencil.as_ptr(), c"setLevel:", (), usize => depth.mip as usize);
                    send!(stencil.as_ptr(), c"setLoadAction:", (), usize => if preserve_depth { 1 } else { LOAD_CLEAR });
                    send!(stencil.as_ptr(), c"setStoreAction:", (), usize => STORE);
                    send!(stencil.as_ptr(), c"setClearStencil:", (), u32 => u32::from(depth.stencil_clear));
                }
            }
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object, Object => pass.as_ptr()), "renderCommandEncoderWithDescriptor")?;
            let mut active_polygon = PolygonMode::Fill;
            let mut had_bias = false;
            let mut active_clamp=false;
            for (pipeline, plan, draw) in draws {
                send!(encoder.as_ptr(), c"setRenderPipelineState:", (), Object => pipeline.pipeline.ptr());
                if let Some(depth) = &pipeline.depth { send!(encoder.as_ptr(), c"setDepthStencilState:", (), Object => depth.ptr()); }
                if let Some((front, back)) = draw.stencil_reference.map(|reference| (reference, reference)).or_else(|| plan.stencil().map(|state| state.references())) {
                    if front == back { send!(encoder.as_ptr(), c"setStencilReferenceValue:", (), u32 => u32::from(front)); }
                    else {
                        // SAFETY: fixed documented independent face stencil reference selector.
                        let selector = unsafe { sel_registerName(c"setStencilFrontReferenceValue:backReferenceValue:".as_ptr()) };
                        if send!(encoder.as_ptr(), c"respondsToSelector:", i8, Sel => selector) == 0 {
                            send!(encoder.as_ptr(), c"endEncoding", ());
                            return Err(GpuError::NotImplemented(Backend::Metal));
                        }
                        send!(encoder.as_ptr(), c"setStencilFrontReferenceValue:backReferenceValue:", (), u32 => u32::from(front), u32 => u32::from(back));
                    }
                }
                let [red, green, blue, alpha] = draw.blend_constant.unwrap_or(plan.blend_constant());
                if !depth_only { send!(encoder.as_ptr(), c"setBlendColorRed:green:blue:alpha:", (), f32 => red, f32 => green, f32 => blue, f32 => alpha); }
                let viewport = NativeViewport { x: f64::from(draw.viewport.x), y: f64::from(draw.viewport.y),
                    width: f64::from(draw.viewport.width), height: f64::from(draw.viewport.height), near: f64::from(draw.viewport.min_depth), far: f64::from(draw.viewport.max_depth) };
                let rect = NativeRect { x: draw.scissor.x as usize, y: draw.scissor.y as usize, width: draw.scissor.extent.width() as usize, height: draw.scissor.extent.height() as usize };
                send!(encoder.as_ptr(), c"setViewport:", (), NativeViewport => viewport);
                send!(encoder.as_ptr(), c"setScissorRect:", (), NativeRect => rect);
                if active_polygon != plan.polygon_mode() {
                    send!(encoder.as_ptr(), c"setTriangleFillMode:", (), usize => usize::from(plan.polygon_mode() == PolygonMode::Line));
                    active_polygon = plan.polygon_mode();
                }
                send!(encoder.as_ptr(), c"setCullMode:", (), usize => match plan.cull_mode() { CullMode::None => 0, CullMode::Front => 1, CullMode::Back => 2 });
                send!(encoder.as_ptr(), c"setFrontFacingWinding:", (), usize => if plan.front_face() == FrontFace::Clockwise { 0 } else { 1 });
                let clamp=plan.depth_raster_options().clamp_depth;
                if clamp!=active_clamp{self.apply_depth_clip_mode(encoder,clamp)?;active_clamp=clamp;}
                if let Some(bias) = plan.depth_bias() {
                    send!(encoder.as_ptr(), c"setDepthBias:slopeScale:clamp:", (), f32 => bias.constant, f32 => bias.slope, f32 => plan.depth_raster_options().bias_clamp);
                    had_bias = true;
                } else if had_bias {
                    send!(encoder.as_ptr(), c"setDepthBias:slopeScale:clamp:", (), f32 => 0.0, f32 => 0.0, f32 => 0.0);
                    had_bias = false;
                }
                for (slot, (buffer, offset)) in draw.vertices.iter().enumerate() {
                    let offset = usize::try_from(*offset).map_err(|_| GpuError::SizeOverflow)?;
                    send!(encoder.as_ptr(), c"setVertexBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => slot);
                }
                for binding in &draw.bindings {
                    let index = usize::from(binding.plan.shader.metal_index().ok_or(GpuError::InvalidDescriptor("invalid Metal graph binding index"))?);
                    let vertex = binding.plan.visibility.contains(ShaderStages::VERTEX);
                    let fragment = binding.plan.visibility.contains(ShaderStages::FRAGMENT);
                    match &binding.resource {
                        PreparedResource::Uniform { buffer, offset } => {
                            let offset = usize::try_from(*offset).map_err(|_| GpuError::SizeOverflow)?;
                            if vertex { send!(encoder.as_ptr(), c"setVertexBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => index); }
                            if fragment { send!(encoder.as_ptr(), c"setFragmentBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => index); }
                        }
                        PreparedResource::Texture { view, .. } | PreparedResource::ShapedTexture { view, .. } => {
                            if vertex { send!(encoder.as_ptr(), c"setVertexTexture:atIndex:", (), Object => view.ptr(), usize => index); }
                            if fragment { send!(encoder.as_ptr(), c"setFragmentTexture:atIndex:", (), Object => view.ptr(), usize => index); }
                        }
                        PreparedResource::Sampler { sampler, .. } => {
                            if vertex { send!(encoder.as_ptr(), c"setVertexSamplerState:atIndex:", (), Object => sampler.ptr(), usize => index); }
                            if fragment { send!(encoder.as_ptr(), c"setFragmentSamplerState:atIndex:", (), Object => sampler.ptr(), usize => index); }
                        }
                    }
                }
                let primitive = match plan.topology() { PrimitiveTopology::PointList => 0, PrimitiveTopology::LineList => 1, PrimitiveTopology::LineStrip => 2, PrimitiveTopology::TriangleList => 3, PrimitiveTopology::TriangleStrip => 4 };
                if let Some((args,stride)) = draw.indirect {
                    let selector=unsafe { sel_registerName(if draw.index.is_some() { c"drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:".as_ptr() } else { c"drawPrimitives:indirectBuffer:indirectBufferOffset:".as_ptr() }) };
                    if send!(encoder.as_ptr(),c"respondsToSelector:",i8,Sel=>selector)==0 { send!(encoder.as_ptr(),c"endEncoding",()); return Err(GpuError::NotImplemented(Backend::Metal)); }
                    for slot in 0..=draw.additional.len() {
                        let offset=slot.checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)?;
                        if let Some((buffer,start,format))=draw.index {
                            send!(encoder.as_ptr(),c"drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:",(),usize=>primitive,usize=>if format==IndexFormat::Uint16 {0}else{1},Object=>buffer.ptr(),usize=>usize::try_from(start).map_err(|_|GpuError::SizeOverflow)?,Object=>args.ptr(),usize=>offset);
                        } else { send!(encoder.as_ptr(),c"drawPrimitives:indirectBuffer:indirectBufferOffset:",(),usize=>primitive,Object=>args.ptr(),usize=>offset); }
                    }
                } else if let Some((buffer, offset, format)) = draw.index {
                    let offset = u64::from(draw.range.first).checked_mul(format.bytes()).and_then(|start| start.checked_add(offset)).ok_or(GpuError::SizeOverflow)?;
                    let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
                    send!(encoder.as_ptr(), c"drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:baseVertex:baseInstance:", (),
                        usize => primitive, usize => draw.range.count as usize, usize => if format == IndexFormat::Uint16 { 0 } else { 1 },
                        Object => buffer.ptr(), usize => offset, usize => draw.instances.count as usize, isize => draw.base_vertex as isize, usize => draw.instances.first as usize);
                } else {
                    send!(encoder.as_ptr(), c"drawPrimitives:vertexStart:vertexCount:instanceCount:baseInstance:", (),
                        usize => primitive, usize => draw.range.first as usize, usize => draw.range.count as usize,
                        usize => draw.instances.count as usize, usize => draw.instances.first as usize);
                }
            }
            send!(encoder.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &owners);
            if !depth_only { Self::set_initialized(first.target, first.mip, completed.is_ok() && (first.resolve.is_none()||retain_msaa)); }
            if let Some((resolve, level)) = first.resolve { Self::set_initialized(resolve, level, completed.is_ok()); }
            for color in first.second_color.iter().chain(&first.additional_colors) {
                Self::set_initialized(color.texture,color.mip,completed.is_ok() && (color.resolve.is_none()||retain_msaa));
                if let Some((resolve,mip)) = color.resolve { Self::set_initialized(resolve,mip,completed.is_ok()); }
            }
            if let Some(depth) = &first.depth { Self::set_initialized(depth.texture, depth.mip, completed.is_ok()); }
            completed
        }

        pub(crate) fn draw_graph(&self, pipeline: &Rc<PersistentGraphPipeline>, plan: &crate::render_plan::RenderPlan,
            draw: crate::render_plan::PreparedDraw<'_, PersistentResource, PersistentResource, PersistentResource, PersistentResource, PersistentResource, PersistentResource>) -> Result<(), GpuError> {
            use crate::api::{CullMode, FrontFace, IndexFormat, PrimitiveTopology, ShaderStages};
            use crate::render_plan::PreparedResource;
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct NativeViewport { x: f64, y: f64, width: f64, height: f64, near: f64, far: f64 }
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct NativeRect { x: usize, y: usize, width: usize, height: usize }
            self.same(&pipeline.pipeline)?;
            self.same(draw.target)?;
            if plan.preserve_color() && draw.target.initialized_mips.get() & (1 << draw.mip) == 0 {
                return Err(GpuError::InvalidDescriptor("cannot load uninitialized Metal color attachment"));
            }
            let mut owners = vec![&pipeline.pipeline, draw.target];
            if let Some((buffer, stride)) = draw.indirect {
                self.same(buffer)?;
                let expected = if draw.index.is_some() { 20 } else { 16 };
                let bytes = (draw.additional.len() + 1).checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)?;
                if stride != expected || draw.span_geometry.iter().any(Option::is_some) || draw.span_bindings.iter().any(Option::is_some)
                    || send!(buffer.ptr(), c"length", usize) < bytes {
                    return Err(GpuError::InvalidDescriptor("indirect draw buffer stride, size or overrides mismatch"));
                }
                owners.push(buffer);
            }
            for color in draw.second_color.iter().chain(&draw.additional_colors) {
                self.same(color.texture)?;
                if plan.preserve_color() && color.texture.initialized_mips.get() & (1 << color.mip) == 0 {
                    return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized second Metal color"));
                }
                owners.push(color.texture);
                if let Some((resolve, _)) = color.resolve { self.same(resolve)?; owners.push(resolve); }
            }
            if let Some((resolve, _)) = draw.resolve { self.same(resolve)?; owners.push(resolve); }
            match (&pipeline.depth, &draw.depth) {
                (Some(state), Some(depth)) => {
                    self.same(state)?;
                    self.same(depth.texture)?;
                    if plan.preserve_depth() && depth.texture.initialized_mips.get() & (1 << depth.mip) == 0 {
                        return Err(GpuError::InvalidDescriptor("cannot load uninitialized Metal depth attachment"));
                    }
                    owners.push(state);
                    owners.push(depth.texture);
                }
                (None, None) => {}
                _ => return Err(GpuError::InvalidDescriptor("Metal graph depth attachment mismatch")),
            }
            for (buffer, _) in &draw.vertices { self.same(buffer)?; owners.push(*buffer); }
            if let Some((buffer, _, _)) = draw.index { self.same(buffer)?; owners.push(buffer); }
            for geometry in draw.span_geometry.iter().flatten() {
                for (buffer, _) in &geometry.vertices { self.same(buffer)?; owners.push(*buffer); }
                if let Some((buffer, _, _)) = geometry.index { self.same(buffer)?; owners.push(buffer); }
            }
            for binding in draw.bindings.iter().chain(draw.span_bindings.iter().flatten().flatten()) {
                match &binding.resource {
                    PreparedResource::Uniform { buffer, .. } => { self.same(buffer)?; owners.push(*buffer); }
                    PreparedResource::Sampler { sampler, descriptor } => { descriptor.validate()?; self.same(sampler)?; owners.push(*sampler); }
                    PreparedResource::ShapedTexture { image, view, descriptor, format } => {
                        self.same(image)?; self.same(view)?;
                        if descriptor.aspect!=if format.depth_texture_format().is_some(){crate::image::ImageAspect::Depth}else{crate::image::ImageAspect::Color} || format.has_stencil() { return Err(GpuError::InvalidDescriptor("invalid shaped sample aspect")); }
                        owners.push(*image); owners.push(*view);
                    }
                    PreparedResource::Texture { texture, view, descriptor,format:sampled_format } => {
                        self.same(texture)?;self.same(view)?;
                        if send!(view.ptr(),c"pixelFormat",usize)!=format(*sampled_format){return Err(GpuError::InvalidDescriptor("sampled view format mismatch"));}
                        if (Rc::ptr_eq(texture,draw.target)&&descriptor.contains_mip(draw.mip)) || draw.second_color.iter().chain(&draw.additional_colors).any(|c|Rc::ptr_eq(texture,c.texture)&&descriptor.contains_mip(c.mip)) || draw.depth.as_ref().is_some_and(|depth|Rc::ptr_eq(texture,depth.texture)&&descriptor.contains_mip(depth.mip)) || draw.resolve.is_some_and(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip)) || draw.second_color.iter().chain(&draw.additional_colors).filter_map(|color|color.resolve).any(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip)) {
                            return Err(GpuError::InvalidDescriptor("graph texture feedback loop"));
                        }
                        let mask = if descriptor.mip_count == 32 { u32::MAX }
                            else { ((1u32 << descriptor.mip_count) - 1) << descriptor.base_mip };
                        if texture.initialized_mips.get() & mask != mask {
                            return Err(GpuError::InvalidDescriptor("sampling uninitialized Metal texture mip range"));
                        }
                        owners.push(*texture);
                        owners.push(*view);
                    }
                }
            }
            let _pool = Pool::new()?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor")?;
            let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor")?;
            if !plan.is_depth_only() {
            let attachment = color_attachment(pass.as_ptr())?;
            send!(attachment, c"setTexture:", (), Object => draw.target.ptr());
            send!(attachment, c"setLevel:", (), usize => draw.mip as usize);
            send!(attachment, c"setLoadAction:", (), usize => if plan.preserve_color() { 1 } else { LOAD_CLEAR });
            if let Some((resolve, mip)) = draw.resolve {
                send!(attachment, c"setResolveTexture:", (), Object => resolve.ptr());
                send!(attachment, c"setResolveLevel:", (), usize => mip as usize);
                // MTLStoreActionMultisampleResolve; multisample data is not preserved.
                send!(attachment,c"setStoreAction:",(),usize=>if plan.retain_multisample_color(){3}else{2});
            } else {
                send!(attachment, c"setStoreAction:", (), usize => STORE);
            }
            let color = ClearColor { red: f64::from(draw.clear[0]), green: f64::from(draw.clear[1]),
                blue: f64::from(draw.clear[2]), alpha: f64::from(draw.clear[3]) };
            send!(attachment, c"setClearColor:", (), ClearColor => color);
            }
            for (slot, color) in draw.second_color.iter().chain(&draw.additional_colors).enumerate() {
                let attachment = color_attachment_at(pass.as_ptr(), slot + 1)?;
                send!(attachment, c"setTexture:", (), Object => color.texture.ptr());
                send!(attachment, c"setLevel:", (), usize => color.mip as usize);
                send!(attachment, c"setLoadAction:", (), usize => if plan.preserve_color() { 1 } else { LOAD_CLEAR });
                if let Some((resolve, mip)) = color.resolve {
                    send!(attachment, c"setResolveTexture:", (), Object => resolve.ptr());
                    send!(attachment, c"setResolveLevel:", (), usize => mip as usize);
                    send!(attachment,c"setStoreAction:",(),usize=>if plan.retain_multisample_color(){3}else{2});
                } else { send!(attachment, c"setStoreAction:", (), usize => STORE); }
                let clear = ClearColor { red: f64::from(color.clear[0]), green: f64::from(color.clear[1]), blue: f64::from(color.clear[2]), alpha: f64::from(color.clear[3]) };
                send!(attachment, c"setClearColor:", (), ClearColor => clear);
            }
            if let Some(depth) = &draw.depth {
                let attachment = object(send!(pass.as_ptr(), c"depthAttachment", Object), "depthAttachment")?;
                send!(attachment.as_ptr(), c"setTexture:", (), Object => depth.texture.ptr());
                send!(attachment.as_ptr(), c"setLevel:", (), usize => depth.mip as usize);
                send!(attachment.as_ptr(), c"setLoadAction:", (), usize => if plan.preserve_depth() { 1 } else { LOAD_CLEAR });
                send!(attachment.as_ptr(), c"setStoreAction:", (), usize => STORE);
                send!(attachment.as_ptr(), c"setClearDepth:", (), f64 => f64::from(depth.clear));
                if plan.stencil().is_some() {
                    let stencil = object(send!(pass.as_ptr(), c"stencilAttachment", Object), "stencilAttachment")?;
                    send!(stencil.as_ptr(), c"setTexture:", (), Object => depth.texture.ptr());
                    send!(stencil.as_ptr(), c"setLevel:", (), usize => depth.mip as usize);
                    send!(stencil.as_ptr(), c"setLoadAction:", (), usize => if plan.preserve_depth() { 1 } else { LOAD_CLEAR });
                    send!(stencil.as_ptr(), c"setStoreAction:", (), usize => STORE);
                    send!(stencil.as_ptr(), c"setClearStencil:", (), u32 => u32::from(depth.stencil_clear));
                }
            }
            let command = object(send!(self.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer")?;
            let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object,
                Object => pass.as_ptr()), "renderCommandEncoderWithDescriptor:")?;
            send!(encoder.as_ptr(), c"setRenderPipelineState:", (), Object => pipeline.pipeline.ptr());
            let initial_blend = (!plan.is_depth_only()).then(|| draw.blend_constant.unwrap_or(plan.blend_constant()));
            if let Some([red, green, blue, alpha]) = initial_blend {
                send!(encoder.as_ptr(), c"setBlendColorRed:green:blue:alpha:", (), f32 => red, f32 => green, f32 => blue, f32 => alpha);
            }
            if let Some(depth) = &pipeline.depth {
                send!(encoder.as_ptr(), c"setDepthStencilState:", (), Object => depth.ptr());
            }
            debug_assert!(draw.scissor.validate(draw.extent).is_ok());
            let viewport = NativeViewport { x: f64::from(draw.viewport.x), y: f64::from(draw.viewport.y),
                width: f64::from(draw.viewport.width), height: f64::from(draw.viewport.height),
                near: f64::from(draw.viewport.min_depth), far: f64::from(draw.viewport.max_depth) };
            let rect = NativeRect { x: draw.scissor.x as usize, y: draw.scissor.y as usize,
                width: draw.scissor.extent.width() as usize, height: draw.scissor.extent.height() as usize };
            send!(encoder.as_ptr(), c"setViewport:", (), NativeViewport => viewport);
            send!(encoder.as_ptr(), c"setScissorRect:", (), NativeRect => rect);
            if plan.polygon_mode() == crate::api::PolygonMode::Line { send!(encoder.as_ptr(), c"setTriangleFillMode:", (), usize => 1); }
            send!(encoder.as_ptr(), c"setCullMode:", (), usize => match plan.cull_mode() { CullMode::None => 0, CullMode::Front => 1, CullMode::Back => 2 });
            send!(encoder.as_ptr(), c"setFrontFacingWinding:", (), usize => if plan.front_face() == FrontFace::Clockwise { 0 } else { 1 });
            if plan.depth_raster_options().clamp_depth{self.apply_depth_clip_mode(encoder,true)?;}
            if let Some(bias) = plan.depth_bias() {
                send!(encoder.as_ptr(), c"setDepthBias:slopeScale:clamp:", (), f32 => bias.constant, f32 => bias.slope, f32 => plan.depth_raster_options().bias_clamp);
            }
            for (slot, (buffer, offset)) in draw.vertices.iter().enumerate() {
                let offset = usize::try_from(*offset).map_err(|_| GpuError::SizeOverflow)?;
                send!(encoder.as_ptr(), c"setVertexBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => slot);
            }
            let primitive = match plan.topology() {
                PrimitiveTopology::PointList => 0, PrimitiveTopology::LineList => 1, PrimitiveTopology::LineStrip => 2,
                PrimitiveTopology::TriangleList => 3, PrimitiveTopology::TriangleStrip => 4,
            };
            let first = crate::native_device::DrawSpan { geometry: None, bindings: None, range: draw.range, instances: draw.instances, base_vertex: draw.base_vertex, stencil_reference: draw.stencil_reference, blend_constant: None, viewport: None, scissor: None };
            let mut active_blend = initial_blend;
            let mut active_viewport = draw.viewport;
            let mut active_scissor = draw.scissor;
            let mut previous_override = false;
            let mut previous_material = false;
            if draw.indirect.is_some() {
                // SAFETY: only fixed documented native indirect draw selectors.
                let selector = unsafe { sel_registerName(if draw.index.is_some() {
                    c"drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:".as_ptr()
                } else { c"drawPrimitives:indirectBuffer:indirectBufferOffset:".as_ptr() }) };
                if send!(encoder.as_ptr(), c"respondsToSelector:", i8, Sel => selector) == 0 {
                    send!(encoder.as_ptr(), c"endEncoding", ());
                    return Err(GpuError::NotImplemented(Backend::Metal));
                }
            }
            for (number, span) in std::iter::once(first).chain(draw.additional.iter().copied()).enumerate() {
                let geometry = number.checked_sub(1).and_then(|slot| draw.span_geometry[slot].as_ref());
                let material = number.checked_sub(1).and_then(|slot| draw.span_bindings[slot].as_ref());
                if number == 0 || material.is_some() || previous_material {
                    for binding in material.unwrap_or(&draw.bindings) {
                        let index = usize::from(binding.plan.shader.metal_index().ok_or(GpuError::InvalidDescriptor("invalid Metal graph binding index"))?);
                        let vertex = binding.plan.visibility.contains(ShaderStages::VERTEX);
                        let fragment = binding.plan.visibility.contains(ShaderStages::FRAGMENT);
                        match &binding.resource {
                            PreparedResource::Uniform { buffer, offset } => {
                                let offset = usize::try_from(*offset).map_err(|_| GpuError::SizeOverflow)?;
                                if vertex { send!(encoder.as_ptr(), c"setVertexBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => index); }
                                if fragment { send!(encoder.as_ptr(), c"setFragmentBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => index); }
                            }
                            PreparedResource::Texture { view, .. } | PreparedResource::ShapedTexture { view, .. } => {
                                if vertex { send!(encoder.as_ptr(), c"setVertexTexture:atIndex:", (), Object => view.ptr(), usize => index); }
                                if fragment { send!(encoder.as_ptr(), c"setFragmentTexture:atIndex:", (), Object => view.ptr(), usize => index); }
                            }
                            PreparedResource::Sampler { sampler, .. } => {
                                if vertex { send!(encoder.as_ptr(), c"setVertexSamplerState:atIndex:", (), Object => sampler.ptr(), usize => index); }
                                if fragment { send!(encoder.as_ptr(), c"setFragmentSamplerState:atIndex:", (), Object => sampler.ptr(), usize => index); }
                            }
                        }
                    }
                }
                previous_material = material.is_some();
                if geometry.is_some() || previous_override {
                    for (slot, (buffer, offset)) in geometry.map_or(&draw.vertices, |g| &g.vertices).iter().enumerate() {
                        let offset = usize::try_from(*offset).map_err(|_| GpuError::SizeOverflow)?;
                        send!(encoder.as_ptr(), c"setVertexBuffer:offset:atIndex:", (), Object => buffer.ptr(), usize => offset, usize => slot);
                    }
                }
                previous_override = geometry.is_some();
                let span_index = geometry.map_or(draw.index, |g| g.index);
                let next_viewport = span.viewport.unwrap_or(draw.viewport);
                let next_scissor = span.scissor.unwrap_or(draw.scissor);
                if next_viewport != active_viewport {
                    let viewport = NativeViewport { x: f64::from(next_viewport.x), y: f64::from(next_viewport.y), width: f64::from(next_viewport.width), height: f64::from(next_viewport.height), near: f64::from(next_viewport.min_depth), far: f64::from(next_viewport.max_depth) };
                    send!(encoder.as_ptr(), c"setViewport:", (), NativeViewport => viewport);
                    active_viewport = next_viewport;
                }
                if next_scissor != active_scissor {
                    let rect = NativeRect { x: next_scissor.x as usize, y: next_scissor.y as usize, width: next_scissor.extent.width() as usize, height: next_scissor.extent.height() as usize };
                    send!(encoder.as_ptr(), c"setScissorRect:", (), NativeRect => rect);
                    active_scissor = next_scissor;
                }
                let next_blend = span.blend_constant.or(initial_blend);
                if next_blend != active_blend {
                    if let Some([red, green, blue, alpha]) = next_blend { send!(encoder.as_ptr(), c"setBlendColorRed:green:blue:alpha:", (), f32 => red, f32 => green, f32 => blue, f32 => alpha); }
                    active_blend = next_blend;
                }
                if let Some((front, back)) = span.stencil_reference.map(|reference| (reference, reference)).or_else(|| plan.stencil().map(|state| state.references())) {
                    if front == back { send!(encoder.as_ptr(), c"setStencilReferenceValue:", (), u32 => u32::from(front)); }
                    else {
                        // SAFETY: fixed public selector, guarded for older Metal runtimes.
                        let selector = unsafe { sel_registerName(c"setStencilFrontReferenceValue:backReferenceValue:".as_ptr()) };
                        if send!(encoder.as_ptr(), c"respondsToSelector:", i8, Sel => selector) == 0 {
                            send!(encoder.as_ptr(), c"endEncoding", ());
                            return Err(GpuError::NotImplemented(Backend::Metal));
                        }
                        send!(encoder.as_ptr(), c"setStencilFrontReferenceValue:backReferenceValue:", (), u32 => u32::from(front), u32 => u32::from(back));
                    }
                }
                if let Some((arguments, stride)) = draw.indirect {
                    let indirect_offset = number.checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)?;
                    if let Some((buffer, offset, format)) = span_index {
                        // The packet itself contains indexStart and baseVertex;
                        // pass the checked base index-buffer offset unchanged.
                        let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
                        send!(encoder.as_ptr(), c"drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:", (),
                            usize => primitive, usize => if format == IndexFormat::Uint16 { 0 } else { 1 },
                            Object => buffer.ptr(), usize => offset, Object => arguments.ptr(), usize => indirect_offset);
                    } else {
                        send!(encoder.as_ptr(), c"drawPrimitives:indirectBuffer:indirectBufferOffset:", (),
                            usize => primitive, Object => arguments.ptr(), usize => indirect_offset);
                    }
                } else if let Some((buffer, offset, format)) = span_index {
                    let offset = u64::from(span.range.first).checked_mul(format.bytes())
                        .and_then(|start| start.checked_add(offset)).ok_or(GpuError::SizeOverflow)?;
                    let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
                    send!(encoder.as_ptr(), c"drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:baseVertex:baseInstance:", (),
                        usize => primitive, usize => span.range.count as usize, usize => if format == IndexFormat::Uint16 { 0 } else { 1 },
                        Object => buffer.ptr(), usize => offset, usize => span.instances.count as usize,
                        isize => span.base_vertex as isize, usize => span.instances.first as usize);
                } else {
                    send!(encoder.as_ptr(), c"drawPrimitives:vertexStart:vertexCount:instanceCount:baseInstance:", (),
                        usize => primitive, usize => span.range.first as usize, usize => span.range.count as usize,
                        usize => span.instances.count as usize, usize => span.instances.first as usize);
                }
            }
            send!(encoder.as_ptr(), c"endEncoding", ());
            let completed = self.complete(command, &owners);
            if !plan.is_depth_only() { Self::set_initialized(draw.target, draw.mip, completed.is_ok() && (draw.resolve.is_none()||plan.retain_multisample_color())); }
            for color in draw.second_color.iter().chain(&draw.additional_colors) {
                Self::set_initialized(color.texture, color.mip, completed.is_ok() && (color.resolve.is_none()||plan.retain_multisample_color()));
                if let Some((resolve, mip)) = color.resolve { Self::set_initialized(resolve, mip, completed.is_ok()); }
            }
            if let Some((resolve, mip)) = draw.resolve { Self::set_initialized(resolve, mip, completed.is_ok()); }
            if let Some(depth) = &draw.depth { Self::set_initialized(depth.texture, depth.mip, completed.is_ok()); }
            completed
        }
        pub(crate) fn create_shader(&self, source: &str) -> Result<Rc<PersistentResource>, GpuError> {
            self.active()?;
            let _pool = Pool::new()?;
            let source = CString::new(source).map_err(|_| GpuError::InvalidDescriptor("MSL source contains NUL"))?;
            let source = string(&source)?;
            let mut error: Object = ptr::null_mut();
            Owned::new(send!(self.0.device.ptr(), c"newLibraryWithSource:options:error:", Object,
                Object => source, Object => ptr::null_mut(), *mut Object => &mut error),
                "newLibraryWithSource:options:error:").map(|object| self.own(object))
        }
    }

    // Source references: Apple CAMetalLayer, nextDrawable,
    // MTLCommandBuffer.present, MTLBlitCommandEncoder.
    use crate::api::{AlphaMode, PresentMode, SurfaceConfiguration, SurfaceError, SurfaceSupport};
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DrawableSize { width: f64, height: f64 }
    struct LayerInner { layer: Owned, available: Cell<bool>, claimed: Cell<bool> }
    /// Retained caller-owned CAMetalLayer; app must keep its view/layer lifecycle valid.
    pub struct MetalLayerWindow(Rc<LayerInner>);
    impl MetalLayerWindow {
        /// # Safety
        /// Pointer must identify the application's live CAMetalLayer, on its UI /
        /// render owner thread. Caller must exclusively assign this layer to the
        /// presentation session; must not mutate its properties or present to it
        /// concurrently. Invalidate and release the session before detaching it.
        pub unsafe fn retain_app_layer(layer: NonNull<c_void>) -> Result<Self, GpuError> {
            let _pool = Pool::new()?;
            let class = class(c"CAMetalLayer", "CAMetalLayer")?;
            if send!(layer.as_ptr(), c"isKindOfClass:", i8, Object => class) == 0 {
                return Err(GpuError::InvalidDescriptor("expected app-owned CAMetalLayer"));
            }
            let layer = Owned::new(send!(layer.as_ptr(), c"retain", Object), "retain CAMetalLayer")?;
            Ok(Self(Rc::new(LayerInner { layer, available: Cell::new(true), claimed: Cell::new(false) })))
        }
        pub fn invalidate(&self) { self.0.available.set(false); }
    }
    struct LayerLease { layer: Rc<LayerInner>, device: PersistentDevice }
    impl Drop for LayerLease {
        fn drop(&mut self) { self.layer.claimed.set(false);let count=self.device.0.presentation_leases.get();self.device.0.presentation_leases.set(count.saturating_sub(1)); }
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DrawableStatus { Acquired, Written, Ended }
    struct DrawableFrame {
        lease: Rc<LayerLease>, drawable: Owned, texture: NonNull<c_void>, configuration: SurfaceConfiguration,
        status: Cell<DrawableStatus>,
    }
    pub(crate) struct PersistentMetalFrame(Rc<DrawableFrame>);
    impl PersistentMetalFrame {
        pub(crate) fn configuration(&self) -> SurfaceConfiguration { self.0.configuration }
        pub(crate) fn render_target(&self) -> Result<Rc<PersistentResource>, SurfaceError> {
            self.ready()?;
            let retained = Owned::new(send!(self.0.texture.as_ptr(), c"retain", Object), "retain drawable texture").map_err(SurfaceError::Device)?;
            Ok(self.0.lease.device.own(retained))
        }
        pub(crate) fn complete_render(&self, success: bool) {
            if self.0.lease.device.0.quarantined.get() { std::mem::forget(Rc::clone(&self.0)); }
            self.0.status.set(if success { DrawableStatus::Written } else { DrawableStatus::Ended });
        }
        fn ready(&self) -> Result<(), SurfaceError> {
            self.0.lease.device.active().map_err(SurfaceError::Device)?;
            if !self.0.lease.layer.available.get() { return Err(SurfaceError::Lost); }
            if self.0.status.get() != DrawableStatus::Acquired { return Err(SurfaceError::Outdated); }
            Ok(())
        }
        fn finish(&self, command: NonNull<c_void>, resources: &[&Rc<PersistentResource>], status: DrawableStatus) -> Result<(), SurfaceError> {
            let completed = self.0.lease.device.complete(command, resources);
            if self.0.lease.device.0.quarantined.get() { std::mem::forget(Rc::clone(&self.0)); }
            self.0.status.set(if completed.is_ok() { status } else { DrawableStatus::Ended });
            completed.map_err(SurfaceError::Device)
        }
        pub(crate) fn clear(&self, color: [f32;4]) -> Result<(), SurfaceError> {
            self.ready()?;
            if color.iter().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)) {
                return Err(SurfaceError::Device(GpuError::InvalidDescriptor("drawable color must be finite and normalized")));
            }
            let _pool = Pool::new().map_err(SurfaceError::Device)?;
            let class = class(c"MTLRenderPassDescriptor", "MTLRenderPassDescriptor").map_err(SurfaceError::Device)?;
            let pass = object(send!(class, c"renderPassDescriptor", Object), "renderPassDescriptor").map_err(SurfaceError::Device)?;
            let attachment = color_attachment(pass.as_ptr()).map_err(SurfaceError::Device)?;
            send!(attachment, c"setTexture:", (), Object => self.0.texture.as_ptr());
            send!(attachment, c"setLoadAction:", (), usize => LOAD_CLEAR);
            send!(attachment, c"setStoreAction:", (), usize => STORE);
            let color = ClearColor { red: f64::from(color[0]), green: f64::from(color[1]), blue: f64::from(color[2]), alpha: f64::from(color[3]) };
            send!(attachment, c"setClearColor:", (), ClearColor => color);
            let command = object(send!(self.0.lease.device.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer").map_err(SurfaceError::Device)?;
            let encoder = object(send!(command.as_ptr(), c"renderCommandEncoderWithDescriptor:", Object, Object => pass.as_ptr()), "renderCommandEncoderWithDescriptor").map_err(SurfaceError::Device)?;
            send!(encoder.as_ptr(), c"endEncoding", ());
            self.finish(command, &[], DrawableStatus::Written)
        }
        pub(crate) fn copy_from(&self, source: &Rc<PersistentResource>, descriptor: TextureDescriptor, mip: u32) -> Result<(), SurfaceError> {
            self.ready()?;
            self.0.lease.device.same(source).map_err(SurfaceError::Device)?;
            if descriptor.samples() != 1 || descriptor.format() != self.0.configuration.format
                || !descriptor.usage().contains(TextureUsage::COPY_SOURCE) || mip >= descriptor.mip_levels()
                || descriptor.extent().mip(mip).map_err(SurfaceError::Device)? != self.0.configuration.extent
                || source.initialized_mips.get() & (1 << mip) == 0 {
                return Err(SurfaceError::Device(GpuError::InvalidDescriptor("drawable copy requires initialized exact-format/extent COPY_SOURCE mip")));
            }
            let _pool = Pool::new().map_err(SurfaceError::Device)?;
            let command = object(send!(self.0.lease.device.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer").map_err(SurfaceError::Device)?;
            let blit = object(send!(command.as_ptr(), c"blitCommandEncoder", Object), "blitCommandEncoder").map_err(SurfaceError::Device)?;
            let origin = Origin { x: 0, y: 0, z: 0 };
            let extent = self.0.configuration.extent;
            let size = Size { width: extent.width() as usize, height: extent.height() as usize, depth: 1 };
            send!(blit.as_ptr(), c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:", (),
                Object => source.ptr(), usize => 0, usize => mip as usize, Origin => origin, Size => size,
                Object => self.0.texture.as_ptr(), usize => 0, usize => 0, Origin => origin);
            send!(blit.as_ptr(), c"endEncoding", ());
            self.finish(command, &[source], DrawableStatus::Written)
        }
    }
    impl Drop for PersistentMetalFrame { fn drop(&mut self) { self.0.status.set(DrawableStatus::Ended); } }

    pub(crate) struct PersistentMetalSurface {
        lease: Rc<LayerLease>, configuration: Option<SurfaceConfiguration>, outstanding: Option<Rc<DrawableFrame>>,
    }
    impl PersistentDevice {
        pub(crate) fn create_metal_surface(&self, window: &MetalLayerWindow) -> Result<PersistentMetalSurface, SurfaceError> {
            self.active().map_err(SurfaceError::Device)?;
            if !window.0.available.get() { return Err(SurfaceError::Lost); }
            let count=self.0.presentation_leases.get().checked_add(1).ok_or(SurfaceError::Device(GpuError::SizeOverflow))?;
            if window.0.claimed.replace(true) { return Err(SurfaceError::Device(GpuError::InvalidDescriptor("CAMetalLayer already claimed"))); }
            self.0.presentation_leases.set(count);
            Ok(PersistentMetalSurface { lease: Rc::new(LayerLease { layer: Rc::clone(&window.0), device: self.clone() }), configuration: None, outstanding: None })
        }
    }
    impl Drop for PersistentMetalSurface { fn drop(&mut self) { self.suspend(); } }
    impl PersistentMetalSurface {
        fn active(&self) -> Result<(), SurfaceError> {
            self.lease.device.active().map_err(SurfaceError::Device)?;
            if !self.lease.layer.available.get() { return Err(SurfaceError::Lost); }
            Ok(())
        }
        fn require_drawable_properties(&self) -> Result<(), SurfaceError> {
            let layer = self.lease.layer.layer.ptr();
            // SAFETY: fixed documented drawable timeout property selector.
            let timeout = unsafe { sel_registerName(c"setAllowsNextDrawableTimeout:".as_ptr()) };
            if send!(layer, c"respondsToSelector:", i8, Sel => timeout) == 0 { return Err(SurfaceError::Unavailable); }
            #[cfg(target_os = "macos")]
            {
                // SAFETY: fixed documented per-layer display sync selector.
                let selector = unsafe { sel_registerName(c"setDisplaySyncEnabled:".as_ptr()) };
                if send!(layer, c"respondsToSelector:", i8, Sel => selector) == 0 { return Err(SurfaceError::Unavailable); }
            }
            Ok(())
        }
        pub(crate) fn support(&self) -> Result<SurfaceSupport, SurfaceError> {
            self.active()?;
            self.require_drawable_properties()?;
            Ok(SurfaceSupport { extent: None, formats: vec![TextureFormat::Bgra8Unorm, TextureFormat::Bgra8Srgb],
                present_modes: vec![PresentMode::Fifo], alpha_modes: vec![AlphaMode::Opaque, AlphaMode::Premultiplied] })
        }
        pub(crate) fn suspend(&mut self) {
            if let Some(frame) = self.outstanding.take() { frame.status.set(DrawableStatus::Ended); }
            self.configuration = None;
        }
        pub(crate) fn configure(&mut self, configuration: SurfaceConfiguration) -> Result<(), SurfaceError> {
            self.active()?;
            configuration.validate().map_err(SurfaceError::Device)?;
            if self.outstanding.as_ref().is_some_and(|frame| frame.status.get() != DrawableStatus::Ended) { return Err(SurfaceError::Outdated); }
            drop(self.outstanding.take());
            self.configuration = None;
            if !matches!(configuration.format, TextureFormat::Bgra8Unorm | TextureFormat::Bgra8Srgb)
                || configuration.present_mode != PresentMode::Fifo {
                return Err(SurfaceError::Device(GpuError::InvalidDescriptor("CAMetalLayer baseline supports BGRA8 linear/sRGB and FIFO only")));
            }
            let _pool = Pool::new().map_err(SurfaceError::Device)?;
            let layer = self.lease.layer.layer.ptr();
            self.require_drawable_properties()?;
            send!(layer, c"setAllowsNextDrawableTimeout:", (), i8 => 1);
            #[cfg(target_os = "macos")]
            send!(layer, c"setDisplaySyncEnabled:", (), i8 => 1);
            send!(layer, c"setDevice:", (), Object => self.lease.device.0.device.ptr());
            send!(layer, c"setPixelFormat:", (), usize => format(configuration.format));
            send!(layer, c"setFramebufferOnly:", (), i8 => 0);
            send!(layer, c"setOpaque:", (), i8 => i8::from(configuration.alpha == AlphaMode::Opaque));
            send!(layer, c"setPresentsWithTransaction:", (), i8 => 0);
            send!(layer, c"setDrawableSize:", (), DrawableSize => DrawableSize { width: f64::from(configuration.extent.width()), height: f64::from(configuration.extent.height()) });
            self.configuration = Some(configuration);
            Ok(())
        }
        pub(crate) fn acquire(&mut self) -> Result<PersistentMetalFrame, SurfaceError> {
            self.active()?;
            if let Some(frame) = &self.outstanding {
                if frame.status.get() != DrawableStatus::Ended { return Err(SurfaceError::Outdated); }
                drop(self.outstanding.take());
            }
            let configuration = self.configuration.ok_or(SurfaceError::Unavailable)?;
            let _pool = Pool::new().map_err(SurfaceError::Device)?;
            let drawable = NonNull::new(send!(self.lease.layer.layer.ptr(), c"nextDrawable", Object)).ok_or(SurfaceError::Timeout)?;
            let drawable = Owned::new(send!(drawable.as_ptr(), c"retain", Object), "retain CAMetalDrawable").map_err(SurfaceError::Device)?;
            let texture = object(send!(drawable.ptr(), c"texture", Object), "CAMetalDrawable texture").map_err(SurfaceError::Device)?;
            if send!(texture.as_ptr(), c"width", usize) != configuration.extent.width() as usize
                || send!(texture.as_ptr(), c"height", usize) != configuration.extent.height() as usize
                || send!(texture.as_ptr(), c"pixelFormat", usize) != format(configuration.format) {
                self.configuration = None;
                return Err(SurfaceError::Outdated);
            }
            let frame = Rc::new(DrawableFrame { lease: Rc::clone(&self.lease), drawable, texture, configuration, status: Cell::new(DrawableStatus::Acquired) });
            self.outstanding = Some(Rc::clone(&frame));
            Ok(PersistentMetalFrame(frame))
        }
        pub(crate) fn present(&mut self, frame: PersistentMetalFrame) -> Result<(), SurfaceError> {
            self.active()?;
            if !self.outstanding.as_ref().is_some_and(|current| Rc::ptr_eq(current, &frame.0)) {
                return Err(SurfaceError::Device(GpuError::InvalidDescriptor("foreign CAMetalDrawable")));
            }
            if frame.0.status.get() != DrawableStatus::Written { return Err(SurfaceError::Outdated); }
            let _pool = Pool::new().map_err(SurfaceError::Device)?;
            let command = object(send!(self.lease.device.0.queue.ptr(), c"commandBuffer", Object), "commandBuffer").map_err(SurfaceError::Device)?;
            send!(command.as_ptr(), c"presentDrawable:", (), Object => frame.0.drawable.ptr());
            let result = frame.finish(command, &[], DrawableStatus::Ended);
            drop(self.outstanding.take());
            if result.is_err() { self.configuration = None; }
            result
        }
        pub(crate) fn discard(&mut self, frame: PersistentMetalFrame) {
            if self.outstanding.as_ref().is_some_and(|current| Rc::ptr_eq(current, &frame.0)) {
                frame.0.status.set(DrawableStatus::Ended);
                drop(self.outstanding.take());
            }
        }
    }

}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) use native::{PersistentBufferCopySubmission,PersistentDevice, PersistentResource, PersistentGraphPipeline, PersistentMetalSurface, PersistentMetalFrame};
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use native::MetalLayerWindow;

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
