//! The app's normal permission query and Android-managed consent request.
//! No silent granting, permission bypass or cross-app checks.
use super::super::{Env, Error, JValue};
use super::{
    calls::{copy_string_array, method_id},
    intent::new_key,
    MainThread,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    Other(i32),
}

fn permission_name(name: &str) -> bool {
    name.contains('.')
        && name.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// Raw, current Android permission observations for the calling app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualMediaPermissions {
    pub images: PermissionState,
    pub video: PermissionState,
    /// None on API 33, which has no selected-photo permission.
    pub user_selected: Option<PermissionState>,
}

const VISUAL_IMAGES: &str = "android.permission.READ_MEDIA_IMAGES";
const VISUAL_VIDEO: &str = "android.permission.READ_MEDIA_VIDEO";
const VISUAL_SELECTED: &str = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisualPermissionLayout {
    Unavailable,
    MediaTypes,
    MediaTypesAndSelection,
}

const fn visual_permission_layout(api: i32) -> VisualPermissionLayout {
    match api {
        ..=32 => VisualPermissionLayout::Unavailable,
        33 => VisualPermissionLayout::MediaTypes,
        _ => VisualPermissionLayout::MediaTypesAndSelection,
    }
}

impl Env<'_> {
    /// Check only the supplied app Context's own current permission state.
    /// Does not request permission or inspect other apps/UIDs.
    /// # Safety
    /// Context is a live app-owned Android Context usable in this frame.
    pub unsafe fn self_permission(
        &self,
        context: NonNull<c_void>,
        permission: &str,
    ) -> Result<PermissionState, Error> {
        if !permission_name(permission) {
            return Err(Error::InvalidPermissionRequest);
        }
        let [state] = unsafe { self.check_self_permissions(context, [permission]) }?;
        Ok(state)
    }

    /// Query the app's image and video permissions independently, plus
    /// the shared selected-visual-media permission on Android 14+.
    /// Returns None below API 33 without querying these permissions.
    ///
    /// These sequential observations are not atomic and do not enumerate
    /// or guarantee access to any item. In Android's legacy compatibility
    /// mode a Granted media type may be a temporary false grant. Apps
    /// should opt in to selected-photo handling and query MediaStore
    /// again after a permission callback or resume, even if these values
    /// have not changed. Does not request permissions or cache a grant.
    ///
    /// # Safety
    /// Context is a live app-owned Android Context usable in this frame.
    pub unsafe fn self_visual_media_permissions(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<VisualMediaPermissions>, Error> {
        match visual_permission_layout(self.android_api_level()?) {
            VisualPermissionLayout::Unavailable => Ok(None),
            VisualPermissionLayout::MediaTypes => {
                let [images, video] = unsafe {
                    self.check_self_permissions(context, [VISUAL_IMAGES, VISUAL_VIDEO])
                }?;
                Ok(Some(VisualMediaPermissions { images, video, user_selected: None }))
            }
            VisualPermissionLayout::MediaTypesAndSelection => {
                let [images, video, user_selected] = unsafe {
                    self.check_self_permissions(context, [VISUAL_IMAGES, VISUAL_VIDEO, VISUAL_SELECTED])
                }?;
                Ok(Some(VisualMediaPermissions { images, video, user_selected: Some(user_selected) }))
            }
        }
    }

    // The caller supplies a live Context and already validated names. All
    // checks in this frame reuse the class and method lookup.
    unsafe fn check_self_permissions<const N: usize>(
        &self,
        context: NonNull<c_void>,
        permissions: [&str; N],
    ) -> Result<[PermissionState; N], Error> {
        let class = self.find_class(c"android/content/Context")?;
        let id = method_id(
            self,
            &class,
            c"checkSelfPermission",
            c"(Ljava/lang/String;)I",
            "Context.checkSelfPermission",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact CallIntMethodA slot.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let mut result = [PermissionState::Denied; N];
        for (slot, permission) in result.iter_mut().zip(permissions) {
            let name = new_key(self, permission)?;
            let args = [JValue { object: name.ptr.as_ptr() }];
            // SAFETY: live Context and exact permission String signature.
            let value = unsafe {
                call(self.ptr.as_ptr(), context.as_ptr(), id.as_ptr(), args.as_ptr())
            };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            *slot = match value {
                0 => PermissionState::Granted,
                -1 => PermissionState::Denied,
                n => PermissionState::Other(n),
            };
        }
        Ok(result)
    }
}

#[cfg(test)]
#[test]
fn visual_permission_layout_covers_android_13_and_14_boundaries() {
    use VisualPermissionLayout::{MediaTypes, MediaTypesAndSelection, Unavailable};
    for (api, expected) in [(26, Unavailable), (32, Unavailable), (33, MediaTypes),
            (34, MediaTypesAndSelection), (35, MediaTypesAndSelection)] {
        assert_eq!(visual_permission_layout(api), expected);
    }
}

/// One reported outcome from Android's normal permission dialog callback.
/// The app should re-check its current permission before using a feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDecision {
    pub permission: String,
    pub state: PermissionState,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionResult {
    pub request_code: u16,
    /// Empty means Android interrupted or returned no decisions, never grant.
    pub decisions: Vec<PermissionDecision>,
}

/// Android platform permission callback with the complete nonnegative Java int request code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformPermissionResult {
    pub request_code: i32,
    /// Empty means Android interrupted or returned no decisions, never grant.
    pub decisions: Vec<PermissionDecision>,
}

