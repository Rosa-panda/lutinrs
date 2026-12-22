//! Descriptive refresh and geometry hints for the app's own display.
use super::super::{Env, Error, LocalClass, OwnedRef};
use super::calls::{method_id, object_no_args};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayRotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
    Other(i32),
}
/// Display mode geometry is not the app window's inset/content size, and
/// refresh rate is a framework setting, not measured rendering throughput.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppDisplayInfo {
    pub refresh_hz: f32,
    pub mode_refresh_hz: f32,
    pub mode_width_pixels: i32,
    pub mode_height_pixels: i32,
    pub rotation: DisplayRotation,
}
impl Env<'_> {
    /// Read only the display associated with the supplied visual Activity.
    /// API30+; None if no display is attached. Does not enumerate displays,
    /// device identities, or change display mode. Use resources and window
    /// insets for actual app layout dimensions.
    /// # Safety
    /// activity must be a live, display-associated app-owned Activity in
    /// this JNI frame. A nonvisual Context may reject getDisplay.
    pub unsafe fn app_display_info(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<AppDisplayInfo>, Error> {
        if self.android_api_level()? < 30 {
            return Ok(None);
        }
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees visual Activity / Context.
        let display = match unsafe {
            object_no_args(
                self,
                activity,
                &class,
                c"getDisplay",
                c"()Landroid/view/Display;",
                "Context.getDisplay",
            )
        } {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let display_class = self.find_class(c"android/view/Display")?;
        // SAFETY: live display, exact public getter.
        let mode = unsafe {
            object_no_args(
                self,
                display.ptr,
                &display_class,
                c"getMode",
                c"()Landroid/view/Display$Mode;",
                "Display.getMode",
            )
        }?;
        let mode_class = self.find_class(c"android/view/Display$Mode")?;
        let table = self.ready_table()?;
        // SAFETY: exact typed JNI int/float call slots.
        let (int, float) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_float_method_a).read(),
            )
        };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let float = float.ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let read_int = |object: &OwnedRef<'_, '_>,
                        class: &LocalClass<'_, '_>,
                        getter: &CStr|
         -> Result<i32, Error> {
            let id = method_id(self, class, getter, c"()I", "Display int property")?;
            // SAFETY: private caller supplies matching object and fixed no-arg int getter name.
            let result = unsafe {
                int(
                    self.ptr.as_ptr(),
                    object.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            };
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(result)
            }
        };
        let read_float =
            |object: &OwnedRef<'_, '_>, class: &LocalClass<'_, '_>| -> Result<f32, Error> {
                let id = method_id(
                    self,
                    class,
                    c"getRefreshRate",
                    c"()F",
                    "Display.getRefreshRate",
                )?;
                // SAFETY: both known Display/Mode classes have exact no-arg float getter.
                let result = unsafe {
                    float(
                        self.ptr.as_ptr(),
                        object.ptr.as_ptr(),
                        id.as_ptr(),
                        core::ptr::null(),
                    )
                };
                if self.exception_pending()? {
                    Err(Error::PendingException)
                } else {
                    Ok(result)
                }
            };
        let rotation = match read_int(&display, &display_class, c"getRotation")? {
            0 => DisplayRotation::Deg0,
            1 => DisplayRotation::Deg90,
            2 => DisplayRotation::Deg180,
            3 => DisplayRotation::Deg270,
            value => DisplayRotation::Other(value),
        };
        Ok(Some(AppDisplayInfo {
            refresh_hz: read_float(&display, &display_class)?,
            mode_refresh_hz: read_float(&mode, &mode_class)?,
            mode_width_pixels: read_int(&mode, &mode_class, c"getPhysicalWidth")?,
            mode_height_pixels: read_int(&mode, &mode_class, c"getPhysicalHeight")?,
            rotation,
        }))
    }
}
