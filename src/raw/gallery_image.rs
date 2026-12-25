//! Transactional publication of a new, app-owned Android MediaStore image.
use super::super::{Env, Error, JValue};
use super::{calls::{copy_string_bounded, method_id, object_no_args}, intent::new_key};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};
use std::{io::{self, Write}, os::fd::BorrowedFd};

/// Encoding of already-encoded caller-owned bytes. No decoding or transcoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryImageFormat { Jpeg, Png, Gif, Webp }

impl GalleryImageFormat {
    fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg", Self::Png => "image/png",
            Self::Gif => "image/gif", Self::Webp => "image/webp",
        }
    }

    fn valid_name(self, name: &str) -> bool {
        if name.len() > 200 || name.starts_with('.') || name.trim() != name
            || name.chars().any(|ch| ch.is_control() || "/\\:*?\"<>|".contains(ch))
        {
            return false;
        }
        let Some((stem, ext)) = name.rsplit_once('.') else { return false; };
        !stem.trim().is_empty() && match self {
            Self::Jpeg => ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"),
            Self::Png => ext.eq_ignore_ascii_case("png"),
            Self::Gif => ext.eq_ignore_ascii_case("gif"),
            Self::Webp => ext.eq_ignore_ascii_case("webp"),
        }
    }
}

/// Exact URI of the new row, not a filesystem path or a grant to other apps.
#[derive(Debug)]
pub struct PublishedGalleryImage(String);

impl PublishedGalleryImage {
    pub fn as_uri(&self) -> &str { &self.0 }
}

#[derive(Debug)]
pub enum GalleryImageError {
    UnsupportedApi(i32),
    InvalidDisplayName,
    EmptyImage,
    ByteLimitExceeded,
    Bridge(Error),
    Write(io::Error),
    UnexpectedUpdateCount(i32),
}

impl From<Error> for GalleryImageError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}

impl core::fmt::Display for GalleryImageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnsupportedApi(api) => write!(f, "MediaStore pending publication requires API 29; device API is {api}"),
            Self::InvalidDisplayName => f.write_str("expected a bounded image filename with its encoding's extension"),
            Self::EmptyImage => f.write_str("image bytes are empty"),
            Self::ByteLimitExceeded => f.write_str("image exceeds caller's publication limit"),
            Self::Bridge(error) => write!(f, "Android MediaStore: {error}"),
            Self::Write(error) => write!(f, "writing pending MediaStore image: {error}"),
            Self::UnexpectedUpdateCount(count) => write!(f, "publishing one MediaStore image updated {count} rows"),
        }
    }
}

impl std::error::Error for GalleryImageError {}

