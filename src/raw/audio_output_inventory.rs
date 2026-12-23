//! Connected output categories only; not active, communication-eligible,
//! routed, or playing devices. No input observations or device identifiers.
use super::super::{CallObjectMethodAFn, CallVoidMethodAFn, DeleteRefFn, Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{calls::method_id, MainThread};
use core::{ffi::{c_void, CStr}, ptr::{self, addr_of, NonNull}};

const CALLBACK: &CStr = c"android/media/AudioDeviceCallback";
const MANAGER: &CStr = c"android/media/AudioManager";
const DEVICE: &CStr = c"android/media/AudioDeviceInfo";
const DEVICE_ARRAY: &CStr = c"[Landroid/media/AudioDeviceInfo;";
const MAX_AUDIO_DEVICES: i32 = 64;
const GET_DEVICES_OUTPUTS: i32 = 0x0002;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct AudioOutputType(i32);

impl AudioOutputType {
    /// Android public getType() category. Unknown values are preserved.
    /// This is not a stable device or route identifier.
    pub const fn raw(self) -> i32 {
        self.0
    }
}

#[must_use = "hold the listener and explicitly unregister it"]
pub enum AppAudioOutputRegistration<'owner, 'vm> {
    Registered(AppAudioOutputSubscription<'owner, 'vm>),
    Uncertain {
        subscription: AppAudioOutputSubscription<'owner, 'vm>,
        error: Error,
    },
}

#[derive(Debug)]
pub enum AppAudioOutputClose {
    Unregistered,
    AlreadyAttempted,
    Uncertain(Error),
}

/// App-managed generation with retained identity. A retired generation
/// cannot publish new output observations, even if an Android Handler
/// has already enqueued a callback for its original Java object.
#[must_use = "explicitly unregister on Android's main thread"]
pub struct AppAudioOutputSubscription<'owner, 'vm> {
    manager: VmGlobalInstance<'owner, 'vm>,
    callback: VmGlobalInstance<'owner, 'vm>,
    retired: bool,
}

impl<'vm> Vm<'vm> {
    /// Register the app's public AudioDeviceCallback with Android's
    /// documented default main-looper Handler. This does not request
    /// playback, microphone capture, routing, focus or a real call.
    ///
    /// # Safety
    /// Context and callback are live same-VM app-owned JNI instances.
    /// The callback is fresh, initialized and not reused between
    /// registrations. Serialize access on the main thread, and ensure
    /// native callbacks do not reenter this setup or teardown borrow.
    pub unsafe fn register_app_audio_outputs<'owner>(
        &'owner self,
        main: &MainThread<'_, '_>,
        context: NonNull<c_void>,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<AppAudioOutputRegistration<'owner, 'vm>, Error> {
        let env = main.env();
        self.check_env(env)?;
        if !unsafe { env.find_class(CALLBACK)?.is_instance(callback.0.ptr) }? {
            return Err(Error::UnexpectedJavaType("AudioDeviceCallback"));
        }
        let manager = unsafe { audio_manager_from_context(env, context) }?;
        let (register, method) = listener_action(
            env, c"registerAudioDeviceCallback", c"(Landroid/media/AudioDeviceCallback;Landroid/os/Handler;)V",
        )?;
        // Retain before dispatch so even an exception after a side effect
        // can be represented by an explicit, closable uncertain guard.
        let subscription = AppAudioOutputSubscription {
            manager: self.keep_instance(&manager)?,
            callback: self.keep_instance(callback)?,
            retired: false,
        };
        let args = [JValue { object: callback.0.ptr.as_ptr() }, JValue { object: ptr::null_mut() }];
        unsafe { register(env.ptr.as_ptr(), manager.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        Ok(match env.exception_pending() {
            Ok(false) => AppAudioOutputRegistration::Registered(subscription),
            error => AppAudioOutputRegistration::Uncertain {
                subscription,
                error: error.err().unwrap_or(Error::PendingException),
            },
        })
    }
}

impl Env<'_> {
    /// Read the currently connected output categories without registering a
    /// listener. An empty vector is valid: Android may also return an empty
    /// array when it cannot enumerate its audio ports. This is not the active
    /// or communication-eligible route, and is not synchronized with callbacks.
    ///
    /// # Safety
    /// Context must be a live strong JNI reference from this environment's VM.
    pub unsafe fn app_audio_output_snapshot(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Vec<AudioOutputType>, Error> {
        let manager = unsafe { audio_manager_from_context(self, context) }?;
        let class = self.find_class(MANAGER)?;
        let get_devices = method_id(
            self, &class, c"getDevices", c"(I)[Landroid/media/AudioDeviceInfo;",
            "AudioManager.getDevices",
        )?;
        let (call, delete) = object_calls(self)?;
        let flags = [JValue { int: GET_DEVICES_OUTPUTS }];
        // SAFETY: checked AudioManager receiver and exact public method.
        let raw = unsafe { call(self.ptr.as_ptr(), manager.0.ptr.as_ptr(), get_devices.as_ptr(), flags.as_ptr()) };
        let devices = self.owned_ref(raw, delete, "AudioManager.getDevices")?;
        unsafe { decode_output_categories(self, devices.ptr) }
    }
}

pub(super) unsafe fn audio_manager_from_context<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<LocalInstance<'env, 'thread>, Error> {
    let context_class = env.find_class(c"android/content/Context")?;
    if !unsafe { context_class.is_instance(context) }? {
        return Err(Error::UnexpectedJavaType("Context"));
    }
    let manager_class = env.find_class(MANAGER)?;
    let lookup = method_id(
        env, &context_class, c"getSystemService", c"(Ljava/lang/Class;)Ljava/lang/Object;",
        "Context.getSystemService(Class)",
    )?;
    let (call, delete) = object_calls(env)?;
    let args = [JValue { object: manager_class.0.ptr.as_ptr() }];
    let raw = unsafe { call(env.ptr.as_ptr(), context.as_ptr(), lookup.as_ptr(), args.as_ptr()) };
    let manager = LocalInstance(env.owned_ref(raw, delete, "AudioManager service")?);
    if !unsafe { manager_class.is_instance(manager.0.ptr) }? {
        return Err(Error::UnexpectedJavaType("AudioManager"));
    }
    Ok(manager)
}

pub(super) fn object_calls(env: &Env<'_>) -> Result<(CallObjectMethodAFn, DeleteRefFn), Error> {
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (addr_of!((*table).call_object_method_a).read(),
         addr_of!((*table).delete_local_ref).read())
    };
    Ok((
        call.ok_or(Error::MissingFunction("CallObjectMethodA"))?,
        delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?,
    ))
}

impl AppAudioOutputSubscription<'_, '_> {
    /// Filter one callback payload by the exact active receiver object.
    /// A retired or different callback yields None, even if its Handler
    /// kept an already queued Java message alive. Some(empty) is a valid
    /// event with no output devices. The caller decides add vs remove
    /// from the exact DEX callback it received.
    ///
    /// # Safety
    /// receiver and devices must be live strong frame-local or same-VM
    /// global references from this app-owned callback.
    pub unsafe fn output_categories_from_event(
        &self,
        main: &MainThread<'_, '_>,
        receiver: NonNull<c_void>,
        devices: NonNull<c_void>,
    ) -> Result<Option<Vec<AudioOutputType>>, Error> {
        if self.retired {
            return Ok(None);
        }
        let env = main.env();
        let expected = self.callback.local(env)?;
        if !unsafe { env.is_same_object(expected.0.ptr, receiver) }? {
            return Ok(None);
        }
        unsafe { decode_output_categories(env, devices) }.map(Some)
    }

    /// Explicitly unregister the exact retained manager and callback. The
    /// generation retires before Java dispatch; an exception after dispatch
    /// is not silently retried. JNI ref destruction is not unregister.
    pub fn unregister(&mut self, main: &MainThread<'_, '_>) -> Result<AppAudioOutputClose, Error> {
        if self.retired {
            return Ok(AppAudioOutputClose::AlreadyAttempted);
        }
        let env = main.env();
        let manager = self.manager.local(env)?;
        let callback = self.callback.local(env)?;
        let (unregister, method) =
            listener_action(env, c"unregisterAudioDeviceCallback", c"(Landroid/media/AudioDeviceCallback;)V")?;
        self.retired = true;
        let args = [JValue { object: callback.0.ptr.as_ptr() }];
        unsafe { unregister(env.ptr.as_ptr(), manager.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        Ok(match env.exception_pending() {
            Ok(false) => AppAudioOutputClose::Unregistered,
            error => AppAudioOutputClose::Uncertain(error.err().unwrap_or(Error::PendingException)),
        })
    }
}

fn listener_action(
    env: &Env<'_>,
    operation: &'static CStr,
    descriptor: &'static CStr,
) -> Result<(CallVoidMethodAFn, NonNull<c_void>), Error> {
    let class = env.find_class(MANAGER)?;
    let method = method_id(env, &class, operation, descriptor, "AudioManager callback action")?;
    let table = env.ready_table()?;
    let call = unsafe { addr_of!((*table).call_void_method_a).read() }
        .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    Ok((call, method))
}

unsafe fn decode_output_categories(env: &Env<'_>, devices: NonNull<c_void>) -> Result<Vec<AudioOutputType>, Error> {
    if !unsafe { env.find_class(DEVICE_ARRAY)?.is_instance(devices) }? {
        return Err(Error::UnexpectedJavaType("AudioDeviceInfo[]"));
    }
    let class = env.find_class(DEVICE)?;
    let sink = method_id(env, &class, c"isSink", c"()Z", "AudioDeviceInfo.isSink")?;
    let category = method_id(env, &class, c"getType", c"()I", "AudioDeviceInfo.getType")?;
    let table = env.ready_table()?;
    let (length, element, delete, call_bool, call_int) = unsafe {
        (addr_of!((*table).get_array_length).read(),
         addr_of!((*table).get_object_array_element).read(),
         addr_of!((*table).delete_local_ref).read(),
         addr_of!((*table).call_boolean_method_a).read(),
         addr_of!((*table).call_int_method_a).read())
    };
    let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
    let element = element.ok_or(Error::MissingFunction("GetObjectArrayElement"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let call_bool = call_bool.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    let call_int = call_int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let len = unsafe { length(env.ptr.as_ptr(), devices.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    if !(0..=MAX_AUDIO_DEVICES).contains(&len) {
        return Err(Error::ArrayTooLarge);
    }
    let mut output = Vec::with_capacity(len as usize);
    for i in 0..len {
        let raw = unsafe { element(env.ptr.as_ptr(), devices.as_ptr(), i) };
        let value = env.owned_ref(raw, delete, "AudioDeviceInfo")?;
        let is_sink = unsafe { call_bool(env.ptr.as_ptr(), value.ptr.as_ptr(), sink.as_ptr(), ptr::null()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        // No input-device metadata, product name, address or identity.
        if is_sink == 0 {
            continue;
        }
        let kind = unsafe { call_int(env.ptr.as_ptr(), value.ptr.as_ptr(), category.as_ptr(), ptr::null()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        output.push(AudioOutputType(kind));
    }
    Ok(output)
}
