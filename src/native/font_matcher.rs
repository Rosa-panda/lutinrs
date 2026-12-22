//! Public Android system-font matching, without shaping, drawing or file reads.
use super::{FontText, FontTextError};
use core::{
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    ptr::NonNull,
};
use std::{rc::Rc, sync::OnceLock};

#[repr(C)]
struct Matcher {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Font {
    _opaque: [u8; 0],
}

struct Api {
    create: unsafe extern "C" fn() -> *mut Matcher,
    destroy: unsafe extern "C" fn(*mut Matcher),
    style: unsafe extern "C" fn(*mut Matcher, u16, bool),
    locales: unsafe extern "C" fn(*mut Matcher, *const c_char),
    variant: unsafe extern "C" fn(*mut Matcher, u32),
    match_text:
        unsafe extern "C" fn(*const Matcher, *const c_char, *const u16, u32, *mut u32) -> *mut Font,
    close: unsafe extern "C" fn(*mut Font),
    path: unsafe extern "C" fn(*const Font) -> *const c_char,
    index: unsafe extern "C" fn(*const Font) -> usize,
    axis_count: unsafe extern "C" fn(*const Font) -> usize,
    axis_tag: unsafe extern "C" fn(*const Font, u32) -> u32,
    axis_value: unsafe extern "C" fn(*const Font, u32) -> f32,
}

fn api() -> Result<&'static Api, FontMatchError> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        macro_rules! symbol {
            ($name:literal, $signature:ty) => {{
                let ptr = super::image_reader::lookup_optional(c"libandroid.so", $name)?;
                // SAFETY: fixed public symbol and exact NDK signature.
                unsafe { core::mem::transmute::<*mut c_void, $signature>(ptr.as_ptr()) }
            }};
        }
        Some(Api {
            create: symbol!(
                c"AFontMatcher_create",
                unsafe extern "C" fn() -> *mut Matcher
            ),
            destroy: symbol!(c"AFontMatcher_destroy", unsafe extern "C" fn(*mut Matcher)),
            style: symbol!(
                c"AFontMatcher_setStyle",
                unsafe extern "C" fn(*mut Matcher, u16, bool)
            ),
            locales: symbol!(
                c"AFontMatcher_setLocales",
                unsafe extern "C" fn(*mut Matcher, *const c_char)
            ),
            variant: symbol!(
                c"AFontMatcher_setFamilyVariant",
                unsafe extern "C" fn(*mut Matcher, u32)
            ),
            match_text: symbol!(
                c"AFontMatcher_match",
                unsafe extern "C" fn(
                    *const Matcher,
                    *const c_char,
                    *const u16,
                    u32,
                    *mut u32,
                ) -> *mut Font
            ),
            close: symbol!(c"AFont_close", unsafe extern "C" fn(*mut Font)),
            path: symbol!(
                c"AFont_getFontFilePath",
                unsafe extern "C" fn(*const Font) -> *const c_char
            ),
            index: symbol!(
                c"AFont_getCollectionIndex",
                unsafe extern "C" fn(*const Font) -> usize
            ),
            axis_count: symbol!(
                c"AFont_getAxisCount",
                unsafe extern "C" fn(*const Font) -> usize
            ),
            axis_tag: symbol!(
                c"AFont_getAxisTag",
                unsafe extern "C" fn(*const Font, u32) -> u32
            ),
            axis_value: symbol!(
                c"AFont_getAxisValue",
                unsafe extern "C" fn(*const Font, u32) -> f32
            ),
        })
    })
    .as_ref()
    .ok_or(FontMatchError::Unsupported)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenericFontFamily {
    SansSerif,
    Serif,
    Monospace,
}
impl GenericFontFamily {
    const fn as_c_str(self) -> &'static CStr {
        match self {
            Self::SansSerif => c"sans-serif",
            Self::Serif => c"serif",
            Self::Monospace => c"monospace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FontFamilyVariant {
    Default = 0,
    Compact = 1,
    Elegant = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontMatchError {
    Unsupported,
    InvalidStyle,
    InvalidLocales,
    NullNativeObject,
    InvalidFontPath,
    Text(FontTextError),
}
impl core::fmt::Display for FontMatchError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FontMatchError {}

/// Thread-confined API29 Android system selector. The app provides text and
/// styling, and Android returns one candidate face for the first run.
pub struct SystemFontMatcher {
    api: &'static Api,
    raw: NonNull<Matcher>,
    _thread: PhantomData<Rc<()>>,
}

impl SystemFontMatcher {
    /// Set exact weight, slant, family variant, and optional locale list.
    /// Android parses the comma-delimited BCP47 tags; Rust bounds the payload.
    pub fn new(
        weight: u16,
        italic: bool,
        variant: FontFamilyVariant,
        locales: Option<&CStr>,
    ) -> Result<Self, FontMatchError> {
        if weight > 1000 {
            return Err(FontMatchError::InvalidStyle);
        }
        if locales.is_some_and(|value| {
            let bytes = value.to_bytes();
            bytes.len() > 256
                || !bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b',' || *b == b'-')
        }) {
            return Err(FontMatchError::InvalidLocales);
        }
        let api = api()?;
        let raw =
            NonNull::new(unsafe { (api.create)() }).ok_or(FontMatchError::NullNativeObject)?;
        // SAFETY: exclusive owner, bounded platform arguments. Android
        // consumes the optional locale string during this setter call.
        unsafe {
            (api.style)(raw.as_ptr(), weight, italic);
            (api.variant)(raw.as_ptr(), variant as u32);
            if let Some(locales) = locales {
                (api.locales)(raw.as_ptr(), locales.as_ptr());
            }
        }
        Ok(Self {
            api,
            raw,
            _thread: PhantomData,
        })
    }

    /// Match and advance without copying, accepting only a checked scalar
    /// boundary in the original UTF-16. A returned face can be the platform
    /// placeholder font; this does not promise glyph coverage or shaping.
    pub fn match_prefix<'text>(
        &self,
        family: GenericFontFamily,
        text: FontText<'text>,
    ) -> Result<FontPrefixMatch<'text>, FontMatchError> {
        let units = text.as_utf16();
        let mut run = 0;
        // SAFETY: valid nonempty bounded UTF-16, fixed family, live matcher,
        // and writable exact run-length out slot.
        let font = unsafe {
            (self.api.match_text)(
                self.raw.as_ptr(),
                family.as_c_str().as_ptr(),
                units.as_ptr(),
                units.len() as u32,
                &mut run,
            )
        };
        let face = SystemFontFace {
            api: self.api,
            raw: NonNull::new(font).ok_or(FontMatchError::NullNativeObject)?,
            _thread: PhantomData,
        };
        let remainder = text.after(run).map_err(FontMatchError::Text)?;
        Ok(FontPrefixMatch {
            face,
            units_consumed: run,
            remainder,
        })
    }
}

