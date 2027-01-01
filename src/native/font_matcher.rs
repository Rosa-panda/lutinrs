//! Public Android system-font matching and enumeration without shaping or file reads.
use super::{FontText, FontTextError, ndk_symbols::resolve_ndk_table};
use core::{
    ffi::{c_char, c_void, CStr},
    iter::FusedIterator,
    marker::PhantomData,
    num::NonZeroUsize,
    ops::Range,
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

#[repr(C)]
struct CatalogCursor { _opaque: [u8; 0] }

// Each lazily published table retains one library reference. A missing
// required symbol drops that table's temporary reference; optional face
// style still remains independently optional on an otherwise valid table.
macro_rules! symbol {
    ($lookup:expr, $name:literal, $signature:ty) => {{
        let ptr = $lookup($name)?;
        // SAFETY: fixed public symbol and exact NDK signature.
        unsafe { core::mem::transmute::<*mut c_void, $signature>(ptr.as_ptr()) }
    }};
}

struct Api {
    create: unsafe extern "C" fn() -> *mut Matcher,
    destroy: unsafe extern "C" fn(*mut Matcher),
    style: unsafe extern "C" fn(*mut Matcher, u16, bool),
    locales: unsafe extern "C" fn(*mut Matcher, *const c_char),
    variant: unsafe extern "C" fn(*mut Matcher, u32),
    match_text:
        unsafe extern "C" fn(*const Matcher, *const c_char, *const u16, u32, *mut u32) -> *mut Font,
}

struct FaceApi {
    close: unsafe extern "C" fn(*mut Font),
    path: unsafe extern "C" fn(*const Font) -> *const c_char,
    index: unsafe extern "C" fn(*const Font) -> usize,
    axis_count: unsafe extern "C" fn(*const Font) -> usize,
    axis_tag: unsafe extern "C" fn(*const Font, u32) -> u32,
    axis_value: unsafe extern "C" fn(*const Font, u32) -> f32,
    style: Option<FaceStyleApi>,
}

#[derive(Clone, Copy)]
struct FaceStyleApi {
    weight: unsafe extern "C" fn(*const Font) -> u16,
    italic: unsafe extern "C" fn(*const Font) -> bool,
}

struct CatalogApi {
    open: unsafe extern "C" fn() -> *mut CatalogCursor,
    next: unsafe extern "C" fn(*mut CatalogCursor) -> *mut Font,
    close: unsafe extern "C" fn(*mut CatalogCursor),
}

fn catalog_api() -> Result<&'static CatalogApi, FontMatchError> {
    static API: OnceLock<Option<CatalogApi>> = OnceLock::new();
    API.get_or_init(|| resolve_ndk_table(c"libandroid.so", |lookup| Some(CatalogApi {
        open: symbol!(lookup, c"ASystemFontIterator_open", unsafe extern "C" fn() -> *mut CatalogCursor),
        next: symbol!(lookup, c"ASystemFontIterator_next", unsafe extern "C" fn(*mut CatalogCursor) -> *mut Font),
        close: symbol!(lookup, c"ASystemFontIterator_close", unsafe extern "C" fn(*mut CatalogCursor)),
    }))).as_ref().ok_or(FontMatchError::DeviceUnsupported { requires: "ASystemFontIterator (Android 10, API 29)" })
}

fn api() -> Result<&'static Api, FontMatchError> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| resolve_ndk_table(c"libandroid.so", |lookup| {
        Some(Api {
            create: symbol!(
                lookup, c"AFontMatcher_create",
                unsafe extern "C" fn() -> *mut Matcher
            ),
            destroy: symbol!(lookup, c"AFontMatcher_destroy", unsafe extern "C" fn(*mut Matcher)),
            style: symbol!(
                lookup, c"AFontMatcher_setStyle",
                unsafe extern "C" fn(*mut Matcher, u16, bool)
            ),
            locales: symbol!(
                lookup, c"AFontMatcher_setLocales",
                unsafe extern "C" fn(*mut Matcher, *const c_char)
            ),
            variant: symbol!(
                lookup, c"AFontMatcher_setFamilyVariant",
                unsafe extern "C" fn(*mut Matcher, u32)
            ),
            match_text: symbol!(
                lookup, c"AFontMatcher_match",
                unsafe extern "C" fn(
                    *const Matcher,
                    *const c_char,
                    *const u16,
                    u32,
                    *mut u32,
                ) -> *mut Font
            ),
        })
    })).as_ref().ok_or(FontMatchError::DeviceUnsupported { requires: "AFontMatcher (Android 10, API 29)" })
}

