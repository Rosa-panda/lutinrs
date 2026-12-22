//! Public NDK resource-configuration snapshots and exact diff masks.
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};
use std::{io, rc::Rc};

#[repr(C)]
struct Configuration {
    _opaque: [u8; 0],
}

#[link(name = "android")]
unsafe extern "C" {
    fn AConfiguration_new() -> *mut Configuration;
    fn AConfiguration_delete(config: *mut Configuration);
    fn AConfiguration_fromAssetManager(config: *mut Configuration, manager: *mut c_void);
    fn AConfiguration_copy(dest: *mut Configuration, src: *mut Configuration);
    fn AConfiguration_diff(old: *mut Configuration, new: *mut Configuration) -> i32;
    fn AConfiguration_getDensity(config: *mut Configuration) -> i32;
    fn AConfiguration_getOrientation(config: *mut Configuration) -> i32;
    fn AConfiguration_getScreenWidthDp(config: *mut Configuration) -> i32;
    fn AConfiguration_getScreenHeightDp(config: *mut Configuration) -> i32;
    fn AConfiguration_getSmallestScreenWidthDp(config: *mut Configuration) -> i32;
    fn AConfiguration_getUiModeNight(config: *mut Configuration) -> i32;
    fn AConfiguration_getLayoutDirection(config: *mut Configuration) -> i32;
}

/// An owned copy of the app's native resource configuration. It does not
/// own or retain an AssetManager. Refresh overwrites an existing allocation.
pub struct NativeConfiguration {
    raw: NonNull<Configuration>,
    _owner: PhantomData<Rc<()>>,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct ConfigurationChanges(u32);

impl ConfigurationChanges {
    pub const LOCALE: Self = Self(0x0004);
    pub const ORIENTATION: Self = Self(0x0080);
    pub const DENSITY: Self = Self(0x0100);
    pub const SCREEN_SIZE: Self = Self(0x0200);
    pub const SCREEN_LAYOUT: Self = Self(0x0800);
    pub const UI_MODE: Self = Self(0x1000);
    pub const SMALLEST_SCREEN_SIZE: Self = Self(0x2000);
    pub const LAYOUT_DIRECTION: Self = Self(0x4000);

    /// The entire NDK mask, including currently unmodeled/future flags.
    pub fn bits(self) -> u32 {
        self.0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ResourceDensity {
    Default,
    Any,
    None,
    Dpi(u32),
    Unrecognized(i32),
}
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ResourceOrientation {
    Unspecified,
    Portrait,
    Landscape,
    Square,
    Unrecognized(i32),
}
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ResourceNightMode {
    Unspecified,
    Day,
    Night,
    Unrecognized(i32),
}
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ResourceLayoutDirection {
    Unspecified,
    LeftToRight,
    RightToLeft,
    Unrecognized(i32),
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct NativeLayoutMetrics {
    pub density: ResourceDensity,
    pub orientation: ResourceOrientation,
    pub width_dp: Option<u32>,
    pub height_dp: Option<u32>,
    pub smallest_width_dp: Option<u32>,
    pub night: ResourceNightMode,
    pub direction: ResourceLayoutDirection,
}

impl NativeConfiguration {
    fn allocate() -> io::Result<Self> {
        let raw = NonNull::new(unsafe { AConfiguration_new() })
            .ok_or_else(|| io::Error::other("could not allocate native resource configuration"))?;
        Ok(Self {
            raw,
            _owner: PhantomData,
        })
    }

    /// SAFETY: this is the app's live manager, valid during the copy.
    pub(crate) unsafe fn from_manager(manager: NonNull<c_void>) -> io::Result<Self> {
        let mut snapshot = Self::allocate()?;
        unsafe {
            snapshot.refresh_from_manager(manager);
        }
        Ok(snapshot)
    }

    /// SAFETY: same live app-owned manager contract as from_manager.
    pub(crate) unsafe fn refresh_from_manager(&mut self, manager: NonNull<c_void>) {
        unsafe { AConfiguration_fromAssetManager(self.raw.as_ptr(), manager.as_ptr()) };
    }

    /// Independent native copy. No JNI reference or Activity lifetime.
    pub fn try_clone(&self) -> io::Result<Self> {
        let copy = Self::allocate()?;
        unsafe { AConfiguration_copy(copy.raw.as_ptr(), self.raw.as_ptr()) };
        Ok(copy)
    }

    /// Compute the native full diff, not a comparison of the projected DP fields.
    pub fn changes_from(&self, previous: &Self) -> ConfigurationChanges {
        ConfigurationChanges(unsafe {
            AConfiguration_diff(previous.raw.as_ptr(), self.raw.as_ptr())
        } as u32)
    }

    pub fn layout_metrics(&self) -> NativeLayoutMetrics {
        let raw = self.raw.as_ptr();
        let density = match unsafe { AConfiguration_getDensity(raw) } {
            0 => ResourceDensity::Default,
            0xfffe => ResourceDensity::Any,
            0xffff => ResourceDensity::None,
            n if n > 0 && n < 0xfffe => ResourceDensity::Dpi(n as u32),
            n => ResourceDensity::Unrecognized(n),
        };
        let orientation = match unsafe { AConfiguration_getOrientation(raw) } {
            0 => ResourceOrientation::Unspecified,
            1 => ResourceOrientation::Portrait,
            2 => ResourceOrientation::Landscape,
            3 => ResourceOrientation::Square,
            n => ResourceOrientation::Unrecognized(n),
        };
        let night = match unsafe { AConfiguration_getUiModeNight(raw) } {
            0 => ResourceNightMode::Unspecified,
            1 => ResourceNightMode::Day,
            2 => ResourceNightMode::Night,
            n => ResourceNightMode::Unrecognized(n),
        };
        let direction = match unsafe { AConfiguration_getLayoutDirection(raw) } {
            0 => ResourceLayoutDirection::Unspecified,
            1 => ResourceLayoutDirection::LeftToRight,
            2 => ResourceLayoutDirection::RightToLeft,
            n => ResourceLayoutDirection::Unrecognized(n),
        };
        fn dp(value: i32) -> Option<u32> {
            u32::try_from(value).ok().filter(|n| *n != 0)
        }
        NativeLayoutMetrics {
            density,
            orientation,
            width_dp: dp(unsafe { AConfiguration_getScreenWidthDp(raw) }),
            height_dp: dp(unsafe { AConfiguration_getScreenHeightDp(raw) }),
            smallest_width_dp: dp(unsafe { AConfiguration_getSmallestScreenWidthDp(raw) }),
            night,
            direction,
        }
    }
}

impl Drop for NativeConfiguration {
    fn drop(&mut self) {
        unsafe { AConfiguration_delete(self.raw.as_ptr()) };
    }
}
