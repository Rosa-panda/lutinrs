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

const MAX_DISPLAY_MODES: usize = 256;
const MAX_ALTERNATIVE_RATES: usize = 256;

/// One mode advertised for the Activity's display. IDs only have meaning
/// for that display and the current platform configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct AppDisplayMode {
    pub id: i32,
    pub width_pixels: i32,
    pub height_pixels: i32,
    pub refresh_hz: f32,
    /// Android 12+ seamless alternatives; Some(empty) means none listed.
    /// Listing a rate does not guarantee the system will switch to it.
    pub seamless_refresh_hz: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDisplayModesError {
    InvalidMode,
    LimitExceeded,
    Bridge(Error),
}
impl From<Error> for AppDisplayModesError {
    fn from(value: Error) -> Self {
        Self::Bridge(value)
    }
}
impl core::fmt::Display for AppDisplayModesError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidMode => f.write_str("invalid advertised display mode"),
            Self::LimitExceeded => f.write_str("advertised modes exceed the bridge limit"),
            Self::Bridge(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for AppDisplayModesError {}

impl Env<'_> {
    /// Catalog the modes advertised for one visual Activity's own display,
    /// in Android's order. API 30+; None when unavailable. The catalog is
    /// not a snapshot of the active mode, a switch request, or a promise
    /// Android will switch to any of these modes.
    ///
    /// # Safety
    /// `activity` is an app-owned visual Activity valid in this JNI frame.
    pub unsafe fn app_display_modes(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<Vec<AppDisplayMode>>, AppDisplayModesError> {
        let api_level = self.android_api_level()?;
        if api_level < 30 {
            return Ok(None);
        }
        let context = self.find_class(c"android/content/Context")?;
        let display = match unsafe {
            object_no_args(
                self, activity, &context, c"getDisplay",
                c"()Landroid/view/Display;", "Context.getDisplay",
            )
        } {
            Ok(display) => display,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let display_class = self.find_class(c"android/view/Display")?;
        let modes = unsafe {
            object_no_args(
                self, display.ptr, &display_class, c"getSupportedModes",
                c"()[Landroid/view/Display$Mode;", "Display.getSupportedModes",
            )
        }?;
        let mode_type = self.find_class(c"android/view/Display$Mode")?;
        let ids = [c"getModeId", c"getPhysicalWidth", c"getPhysicalHeight"];
        let id_getter = method_id(self, &mode_type, ids[0], c"()I", "display mode ID")?;
        let width = method_id(self, &mode_type, ids[1], c"()I", "display mode width")?;
        let height = method_id(self, &mode_type, ids[2], c"()I", "display mode height")?;
        let refresh = method_id(self, &mode_type, c"getRefreshRate", c"()F", "display mode refresh")?;
        let alternatives = if api_level >= 31 {
            Some(method_id(
                self, &mode_type, c"getAlternativeRefreshRates", c"()[F", "display mode alternatives",
            )?)
        } else {
            None
        };
        let table = self.ready_table()?;
        // SAFETY: read only the existing typed JNI slots from this environment.
        let (length, element, int, float, object, delete) = unsafe {
            (
                addr_of!((*table).get_array_length).read(),
                addr_of!((*table).get_object_array_element).read(),
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_float_method_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let element = element.ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let float = float.ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let object = object.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let jni = self.ptr.as_ptr();
        let count = unsafe { length(jni, modes.ptr.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let count = usize::try_from(count).map_err(|_| AppDisplayModesError::InvalidMode)?;
        if count > MAX_DISPLAY_MODES {
            return Err(AppDisplayModesError::LimitExceeded);
        }
        let mut result = Vec::new();
        result.try_reserve_exact(count).map_err(|_| Error::ArrayAllocationFailed)?;
        for index in 0..count {
            // The exact Mode[] returned from Android owns this entry. Keep
            // only one scoped element reference live at a time.
            let raw = unsafe { element(jni, modes.ptr.as_ptr(), index as i32) };
            let row = self.owned_ref(raw, delete, "Display.Mode")?;
            let read = |getter: NonNull<c_void>| -> Result<i32, Error> {
                let value = unsafe { int(jni, row.ptr.as_ptr(), getter.as_ptr(), core::ptr::null()) };
                if self.exception_pending()? {
                    return Err(Error::PendingException);
                }
                Ok(value)
            };
            let (id, width_pixels, height_pixels) = (read(id_getter)?, read(width)?, read(height)?);
            let refresh_hz = unsafe {
                float(jni, row.ptr.as_ptr(), refresh.as_ptr(), core::ptr::null())
            };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            if width_pixels <= 0 || height_pixels <= 0 || !refresh_hz.is_finite() || refresh_hz <= 0.0 {
                return Err(AppDisplayModesError::InvalidMode);
            }
            let seamless_refresh_hz = if let Some(getter) = alternatives {
                // SAFETY: the receiver is the current Mode, and the exact
                // bound descriptor guarantees a Java float array.
                let array = unsafe {
                    object(jni, row.ptr.as_ptr(), getter.as_ptr(), core::ptr::null())
                };
                let array = self.owned_ref(array, delete, "Display.Mode alternatives")?;
                let mut scratch = [0.0; MAX_ALTERNATIVE_RATES];
                let count = unsafe { self.float_array_into(array.ptr, &mut scratch) }
                    .map_err(|error| match error {
                        Error::ArrayTooLarge => AppDisplayModesError::LimitExceeded,
                        error => error.into(),
                    })?;
                let rates = &scratch[..count];
                if rates.iter().any(|rate| !rate.is_finite() || *rate <= 0.0) {
                    return Err(AppDisplayModesError::InvalidMode);
                }
                let mut owned = Vec::new();
                owned.try_reserve_exact(count).map_err(|_| Error::ArrayAllocationFailed)?;
                owned.extend_from_slice(rates);
                Some(owned)
            } else {
                None
            };
            result.push(AppDisplayMode {
                id, width_pixels, height_pixels, refresh_hz, seamless_refresh_hz,
            });
        }
        Ok(Some(result))
    }
}