fn face_api() -> Result<&'static FaceApi, FontMatchError> {
    static API: OnceLock<Option<FaceApi>> = OnceLock::new();
    API.get_or_init(|| resolve_ndk_table(c"libandroid.so", |lookup| {
        Some(FaceApi {
            close: symbol!(lookup, c"AFont_close", unsafe extern "C" fn(*mut Font)),
            path: symbol!(
                lookup, c"AFont_getFontFilePath",
                unsafe extern "C" fn(*const Font) -> *const c_char
            ),
            index: symbol!(
                lookup, c"AFont_getCollectionIndex",
                unsafe extern "C" fn(*const Font) -> usize
            ),
            axis_count: symbol!(
                lookup, c"AFont_getAxisCount",
                unsafe extern "C" fn(*const Font) -> usize
            ),
            axis_tag: symbol!(
                lookup, c"AFont_getAxisTag",
                unsafe extern "C" fn(*const Font, u32) -> u32
            ),
            axis_value: symbol!(
                lookup, c"AFont_getAxisValue",
                unsafe extern "C" fn(*const Font, u32) -> f32
            ),
            style: (|| Some(FaceStyleApi {
                weight: symbol!(lookup, c"AFont_getWeight", unsafe extern "C" fn(*const Font) -> u16),
                italic: symbol!(lookup, c"AFont_isItalic", unsafe extern "C" fn(*const Font) -> bool),
            }))(),
        })
    }))
    .as_ref()
    .ok_or(FontMatchError::DeviceUnsupported { requires: "AFont (Android 10, API 29)" })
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
#[non_exhaustive]
pub enum FontMatchError {
    DeviceUnsupported { requires: &'static str },
    InvalidStyle,
    InvalidLocales,
    NullNativeObject,
    InvalidFontPath,
    Text(FontTextError),
}
impl core::fmt::Display for FontMatchError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device's libandroid.so lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::InvalidStyle => f.write_str("Pass a font weight from 1 to 1000"),
            Self::InvalidLocales => f.write_str("Pass BCP 47 locale tags made of ASCII letters, digits and '-', separated by commas"),
            Self::NullNativeObject => f.write_str("Android returned a null font object; retry, and treat this text run as having no system font"),
            Self::InvalidFontPath => f.write_str("Android returned a font without an absolute file path; skip this face"),
            Self::Text(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for FontMatchError {}

/// Thread-confined API29 Android system selector. The app provides text and
/// styling, and Android returns one candidate face for the first run.
pub struct SystemFontMatcher {
    api: &'static Api,
    faces: &'static FaceApi,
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
        let faces = face_api()?;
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
            faces,
            raw,
            _thread: PhantomData,
        })
    }

    /// Lazily match consecutive platform font runs without copying text
    /// or collecting faces into an intermediate allocation. This is
    /// fallback selection only, not shaping, grapheme segmentation or layout.
    pub fn match_runs<'matcher, 'text>(
        &'matcher self,
        family: GenericFontFamily,
        text: FontText<'text>,
    ) -> SystemFontRuns<'matcher, 'text> {
        SystemFontRuns {
            matcher: self,
            family,
            remaining: Some(text),
            offset: 0,
            failed: false,
        }
    }

    /// Match Rust UTF-8 text with caller-owned UTF-16 scratch. Both byte
    /// and UTF-16 ranges are relative to the original submitted string.
    pub fn match_utf8_runs<'matcher, 'text, 'scratch>(
        &'matcher self,
        family: GenericFontFamily,
        text: &'text str,
        scratch: &'scratch mut [u16],
    ) -> Result<SystemUtf8FontRuns<'matcher, 'text, 'scratch>, FontMatchError> {
        let encoded = FontText::encode_utf8(text, scratch).map_err(FontMatchError::Text)?;
        Ok(SystemUtf8FontRuns {
            inner: self.match_runs(family, encoded),
            remaining: text,
            offset: 0,
            failed: false,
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
            api: self.faces,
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
    api: &'static FaceApi,
    raw: NonNull<Font>,
    _thread: PhantomData<Rc<()>>,
}

/// A bounded cursor over Android's installed system font faces.
/// The OS controls ordering; neither filenames nor TTC faces are deduped.
/// The bridge never opens a font file or eagerly collects the catalog.
pub struct SystemFontCatalog {
    api: &'static CatalogApi,
    faces: &'static FaceApi,
    raw: Option<NonNull<CatalogCursor>>,
    remaining: usize,
    _thread: PhantomData<Rc<()>>,
}

impl SystemFontCatalog {
    /// Limit the number of returned entries. Reaching the limit does not
    /// imply the OS catalog ended. Android may allocate its own iterator state.
    pub fn open(max_faces: NonZeroUsize) -> Result<Self, FontMatchError> {
        let api = catalog_api()?;
        let faces = face_api()?;
        // SAFETY: platform constructor; a successful result is owned once.
        let raw = NonNull::new(unsafe { (api.open)() }).ok_or(FontMatchError::NullNativeObject)?;
        Ok(Self { api, faces, raw: Some(raw), remaining: max_faces.get(), _thread: PhantomData })
    }

    pub fn remaining_budget(&self) -> usize { self.remaining }

    fn close(&mut self) {
        if let Some(raw) = self.raw.take() {
            // SAFETY: this cursor is owned once on its creation thread.
            unsafe { (self.api.close)(raw.as_ptr()) };
        }
    }
}

impl Iterator for SystemFontCatalog {
    type Item = SystemFontFace;

    fn next(&mut self) -> Option<Self::Item> {
        let raw = self.raw?;
        // SAFETY: exclusive live cursor. The returned face, if any, is
        // independently owned under the public ASystemFontIterator contract.
        let face = NonNull::new(unsafe { (self.api.next)(raw.as_ptr()) });
        match face {
            Some(raw) => {
                self.remaining -= 1;
                if self.remaining == 0 { self.close(); }
                Some(SystemFontFace { api: self.faces, raw, _thread: PhantomData })
            }
            None => { self.close(); None }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(if self.raw.is_some() { self.remaining } else { 0 }))
    }
}

impl FusedIterator for SystemFontCatalog {}

impl Drop for SystemFontCatalog {
    fn drop(&mut self) { self.close(); }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SystemFontFaceStyle {
    pub weight: u16,
    pub italic: bool,
}

pub struct FontPrefixMatch<'text> {
    pub face: SystemFontFace,
    pub units_consumed: u32,
    pub remainder: Option<FontText<'text>>,
}

/// A native candidate face and its exact interval in the original UTF-16.
pub struct SystemFontRun<'text> {
    pub face: SystemFontFace,
    pub range: Range<usize>,
    pub utf16: &'text [u16],
}

