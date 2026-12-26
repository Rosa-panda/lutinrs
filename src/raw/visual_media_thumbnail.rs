//! Decode only a platform thumbnail and borrow its visible software pixels.
use super::super::{Env, Error, JValue};
use super::{
    calls::{method_id, object_no_args},
    share_provider::parse_share_uri,
    AppBitmapError, AppBitmapRgbaRows, ListedVisualMedia,
};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
};

#[derive(Debug)]
pub enum VisualMediaThumbnailError {
    Bridge(Error),
    Bitmap(AppBitmapError),
    InvalidTargetSize,
    UnsupportedApi(i32),
}

impl From<Error> for VisualMediaThumbnailError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl From<AppBitmapError> for VisualMediaThumbnailError {
    fn from(error: AppBitmapError) -> Self {
        Self::Bitmap(error)
    }
}

impl core::fmt::Display for VisualMediaThumbnailError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for VisualMediaThumbnailError {}

impl Env<'_> {
    /// Ask Android for a preview of this emitted row, then borrow the visible
    /// software RGBA8888 pixels for a Rust-only callback. The requested width
    /// and height (1–1024 each) are hints, not returned dimensions.
    /// `max_extent_bytes` limits the callback's native pixel extent including
    /// row gaps, not Android's fetch, decoder memory, or source file size.
    /// No Rust pixel copy, implicit color conversion, or full-file fallback.
    /// Use an attached worker: the resolver and decoder can both block.
    ///
    /// # Safety
    /// Supply the live framework Context for the same app and user that
    /// produced the row. Its resolver must return a fresh framework Bitmap
    /// whose storage no other code mutates, renders into, or recycles during
    /// the callback. Do not perform JNI or retain row pointers in that callback.
    pub unsafe fn with_listed_visual_media_thumbnail_rgba<R>(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
        target: (u16, u16),
        max_extent_bytes: usize,
        inspect: impl for<'view> FnOnce(AppBitmapRgbaRows<'view>) -> R,
    ) -> Result<R, VisualMediaThumbnailError> {
        let (width, height) = target;
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return Err(VisualMediaThumbnailError::InvalidTargetSize);
        }
        let api = self.android_api_level()?;
        if api < 29 {
            return Err(VisualMediaThumbnailError::UnsupportedApi(api));
        }
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: the context reference is live on this thread.
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        // SAFETY: exact SDK getter on the checked Context.
        let resolver = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getContentResolver",
                c"()Landroid/content/ContentResolver;",
                "Context.getContentResolver",
            )?
        };
        let uri = parse_share_uri(self, &row.primary_item_uri())?;
        let size = self.find_class(c"android/util/Size")?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let ctor = method_id(self, &size, c"<init>", c"(II)V", "Size constructor")?;
        let load = method_id(
            self, &resolver_class, c"loadThumbnail",
            c"(Landroid/net/Uri;Landroid/util/Size;Landroid/os/CancellationSignal;)Landroid/graphics/Bitmap;",
            "ContentResolver.loadThumbnail",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact slots for constructing Size and returning a reference.
        let (construct, call, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let construct = construct.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let thread = self.ptr.as_ptr();
        let dimensions = [
            JValue {
                int: i32::from(width),
            },
            JValue {
                int: i32::from(height),
            },
        ];
        // SAFETY: the public Size(int,int) constructor takes exactly these arguments.
        let target = self.owned_ref(
            unsafe {
                construct(
                    thread,
                    size.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    dimensions.as_ptr(),
                )
            },
            delete,
            "thumbnail target Size",
        )?;
        let args = [
            JValue {
                object: uri.ptr.as_ptr(),
            },
            JValue {
                object: target.ptr.as_ptr(),
            },
            JValue {
                object: ptr::null_mut(),
            },
        ];
        // SAFETY: exact resolver overload, fixed primary item URI and null optional signal.
        let bitmap = self.owned_ref(
            unsafe { call(thread, resolver.ptr.as_ptr(), load.as_ptr(), args.as_ptr()) },
            delete,
            "MediaStore thumbnail Bitmap",
        )?;
        // SAFETY: fresh, initialized framework Bitmap remains a local strong reference;
        // the caller excludes use or mutation until this Rust-only view is released.
        unsafe { self.with_app_rgba_bitmap_rows(bitmap.ptr, max_extent_bytes, inspect) }
            .map_err(Into::into)
    }
}
