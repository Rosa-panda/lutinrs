//! Software text layout and rasterization, without a View or Activity.
#[cfg(target_os = "android")]
use super::{flag, float, int, new_key, null, obj, Env, Jni, OwnedRef};
#[cfg(target_os = "android")]
use crate::raw::android::AppBitmapError;
use crate::raw::Error;

// Match Picture::from_rgba so a caption can also be displayed directly.
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u32 = 4_194_304;
const MAX_TEXT_BYTES: usize = 8192;

/// Pixel-based settings for a centered caption. Colors are straight 0xAARRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionStyle {
    /// Maximum width including padding, up to 4096 px. Leave room for one em.
    pub max_width: u32,
    /// Text size in pixels (1–1024), independent of display density and font scale.
    pub text_px: u32,
    /// Text color.
    pub color: u32,
    /// Color of the entire padded rectangle. Use zero for transparent.
    pub background: u32,
}

/// A caption with tightly packed, top-to-bottom premultiplied RGBA8888 pixels.
#[derive(Debug)]
pub struct CaptionBitmap {
    pub width: u32,
    pub height: u32,
    /// Exactly `width * height * 4` bytes, with no row padding.
    pub rgba: Vec<u8>,
}

/// Failure to lay out, draw or copy a caption. Text is never truncated to fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CaptionError {
    InvalidInput(&'static str),
    InvalidLayout,
    TooLarge,
    AllocationFailed,
    Bridge(Error),
    #[cfg(target_os = "android")]
    Bitmap(AppBitmapError),
}

impl From<Error> for CaptionError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for CaptionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidInput(message) => f.write_str(message),
            Self::InvalidLayout => f.write_str("Android returned invalid caption dimensions"),
            Self::TooLarge => f.write_str("caption exceeds 4096 px per side or 4,194,304 pixels; reduce the text size or split the caption"),
            Self::AllocationFailed => f.write_str("could not allocate the caption pixel buffer"),
            Self::Bridge(error) => error.fmt(f),
            #[cfg(target_os = "android")]
            Self::Bitmap(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CaptionError {}

impl CaptionStyle {
    fn checked_padding(self, text: &str) -> Result<u32, CaptionError> {
        if text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return Err(CaptionError::InvalidInput(
                "caption must contain 1–8192 UTF-8 bytes",
            ));
        }
        if !(1..=1024).contains(&self.text_px) {
            return Err(CaptionError::InvalidInput("text_px must be in 1–1024"));
        }
        let pad = self.text_px.div_ceil(4);
        if !(self.text_px + 2 * pad..=MAX_SIDE).contains(&self.max_width) {
            return Err(CaptionError::InvalidInput(
                "max_width must fit one em plus padding and be at most 4096 px",
            ));
        }
        Ok(pad)
    }
}