/// One native call per attempted run. After an error it is fused; the
/// unconsumed input remains accessible and no further calls are issued.
pub struct SystemFontRuns<'matcher, 'text> {
    matcher: &'matcher SystemFontMatcher,
    family: GenericFontFamily,
    remaining: Option<FontText<'text>>,
    offset: usize,
    failed: bool,
}
impl<'text> SystemFontRuns<'_, 'text> {
    pub fn remaining(&self) -> Option<FontText<'text>> {
        self.remaining
    }
}
impl<'text> Iterator for SystemFontRuns<'_, 'text> {
    type Item = Result<SystemFontRun<'text>, FontMatchError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let text = self.remaining?;
        let matched = match self.matcher.match_prefix(self.family, text) {
            Ok(matched) => matched,
            Err(error) => {
                self.failed = true;
                return Some(Err(error));
            }
        };
        // match_prefix accepts only advancing scalar boundaries in the
        // bounded original UTF-16, so neither the slice nor offset can wrap.
        let consumed = matched.units_consumed as usize;
        let start = self.offset;
        self.offset += consumed;
        self.remaining = matched.remainder;
        Some(Ok(SystemFontRun {
            face: matched.face,
            range: start..self.offset,
            utf16: &text.as_utf16()[..consumed],
        }))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self.remaining {
            Some(text) if !self.failed => (1, Some(text.as_utf16().len())),
            _ => (0, Some(0)),
        }
    }
}
impl FusedIterator for SystemFontRuns<'_, '_> {}