impl Drop for SystemFontMatcher {
    fn drop(&mut self) {
        // SAFETY: the matcher is owned once and never leaves this thread.
        unsafe { (self.api.destroy)(self.raw.as_ptr()) };
    }
}

/// Owned Android font metadata for one run. Independent of the matcher and
/// caller text, with borrowed strings tied to the face lifetime.
pub struct SystemFontFace {
    api: &'static Api,
    raw: NonNull<Font>,
    _thread: PhantomData<Rc<()>>,
}

pub struct FontPrefixMatch<'text> {
    pub face: SystemFontFace,
    pub units_consumed: u32,
    pub remainder: Option<FontText<'text>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontVariationAxis {
    pub tag: [u8; 4],
    pub value: f32,
}

impl SystemFontFace {
    pub fn file_path(&self) -> Result<&CStr, FontMatchError> {
        let ptr = unsafe { (self.api.path)(self.raw.as_ptr()) };
        if ptr.is_null() {
            return Err(FontMatchError::InvalidFontPath);
        }
        // SAFETY: NDK guarantees a C string valid until AFont_close.
        let path = unsafe { CStr::from_ptr(ptr) };
        if !path.to_bytes().starts_with(b"/") {
            return Err(FontMatchError::InvalidFontPath);
        }
        Ok(path)
    }

    pub fn collection_index(&self) -> usize {
        unsafe { (self.api.index)(self.raw.as_ptr()) }
    }

    pub fn variation_axis_count(&self) -> usize {
        unsafe { (self.api.axis_count)(self.raw.as_ptr()) }
    }

    pub fn variation_axis(&self, index: u32) -> Option<FontVariationAxis> {
        if index as usize >= self.variation_axis_count() {
            return None;
        }
        // SAFETY: the static native axis table was bounds-checked above.
        let tag = unsafe { (self.api.axis_tag)(self.raw.as_ptr(), index) }.to_be_bytes();
        let value = unsafe { (self.api.axis_value)(self.raw.as_ptr(), index) };
        value
            .is_finite()
            .then_some(FontVariationAxis { tag, value })
    }
}

impl Drop for SystemFontFace {
    fn drop(&mut self) {
        // SAFETY: this object owns the returned face exactly once.
        unsafe { (self.api.close)(self.raw.as_ptr()) };
    }
}