impl CaptionBitmap {
    // Check both dimensions and their product before either pixel allocation.
    fn allocate(width: u32, height: u32) -> Result<Self, CaptionError> {
        if width == 0 || height == 0 {
            return Err(CaptionError::InvalidLayout);
        }
        if width > MAX_SIDE || height > MAX_SIDE || width * height > MAX_PIXELS {
            return Err(CaptionError::TooLarge);
        }
        let bytes = (width * height * 4) as usize;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(bytes)
            .map_err(|_| CaptionError::AllocationFailed)?;
        rgba.resize(bytes, 0);
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
}

#[cfg(target_os = "android")]
fn desired_width(
    env: &Env<'_>,
    text: &OwnedRef<'_, '_>,
    paint: &OwnedRef<'_, '_>,
) -> Result<u32, CaptionError> {
    use core::ptr::addr_of;
    let layout = env.find_class(c"android/text/Layout")?;
    let table = env.ready_table()?;
    // SAFETY: Layout.getDesiredWidth(CharSequence, TextPaint) takes the live
    // String and TextPaint from this frame and returns a float, not an object.
    let width = unsafe {
        let resolve = addr_of!((*table).get_static_method_id)
            .read()
            .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = addr_of!((*table).call_static_float_method_a)
            .read()
            .ok_or(Error::MissingFunction("CallStaticFloatMethodA"))?;
        let thread = env.ptr.as_ptr();
        let class = layout.0.ptr.as_ptr();
        let id = env.checked_pointer(
            resolve(
                thread,
                class,
                c"getDesiredWidth".as_ptr(),
                c"(Ljava/lang/CharSequence;Landroid/text/TextPaint;)F".as_ptr(),
            ),
            "Layout.getDesiredWidth",
        )?;
        let args = [obj(text.ptr), obj(paint.ptr)];
        call(thread, class, id.as_ptr(), args.as_ptr())
    };
    if env.exception_pending()? {
        return Err(Error::PendingException.into());
    }
    if !width.is_finite() || width < 0.0 {
        return Err(CaptionError::InvalidLayout);
    }
    Ok((width.ceil() as u32).max(1))
}

#[cfg(target_os = "android")]
impl Env<'_> {
    /// Rasterize a centered Unicode caption for preview or video compositing (API 26+).
    /// Run on a VM-attached worker. No Activity, permissions or features are needed.
    /// Android's system fonts and StaticLayout wrap the text inside `max_width`;
    /// explicit line breaks are preserved. Short lines use only the measured width.
    /// Each edge adds one quarter of `text_px`, rounded up, outside the layout.
    ///
    /// Supply 1–8192 UTF-8 bytes. The bitmap is limited to 4096 px per side and
    /// 4,194,304 pixels (16 MiB each for the software bitmap and the Rust copy).
    /// Java exceptions remain pending. Cache the result while the caption is unchanged.
    #[doc(alias = "subtitle")]
    #[doc(alias = "rasterize_text")]
    pub fn caption_rgba(
        &self,
        text: &str,
        style: CaptionStyle,
    ) -> Result<CaptionBitmap, CaptionError> {
        const PAINT: &core::ffi::CStr = c"android/graphics/Paint";
        const BUILDER: &core::ffi::CStr = c"android/text/StaticLayout$Builder";
        const LAYOUT: &core::ffi::CStr = c"android/text/Layout";
        const BITMAP: &core::ffi::CStr = c"android/graphics/Bitmap";
        const CANVAS: &core::ffi::CStr = c"android/graphics/Canvas";

        let pad = style.checked_padding(text)?;
        let normalized;
        let text = if text.contains('\r') {
            normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            &normalized
        } else {
            text
        };
        let j = Jni(self);
        let source = new_key(self, text)?;
        let paint = j.construct(c"android/text/TextPaint", c"(I)V", &[int(1)])?; // ANTI_ALIAS_FLAG
        j.void(
            paint.ptr,
            PAINT,
            c"setTextSize",
            c"(F)V",
            &[float(style.text_px as f32)],
        )?;
        j.void(
            paint.ptr,
            PAINT,
            c"setColor",
            c"(I)V",
            &[int(style.color as i32)],
        )?;
        let inner = desired_width(self, &source, &paint)?.min(style.max_width - 2 * pad);
        let builder = j.static_call(BUILDER, c"obtain",
            c"(Ljava/lang/CharSequence;IILandroid/text/TextPaint;I)Landroid/text/StaticLayout$Builder;",
            &[obj(source.ptr), int(0), int(text.encode_utf16().count() as i32), obj(paint.ptr), int(inner as i32)])?;
        let center = j.static_call(
            c"android/text/Layout$Alignment",
            c"valueOf",
            c"(Ljava/lang/String;)Landroid/text/Layout$Alignment;",
            &[obj(new_key(self, "ALIGN_CENTER")?.ptr)],
        )?;
        j.call(
            builder.ptr,
            BUILDER,
            c"setAlignment",
            c"(Landroid/text/Layout$Alignment;)Landroid/text/StaticLayout$Builder;",
            &[obj(center.ptr)],
        )?;
        if self.android_api_level()? >= 28 {
            j.call(
                builder.ptr,
                BUILDER,
                c"setUseLineSpacingFromFallbacks",
                c"(Z)Landroid/text/StaticLayout$Builder;",
                &[flag(true)],
            )?;
        }
        let layout = j.object(
            builder.ptr,
            BUILDER,
            c"build",
            c"()Landroid/text/StaticLayout;",
        )?;
        let height = j.integer(layout.ptr, LAYOUT, c"getHeight")?;
        if height <= 0 {
            return Err(CaptionError::InvalidLayout);
        }
        let mut output = CaptionBitmap::allocate(inner + 2 * pad, height as u32 + 2 * pad)?;

        let config = j.static_call(
            c"android/graphics/Bitmap$Config",
            c"valueOf",
            c"(Ljava/lang/String;)Landroid/graphics/Bitmap$Config;",
            &[obj(new_key(self, "ARGB_8888")?.ptr)],
        )?;
        let bitmap = j.static_call(
            BITMAP,
            c"createBitmap",
            c"(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[
                int(output.width as i32),
                int(output.height as i32),
                obj(config.ptr),
            ],
        )?;
        j.void(
            bitmap.ptr,
            BITMAP,
            c"eraseColor",
            c"(I)V",
            &[int(style.background as i32)],
        )?;
        let canvas = j.construct(CANVAS, c"(Landroid/graphics/Bitmap;)V", &[obj(bitmap.ptr)])?;
        j.void(
            canvas.ptr,
            CANVAS,
            c"translate",
            c"(FF)V",
            &[float(pad as f32), float(pad as f32)],
        )?;
        j.void(
            layout.ptr,
            LAYOUT,
            c"draw",
            c"(Landroid/graphics/Canvas;)V",
            &[obj(canvas.ptr)],
        )?;
        j.void(
            canvas.ptr,
            CANVAS,
            c"setBitmap",
            c"(Landroid/graphics/Bitmap;)V",
            &[null()],
        )?;

