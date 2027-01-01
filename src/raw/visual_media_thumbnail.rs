//! Decode only a platform thumbnail and borrow its visible software pixels.
use super::super::{Env, Error, JValue};
use super::{
    calls::{method_id, object_no_args},
    share_provider::parse_share_uri,
    AppBitmapError, AppBitmapRgbaRows, DocumentOpenCancelRequest, DocumentOpenCancellation,
    ListedVisualMedia,
};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
};

#[derive(Debug)]
#[non_exhaustive]
pub enum VisualMediaThumbnailError {
    Bridge(Error),
    Bitmap(AppBitmapError),
    InvalidTargetSize,
    SignalAlreadyUsed,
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
        match self {
            Self::Bridge(error) => write!(formatter, "Check item access and handle any pending Java exception, including cancellation: {error}"),
            Self::Bitmap(error) => write!(formatter, "Check the thumbnail bitmap and pixel budget: {error}"),
            Self::InvalidTargetSize => formatter.write_str("Request a thumbnail width and height of 1–1024 pixels each"),
            Self::SignalAlreadyUsed => formatter.write_str("Create a fresh VisualMediaThumbnailCancellation for each load"),
        }
    }
}

impl std::error::Error for VisualMediaThumbnailError {}

/// The request reached Android, or the one-shot thumbnail load has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualMediaThumbnailCancelRequest {
    Requested,
    LoadFinished,
}

/// One app-owned CancellationSignal for a single thumbnail load.
pub struct VisualMediaThumbnailCancellation<'owner, 'vm>(DocumentOpenCancellation<'owner, 'vm>);

impl<'owner, 'vm> VisualMediaThumbnailCancellation<'owner, 'vm> {
    pub fn new(env: &Env<'_>, vm: &'owner super::super::Vm<'vm>) -> Result<Self, Error> {
        Ok(Self(DocumentOpenCancellation::new(env, vm)?))
    }

    /// Request cancellation on a control worker; Binder may block. A request
    /// can lose to platform completion. It cannot interrupt the Rust pixel
    /// callback or guarantee interruption of an in-flight native decode.
    pub fn request_cancel(&self) -> Result<VisualMediaThumbnailCancelRequest, Error> {
        Ok(match self.0.request_cancel()? {
            DocumentOpenCancelRequest::Requested => VisualMediaThumbnailCancelRequest::Requested,
            DocumentOpenCancelRequest::OpenFinished => {
                VisualMediaThumbnailCancelRequest::LoadFinished
            }
        })
    }
}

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
        // SAFETY: same framework Context and exclusive Bitmap contract.
        unsafe {
            self.with_listed_thumbnail_impl(context, row, target, max_extent_bytes, None, inspect)
        }
    }

    /// Version with a fresh one-shot signal for the Android load only.
    /// A pre-cancelled signal is checked before the resolver load.
    /// Android's exception stays pending. Cancellation is best-effort after
    /// the load starts and cannot stop the Rust pixel callback.
    ///
    /// # Safety
    /// Same framework Context and exclusive Bitmap contract as the ordinary load.
    pub unsafe fn with_listed_visual_media_thumbnail_rgba_cancellable<R>(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
        target: (u16, u16),
        max_extent_bytes: usize,
        cancellation: &VisualMediaThumbnailCancellation<'_, '_>,
        inspect: impl for<'view> FnOnce(AppBitmapRgbaRows<'view>) -> R,
    ) -> Result<R, VisualMediaThumbnailError> {
        // SAFETY: same framework Context and exclusive Bitmap contract.
        unsafe {
            self.with_listed_thumbnail_impl(
                context,
                row,
                target,
                max_extent_bytes,
                Some(cancellation),
                inspect,
            )
        }
    }

    unsafe fn with_listed_thumbnail_impl<R>(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
        target: (u16, u16),
        max_extent_bytes: usize,
        cancellation: Option<&VisualMediaThumbnailCancellation<'_, '_>>,
        inspect: impl for<'view> FnOnce(AppBitmapRgbaRows<'view>) -> R,
    ) -> Result<R, VisualMediaThumbnailError> {
        let (width, height) = target;
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return Err(VisualMediaThumbnailError::InvalidTargetSize);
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
        let load = |signal| {
            let args = [
                JValue {
                    object: uri.ptr.as_ptr(),
                },
                JValue {
                    object: target.ptr.as_ptr(),
                },
                JValue { object: signal },
            ];
            // SAFETY: exact resolver call, fixed item URI, and optional live CancellationSignal.
            self.owned_ref(
                unsafe { call(thread, resolver.ptr.as_ptr(), load.as_ptr(), args.as_ptr()) },
                delete,
                "MediaStore thumbnail Bitmap",
            )
        };
        let bitmap = if let Some(cancellation) = cancellation {
            let class = self.find_class(c"android/os/CancellationSignal")?;
            let check = method_id(
                self,
                &class,
                c"throwIfCanceled",
                c"()V",
                "CancellationSignal.throwIfCanceled",
            )?;
            // SAFETY: exact JNI void-call function slot.
            let check_void = unsafe { addr_of!((*table).call_void_method_a).read() }
                .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
            cancellation.0.with_open_signal(
                self,
                VisualMediaThumbnailError::SignalAlreadyUsed,
                |signal| {
                    // SAFETY: the retained signal is a live CancellationSignal on this VM.
                    unsafe { check_void(thread, signal.as_raw(), check.as_ptr(), ptr::null()) };
                    if self.exception_pending()? {
                        return Err(Error::PendingException.into());
                    }
                    load(signal.as_raw()).map_err(VisualMediaThumbnailError::from)
                },
            )?
        } else {
            load(ptr::null_mut())?
        };
        // SAFETY: fresh, initialized framework Bitmap remains a local strong reference;
        // the caller excludes use or mutation until this Rust-only view is released.
        let result = unsafe { self.with_app_rgba_bitmap_rows(bitmap.ptr, max_extent_bytes, inspect) };
        // The pixel lock is released and no Java code saw this Bitmap, so
        // free its pixels now instead of waiting for GC; a gallery grid
        // loads many in a row. Best effort, keeping any pending exception.
        let _ = self.with_preserved_drop_exception(|| {
            let Ok(class) = self.find_class(c"android/graphics/Bitmap") else { return };
            let Ok(recycle) = method_id(self, &class, c"recycle", c"()V", "Bitmap.recycle") else { return };
            let Ok(table) = self.ready_table() else { return };
            // SAFETY: exact JNI void-call slot; recycle()V on the live Bitmap.
            if let Some(call) = unsafe { addr_of!((*table).call_void_method_a).read() } {
                unsafe { call(thread, bitmap.ptr.as_ptr(), recycle.as_ptr(), ptr::null()) };
            }
        });
        result.map_err(Into::into)
    }
}
