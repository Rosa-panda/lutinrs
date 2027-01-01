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

/// Untrusted metadata for a single bounded SEND_MULTIPLE stream list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingImageShares {
    pub mime_type: String,
    /// Original sender order (duplicates are not interpreted or removed).
    pub content_uris: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingImageSharesResult {
    NotImageSendMultiple,
    UnsupportedPlatform,
    MissingStream,
    MalformedStream,
    OverBudget,
    Images(IncomingImageShares),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingImageClipResult {
    NotImageShare,
    /// Do not fall back when EXTRA_STREAM is present, even if invalid.
    ExplicitStreamPresent,
    MissingClip,
    MalformedClip,
    OverBudget,
    Images(IncomingImageShares),
}

const MAX_ITEMS: i32 = 8;
pub(super) const MAX_URI_UNITS: usize = 4096;
const MAX_BATCH_UNITS: usize = 16_384;

fn image_mime(value: &str) -> bool {
    value.split_once('/').is_some_and(|(kind, subtype)| {
        kind.eq_ignore_ascii_case("image")
            && (subtype == "*" || (!subtype.is_empty()
                && subtype.bytes().all(|b| b.is_ascii_alphanumeric()
                    || matches!(b, b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+'))))
    })
}

#[cfg(target_os = "android")]
pub(super) fn valid_import_metadata(share: &IncomingImageShare) -> bool {
    share.mime_type.len() <= 128
        && image_mime(&share.mime_type)
        && share.content_uri.len() <= 3 * MAX_URI_UNITS
        && share.content_uri.encode_utf16().take(MAX_URI_UNITS + 1).count() <= MAX_URI_UNITS
        && content_uri_shape(&share.content_uri)
}

/// Strip the optional `userId@` prefix the same way ContentResolver does
/// (`ContentProvider.getAuthorityWithoutUserId`: everything after the last
/// '@'), so `content://0@pkg.provider/...` cannot dodge the own-UID check.
#[cfg(any(target_os = "android", test))]
pub(super) fn authority_without_user(authority: &str) -> &str {
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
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
    multiple: bool,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
    let key = new_key(env, "android.intent.extra.STREAM")?;
    let (getter, signature) = if multiple {
        (c"getParcelableArrayListExtra", c"(Ljava/lang/String;Ljava/lang/Class;)Ljava/util/ArrayList;")
    } else {
        (c"getParcelableExtra", c"(Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/Object;")
    };
    let method = method_id(env, intent_class, getter, signature, "Intent typed EXTRA_STREAM")?;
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

// A non-null Uri reference can be a sender-driven value. Validate the
// actual runtime class before the bounded representation is read.
fn shared_uri_text(
    env: &Env<'_>,
    value: &OwnedRef<'_, '_>,
    uri_class: &LocalClass<'_, '_>,
    object: &LocalClass<'_, '_>,
    max_utf16_units: usize,
) -> Result<Option<(String, usize)>, Error> {
    // SAFETY: requested runtime class is checked on a live local reference.
    if !unsafe { uri_class.is_instance(value.ptr) }? { return Ok(None); }
    // SAFETY: actual Android Uri object; no scheme resolution/provider operations.
    let text = unsafe {
        object_no_args(env, value.ptr, object, c"toString", c"()Ljava/lang/String;", "shared Uri text")
    }?;
    match copy_string_bounded(text, max_utf16_units) {
        Ok((text, units)) if content_uri_shape(&text) => Ok(Some((text, units))),
        Ok(_) | Err(Error::InvalidUtf16) => Ok(None),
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
    let Some(uri) = typed_stream(env, intent, &class, &uri_class, false)? else {
        return Ok(MalformedStream);
    };
    let object = env.find_class(c"java/lang/Object")?;
    let content_uri = match shared_uri_text(env, &uri, &uri_class, &object, 4096) {
        Ok(Some((value, _))) => value,
        Ok(None) => return Ok(MalformedStream),
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    Ok(Image(IncomingImageShare { mime_type: mime, content_uri }))
}

pub(super) fn inspect_image_shares(
    env: &Env<'_>, intent: NonNull<c_void>,
    has_stream: impl FnOnce() -> Result<bool, Error>,
) -> Result<IncomingImageSharesResult, Error> {
    use IncomingImageSharesResult::*;
    let class = env.find_class(c"android/content/Intent")?;
    let action = match metadata(env, intent, &class, c"getAction", 128) {
        Ok(value) => value,
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    if action.as_deref() != Some("android.intent.action.SEND_MULTIPLE") { return Ok(NotImageSendMultiple); }
    let mime_type = match metadata(env, intent, &class, c"getType", 128) {
        Ok(Some(value)) if image_mime(&value) => value,
        Ok(_) => return Ok(NotImageSendMultiple),
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    if env.android_api_level()? < 34 { return Ok(UnsupportedPlatform); }
    if !has_stream()? { return Ok(MissingStream); }
    let uri_class = env.find_class(c"android/net/Uri")?;
    let Some(list) = typed_stream(env, intent, &class, &uri_class, true)? else {
        return Ok(MalformedStream);
    };
    let list_class = env.find_class(c"java/util/ArrayList")?;
    // SAFETY: require actual list class before calling anything on it.
    if !unsafe { list_class.is_instance(list.ptr) }? { return Ok(MalformedStream); }
    let size = method_id(env, &list_class, c"size", c"()I", "shared stream list size")?;
    let get = method_id(env, &list_class, c"get", c"(I)Ljava/lang/Object;", "shared stream list item")?;
    let table = env.ready_table()?;
    // SAFETY: exact int/object/local deletion JNI slots.
    let (count, element, delete) = unsafe {
        (
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let count = count.ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let element = element.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: size() on the live verified list.
    let items = unsafe { count(env.ptr.as_ptr(), list.ptr.as_ptr(), size.as_ptr(), core::ptr::null()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    if items <= 0 { return Ok(MalformedStream); }
    if items > MAX_ITEMS { return Ok(OverBudget); }
    let object = env.find_class(c"java/lang/Object")?;
    let mut content_uris = Vec::new();
    content_uris.try_reserve_exact(items as usize).map_err(|_| Error::ArrayAllocationFailed)?;
    let mut remaining = MAX_BATCH_UNITS;
    for index in 0..items {
        let args = [JValue { int: index }];
        // SAFETY: exact ArrayList.get signature; a Java-side exception is preserved.
        let raw = unsafe { element(env.ptr.as_ptr(), list.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) };
        let item = match env.owned_ref(raw, delete, "shared stream list item") {
            Ok(item) => item,
            Err(Error::NullResult(_)) => return Ok(MalformedStream),
            Err(error) => return Err(error),
        };
        match shared_uri_text(env, &item, &uri_class, &object, remaining.min(MAX_URI_UNITS)) {
            Ok(Some((text, units))) => {
                remaining -= units;
                content_uris.push(text);
            }
            Ok(None) => return Ok(MalformedStream),
            Err(Error::StringTooLong) => return Ok(OverBudget),
            Err(error) => return Err(error),
        }
    }
    Ok(Images(IncomingImageShares { mime_type, content_uris }))
}

pub(super) fn inspect_image_clip(
    env: &Env<'_>, intent: NonNull<c_void>,
    has_stream: impl FnOnce() -> Result<bool, Error>,
) -> Result<IncomingImageClipResult, Error> {
    use IncomingImageClipResult::*;
    let class = env.find_class(c"android/content/Intent")?;
    let action = match metadata(env, intent, &class, c"getAction", 128) {
        Ok(value) => value,
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    let is_single = match action.as_deref() {
        Some("android.intent.action.SEND") => true,
        Some("android.intent.action.SEND_MULTIPLE") => false,
        _ => return Ok(NotImageShare),
    };
    let mime_type = match metadata(env, intent, &class, c"getType", 128) {
        Ok(Some(value)) if image_mime(&value) => value,
        Ok(_) => return Ok(NotImageShare),
        Err(Error::StringTooLong) => return Ok(OverBudget),
        Err(error) => return Err(error),
    };
    if has_stream()? { return Ok(ExplicitStreamPresent); }
    Ok(match clip_content(env, intent, &class, MAX_ITEMS, is_single, MAX_BATCH_UNITS)? {
        ClipContent::MissingClip => MissingClip,
        ClipContent::MalformedClip => MalformedClip,
        ClipContent::OverBudget => OverBudget,
        ClipContent::Uris(content_uris) => Images(IncomingImageShares { mime_type, content_uris }),
    })
}

pub(super) fn picker_clip_uris(
    env: &Env<'_>, intent: NonNull<c_void>, max_items: i32,
) -> Result<Vec<String>, Error> {
    let class = env.find_class(c"android/content/Intent")?;
    // A picker has its own selection limit, not the smaller SEND_MULTIPLE budget.
    let budget = (max_items as usize).saturating_mul(MAX_URI_UNITS);
    match clip_content(env, intent, &class, max_items, false, budget)? {
        ClipContent::MissingClip => Ok(Vec::new()),
        ClipContent::Uris(uris) => Ok(uris),
        ClipContent::MalformedClip | ClipContent::OverBudget => Err(Error::InvalidDocumentRequest),
    }
}

enum ClipContent {
    MissingClip,
    MalformedClip,
    OverBudget,
    Uris(Vec<String>),
}

fn clip_content(
    env: &Env<'_>, intent: NonNull<c_void>, class: &LocalClass<'_, '_>,
    max_items: i32, is_single: bool, mut remaining: usize,
) -> Result<ClipContent, Error> {
    use ClipContent::*;
    // SAFETY: known nullable ClipData getter on the delivered Intent.
    let clip = match unsafe {
        object_no_args(env, intent, class, c"getClipData", c"()Landroid/content/ClipData;", "incoming ClipData")
    } {
        Ok(value) => value,
        Err(Error::NullResult(_)) => return Ok(MissingClip),
        Err(error) => return Err(error),
    };
    let class = env.find_class(c"android/content/ClipData")?;
    let count_id = method_id(env, &class, c"getItemCount", c"()I", "incoming ClipData item count")?;
    let item_id = method_id(env, &class, c"getItemAt", c"(I)Landroid/content/ClipData$Item;", "incoming ClipData item")?;
    let table = env.ready_table()?;
    // SAFETY: exact int/object/deletion slots.
    let (count, get, delete) = unsafe {
        (
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let count = count.ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let get = get.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: live ClipData and exact getItemCount() method.
    let items = unsafe { count(env.ptr.as_ptr(), clip.ptr.as_ptr(), count_id.as_ptr(), core::ptr::null()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    if items > max_items { return Ok(OverBudget); }
    if items <= 0 || (is_single && items != 1) { return Ok(MalformedClip); }
    let item_class = env.find_class(c"android/content/ClipData$Item")?;
    let uri_class = env.find_class(c"android/net/Uri")?;
    let object_class = env.find_class(c"java/lang/Object")?;
    let mut content_uris = Vec::new();
    content_uris.try_reserve_exact(items as usize).map_err(|_| Error::ArrayAllocationFailed)?;
    for index in 0..items {
        let args = [JValue { int: index }];
        // SAFETY: bounded index and the platform Item return descriptor.
        let raw = unsafe { get(env.ptr.as_ptr(), clip.ptr.as_ptr(), item_id.as_ptr(), args.as_ptr()) };
        let item = match env.owned_ref(raw, delete, "incoming ClipData item") {
            Ok(item) => item,
            Err(Error::NullResult(_)) => return Ok(MalformedClip),
            Err(error) => return Err(error),
        };
        // SAFETY: only the nullable URI accessor; never coerces text or opens URI.
        let uri = match unsafe {
            object_no_args(env, item.ptr, &item_class, c"getUri", c"()Landroid/net/Uri;", "incoming ClipData item Uri")
        } {
            Ok(uri) => uri,
            Err(Error::NullResult(_)) => return Ok(MalformedClip),
            Err(error) => return Err(error),
        };
        match shared_uri_text(env, &uri, &uri_class, &object_class, remaining.min(MAX_URI_UNITS)) {
            Ok(Some((text, units))) => {
                remaining -= units;
                content_uris.push(text);
            }
            Ok(None) => return Ok(MalformedClip),
            Err(Error::StringTooLong) => return Ok(OverBudget),
            Err(error) => return Err(error),
        }
    }
    Ok(Uris(content_uris))
}

#[cfg(test)]
mod tests {
    use super::{authority_without_user, image_mime};
    #[test]
    fn user_prefixed_authorities_resolve_like_content_resolver() {
        assert_eq!(authority_without_user("dev.app.viewer"), "dev.app.viewer");
        assert_eq!(authority_without_user("0@dev.app.viewer"), "dev.app.viewer");
        assert_eq!(authority_without_user("a@10@dev.app.viewer"), "dev.app.viewer");
        assert_eq!(authority_without_user("dev.app.viewer@"), "");
    }
    #[test]
    fn only_explicit_image_mime_hints_are_admitted() {
        assert!(image_mime("image/*"));
        assert!(image_mime("IMAGE/svg+xml"));
        assert!(!image_mime("application/image"));
        assert!(!image_mime("image/png;param"));
        assert!(!image_mime("image/"));
    }
}