        // SAFETY: the private software bitmap is initialized and detached from
        // its only Canvas. The local stays live and the callback only copies
        // the stored premultiplied RGBA rows, without calling JNI.
        unsafe {
            self.with_app_rgba_bitmap_rows(bitmap.ptr, (MAX_PIXELS * 4) as usize, |rows| {
                rows.copy_to_packed_rgba(&mut output.rgba)
            })
        }
        .and_then(|copy| copy)
        .map_err(CaptionError::Bitmap)?;
        j.void(bitmap.ptr, BITMAP, c"recycle", c"()V", &[])?;
        Ok(output)
    }
}

#[cfg(test)]
#[test]
fn caption_limits_apply_before_allocating_pixels() {
    let style = CaptionStyle {
        max_width: 50,
        text_px: 32,
        color: 0xffff_ffff,
        background: 0x8000_0000,
    };
    assert_eq!(style.checked_padding("中文\nEnglish 🎬"), Ok(8));
    assert!(style.checked_padding("").is_err());
    assert!(style
        .checked_padding(&"中".repeat(MAX_TEXT_BYTES / 3 + 1))
        .is_err());
    assert!((CaptionStyle {
        text_px: u32::MAX,
        ..style
    })
    .checked_padding("!")
    .is_err());
    assert!((CaptionStyle {
        max_width: 47,
        ..style
    })
    .checked_padding("中")
    .is_err());
    let bitmap = CaptionBitmap::allocate(47, 32).unwrap();
    assert_eq!(
        bitmap.rgba.len(),
        (bitmap.width * bitmap.height * 4) as usize
    );
    for (w, h) in [(4096, 1025), (1, 4097), (u32::MAX, u32::MAX)] {
        assert_eq!(
            CaptionBitmap::allocate(w, h).unwrap_err(),
            CaptionError::TooLarge
        );
    }
}
