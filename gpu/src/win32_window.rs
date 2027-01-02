//! Application-owned Win32 window lease for native graphics presentation.
//! No safe API accepts or enumerates foreign HWNDs. The owner is thread-bound.
use crate::{Extent2d, GpuError};
use std::{ffi::c_void, ptr::{self, NonNull}, rc::Rc, sync::OnceLock};

type Handle = *mut c_void;
type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;
#[repr(C)]
struct WindowClass {
    style: u32, procedure: WndProc, class_extra: i32, window_extra: i32,
    instance: Handle, icon: Handle, cursor: Handle, background: Handle, menu_name: *const u16, class_name: *const u16,
}
#[repr(C)]
#[derive(Default)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
struct Point { x: i32, y: i32 }
#[repr(C)]
struct Msg { window: Handle, message: u32, wparam: usize, lparam: isize, time: u32, point: Point, private: u32 }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetLastError() -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(exstyle: u32, class_name: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle, instance: Handle, parameter: *mut c_void) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, exstyle: u32) -> i32;
    fn GetClientRect(window: Handle, rect: *mut Rect) -> i32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn IsIconic(window: Handle) -> i32;
    fn PeekMessageW(message: *mut Msg, window: Handle, first: u32, last: u32, remove: u32) -> i32;
    fn TranslateMessage(message: *const Msg) -> i32;
    fn DispatchMessageW(message: *const Msg) -> isize;
    fn PostQuitMessage(exit_code: i32);
}

const STYLE: u32 = 0x00cf_0000;
static CLASS: OnceLock<Result<(), GpuError>> = OnceLock::new();
fn class_name() -> Vec<u16> { "LutinRS.Gpu.OwnedWindow.1".encode_utf16().chain([0]).collect() }
fn last_error() -> GpuError {
    // SAFETY: Win32 diagnostic of the current thread, no handle or data access.
    GpuError::NativeError(unsafe { GetLastError() } as i32)
}

unsafe extern "system" fn window_proc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    if message == 0x0010 { // WM_CLOSE: hide, retain actual HWND until native surface owner drops.
        // SAFETY: only this class's own live window receives the callback.
        unsafe { ShowWindow(window, 0) };
        return 0;
    }
    // SAFETY: conventional default handler for our window class's message.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

struct Inner { window: NonNull<c_void>, instance: NonNull<c_void>, surface_claimed: std::cell::Cell<bool> }
impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: sole owner; all native surface leases have released their Rc.
        unsafe { DestroyWindow(self.window.as_ptr()) };
    }
}

/// Owns an application-created HWND. Clones keep the window alive; Rc makes
/// the handle non-Send/non-Sync, keeping Win32 messages and WSI on its owner thread.
#[derive(Clone)]
pub struct Win32Window(Rc<Inner>);

impl Win32Window {
    pub fn new(title: &str, client_extent: Extent2d) -> Result<Self, GpuError> {
        if title.contains('\0') || title.encode_utf16().count() > 1024 {
            return Err(GpuError::InvalidDescriptor("invalid Win32 window title"));
        }
        let width = i32::try_from(client_extent.width()).map_err(|_| GpuError::SizeOverflow)?;
        let height = i32::try_from(client_extent.height()).map_err(|_| GpuError::SizeOverflow)?;
        // SAFETY: NULL asks for the current executable module.
        let instance = NonNull::new(unsafe { GetModuleHandleW(ptr::null()) }).ok_or_else(last_error)?;
        let name = class_name();
        CLASS.get_or_init(|| {
            let class = WindowClass { style: 0, procedure: window_proc, class_extra: 0, window_extra: 0,
                instance: instance.as_ptr(), icon: ptr::null_mut(), cursor: ptr::null_mut(), background: ptr::null_mut(),
                menu_name: ptr::null(), class_name: name.as_ptr() };
            // SAFETY: our fixed class and valid process module; class registration copies the name.
            if unsafe { RegisterClassW(&class) } == 0 { Err(last_error()) } else { Ok(()) }
        }).as_ref().map_err(|error| *error)?;
        let mut rect = Rect { left: 0, top: 0, right: width, bottom: height };
        // SAFETY: writable RECT and fixed ordinary nonexclusive window style.
        if unsafe { AdjustWindowRectEx(&mut rect, STYLE, 0, 0) } == 0 { return Err(last_error()); }
        let outer_width = rect.right.checked_sub(rect.left).ok_or(GpuError::SizeOverflow)?;
        let outer_height = rect.bottom.checked_sub(rect.top).ok_or(GpuError::SizeOverflow)?;
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        // SAFETY: create a new owned window, no parent/foreign HWND or menu.
        let raw = unsafe { CreateWindowExW(0, name.as_ptr(), title.as_ptr(), STYLE, i32::MIN, i32::MIN,
            outer_width, outer_height, ptr::null_mut(), ptr::null_mut(), instance.as_ptr(), ptr::null_mut()) };
        let window = NonNull::new(raw).ok_or_else(last_error)?;
        let owner = Self(Rc::new(Inner { window, instance, surface_claimed: std::cell::Cell::new(false) }));
        // SAFETY: freshly created owned window.
        unsafe { ShowWindow(window.as_ptr(), 5) };
        Ok(owner)
    }

