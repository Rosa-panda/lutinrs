//! Public NDK resource-configuration snapshots and exact diff masks.
use core::{ffi::{c_char, c_void}, marker::PhantomData, ptr::NonNull};
use std::{io, rc::Rc};

#[repr(C)]
struct AConfiguration {
    _opaque: [u8; 0],
}

#[link(name = "android")]
unsafe extern "C" {
    fn AConfiguration_new() -> *mut AConfiguration;
    fn AConfiguration_delete(config: *mut AConfiguration);
    fn AConfiguration_fromAssetManager(config: *mut AConfiguration, manager: *mut c_void);
    fn AConfiguration_copy(dest: *mut AConfiguration, src: *mut AConfiguration);
    fn AConfiguration_diff(old: *mut AConfiguration, new: *mut AConfiguration) -> i32;
    fn AConfiguration_match(candidate: *mut AConfiguration, requested: *mut AConfiguration) -> i32;
    fn AConfiguration_isBetterThan(
        candidate: *mut AConfiguration,
        current: *mut AConfiguration,
        requested: *mut AConfiguration,
    ) -> i32;
    fn AConfiguration_setLanguage(config: *mut AConfiguration, language: *const c_char);
    fn AConfiguration_setCountry(config: *mut AConfiguration, country: *const c_char);
    fn AConfiguration_setOrientation(config: *mut AConfiguration, orientation: i32);
    fn AConfiguration_setUiModeNight(config: *mut AConfiguration, night: i32);
    fn AConfiguration_setDensity(config: *mut AConfiguration, density: i32);
    fn AConfiguration_setLayoutDirection(config: *mut AConfiguration, direction: i32);
    fn AConfiguration_setScreenWidthDp(config: *mut AConfiguration, width: i32);
    fn AConfiguration_setScreenHeightDp(config: *mut AConfiguration, height: i32);
    fn AConfiguration_setSmallestScreenWidthDp(config: *mut AConfiguration, width: i32);
    fn AConfiguration_getDensity(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getOrientation(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getScreenWidthDp(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getScreenHeightDp(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getSmallestScreenWidthDp(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getUiModeNight(config: *mut AConfiguration) -> i32;
    fn AConfiguration_getLayoutDirection(config: *mut AConfiguration) -> i32;
}

/// Old name of [`Configuration`].
#[deprecated(note = "renamed to Configuration")]
pub type NativeConfiguration = Configuration;

/// An owned copy of the app's native resource configuration. It does not
/// own or retain an AssetManager. Refresh overwrites an existing allocation.
#[doc(alias = "AConfiguration")]
#[doc(alias = "NativeConfiguration")]
pub struct Configuration {
    raw: NonNull<AConfiguration>,
    _owner: PhantomData<Rc<()>>,
}

/// Two reusable resource snapshots for one app resource scope. Refresh with
/// the manager from that same scope, usually in a configuration callback.
pub struct NativeConfigurationTracker {
    current: Configuration,
    scratch: Configuration,
}

impl NativeConfigurationTracker {
    /// Latest retained snapshot, initially the one read at construction.
    pub fn current(&self) -> &Configuration {
        &self.current
    }

    // SAFETY: manager is the live, borrowed AssetManager for this scope.
    pub(crate) unsafe fn from_manager(manager: NonNull<c_void>) -> io::Result<Self> {
        Ok(Self {
            current: unsafe { Configuration::from_manager(manager) }?,
            scratch: Configuration::allocate()?,
        })
    }

    // SAFETY: manager is the live, borrowed AssetManager for this scope.
    pub(crate) unsafe fn refresh_from_manager(
        &mut self,
        manager: NonNull<c_void>,
    ) -> ConfigurationChanges {
        unsafe { self.scratch.refresh_from_manager(manager) };
        let changes = self.scratch.changes_from(&self.current);
        // Retain the newest complete snapshot even if the native mask is empty.
        core::mem::swap(&mut self.current, &mut self.scratch);
        changes
    }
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

impl Configuration {
    fn allocate() -> io::Result<Self> {
        let raw = NonNull::new(unsafe { AConfiguration_new() })
            .ok_or_else(|| io::Error::other("could not allocate native resource configuration"))?;
        Ok(Self {
            raw,
            _owner: PhantomData,
        })
    }

    /// An empty resource candidate: no qualifiers constrain the match.
    pub fn unqualified() -> io::Result<Self> {
        Self::allocate()
    }

    /// Create an otherwise unqualified native candidate with a two-letter
    /// language and optional two-letter region. Input is case-normalized
    /// ASCII, not a BCP-47 parser. For scripts, variants, or app locale changes
    /// use the platform's separate locale APIs instead.
    ///
    /// Start with a fresh configuration rather than overwriting part of an
    /// existing locale, which would leave unrelated native qualifiers intact.
    /// This creates resource matching data only; it does not change device
    /// or application language.
    pub fn legacy_locale_candidate(language: &str, region: Option<&str>) -> io::Result<Self> {
        let language = legacy_locale_code(language, false)?;
        let region = region.map(|region| legacy_locale_code(region, true)).transpose()?;
        let candidate = Self::allocate()?;
        // SAFETY: owned new configuration. AOSP's setLanguage/setCountry
        // pack through ResTable_config::packLanguageOrRegion, which reads
        // in[0], in[1] and then in[2] to decide between a two-letter code
        // (in[2] is 0 or '-') and a packed three-letter code. Each buffer is
        // therefore three readable bytes with a NUL third byte.
        unsafe {
            AConfiguration_setLanguage(candidate.raw.as_ptr(), language.as_ptr().cast());
            if let Some(region) = region {
                AConfiguration_setCountry(candidate.raw.as_ptr(), region.as_ptr().cast());
            }
        }
        Ok(candidate)
    }

    /// Set a resource candidate's orientation. Unknown observed values are
    /// intentionally not accepted as explicit qualifiers.
    pub fn set_orientation(&mut self, orientation: ResourceOrientation) -> io::Result<()> {
        let value = match orientation {
            ResourceOrientation::Unspecified => 0,
            ResourceOrientation::Portrait => 1,
            ResourceOrientation::Landscape => 2,
            ResourceOrientation::Square => 3,
            ResourceOrientation::Unrecognized(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unknown orientation",
                ));
            }
        };
        unsafe { AConfiguration_setOrientation(self.raw.as_ptr(), value) };
        Ok(())
    }

    /// Set only the night qualifier, preserving the other configuration fields.
    pub fn set_night_mode(&mut self, night: ResourceNightMode) -> io::Result<()> {
        let value = match night {
            ResourceNightMode::Unspecified => 0,
            ResourceNightMode::Day => 1,
            ResourceNightMode::Night => 2,
            ResourceNightMode::Unrecognized(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unknown night mode",
                ));
            }
        };
        unsafe { AConfiguration_setUiModeNight(self.raw.as_ptr(), value) };
        Ok(())
    }

    /// Set the density qualifier of this owned resource configuration.
    /// The native anydpi and nodpi tags are distinct from ordinary DPI;
    /// callers must select the corresponding variant rather than a number.
    pub fn set_density(&mut self, density: ResourceDensity) -> io::Result<()> {
        let value = match density {
            ResourceDensity::Default => 0,
            ResourceDensity::Any => 0xfffe,
            ResourceDensity::None => 0xffff,
            ResourceDensity::Dpi(n @ 1..=0xfffd) => n as i32,
            ResourceDensity::Dpi(_) | ResourceDensity::Unrecognized(_) => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid resource density"));
            }
        };
        // SAFETY: owned configuration and an exact, valid NDK tag.
        unsafe { AConfiguration_setDensity(self.raw.as_ptr(), value) };
        Ok(())
    }

    /// Set only the layout-direction qualifier on this owned configuration.
    /// This does not set app languages or change any on-screen layout.
    pub fn set_layout_direction(&mut self, direction: ResourceLayoutDirection) -> io::Result<()> {
        let value = match direction {
            ResourceLayoutDirection::Unspecified => 0,
            ResourceLayoutDirection::LeftToRight => 1,
            ResourceLayoutDirection::RightToLeft => 2,
            ResourceLayoutDirection::Unrecognized(_) => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid layout direction"));
            }
        };
        // SAFETY: owned configuration and an unshifted NDK enum value. The
        // platform masks and shifts only the layout-direction bits.
        unsafe { AConfiguration_setLayoutDirection(self.raw.as_ptr(), value) };
        Ok(())
    }

    /// Replace the width, height and smallest-width DP qualifiers together.
    /// None removes that qualifier. Explicit zero and values above 65535
    /// are rejected before any write; orientation and other qualifiers stay
    /// unchanged. Only this owned configuration changes, not Android's state.
    pub fn set_size_qualifiers(
        &mut self,
        width_dp: Option<u32>,
        height_dp: Option<u32>,
        smallest_width_dp: Option<u32>,
    ) -> io::Result<()> {
        fn encode(value: Option<u32>) -> io::Result<i32> {
            match value {
                None => Ok(0),
                Some(n @ 1..=65535) => Ok(n as i32),
                Some(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "resource size qualifier must fit a nonzero uint16",
                )),
            }
        }
        // Public setters take int32_t, but AOSP ResTable_config stores each
        // DP field as uint16_t. Validate all three before writing any of them.
        let width = encode(width_dp)?;
        let height = encode(height_dp)?;
        let smallest = encode(smallest_width_dp)?;
        let raw = self.raw.as_ptr();
        // SAFETY: this configuration is exclusively owned and all inputs
        // fit the NDK's storage layout.
        unsafe {
            AConfiguration_setScreenWidthDp(raw, width);
            AConfiguration_setScreenHeightDp(raw, height);
            AConfiguration_setSmallestScreenWidthDp(raw, smallest);
        }
        Ok(())
    }

    /// Select from configurations for one logical app-owned resource using
    /// Android's native qualifier ordering. This compares configurations only:
    /// it does not resolve resource IDs, overlays, or Android package precedence.
    /// The first candidate is retained when a later candidate is not better.
    pub fn best_resource_match<'a>(
        &self,
        candidates: impl IntoIterator<Item = &'a Self>,
    ) -> Option<&'a Self> {
        let requested = self.raw.as_ptr();
        let mut best: Option<&'a Self> = None;
        for candidate in candidates {
            let next = candidate.raw.as_ptr();
            if unsafe { AConfiguration_match(next, requested) } == 0 {
                continue;
            }
            if best.is_none_or(|current| unsafe {
                // AOSP calls first->isBetterThan(*second, requested). The
                // NDK prose describes the opposite argument order.
                AConfiguration_isBetterThan(next, current.raw.as_ptr(), requested) != 0
            }) {
                best = Some(candidate);
            }
        }
        best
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

/// Validate one two-letter legacy locale code and return it as a
/// NUL-terminated three-byte buffer for `AConfiguration_setLanguage` /
/// `AConfiguration_setCountry`. The NDK packs through
/// `packLanguageOrRegion`, which reads the third byte to tell two-letter
/// codes from three-letter ones, so a bare two-byte buffer is both an
/// out-of-bounds read and a source of garbled qualifiers.
fn legacy_locale_code(value: &str, upper: bool) -> io::Result<[u8; 3]> {
    let [first, second] = value.as_bytes() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected two ASCII locale letters"));
    };
    if !first.is_ascii_alphabetic() || !second.is_ascii_alphabetic() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected two ASCII locale letters"));
    }
    let case = |b: u8| if upper { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() };
    Ok([case(*first), case(*second), 0])
}

impl Drop for Configuration {
    fn drop(&mut self) {
        unsafe { AConfiguration_delete(self.raw.as_ptr()) };
    }
}
