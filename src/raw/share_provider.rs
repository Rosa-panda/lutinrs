//! Read-only preflight for an app's private attachment provider.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{
    calls::{copy_string_bounded, method_id, object_no_args},
    intent::new_key,
    voip_binding::{boolean_field, field, object_field},
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateShareProvider {
    /// The bounded authority is not in this app's namespace, or resolution
    /// did not identify the exact own provider.
    Unavailable,
    Disabled,
    Exported,
    GrantsNotDeclared,
    /// The provider declares URI-grant patterns. No path is approved here.
    PathScopedGrants,
    /// Own, enabled, non-exported provider with URI grants declared.
    /// No individual URI, file, grant, chooser, or recipient is verified.
    Ready,
}

fn own_authority(package: &str, authority: &str) -> bool {
    !package.is_empty()
        && authority.len() <= 255
        && authority.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        && (authority == package
            || authority.strip_prefix(package).is_some_and(|suffix| suffix.starts_with('.')))
}

const GET_URI_PERMISSION_PATTERNS: i32 = 0x0000_0800;

fn has_path_patterns(env: &Env<'_>, field: Option<&OwnedRef<'_, '_>>) -> Result<bool, Error> {
    let Some(array) = field else { return Ok(false) };
    let table = env.ready_table()?;
    // SAFETY: exact GetArrayLength slot; the field descriptor is PatternMatcher[].
    let length = unsafe { addr_of!((*table).get_array_length).read() }
        .ok_or(Error::MissingFunction("GetArrayLength"))?;
    let count = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(usize::try_from(count).map_err(|_| Error::ArrayTooLarge)? != 0)
}

struct ProviderFlags {
    enabled: bool,
    exported: bool,
    grant_uri_permissions: bool,
    path_scoped: bool,
}

fn provider_state(
    package: &str,
    authority: &str,
    owner: &str,
    declared_authorities: &str,
    flags: ProviderFlags,
) -> PrivateShareProvider {
    if owner != package || !declared_authorities.split(';').any(|entry| entry == authority) {
        return PrivateShareProvider::Unavailable;
    }
    if !flags.enabled {
        PrivateShareProvider::Disabled
    } else if flags.exported {
        PrivateShareProvider::Exported
    } else if flags.path_scoped {
        PrivateShareProvider::PathScopedGrants
    } else if !flags.grant_uri_permissions {
        PrivateShareProvider::GrantsNotDeclared
    } else {
        PrivateShareProvider::Ready
    }
}

/// Manifest preflight for a single app-local content URI. This is not a grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateSharePath {
    Unavailable,
    NotInDeclaredGrantPaths,
    ManifestAllowsPath,
}

struct ResolvedShareProvider<'env, 'thread> {
    state: PrivateShareProvider,
    patterns: Option<OwnedRef<'env, 'thread>>,
}

fn attachment_uri_authority(uri: &str) -> Option<&str> {
    if uri.len() > 4096 || uri.contains(['?', '#']) || uri.chars().any(char::is_control) {
        return None;
    }
    let (authority, path) = uri.strip_prefix("content://")?.split_once('/')?;
    (!authority.is_empty() && !path.is_empty()).then_some(authority)
}

fn pattern_matches_path(
    env: &Env<'_>,
    array: &OwnedRef<'_, '_>,
    path: &OwnedRef<'_, '_>,
) -> Result<bool, Error> {
    let class = env.find_class(c"android/os/PatternMatcher")?;
    let method = method_id(env, &class, c"match", c"(Ljava/lang/String;)Z", "PatternMatcher.match")?;
    let table = env.ready_table()?;
    // SAFETY: exact array, local-ref and Boolean JNI slots.
    let (length, get, delete, call) = unsafe {
        (
            addr_of!((*table).get_array_length).read(),
            addr_of!((*table).get_object_array_element).read(),
            addr_of!((*table).delete_local_ref).read(),
            addr_of!((*table).call_boolean_method_a).read(),
        )
    };
    let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
    let get = get.ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let call = call.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    // SAFETY: valid Android PatternMatcher[] from ProviderInfo.
    let len = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    if !(0..=64).contains(&len) { return Err(Error::ArrayTooLarge); }
    let args = [JValue { object: path.ptr.as_ptr() }];
    for index in 0..len {
        // SAFETY: the index is within the JVM length; the object is a matcher or null.
        let raw = unsafe { get(env.ptr.as_ptr(), array.ptr.as_ptr(), index) };
        let pattern = match env.owned_ref(raw, delete, "ProviderInfo URI-grant matcher") {
            Ok(value) => value,
            Err(Error::NullResult(_)) => continue,
            Err(error) => return Err(error),
        };
        // SAFETY: exact PatternMatcher method and live decoded Java String.
        let result = unsafe { call(env.ptr.as_ptr(), pattern.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? { return Err(Error::PendingException); }
        if result != 0 { return Ok(true); }
    }
    Ok(false)
}

pub(super) fn parse_share_uri<'env, 'thread>(
    env: &'env Env<'thread>, uri: &str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/net/Uri")?;
    let text = new_key(env, uri)?;
    let table = env.ready_table()?;
    // SAFETY: exact JNI static method/object slots and local-reference release.
    let (lookup, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let lookup = lookup.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: resolve the public static Uri.parse(String) signature.
    let method = unsafe {
        lookup(env.ptr.as_ptr(), class.0.ptr.as_ptr(), c"parse".as_ptr(),
            c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr())
    };
    let method = env.checked_pointer(method, "Uri.parse")?;
    let args = [JValue { object: text.ptr.as_ptr() }];
    // SAFETY: exact class/static method and live Java String.
    env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), class.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) },
        delete, "Uri.parse",
    )
}

