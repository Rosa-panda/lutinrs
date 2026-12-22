//! Current configuration of the supplied app's resources.
use super::super::{Env, Error};
use super::{
    app_info::int_field,
    calls::{copy_string, method_id, object_no_args},
    metrics::float_field,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Undefined,
    Portrait,
    Landscape,
    Square,
    Other(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NightMode {
    Undefined,
    Light,
    Dark,
    Other(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutDirection {
    LeftToRight,
    RightToLeft,
    Other(i32),
}

/// Resource configuration read from the given Context (not global defaults).
/// Each value is a separate read; refresh when the app configuration changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceConfiguration {
    /// Ordered BCP-47 resource locale tags, including app-specific overrides.
    pub language_tags: Vec<String>,
    pub orientation: Orientation,
    pub night_mode: NightMode,
    pub layout_direction: LayoutDirection,
    pub screen_width_dp: i32,
    pub screen_height_dp: i32,
    pub smallest_screen_width_dp: i32,
    /// User font-scale metadata; not an SP-to-pixel conversion multiplier.
    pub font_scale: f32,
}

impl Env<'_> {
    /// Read current configuration via the app's Resources. Does not modify
    /// system locale, theme, orientation, font scaling, or window state.
    ///
    /// # Safety
    /// Context must be a live Android Context in this VM, valid on the
    /// calling thread through this call.
    pub unsafe fn app_configuration(
        &self,
        context: NonNull<c_void>,
    ) -> Result<ResourceConfiguration, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees a live Context, exact Resources return.
        let resources = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getResources",
                c"()Landroid/content/res/Resources;",
                "Context.getResources",
            )
        }?;
        let resources_class = self.find_class(c"android/content/res/Resources")?;
        // SAFETY: getter returned a live Resources.
        let config = unsafe {
            object_no_args(
                self,
                resources.ptr,
                &resources_class,
                c"getConfiguration",
                c"()Landroid/content/res/Configuration;",
                "Resources.getConfiguration",
            )
        }?;
        let class = self.find_class(c"android/content/res/Configuration")?;
        // SAFETY: the exact Configuration instance and field declarations.
        let (
            orientation,
            ui_mode,
            screen_width_dp,
            screen_height_dp,
            smallest_screen_width_dp,
            font_scale,
        ) = unsafe {
            (
                int_field(self, config.ptr, &class, c"orientation")?,
                int_field(self, config.ptr, &class, c"uiMode")?,
                int_field(self, config.ptr, &class, c"screenWidthDp")?,
                int_field(self, config.ptr, &class, c"screenHeightDp")?,
                int_field(self, config.ptr, &class, c"smallestScreenWidthDp")?,
                float_field(self, config.ptr, &class, c"fontScale")?,
            )
        };
        let orientation = match orientation {
            0 => Orientation::Undefined,
            1 => Orientation::Portrait,
            2 => Orientation::Landscape,
            3 => Orientation::Square,
            n => Orientation::Other(n),
        };
        let night_mode = match ui_mode & 0x30 {
            0 => NightMode::Undefined,
            0x10 => NightMode::Light,
            0x20 => NightMode::Dark,
            n => NightMode::Other(n),
        };
        let id = method_id(
            self,
            &class,
            c"getLayoutDirection",
            c"()I",
            "Configuration.getLayoutDirection",
        )?;
        let table = self.ready_table()?;
        // SAFETY: CallIntMethodA at slot 51.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: known no-arg int result on the live Configuration.
        let direction = unsafe {
            call(
                self.ptr.as_ptr(),
                config.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let layout_direction = match direction {
            0 => LayoutDirection::LeftToRight,
            1 => LayoutDirection::RightToLeft,
            n => LayoutDirection::Other(n),
        };
        // SAFETY: Configuration.getLocales is API 24+, our minimum is 26.
        let locales = unsafe {
            object_no_args(
                self,
                config.ptr,
                &class,
                c"getLocales",
                c"()Landroid/os/LocaleList;",
                "Configuration.getLocales",
            )
        }?;
        let locale_class = self.find_class(c"android/os/LocaleList")?;
        // SAFETY: getLocales returns a live LocaleList, exact String getter.
        let tags = unsafe {
            object_no_args(
                self,
                locales.ptr,
                &locale_class,
                c"toLanguageTags",
                c"()Ljava/lang/String;",
                "LocaleList.toLanguageTags",
            )
        }?;
        let tags = copy_string(tags)?;
        let language_tags = if tags.is_empty() {
            Vec::new()
        } else {
            tags.split(',').map(str::to_owned).collect()
        };
        Ok(ResourceConfiguration {
            language_tags,
            orientation,
            night_mode,
            layout_direction,
            screen_width_dp,
            screen_height_dp,
            smallest_screen_width_dp,
            font_scale,
        })
    }
}