/// Native fallback metadata with both Rust string and Android text offsets.
pub struct SystemUtf8FontRun<'text> {
    pub face: SystemFontFace,
    pub byte_range: Range<usize>,
    pub utf16_range: Range<usize>,
    pub text: &'text str,
}

pub struct SystemUtf8FontRuns<'matcher, 'text, 'scratch> {
    inner: SystemFontRuns<'matcher, 'scratch>,
    remaining: &'text str,
    offset: usize,
    failed: bool,
}
impl<'text> SystemUtf8FontRuns<'_, 'text, '_> {
    pub fn remaining(&self) -> &'text str {
        self.remaining
    }
}
// Count UTF-16 units from validated UTF-8: each leading byte
// contributes one unit, and a four-byte leading byte contributes one
// extra. At most 65 units can begin in a 64-byte block (a final
// supplementary scalar may end in the next block). Advance across
// its continuation bytes to keep every returned offset a boundary.
#[inline(never)]
fn utf8_run_bytes_block(
    text: &str, required: usize, mut length: usize,
) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut units = length;
    while required - units >= 65 {
        let Some((block, _)) = bytes[length..].split_first_chunk::<64>() else { break; };
        let count: u8 = block.iter().map(|&byte| {
            u8::from(byte & 0xc0 != 0x80) + u8::from(byte >= 0xf0)
        }).sum();
        units += usize::from(count);
        length += 64;
        while !text.is_char_boundary(length) {
            length += 1;
        }
    }
    if units == required {
        return Some(length);
    }
    for ch in text[length..].chars() {
        units += ch.len_utf16();
        length += ch.len_utf8();
        if units >= required {
            break;
        }
    }
    (units == required).then_some(length)
}

// Each fully ASCII prefix has one UTF-16 unit per byte. Skip only
// verified blocks within this run; when Unicode begins, use the
// original scalar walk for short ranges or bounded blocks for long ones.
fn utf8_run_bytes(remaining: &str, required: usize) -> Option<usize> {
    let mut length = 0;
    if required >= 32 && remaining.as_bytes().first().is_some_and(u8::is_ascii) {
        let covered = required.min(remaining.len());
        for block in remaining.as_bytes()[..covered].chunks(64) {
            if !block.is_ascii() {
                break;
            }
            length += block.len();
        }
        if length == required {
            return Some(length);
        }
    }
    if required.saturating_sub(length) >= 128 {
        return utf8_run_bytes_block(remaining, required, length);
    }
    let mut units = length;
    for ch in remaining[length..].chars() {
        units += ch.len_utf16();
        length += ch.len_utf8();
        if units >= required {
            break;
        }
    }
    (units == required).then_some(length)
}