fn decoded_uri_path<'env, 'thread>(
    env: &'env Env<'thread>, uri: &str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let parsed = parse_share_uri(env, uri)?;
    let class = env.find_class(c"android/net/Uri")?;
    // SAFETY: public, exact Uri.getPath getter, decoding according to Android.
    unsafe { object_no_args(env, parsed.ptr, &class, c"getPath", c"()Ljava/lang/String;", "Uri.getPath") }
}

impl<'thread> Env<'thread> {
    /// Check a bounded, app-local `content://` URI against manifest URI
    /// grant path declarations. Uses Android's own path decoding and
    /// PatternMatcher, not a Rust interpretation of Android glob syntax.
    /// This private attachment preflight refuses query/fragment variants,
    /// access to other providers, and more than 64 pattern entries.
    /// It does not open files, grant access, or prove delivery is allowed.
    ///
    /// # Safety
    /// `context` is this app's live Context in the current JNI frame.
    pub unsafe fn private_share_path(
        &self,
        context: NonNull<c_void>,
        uri: &str,
    ) -> Result<PrivateSharePath, Error> {
        let Some(authority) = attachment_uri_authority(uri) else {
            return Ok(PrivateSharePath::Unavailable);
        };
        // SAFETY: caller supplies own live Context; authority is constrained again below.
        let Some(provider) = (unsafe { self.resolve_share_provider(context, authority) })? else {
            return Ok(PrivateSharePath::Unavailable);
        };
        match provider.state {
            PrivateShareProvider::Ready => Ok(PrivateSharePath::ManifestAllowsPath),
            PrivateShareProvider::PathScopedGrants => {
                let Some(patterns) = provider.patterns else {
                    return Ok(PrivateSharePath::NotInDeclaredGrantPaths);
                };
                let path = decoded_uri_path(self, uri)?;
                if pattern_matches_path(self, &patterns, &path)? {
                    Ok(PrivateSharePath::ManifestAllowsPath)
                } else {
                    Ok(PrivateSharePath::NotInDeclaredGrantPaths)
                }
            }
            _ => Ok(PrivateSharePath::Unavailable),
        }
    }

    /// Verify the manifest properties of one app-private provider before
    /// building an attachment share. This only accepts the exact app
    /// package name or a dot-qualified authority under that package.
    /// Uses the public package manager; never opens a URI, takes or
    /// supplies grants, or starts a chooser. No global package scan.
    ///
    /// # Safety
    /// `context` is this app's live Context in the current JNI frame.
    pub unsafe fn private_share_provider(
        &self,
        context: NonNull<c_void>,
        authority: &str,
    ) -> Result<PrivateShareProvider, Error> {
        // SAFETY: own Context is required by this method.
        Ok(unsafe { self.resolve_share_provider(context, authority) }?
            .map_or(PrivateShareProvider::Unavailable, |value| value.state))
    }

