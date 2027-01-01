//! Public Android 14+ transactional Telecom account for the app's own VoIP.
//! No SIM/carrier access, call interception, phone-number enumeration,
//! call initiation or automatic account registration.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{calls::method_id, intent::new_key, PermissionState};
use crate::telecom_state::CallDirection;
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoipAccountError {
    InvalidAccount,
    InvalidCall,
    TooManyEndpoints,
    InvalidPlatformResult,
    PermissionUnavailable,
    Jni(Error),
}
impl From<Error> for VoipAccountError {
    fn from(value: Error) -> Self {
        Self::Jni(value)
    }
}
impl core::fmt::Display for VoipAccountError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidAccount => f.write_str("Pass an account ID and label that are nonempty, short and free of control characters"),
            Self::InvalidCall => f.write_str("Pass a peer key and display name that are nonempty, short and free of control characters"),
            Self::TooManyEndpoints => f.write_str("Android reported more audio endpoints than this library accepts; use the default route"),
            Self::InvalidPlatformResult => f.write_str("Telecom returned an unexpected object; treat the account list as empty"),
            Self::PermissionUnavailable => f.write_str("Declare android.permission.MANAGE_OWN_CALLS in the app manifest"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for VoipAccountError {}

const MANAGE_OWN_CALLS: &str = "android.permission.MANAGE_OWN_CALLS";
const TRANSACTIONAL: i32 = 0x40000;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}
fn valid_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.encode_utf16().take(129).count() <= 128
        && !label.chars().any(char::is_control)
}
fn arg(value: &OwnedRef<'_, '_>) -> JValue {
    JValue {
        object: value.ptr.as_ptr(),
    }
}

pub(super) unsafe fn construct<'env, 'thread>(
    env: &'env Env<'thread>,
    class: &LocalClass<'_, 'thread>,
    signature: &CStr,
    args: &[JValue],
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let id = method_id(env, class, c"<init>", signature, "VoIP constructor")?;
    let table = env.ready_table()?;
    let (new, delete) = unsafe {
        (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    env.owned_ref(
        unsafe {
            new(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "VoIP constructor",
    )
}
pub(super) unsafe fn object<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    id: NonNull<c_void>,
    args: &[JValue],
    op: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr(), args) },
        delete,
        op,
    )
}