impl<'text> Iterator for SystemUtf8FontRuns<'_, 'text, '_> {
    type Item = Result<SystemUtf8FontRun<'text>, FontMatchError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let run = match self.inner.next()? {
            Ok(run) => run,
            Err(error) => {
                self.failed = true;
                return Some(Err(error));
            }
        };
        let required = run.utf16.len();
        let Some(length) = utf8_run_bytes(self.remaining, required) else {
            self.failed = true;
            return Some(Err(FontMatchError::Text(FontTextError::InvalidNativeRun)));
        };
        let start = self.offset;
        self.offset += length;
        let (text, remainder) = self.remaining.split_at(length);
        self.remaining = remainder;
        Some(Ok(SystemUtf8FontRun {
            face: run.face,
            byte_range: start..self.offset,
            utf16_range: run.range,
            text,
        }))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.failed { (0, Some(0)) } else { self.inner.size_hint() }
    }
}
impl FusedIterator for SystemUtf8FontRuns<'_, '_, '_> {}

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

    /// Style reported for this exact face, not an inferred CSS match.
    pub fn reported_style(&self) -> Option<SystemFontFaceStyle> {
        let api = self.api.style?;
        // SAFETY: both metadata getters use the same live owned face.
        Some(unsafe { SystemFontFaceStyle {
            weight: (api.weight)(self.raw.as_ptr()),
            italic: (api.italic)(self.raw.as_ptr()),
        } })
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

#[cfg(test)]
#[test]
fn font_utf8_run_mapping_keeps_exact_old_scalar_boundaries() {
    fn reference(text: &str, required: usize) -> Option<usize> {
        let (mut units, mut length) = (0, 0);
        for ch in text.chars() {
            units += ch.len_utf16();
            length += ch.len_utf8();
            if units >= required {
                break;
            }
        }
        (units == required).then_some(length)
    }
    let mut seed=7_u32;
    let scalar=['A', '\0', '\u{7f}', 'é', '字', '\u{d7ff}', '\u{e000}', '\u{ffff}', '😀', '\u{10ffff}'];
    for size in [0, 1, 15, 16, 17, 31, 32, 64, 129] {
        for _ in 0..96 {
            let text:String=(0..size).map(|_| {
                seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                scalar[(seed >> 11) as usize % scalar.len()]
            }).collect();
            for required in 0..=text.len()+2 {
                let got=utf8_run_bytes(&text, required);
                assert_eq!(got,reference(&text, required));
                if let Some(bytes)=got {
                    assert!(text.is_char_boundary(bytes));
                    assert_eq!(text[..bytes].encode_utf16().count(),required);
                }
            }
        }
    }
    for text in ["x".repeat(16_384), "字".repeat(16_384), "😀".repeat(8_192),
        format!("{}😀{}", "a".repeat(8191), "b".repeat(8191))]
    {
        for required in [0,1,2,15,16,17,63,64,65,8190,8191,8192,8193,8194,16_383,16_384,16_385] {
            assert_eq!(utf8_run_bytes(&text,required),reference(&text,required));
        }
    }
}

#[cfg(test)]
#[test]
fn utf8_block_run_boundaries_match_scalar_mapping_across_every_block_edge() {
    fn reference(text: &str, required: usize) -> Option<usize> {
        let (mut units, mut length) = (0, 0);
        for ch in text.chars() {
            units += ch.len_utf16();
            length += ch.len_utf8();
            if units >= required { break; }
        }
        (units == required).then_some(length)
    }
    // Exercise every possible scalar crossing of a 64-byte boundary,
    // including an emoji whose lead is the very last byte of a block.
    for pad in 0..=64 {
        for scalar in ['A', char::from(128), 'é', '中', '\u{d7ff}', '\u{e000}', '😀', '\u{10ffff}'] {
            for first in ["", "é"] {
                let text = format!("{first}{}{scalar}{}", "x".repeat(pad), "中😀éx".repeat(48));
                for required in 0..=text.encode_utf16().count() + 2 {
                    assert_eq!(utf8_run_bytes(&text, required), reference(&text, required));
                }
            }
        }
    }
    for text in ["A".repeat(63) + "😀" + &"A".repeat(130),
        "中".repeat(16_384), "😀".repeat(16_384 / 2)] {
        for required in [64, 65, 127, 128, 129, 1023, 1024, 16_383,
            16_384, 16_385, usize::MAX] {
            assert_eq!(utf8_run_bytes(&text, required), reference(&text, required));
        }
    }
}