/// How a callback matches one application's pending request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionRequestMatch {
    /// The request code belongs to a different request.
    Unrelated,
    /// Matching request code, but Android delivered no decisions.
    NoDecision,
    /// Every requested name appeared exactly once, regardless of order.
    Exact,
    /// Matching code with missing, duplicate, or unexpected names.
    Mismatch,
}

/// An app's own expected code and permission names (up to 64).
/// This correlates callback data only; it does not establish live permission.
#[derive(Debug, Clone, Copy)]
pub struct PendingPermissionRequest<'a> {
    code: i32,
    permissions: &'a [&'a str],
}

impl<'a> PendingPermissionRequest<'a> {
    /// Validate a nonnegative platform code and a distinct, nonempty list.
    /// The 64-name bound is local to this helper, not an Android limit.
    pub fn new(code: i32, permissions: &'a [&'a str]) -> Result<Self, Error> {
        if code < 0 || permissions.is_empty() || permissions.len() > 64 {
            return Err(Error::InvalidPermissionRequest);
        }
        for (i, name) in permissions.iter().enumerate() {
            if !permission_name(name) || permissions[..i].contains(name) {
                return Err(Error::InvalidPermissionRequest);
            }
        }
        Ok(Self { code, permissions })
    }

    pub const fn code(&self) -> i32 {
        self.code
    }

    pub const fn permissions(&self) -> &'a [&'a str] {
        self.permissions
    }

    /// Correlate without allocation or changing result ordering. Exact does
    /// not mean granted; denied and unknown decisions remain in the result.
    /// Check live permission before accessing a protected feature.
    pub fn classify(&self, result: &PlatformPermissionResult) -> PermissionRequestMatch {
        if result.request_code != self.code {
            return PermissionRequestMatch::Unrelated;
        }
        if result.decisions.is_empty() {
            return PermissionRequestMatch::NoDecision;
        }
        if result.decisions.len() != self.permissions.len() {
            return PermissionRequestMatch::Mismatch;
        }
        let mut seen = 0u64;
        for decision in &result.decisions {
            let Some(index) = self
                .permissions
                .iter()
                .position(|name| *name == decision.permission.as_str())
            else {
                return PermissionRequestMatch::Mismatch;
            };
            let bit = 1u64 << index;
            if seen & bit != 0 {
                return PermissionRequestMatch::Mismatch;
            }
            seen |= bit;
        }
        PermissionRequestMatch::Exact
    }
}