impl Env<'_> {
    /// Publish bytes unchanged to one newly inserted row in primary shared
    /// Pictures storage (Android 10+). This blocks: use an attached worker.
    /// The caller selects the bytes and the export action. No existing row is
    /// accepted as input. The OS decides the final filename on collision.
    /// Pending items are closed before publish; failure triggers best-effort
    /// deletion of the exact new row without replacing the primary error.
    /// No process-death rollback, gallery indexing latency or disk durability
    /// guarantee is implied. This does not verify the image encoding.
    ///
    /// # Safety
    /// Provide this app's live Context reference, valid on this JNI thread,
    /// and bytes explicitly intended for shared gallery publication.
    pub unsafe fn publish_gallery_image(
        &self,
        context: NonNull<c_void>,
        name: &str,
        format: GalleryImageFormat,
        bytes: &[u8],
        byte_limit: usize,
    ) -> Result<PublishedGalleryImage, GalleryImageError> {
        if !format.valid_name(name) { return Err(GalleryImageError::InvalidDisplayName); }
        if bytes.is_empty() { return Err(GalleryImageError::EmptyImage); }
        if bytes.len() > byte_limit { return Err(GalleryImageError::ByteLimitExceeded); }
        let api = self.android_api_level()?;
        if api < 29 { return Err(GalleryImageError::UnsupportedApi(api)); }

        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller's live Context and the exact public SDK getter.
        let resolver = unsafe { object_no_args(self, context, &context_class,
            c"getContentResolver", c"()Landroid/content/ContentResolver;", "Context.getContentResolver") }?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let image_class = self.find_class(c"android/provider/MediaStore$Images$Media")?;
        let values_class = self.find_class(c"android/content/ContentValues")?;
        let integer_class = self.find_class(c"java/lang/Integer")?;
        let descriptor_class = self.find_class(c"android/os/ParcelFileDescriptor")?;
        let uri_class = self.find_class(c"android/net/Uri")?;

        let insert = method_id(self, &resolver_class, c"insert",
            c"(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;", "MediaStore insert")?;
        let open = method_id(self, &resolver_class, c"openFileDescriptor",
            c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;", "MediaStore openFileDescriptor")?;
        let update = method_id(self, &resolver_class, c"update",
            c"(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I", "MediaStore update")?;
        let remove = method_id(self, &resolver_class, c"delete",
            c"(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I", "MediaStore delete")?;
        let put_text = method_id(self, &values_class, c"put",
            c"(Ljava/lang/String;Ljava/lang/String;)V", "ContentValues.put String")?;
        let put_integer = method_id(self, &values_class, c"put",
            c"(Ljava/lang/String;Ljava/lang/Integer;)V", "ContentValues.put Integer")?;
        let get_fd = method_id(self, &descriptor_class, c"getFd", c"()I", "ParcelFileDescriptor.getFd")?;
        let close = method_id(self, &descriptor_class, c"close", c"()V", "ParcelFileDescriptor.close")?;

        let table = self.ready_table()?;
        // SAFETY: exact JNI ABI slots. All SDK lookups above use fixed descriptors.
        let (get_static, call_static, call, int, void, delete) = unsafe { (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_void_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let get_static = get_static.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call_static = call_static.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let env = self.ptr.as_ptr();
        let call_ok = || if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) };
        let obj = |object| JValue { object };
        let null = ptr::null_mut();
        // SAFETY: known static SDK APIs and app-owned, temporary argument objects.
        let (collection, pending, published, write_mode) = unsafe {
            let get_collection = self.checked_pointer(get_static(env,
                image_class.0.ptr.as_ptr(), c"getContentUri".as_ptr(),
                c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr()), "Images.Media.getContentUri")?;
            let volume = new_key(self, "external_primary")?;
            let collection = self.owned_ref(call_static(env, image_class.0.ptr.as_ptr(),
                get_collection.as_ptr(), [obj(volume.ptr.as_ptr())].as_ptr()), delete, "Images.Media.getContentUri")?;
            let box_integer = self.checked_pointer(get_static(env, integer_class.0.ptr.as_ptr(),
                c"valueOf".as_ptr(), c"(I)Ljava/lang/Integer;".as_ptr()), "Integer.valueOf")?;
            let pending = values_class.construct_no_args()?;
            let published = values_class.construct_no_args()?;
            for (values, flag) in [(&pending, 1), (&published, 0)] {
                let boxed = self.owned_ref(call_static(env, integer_class.0.ptr.as_ptr(),
                    box_integer.as_ptr(), [JValue { int: flag }].as_ptr()), delete, "Integer.valueOf")?;
                let key = new_key(self, "is_pending")?;
                void(env, values.as_raw(), put_integer.as_ptr(),
                    [obj(key.ptr.as_ptr()), obj(boxed.ptr.as_ptr())].as_ptr());
                call_ok()?;
            }
            for (key, value) in [("_display_name", name), ("mime_type", format.mime()), ("relative_path", "Pictures/")] {
                let key = new_key(self, key)?;
                let value = new_key(self, value)?;
                void(env, pending.as_raw(), put_text.as_ptr(),
                    [obj(key.ptr.as_ptr()), obj(value.ptr.as_ptr())].as_ptr());
                call_ok()?;
            }
            (collection, pending, published, new_key(self, "wt")?)
        };

        let resolver = resolver.ptr.as_ptr();
        // SAFETY: fresh insertion into the specific writable primary Images collection.
        let item_ref = self.owned_ref(unsafe { call(env, resolver, insert.as_ptr(),
            [obj(collection.ptr.as_ptr()), obj(pending.as_raw())].as_ptr()) }, delete, "MediaStore insert")?;
        let item = item_ref.ptr;
        // Keep the JNI reference in scope until after the transaction.
        let result = (|| {
            // SAFETY: this is the exact URI returned by our insert; no caller URI accepted.
            let descriptor = self.owned_ref(unsafe { call(env, resolver, open.as_ptr(),
                [obj(item.as_ptr()), obj(write_mode.ptr.as_ptr())].as_ptr()) }, delete, "MediaStore openFileDescriptor")?;
            let written = (|| {
                // SAFETY: getFd borrows the live descriptor; only the duplicate is Rust-owned.
                let raw = unsafe { int(env, descriptor.ptr.as_ptr(), get_fd.as_ptr(), ptr::null()) };
                call_ok()?;
                if raw < 0 { return Err(Error::NullResult("MediaStore open fd").into()); }
                let fd = unsafe { BorrowedFd::borrow_raw(raw) }.try_clone_to_owned().map_err(GalleryImageError::Write)?;
                std::fs::File::from(fd).write_all(bytes).map_err(GalleryImageError::Write)
            })();
            // SAFETY: exact PFD close, once, after the Rust duplicate dropped.
            let closed = unsafe { self.finish_void_preserving_exception(descriptor.ptr, close) };
            if written.is_err() && closed.is_err() {
                // Close alone must not mask a primary Rust error as a Java exception.
                if !matches!(&written, Err(GalleryImageError::Bridge(Error::PendingException))) {
                    let _ = self.discard_pending_exception();
                }
            }
            written?;
            closed?;

            // SAFETY: exact Uri.toString on the framework-issued URI.
            let text = unsafe { object_no_args(self, item, &uri_class, c"toString",
                c"()Ljava/lang/String;", "MediaStore URI text") }?;
            let (text, _) = copy_string_bounded(text, 4096)?;
            // SAFETY: release pending on this single new URI, no SQL selection.
            let count = unsafe { int(env, resolver, update.as_ptr(),
                [obj(item.as_ptr()), obj(published.as_raw()), obj(null), obj(null)].as_ptr()) };
            call_ok()?;
            if count != 1 { return Err(GalleryImageError::UnexpectedUpdateCount(count)); }
            Ok(PublishedGalleryImage(text))
        })();
        if result.is_err() {
            let _ = self.with_preserved_drop_exception(|| {
                // SAFETY: only our newly inserted row; secondary errors never replace the primary one.
                unsafe { int(env, resolver, remove.as_ptr(), [obj(item.as_ptr()), obj(null), obj(null)].as_ptr()) };
            });
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_bounded_and_encoding_specific() {
        assert!(GalleryImageFormat::Jpeg.valid_name("写真.JPG"));
        assert!(GalleryImageFormat::Png.valid_name(&format!("{}.png", "a".repeat(196))));
        for bad in ["../a.png", "a/b.png", "a\\b.png", ".png", " .png", "a\n.png", "a.png ", "a.gif"] {
            assert!(!GalleryImageFormat::Png.valid_name(bad), "{bad:?}");
        }
        assert!(!GalleryImageFormat::Png.valid_name(&format!("{}.png", "a".repeat(197))));
        assert!(GalleryImageFormat::Gif.valid_name("a.gif"));
        assert!(GalleryImageFormat::Webp.valid_name("a.webp"));
    }
}
