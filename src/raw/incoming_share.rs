//! Bounded metadata from one received image ACTION_SEND Intent.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{
    calls::{copy_string_bounded, method_id, object_no_args},
    clipboard::content_uri_shape,
    intent::new_key,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// Untrusted declarations in one delivered image-share Intent. Neither
/// field establishes provider access or that the contents are an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingImageShare {
    pub mime_type: String,
    pub content_uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingImageShareResult {
    NotImageSend,
    UnsupportedPlatform,
    MissingStream,
    MalformedStream,
    OverBudget,
    Image(IncomingImageShare),
}

fn image_mime(value: &str) -> bool {
    value.split_once('/').is_some_and(|(kind, subtype)| {
        kind.eq_ignore_ascii_case("image")
            && (subtype == "*" || (!subtype.is_empty()
                && subtype.bytes().all(|b| b.is_ascii_alphanumeric()
                    || matches!(b, b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+'))))
    })
}

fn metadata(
    env: &Env<'_>, intent: NonNull<c_void>, class: &LocalClass<'_, '_>, getter: &CStr, bound: usize,
) -> Result<Option<String>, Error> {
    // SAFETY: callers pass one of the fixed no-argument String getters on a live Intent.
    let value = match unsafe {
        object_no_args(env, intent, class, getter, c"()Ljava/lang/String;", "incoming share metadata")
    } {
        Ok(value) => value,
        Err(Error::NullResult(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    copy_string_bounded(value, bound).map(|(value, _)| Some(value))
}

fn typed_stream<'env, 'thread>(
    env: &'env Env<'thread>,
    intent: NonNull<c_void>,
    intent_class: &LocalClass<'_, '_>,
    uri_class: &LocalClass<'_, '_>,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
    let key = new_key(env, "android.intent.extra.STREAM")?;
    let method = method_id(
        env, intent_class, c"getParcelableExtra",
        c"(Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/Object;",
        "Intent typed EXTRA_STREAM",
    )?;
    let table = env.ready_table()?;
    // SAFETY: exact object call and local deletion slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [
        JValue { object: key.ptr.as_ptr() },
        JValue { object: uri_class.0.ptr.as_ptr() },
    ];
    // SAFETY: this is the typed getter on an already delivered live Intent.
    let value = unsafe { call(env.ptr.as_ptr(), intent.as_ptr(), method.as_ptr(), args.as_ptr()) };
    match env.owned_ref(value, delete, "Intent typed EXTRA_STREAM") {
        Ok(value) => Ok(Some(value)),
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn inspect_image_share(
    env: &Env<'_>, intent: NonNull<c_void>,
    has_stream: impl FnOnce() -> Result<bool, Error>,
) -> Result<IncomingImageShareResult, Error> {
    // Internal callers keep the owning Intent guard live. No recursive access
    // to extras, ClipData, or any provider is needed.
    use IncomingImageShareResult::*;
    let class = env.find_class(c"android/content/Intent")?;
    let action = match metadata(env, intent, &class, c"getAction", 128) {
        Ok(value) => value,
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    if action.as_deref() != Some("android.intent.action.SEND") { return Ok(NotImageSend); }
    let mime = match metadata(env, intent, &class, c"getType", 128) {
        Ok(Some(value)) if image_mime(&value) => value,
        Ok(_) => return Ok(NotImageSend),
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    // Follow AndroidX's SDK 34 floor for the reliable typed behavior. Do
    // not silently use the old untyped Parcelable getter on sender data.
    if env.android_api_level()? < 34 { return Ok(UnsupportedPlatform); }
    if !has_stream()? { return Ok(MissingStream); }
    let uri_class = env.find_class(c"android/net/Uri")?;
    let Some(uri) = typed_stream(env, intent, &class, &uri_class)? else {
        return Ok(MalformedStream);
    };
    // SAFETY: typed result is checked independently before any Uri calls.
    if !unsafe { uri_class.is_instance(uri.ptr) }? { return Ok(MalformedStream); }
    let object = env.find_class(c"java/lang/Object")?;
    // SAFETY: live Android Uri object; only its representation is read.
    let text = unsafe {
        object_no_args(env, uri.ptr, &object, c"toString", c"()Ljava/lang/String;", "shared Uri text")
    }?;
    let content_uri = match copy_string_bounded(text, 4096) {
        Ok((value, _)) => value,
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(Error::InvalidUtf16) => return Ok(MalformedStream),
        Err(error) => return Err(error),
    };
    if !content_uri_shape(&content_uri) { return Ok(MalformedStream); }
    Ok(Image(IncomingImageShare { mime_type: mime, content_uri }))
}

#[cfg(test)]
mod tests {
    use super::image_mime;
    #[test]
    fn only_explicit_image_mime_hints_are_admitted() {
        assert!(image_mime("image/*"));
        assert!(image_mime("IMAGE/svg+xml"));
        assert!(!image_mime("application/image"));
        assert!(!image_mime("image/png;param"));
        assert!(!image_mime("image/"));
    }
}