/// Frame-local account preparation. Own package identity is derived from
/// the provided Context, never from an external package or phone number.
/// Construction is side-effect free: no account is registered.
pub struct PreparedVoipAccount<'env, 'thread> {
    env: &'env Env<'thread>,
    package: String,
    handle: OwnedRef<'env, 'thread>,
    account: OwnedRef<'env, 'thread>,
}
impl<'thread> Env<'thread> {
    /// Construct the public PhoneAccount / PhoneAccountHandle pair used by
    /// Android 14+ transactional Telecom. The supplied ID is an app-local
    /// stable logical key, not a telephone number, and label is user-visible.
    /// # Safety
    /// context is a live Context of this app and VM in the current frame.
    pub unsafe fn prepare_voip_account(
        &self,
        context: NonNull<c_void>,
        id: &str,
        label: &str,
    ) -> Result<PreparedVoipAccount<'_, 'thread>, VoipAccountError> {
        if !valid_id(id) || !valid_label(label) {
            return Err(VoipAccountError::InvalidAccount);
        }
        let package = unsafe { self.app_package_name(context) }?;
        let package_key = new_key(self, &package)?;
        let class = self.find_class(c"android/content/ComponentName")?;
        // Transactional API uses an app package component identity rather than
        // a Service class; no foreign package or class input is accepted.
        let component = unsafe {
            construct(
                self,
                &class,
                c"(Ljava/lang/String;Ljava/lang/String;)V",
                &[arg(&package_key), arg(&package_key)],
            )
        }?;
        let id = new_key(self, id)?;
        let class = self.find_class(c"android/telecom/PhoneAccountHandle")?;
        let handle = unsafe {
            construct(
                self,
                &class,
                c"(Landroid/content/ComponentName;Ljava/lang/String;)V",
                &[arg(&component), arg(&id)],
            )
        }?;
        let label = new_key(self, label)?;
        let class = self.find_class(c"android/telecom/PhoneAccount$Builder")?;
        let builder = unsafe {
            construct(
                self,
                &class,
                c"(Landroid/telecom/PhoneAccountHandle;Ljava/lang/CharSequence;)V",
                &[arg(&handle), arg(&label)],
            )
        }?;
        let capability = method_id(
            self,
            &class,
            c"setCapabilities",
            c"(I)Landroid/telecom/PhoneAccount$Builder;",
            "PhoneAccount.Builder.setCapabilities",
        )?;
        let builder = unsafe {
            object(
                self,
                builder.ptr,
                capability,
                &[JValue { int: TRANSACTIONAL }],
                "PhoneAccount.Builder.setCapabilities",
            )
        }?;
        let scheme = new_key(self, "sip")?;
        let scheme_id = method_id(
            self,
            &class,
            c"addSupportedUriScheme",
            c"(Ljava/lang/String;)Landroid/telecom/PhoneAccount$Builder;",
            "PhoneAccount.Builder.addSupportedUriScheme",
        )?;
        let builder = unsafe {
            object(
                self,
                builder.ptr,
                scheme_id,
                &[arg(&scheme)],
                "PhoneAccount.Builder.addSupportedUriScheme",
            )
        }?;
        let build = method_id(
            self,
            &class,
            c"build",
            c"()Landroid/telecom/PhoneAccount;",
            "PhoneAccount.Builder.build",
        )?;
        let account =
            unsafe { object(self, builder.ptr, build, &[], "PhoneAccount.Builder.build") }?;
        Ok(PreparedVoipAccount {
            env: self,
            package,
            handle,
            account,
        })
    }
}
impl<'env, 'thread> PreparedVoipAccount<'env, 'thread> {
    /// Construct the app's own audio-call description for later explicit
    /// user-authorized registration with Telecom. This does not add, dial,
    /// route or answer a call. A peer key is opaque app-SIP identity only;
    /// no carrier tel: address, dial string, video or streaming capability.
    pub fn prepare_audio_call(
        &self,
        direction: CallDirection,
        peer_key: &str,
        display_name: &str,
        can_hold: bool,
    ) -> Result<PreparedVoipCallAttributes<'env, 'thread>, VoipAccountError> {
        if !valid_peer_key(peer_key) || !valid_label(display_name) {
            return Err(VoipAccountError::InvalidCall);
        }
        let env = self.env;
        let direction_value = match direction {
            CallDirection::Incoming => 1,
            CallDirection::Outgoing => 2,
        };
        let label = new_key(env, display_name)?;
        let address = sip_uri(env, peer_key)?;
        let class = env.find_class(c"android/telecom/CallAttributes$Builder")?;
        let builder = unsafe {
            construct(
            env, &class, c"(Landroid/telecom/PhoneAccountHandle;ILjava/lang/CharSequence;Landroid/net/Uri;)V",
            &[arg(&self.handle), JValue { int: direction_value }, arg(&label), arg(&address)]
        )
        }?;
        let set_type = method_id(
            env,
            &class,
            c"setCallType",
            c"(I)Landroid/telecom/CallAttributes$Builder;",
            "CallAttributes.Builder.setCallType",
        )?;
        let builder = unsafe {
            object(
                env,
                builder.ptr,
                set_type,
                &[JValue { int: 1 }],
                "CallAttributes.Builder.setCallType",
            )
        }?;
        let hold = method_id(
            env,
            &class,
            c"setCallCapabilities",
            c"(I)Landroid/telecom/CallAttributes$Builder;",
            "CallAttributes.Builder.setCallCapabilities",
        )?;
        let builder = unsafe {
            object(
                env,
                builder.ptr,
                hold,
                &[JValue {
                    int: if can_hold { 2 } else { 0 },
                }],
                "CallAttributes.Builder.setCallCapabilities",
            )
        }?;
        let build = method_id(
            env,
            &class,
            c"build",
            c"()Landroid/telecom/CallAttributes;",
            "CallAttributes.Builder.build",
        )?;
        let attributes =
            unsafe { object(env, builder.ptr, build, &[], "CallAttributes.Builder.build") }?;
        Ok(PreparedVoipCallAttributes {
            env,
            attributes,
            package: self.package.clone(),
            direction,
        })
    }
    /// Inspect capability bits on this freshly constructed account only.
    pub fn is_transactional(&self) -> Result<bool, VoipAccountError> {
        let env = self.env;
        let class = env.find_class(c"android/telecom/PhoneAccount")?;
        let method = method_id(
            env,
            &class,
            c"getCapabilities",
            c"()I",
            "PhoneAccount.getCapabilities",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                self.account.ptr.as_ptr(),
                method.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        Ok(value & TRANSACTIONAL != 0)
    }

    /// Register this app's own phone account (`TelecomManager.registerPhoneAccount`).
    /// Registration is persistent Android state, not a call, and Drop never
    /// alters it.
    /// # Safety
    /// context must be a live Context from the same app/VM/frame.
    pub unsafe fn register(&self, context: NonNull<c_void>) -> Result<(), VoipAccountError> {
        unsafe { self.change_registration(context, true) }
    }
    /// Explicitly remove only this prepared account. No bulk cleanup.
    /// # Safety
    /// context must be a live Context from the same app/VM/frame.
    pub unsafe fn unregister(&self, context: NonNull<c_void>) -> Result<(), VoipAccountError> {
        unsafe { self.change_registration(context, false) }
    }
    /// Check if Android currently reports this exact app-owned account.
    /// No identifiers or list of accounts are returned. A negative answer is
    /// not proof of unregistration: the framework can return an empty list
    /// when the service is unavailable. This is not call-admission approval.
    ///
    /// # Safety
    /// context must be a live Context from the same app/VM/frame.
    pub unsafe fn is_reported_registered(
        &self,
        context: NonNull<c_void>,
    ) -> Result<bool, VoipAccountError> {
        let env = self.env;
        let (manager, class) = unsafe { self.own_account_manager(context) }?;
        let query = method_id(
            env,
            &class,
            c"getOwnSelfManagedPhoneAccounts",
            c"()Ljava/util/List;",
            "TelecomManager.getOwnSelfManagedPhoneAccounts",
        )?;
        let accounts = unsafe { object(env, manager.ptr, query, &[], "own Telecom accounts") }?;
        let list = env.find_class(c"java/util/List")?;
        if !unsafe { list.is_instance(accounts.ptr)? } {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        let contains = method_id(
            env,
            &list,
            c"contains",
            c"(Ljava/lang/Object;)Z",
            "own Telecom account equality",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // List membership uses Java value equality on the complete
        // platform handle, including user, not Rust string comparison.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                accounts.ptr.as_ptr(),
                contains.as_ptr(),
                [arg(&self.handle)].as_ptr(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        match result {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(VoipAccountError::InvalidPlatformResult),
        }
    }

    unsafe fn own_account_manager(
        &self,
        context: NonNull<c_void>,
    ) -> Result<(OwnedRef<'env, 'thread>, LocalClass<'env, 'thread>), VoipAccountError> {
        let env = self.env;
        if unsafe { env.app_package_name(context) }? != self.package {
            return Err(VoipAccountError::InvalidAccount);
        }
        if unsafe { env.self_permission(context, MANAGE_OWN_CALLS) }? != PermissionState::Granted {
            return Err(VoipAccountError::PermissionUnavailable);
        }
        let class = env.find_class(c"android/content/Context")?;
        let name = new_key(env, "telecom")?;
        let service = method_id(
            env,
            &class,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService",
        )?;
        let manager = unsafe {
            object(
                env,
                context,
                service,
                &[arg(&name)],
                "TelecomManager service",
            )
        }?;
        let class = env.find_class(c"android/telecom/TelecomManager")?;
        if !unsafe { class.is_instance(manager.ptr)? } {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        Ok((manager, class))
    }

    unsafe fn change_registration(
        &self,
        context: NonNull<c_void>,
        register: bool,
    ) -> Result<(), VoipAccountError> {
        let env = self.env;
        let (manager, class) = unsafe { self.own_account_manager(context) }?;
        let (name, signature, value) = if register {
            (
                c"registerPhoneAccount",
                c"(Landroid/telecom/PhoneAccount;)V",
                &self.account,
            )
        } else {
            (
                c"unregisterPhoneAccount",
                c"(Landroid/telecom/PhoneAccountHandle;)V",
                &self.handle,
            )
        };
        let method = method_id(env, &class, name, signature, "Telecom account registration")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let values = [arg(value)];
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                method.as_ptr(),
                values.as_ptr(),
            );
        }
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        Ok(())
    }
}
fn valid_peer_key(peer: &str) -> bool {
    !peer.is_empty()
        && peer.len() <= 128
        && peer.bytes().any(|b| b.is_ascii_alphabetic())
        && peer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+' | b'@'))
}
fn sip_uri<'env, 'thread>(
    env: &'env Env<'thread>,
    peer: &str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let scheme = new_key(env, "sip")?;
    let peer = new_key(env, peer)?;
    let class = env.find_class(c"android/net/Uri")?;
    let table = env.ready_table()?;
    let (get, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let method = env.checked_pointer(
        unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"fromParts".as_ptr(),
                c"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;"
                    .as_ptr(),
            )
        },
        "Uri.fromParts",
    )?;
    let args = [
        arg(&scheme),
        arg(&peer),
        JValue {
            object: core::ptr::null_mut(),
        },
    ];
    env.owned_ref(
        unsafe {
            call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "Uri.fromParts",
    )
}
/// Frame-local CallAttributes description for **this application's** VoIP
/// account. No call registration, creation, signaling or routing side effect.
pub struct PreparedVoipCallAttributes<'env, 'thread> {
    pub(super) env: &'env Env<'thread>,
    pub(super) attributes: OwnedRef<'env, 'thread>,
    pub(super) package: String,
    pub(super) direction: CallDirection,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct VoipAttributeSummary {
    pub direction: CallDirection,
    pub audio_only: bool,
    pub can_hold: bool,
}
pub(super) unsafe fn read_int(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
) -> Result<i32, Error> {
    let method = method_id(env, class, name, c"()I", "VoIP typed descriptor")?;
    unsafe { read_int_id(env, receiver, method) }
}

unsafe fn read_int_id(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    method: NonNull<c_void>,
) -> Result<i32, Error> {
    let table = env.ready_table()?;
    let call = unsafe { addr_of!((*table).call_int_method_a).read() }
        .ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            method.as_ptr(),
            core::ptr::null(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(value)
}
impl PreparedVoipCallAttributes<'_, '_> {
    /// Inspect only non-personal local description properties; no peer
    /// address, label, platform call ID or global call history is returned.
    pub fn summary(&self) -> Result<VoipAttributeSummary, VoipAccountError> {
        let env = self.env;
        let class = env.find_class(c"android/telecom/CallAttributes")?;
        let direction =
            match unsafe { read_int(env, self.attributes.ptr, &class, c"getDirection") }? {
                1 => CallDirection::Incoming,
                2 => CallDirection::Outgoing,
                _ => return Err(VoipAccountError::InvalidPlatformResult),
            };
        let call_type = unsafe { read_int(env, self.attributes.ptr, &class, c"getCallType") }?;
        let capabilities =
            unsafe { read_int(env, self.attributes.ptr, &class, c"getCallCapabilities") }?;
        Ok(VoipAttributeSummary {
            direction,
            audio_only: call_type == 1,
            can_hold: capabilities & 2 != 0,
        })
    }
}
/// Route category from an already-delivered app-owned Telecom event. No
/// address, device label or stable identifier is queried.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum VoipEndpointKind {
    Earpiece,
    Bluetooth,
    WiredHeadset,
    Speaker,
    Streaming,
    Unknown(i32),
}
impl From<i32> for VoipEndpointKind {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::Earpiece,
            2 => Self::Bluetooth,
            3 => Self::WiredHeadset,
            4 => Self::Speaker,
            5 => Self::Streaming,
            n => Self::Unknown(n),
        }
    }
}
impl Env<'_> {
    /// Decode only the category of a CallEndpoint delivered by Android to
    /// this application's own registered CallEventCallback. Observation
    /// is independent of route requests; does not change the selected route.
    /// # Safety
    /// endpoint must be the live android.telecom.CallEndpoint from this
    /// app's own call event and in this JNI frame and VM.
    pub unsafe fn observe_voip_endpoint(
        &self,
        endpoint: NonNull<c_void>,
    ) -> Result<VoipEndpointKind, VoipAccountError> {
        let class = self.find_class(c"android/telecom/CallEndpoint")?;
        if !unsafe { class.is_instance(endpoint)? } {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        Ok(unsafe { read_int(self, endpoint, &class, c"getEndpointType") }?.into())
    }
}
/// The list from one available-endpoints callback. This guard is JNI-frame
/// local and does not cache choices across a subsequent platform event.
pub struct VoipEndpointList<'env, 'thread> {
    env: &'env Env<'thread>,
    list: OwnedRef<'env, 'thread>,
    endpoint_class: LocalClass<'env, 'thread>,
    get: NonNull<c_void>,
    get_kind: NonNull<c_void>,
    len: usize,
}

/// A single exact platform endpoint, retained only for the current list guard.
/// Two choices can have the same kind without being the same platform object.
pub struct VoipEndpointChoice<'list, 'thread> {
    endpoint: OwnedRef<'list, 'thread>,
    kind: VoipEndpointKind,
}

impl VoipEndpointChoice<'_, '_> {
    pub fn kind(&self) -> VoipEndpointKind {
        self.kind
    }

    /// Borrow the exact endpoint for app-owned JNI integration. Do not keep
    /// this reference or reuse it after the current endpoint-list event.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.endpoint.ptr
    }
}

impl<'thread> Env<'thread> {
    /// Borrow the available route choices from this app's own
    /// CallEventCallback. No account, call or route is changed.
    ///
    /// # Safety
    /// list is the live callback's java.util.List in this VM and JNI frame.
    /// The caller must serialize access with the callback and not mutate it
    /// while using the guard. This does not fetch endpoints from Android.
    pub unsafe fn voip_endpoint_list(
        &self,
        list: NonNull<c_void>,
    ) -> Result<VoipEndpointList<'_, 'thread>, VoipAccountError> {
        const MAX_ENDPOINTS: i32 = 64;
        let list_class = self.find_class(c"java/util/List")?;
        if !unsafe { list_class.is_instance(list)? } {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        let count = unsafe { read_int(self, list, &list_class, c"size")? };
        if count < 0 {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        if count > MAX_ENDPOINTS {
            return Err(VoipAccountError::TooManyEndpoints);
        }
        let get = method_id(
            self,
            &list_class,
            c"get",
            c"(I)Ljava/lang/Object;",
            "VoIP endpoint list get",
        )?;
        let endpoint_class = self.find_class(c"android/telecom/CallEndpoint")?;
        let get_kind = method_id(
            self,
            &endpoint_class,
            c"getEndpointType",
            c"()I",
            "VoIP endpoint kind",
        )?;
        let table = self.ready_table()?;
        let (duplicate, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let duplicate = duplicate.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let list = self.owned_ref(
            unsafe { duplicate(self.ptr.as_ptr(), list.as_ptr()) },
            delete,
            "VoIP endpoint list",
        )?;
        Ok(VoipEndpointList {
            env: self,
            list,
            endpoint_class,
            get,
            get_kind,
            len: count as usize,
        })
    }
}

impl<'thread> VoipEndpointList<'_, 'thread> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Read one choice without allocating a Rust vector or retaining all
    /// list members. An out-of-range index makes no Java call.
    pub fn get(
        &self,
        index: usize,
    ) -> Result<Option<VoipEndpointChoice<'_, 'thread>>, VoipAccountError> {
        if index >= self.len {
            return Ok(None);
        }
        let endpoint = unsafe {
            object(
                self.env,
                self.list.ptr,
                self.get,
                &[JValue { int: index as i32 }],
                "VoIP endpoint",
            )
        }?;
        if !unsafe { self.endpoint_class.is_instance(endpoint.ptr)? } {
            return Err(VoipAccountError::InvalidPlatformResult);
        }
        let kind = unsafe { read_int_id(self.env, endpoint.ptr, self.get_kind) }?.into();
        Ok(Some(VoipEndpointChoice { endpoint, kind }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_identity_and_label_limits() {
        assert!(valid_id("lutinrs.voip-main"));
        assert!(!valid_id(""));
        assert!(!valid_id("sip:alice@example.com"));
        assert!(!valid_id(&"a".repeat(65)));
        assert!(valid_label("应用内通话"));
        assert!(!valid_label(" "));
        assert!(!valid_label("a\n"));
        assert!(!valid_label(&"😀".repeat(65)));
        assert!(valid_peer_key("test-peer@example.invalid"));
        assert!(!valid_peer_key("123456"));
        assert!(!valid_peer_key("tel:1234"));
        assert!(!valid_peer_key(
            "test
peer"
        ));
        assert_eq!(VoipEndpointKind::from(4), VoipEndpointKind::Speaker);
        assert_eq!(VoipEndpointKind::from(99), VoipEndpointKind::Unknown(99));
    }
}