impl Env<'_> {
    /// Decode Android's onRequestPermissionsResult arrays without granting,
    /// requesting, or inspecting any third-party package. Names and results
    /// are paired by index; size and mismatches are checked before copying.
    /// This compatibility entry point is limited to 16-bit request codes.
    /// Use [Self::borrow_platform_permission_results] for the complete range.
    /// The caller must correlate the code with its own pending OS consent
    /// request and still check the current permission before using it.
    /// # Safety
    /// Both arrays must be live JNI String[] and int[] in this thread and
    /// VM, supplied by the app's normal permission result callback.
    pub unsafe fn borrow_permission_results(
        &self,
        request_code: i32,
        names: NonNull<c_void>,
        results: NonNull<c_void>,
        max_permissions: usize,
    ) -> Result<PermissionResult, Error> {
        let request_code =
            u16::try_from(request_code).map_err(|_| Error::InvalidPermissionResult)?;
        // SAFETY: this wrapper has the same array contract as the platform decoder.
        let decoded = unsafe {
            self.borrow_platform_permission_results(
                i32::from(request_code),
                names,
                results,
                max_permissions,
            )
        }?;
        Ok(PermissionResult {
            request_code,
            decisions: decoded.decisions,
        })
    }

    /// Decode the platform Activity callback without truncating its nonnegative request code.
    /// The caller still correlates the code and re-checks the live permission.
    /// # Safety
    /// Both arrays must be live JNI String[] and int[] in this thread and VM,
    /// supplied by the app's normal permission result callback.
    pub unsafe fn borrow_platform_permission_results(
        &self,
        request_code: i32,
        names: NonNull<c_void>,
        results: NonNull<c_void>,
        max_permissions: usize,
    ) -> Result<PlatformPermissionResult, Error> {
        if request_code < 0 {
            return Err(Error::InvalidPermissionResult);
        }
        let table = self.ready_table()?;
        // SAFETY: exact JNI array length slot.
        let length = unsafe { addr_of!((*table).get_array_length).read() }
            .ok_or(Error::MissingFunction("GetArrayLength"))?;
        // SAFETY: caller supplied the live matching arrays.
        let n = unsafe { length(self.ptr.as_ptr(), names.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let r = unsafe { length(self.ptr.as_ptr(), results.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        // Android documents an interrupted request as empty arrays; do not
        // infer a grant or silently pair mismatching nonempty arrays.
        if n != r || n < 0 {
            return Err(Error::InvalidPermissionResult);
        }
        let count = n as usize;
        if count > max_permissions {
            return Err(Error::ArrayTooLarge);
        }
        if count == 0 {
            return Ok(PlatformPermissionResult {
                request_code,
                decisions: Vec::new(),
            });
        }
        // SAFETY: exact JNI int-region and local reference slots.
        let (region, new, delete) = unsafe {
            (
                addr_of!((*table).get_int_array_region).read(),
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let region = region.ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: duplicate supplied String[], preserving caller ownership.
        let names = self.owned_ref(
            unsafe { new(self.ptr.as_ptr(), names.as_ptr()) },
            delete,
            "Permission result names",
        )?;
        let names = unsafe { copy_string_array(names, count, count.saturating_mul(256)) }?;
        let mut states = Vec::new();
        states
            .try_reserve_exact(count)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        states.resize(count, 0i32);
        // SAFETY: exact positive int[] length and writable destination of n integers.
        unsafe {
            region(
                self.ptr.as_ptr(),
                results.as_ptr(),
                0,
                n,
                states.as_mut_ptr(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let mut decisions = Vec::new();
        decisions
            .try_reserve_exact(count)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        for (name, state) in names.into_iter().zip(states) {
            let name = name.ok_or(Error::InvalidPermissionResult)?;
            if !permission_name(&name) {
                return Err(Error::InvalidPermissionResult);
            }
            decisions.push(PermissionDecision {
                permission: name,
                state: match state {
                    0 => PermissionState::Granted,
                    -1 => PermissionState::Denied,
                    other => PermissionState::Other(other),
                },
            });
        }
        Ok(PlatformPermissionResult {
            request_code,
            decisions,
        })
    }
}
impl MainThread<'_, '_> {
    /// Ask Android whether this Activity should explain a permission before
    /// requesting it. False does not mean a permission is granted.
    /// # Safety
    /// activity is a live, usable app-owned Activity in this current frame.
    pub unsafe fn should_show_permission_rationale(
        &self,
        activity: NonNull<c_void>,
        permission: &str,
    ) -> Result<bool, Error> {
        if !permission_name(permission) {
            return Err(Error::InvalidPermissionRequest);
        }
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"shouldShowRequestPermissionRationale",
            c"(Ljava/lang/String;)Z",
            "Activity.shouldShowRequestPermissionRationale",
        )?;
        let name = new_key(env, permission)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallBooleanMethodA slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: live app Activity and exact String descriptor.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value != 0)
        }
    }

    /// Initiate Android's normal runtime permission dialog for this app.
    /// Call only in response to an appropriate app action and explain why
    /// first. Android's manifest, permission policy and user's decision
    /// apply; returning does NOT mean permission was granted. Handle the
    /// Activity result (see [Env::borrow_platform_permission_results]) or
    /// recheck self_permission before protected use. Register the request
    /// code before calling: Android can invoke an empty result synchronously
    /// if this Activity already has a permission request in flight. Do not
    /// hold a lock the callback needs across this call.
    ///
    /// # Safety
    /// activity is a live, visible, app-owned Activity in this current
    /// frame and the app has declared the requested permissions.
    pub unsafe fn request_permissions(
        &self,
        activity: NonNull<c_void>,
        permissions: &[&str],
        request_code: i32,
    ) -> Result<(), Error> {
        let count =
            i32::try_from(permissions.len()).map_err(|_| Error::InvalidPermissionRequest)?;
        if count == 0 || request_code < 0 || permissions.iter().any(|name| !permission_name(name)) {
            return Err(Error::InvalidPermissionRequest);
        }
        {
            let mut seen = HashSet::with_capacity(permissions.len());
            if permissions.iter().any(|name| !seen.insert(*name)) {
                return Err(Error::InvalidPermissionRequest);
            }
        }
        // SAFETY: the caller guarantees activity and the request was validated here.
        unsafe { self.request_validated_permissions(activity, permissions, request_code, count) }
    }

    /// Initiate the normal Android request using the same validated spec that
    /// will classify the completion. This does not allocate a Rust set to
    /// revalidate the names; JNI still constructs the platform String[].
    /// Install the expected request in app state first and release any lock
    /// the callback needs before calling. A synchronous empty result is possible.
    /// # Safety
    /// Same requirements as [Self::request_permissions]: a live visible
    /// app-owned Activity and manifest-declared permissions for this action.
    pub unsafe fn request_pending_permissions(
        &self,
        activity: NonNull<c_void>,
        pending: &PendingPermissionRequest<'_>,
    ) -> Result<(), Error> {
        let permissions = pending.permissions();
        // SAFETY: the request constructor validated all names and bounded the list to 64.
        unsafe {
            self.request_validated_permissions(
                activity,
                permissions,
                pending.code(),
                permissions.len() as i32,
            )
        }
    }

    unsafe fn request_validated_permissions(
        &self,
        activity: NonNull<c_void>,
        permissions: &[&str],
        request_code: i32,
        count: i32,
    ) -> Result<(), Error> {
        let env = self.env();
        let string = env.find_class(c"java/lang/String")?;
        let activity_class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &activity_class,
            c"requestPermissions",
            c"([Ljava/lang/String;I)V",
            "Activity.requestPermissions",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact object-array allocation, element setter, local deletion and void call slots.
        let (new, set, delete, call) = unsafe {
            (
                addr_of!((*table).new_object_array).read(),
                addr_of!((*table).set_object_array_element).read(),
                addr_of!((*table).delete_local_ref).read(),
                addr_of!((*table).call_void_method_a).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: String[] with valid jsize and null initial elements.
        let ptr = unsafe {
            new(
                env.ptr.as_ptr(),
                count,
                string.0.ptr.as_ptr(),
                core::ptr::null_mut(),
            )
        };
        let array = env.owned_ref(ptr, delete, "NewObjectArray")?;
        for (i, permission) in permissions.iter().enumerate() {
            let name = new_key(env, permission)?;
            // SAFETY: the index is < count, which fits jint; exact String element.
            unsafe {
                set(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    i as i32,
                    name.ptr.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        let args = [
            JValue {
                object: array.ptr.as_ptr(),
            },
            JValue { int: request_code },
        ];
        // SAFETY: live app Activity, String[] and nonnegative request code.
        unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        permission_name, PendingPermissionRequest, PermissionDecision, PermissionRequestMatch,
        PermissionState, PlatformPermissionResult,
    };

    #[test]
    fn matches_only_the_own_code_and_exact_name_set() {
        use PermissionRequestMatch::{Exact, Mismatch, NoDecision, Unrelated};
        let a = "dev.app.FIRST";
        let b = "dev.app.SECOND";
        let expected = [a, b];
        let pending = PendingPermissionRequest::new(i32::MAX, &expected).unwrap();
        let make = |request_code, names: &[&str]| PlatformPermissionResult {
            request_code,
            decisions: names
                .iter()
                .map(|name| PermissionDecision {
                    permission: (*name).to_owned(),
                    state: PermissionState::Other(13),
                })
                .collect(),
        };
        assert_eq!(pending.classify(&make(7, &[])), Unrelated);
        assert_eq!(pending.classify(&make(i32::MAX, &[])), NoDecision);
        assert_eq!(pending.classify(&make(i32::MAX, &[b, a])), Exact);
        assert_eq!(pending.classify(&make(i32::MAX, &[a])), Mismatch);
        assert_eq!(pending.classify(&make(i32::MAX, &[a, a])), Mismatch);
        assert_eq!(pending.classify(&make(i32::MAX, &[a, "dev.app.OTHER"])), Mismatch);
        assert!(PendingPermissionRequest::new(-1, &[a]).is_err());
        assert!(PendingPermissionRequest::new(0, &[]).is_err());
        assert!(PendingPermissionRequest::new(0, &[a, a]).is_err());
        let expected_single = [a];
        let single = PendingPermissionRequest::new(7, &expected_single).unwrap();
        assert_eq!(single.classify(&make(7, &[b])), Mismatch);
        assert_eq!(single.classify(&make(7, &[a])), Exact);

        let names: Vec<_> = (0..65).map(|index| format!("dev.app.NAME_{index}")).collect();
        let refs: Vec<_> = names.iter().map(String::as_str).collect();
        assert!(PendingPermissionRequest::new(7, &refs).is_err());
        let largest = PendingPermissionRequest::new(7, &refs[..64]).unwrap();
        assert_eq!(largest.classify(&make(7, &refs[..64])), Exact);
    }

    #[test]
    fn permission_names_are_explicit_identifiers() {
        for good in ["android.permission.INTERNET", "dev.example.OWN"] {
            assert!(permission_name(good));
        }
        for bad in [
            "",
            "android",
            "android..permission",
            "android.permission.*",
            "android.permission/invalid",
            " a.b",
        ] {
            assert!(!permission_name(bad));
        }
    }
}