    /// Dispatch only messages addressed to this application's owned HWND.
    /// The bounded loop leaves the host's other windows/messages untouched.
    pub fn poll_events(&self) -> usize {
        let mut count = 0;
        for _ in 0..256 {
            let mut message = std::mem::MaybeUninit::<Msg>::zeroed();
            // SAFETY: writable MSG and own window filter. WM_QUIT is thread
            // scoped and may bypass the HWND filter; do not consume it.
            if unsafe { PeekMessageW(message.as_mut_ptr(), self.0.window.as_ptr(), 0, 0, 0) } == 0 { break; }
            // SAFETY: nonzero Peek populated message without removing it.
            if unsafe { message.assume_init_ref() }.message == 0x0012 { break; }
            // SAFETY: same queue and writable storage. A sent message may have
            // posted thread quit in between; preserve it if it now appears.
            if unsafe { PeekMessageW(message.as_mut_ptr(), self.0.window.as_ptr(), 0, 0, 1) } == 0 { break; }
            // SAFETY: successful PeekMessageW populated this MSG.
            let message = unsafe { message.assume_init() };
            if message.message == 0x0012 {
                // SAFETY: restore the current thread's quit signal for its host event loop.
                unsafe { PostQuitMessage(message.wparam as i32) };
                break;
            }
            // SAFETY: dispatch the message returned by our own window's queue.
            unsafe { TranslateMessage(&message); DispatchMessageW(&message); }
            count += 1;
        }
        count
    }

    /// The owned window has been closed (its HWND is kept alive by leases).
    pub fn is_closed(&self) -> bool {
        // SAFETY: retained own window; only its class's close handler hides it.
        unsafe { IsWindowVisible(self.0.window.as_ptr()) == 0 }
    }

    /// None means hidden/closed, minimized, or zero-size client area.
    pub fn client_extent(&self) -> Result<Option<Extent2d>, GpuError> {
        let window = self.0.window.as_ptr();
        // SAFETY: all operations address the retained own HWND.
        if unsafe { IsWindowVisible(window) } == 0 || unsafe { IsIconic(window) } != 0 { return Ok(None); }
        let mut rect = Rect::default();
        // SAFETY: own live window and writable RECT.
        if unsafe { GetClientRect(window, &mut rect) } == 0 { return Err(last_error()); }
        let width = rect.right.checked_sub(rect.left).ok_or(GpuError::SizeOverflow)?;
        let height = rect.bottom.checked_sub(rect.top).ok_or(GpuError::SizeOverflow)?;
        if width <= 0 || height <= 0 { return Ok(None); }
        Ok(Some(Extent2d::new(width as u32, height as u32)?))
    }

    pub(crate) fn claim_surface(&self) -> Result<Win32SurfaceLease, GpuError> {
        if self.0.surface_claimed.replace(true) { return Err(GpuError::InvalidDescriptor("owned window already has a graphics surface lease")); }
        Ok(Win32SurfaceLease(self.clone()))
    }
}

/// Private one-surface lifetime lease; raw handles never cross the public API.
pub(crate) struct Win32SurfaceLease(Win32Window);
impl Win32SurfaceLease {
    pub(crate) fn handles(&self) -> (Handle, Handle) { (self.0.0.instance.as_ptr(), self.0.0.window.as_ptr()) }
    pub(crate) fn extent(&self) -> Result<Option<Extent2d>, GpuError> { self.0.client_extent() }
}
impl Drop for Win32SurfaceLease {
    fn drop(&mut self) { self.0.0.surface_claimed.set(false); }
}