    unsafe fn resolve_share_provider<'env>(
        &'env self,
        context: NonNull<c_void>,
        authority: &str,
    ) -> Result<Option<ResolvedShareProvider<'env, 'thread>>, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context)? } {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        // SAFETY: the caller supplies this app's Context.
        let package = unsafe { self.app_package_name(context)? };
        if !own_authority(&package, authority) {
            return Ok(None);
        }
        // SAFETY: exact no-argument Context method.
        let manager = unsafe {
            object_no_args(
                self, context, &context_class, c"getPackageManager",
                c"()Landroid/content/pm/PackageManager;", "Context.getPackageManager",
            )
        }?;
        let manager_class = self.find_class(c"android/content/pm/PackageManager")?;
        let lookup = method_id(
            self, &manager_class, c"resolveContentProvider",
            c"(Ljava/lang/String;I)Landroid/content/pm/ProviderInfo;",
            "PackageManager.resolveContentProvider",
        )?;
        let authority_value = new_key(self, authority)?;
        let table = self.ready_table()?;
        // SAFETY: exact slots for an object return and deletion of a local reference.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [
            JValue { object: authority_value.ptr.as_ptr() },
            JValue { int: GET_URI_PERMISSION_PATTERNS },
        ];
        // SAFETY: same manager, exact String/flags descriptor, live local string.
        let raw = unsafe { call(self.ptr.as_ptr(), manager.ptr.as_ptr(), lookup.as_ptr(), args.as_ptr()) };
        if raw.is_null() && !self.exception_pending()? {
            return Ok(None);
        }
        let info = self.owned_ref(raw, delete, "PackageManager.resolveContentProvider")?;
        let class = self.find_class(c"android/content/pm/ProviderInfo")?;
        let owner_id = field(self, &class, c"packageName", c"Ljava/lang/String;")?;
        let authority_id = field(self, &class, c"authority", c"Ljava/lang/String;")?;
        let enabled_id = field(self, &class, c"enabled", c"Z")?;
        let exported_id = field(self, &class, c"exported", c"Z")?;
        let grant_id = field(self, &class, c"grantUriPermissions", c"Z")?;
        let patterns_id = field(self, &class, c"uriPermissionPatterns", c"[Landroid/os/PatternMatcher;")?;
        // SAFETY: resolved object is a ProviderInfo, and fields have precise types.
        let Some(owner) = (unsafe { object_field(self, info.ptr, owner_id) })? else {
            return Ok(None);
        };
        let Some(declared) = (unsafe { object_field(self, info.ptr, authority_id) })? else {
            return Ok(None);
        };
        let patterns = unsafe { object_field(self, info.ptr, patterns_id)? };
        let state = provider_state(
            &package, authority,
            &copy_string_bounded(owner, 255)?.0, &copy_string_bounded(declared, 4096)?.0,
            ProviderFlags {
                enabled: unsafe { boolean_field(self, info.ptr, enabled_id)? },
                exported: unsafe { boolean_field(self, info.ptr, exported_id)? },
                grant_uri_permissions: unsafe { boolean_field(self, info.ptr, grant_id)? },
                path_scoped: has_path_patterns(self, patterns.as_ref())?,
            },
        );
        Ok(Some(ResolvedShareProvider { state, patterns }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(enabled: bool, exported: bool, grant_uri_permissions: bool, path_scoped: bool) -> ProviderFlags {
        ProviderFlags { enabled, exported, grant_uri_permissions, path_scoped }
    }

    #[test]
    fn attachment_uri_requires_bounded_content_path_without_variant() {
        assert_eq!(attachment_uri_authority("content://dev.own.files/%6fne"), Some("dev.own.files"));
        for uri in ["file://dev.own.files/one", "content://dev.own.files", "content://dev.own.files/",
            "content:///one", "content://dev.own.files/one?query", "content://dev.own.files/one#part",
            "content://dev.own.files/a\n"] {
            assert_eq!(attachment_uri_authority(uri), None);
        }
    }

    #[test]
    fn provider_preflight_requires_scoped_authority_and_matching_private_metadata() {
        let package = "dev.owned";
        let own = "dev.owned.files";
        assert!(own_authority(package, own));
        assert!(own_authority(package, package));
        for invalid in ["dev.owned2.files", "dev.owned.", "dev.owned..files", "0@dev.owned",
            "dev.owned/%2f", "dev.owned;dev.other"] {
            assert!(!own_authority(package, invalid));
        }
        assert_eq!(
            provider_state(package, own, package, "dev.owned.alias;dev.owned.files", flags(true, false, true, false)),
            PrivateShareProvider::Ready
        );
        assert_eq!(
            provider_state(package, own, "dev.other", own, flags(true, false, true, false)),
            PrivateShareProvider::Unavailable
        );
        assert_eq!(
            provider_state(package, own, package, "dev.owned.filesx", flags(true, false, true, false)),
            PrivateShareProvider::Unavailable
        );
        assert_eq!(
            provider_state(package, own, package, own, flags(true, true, true, false)),
            PrivateShareProvider::Exported
        );
        assert_eq!(
            provider_state(package, own, package, own, flags(false, false, true, false)),
            PrivateShareProvider::Disabled
        );
        assert_eq!(
            provider_state(package, own, package, own, flags(true, false, false, false)),
            PrivateShareProvider::GrantsNotDeclared
        );
        assert_eq!(
            provider_state(package, own, package, own, flags(true, false, true, true)),
            PrivateShareProvider::PathScopedGrants
        );
    }
}
