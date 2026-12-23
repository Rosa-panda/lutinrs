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
const MAX_PROFILES_PER_DEVICE: i32 = 64;
const MAX_PROFILES_TOTAL: usize = 256;
const MAX_PROFILE_VALUES: i32 = 128;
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

/// Framework AudioProfile for one connected output. Values in different
/// rows must never be combined to infer a supported output tuple.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOutputProfile {
    pub format: i32,
    pub encapsulation: i32,
    pub sample_rates_hz: Vec<i32>,
    pub position_masks: Vec<i32>,
    pub index_masks: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOutputProfiles {
    pub category: AudioOutputType,
    /// Platform enumeration, not a proof of route selection or AAudio support.
    pub profiles: Vec<AudioOutputProfile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioProfileChannels {
    PositionMask(i32),
    IndexMask(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioProfileRequest {
    pub format: i32,
    pub encapsulation: i32,
    pub sample_rate_hz: i32,
    pub channels: AudioProfileChannels,
}

impl AudioProfileRequest {
    /// Compare an explicit Rust PCM request to framework output advertisements.
    ///
    /// Does not open a stream or imply that AAudio can use this format without
    /// conversion, nor that a given device will be selected. This requires a
    /// positional output layout; a channel count alone cannot identify it.
    /// Returns `None` for default (zero) or unrepresentable sample rates.
    pub const fn for_pcm<T: crate::audio::PcmSample>(
        sample_rate_hz: u32,
        layout: crate::audio::OutputChannelLayout,
    ) -> Option<Self> {
        if sample_rate_hz == 0 || sample_rate_hz > i32::MAX as u32 {
            return None;
        }
        Some(Self {
            format: T::FRAMEWORK_ENCODING,
            encapsulation: 0, // AudioProfile.AUDIO_ENCAPSULATION_TYPE_NONE
            sample_rate_hz: sample_rate_hz as i32,
            channels: AudioProfileChannels::PositionMask(layout.framework_position_mask()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioProfileAssessment {
    /// All dimensions were present in one exact-format profile.
    AdvertisedTogether,
    /// There were no rows, or a matching row didn't enumerate all dimensions.
    NotFullyEnumerated,
    /// The selected output didn't advertise this tuple.
    NotAdvertised,
}

impl AudioOutputProfiles {
    pub fn assess(&self, request: AudioProfileRequest) -> AudioProfileAssessment {
        use AudioProfileAssessment::*;
        let mask = match request.channels {
            AudioProfileChannels::PositionMask(value) | AudioProfileChannels::IndexMask(value) => value,
        };
        if request.sample_rate_hz <= 0 || request.format <= 0 || mask == 0 {
            return NotAdvertised;
        }
        let mut unspecified = self.profiles.is_empty();
        for profile in &self.profiles {
            if profile.format != request.format || profile.encapsulation != request.encapsulation {
                continue;
            }
            let masks = match request.channels {
                AudioProfileChannels::PositionMask(_) => &profile.position_masks,
                AudioProfileChannels::IndexMask(_) => &profile.index_masks,
            };
            let rate_matches = profile.sample_rates_hz.contains(&request.sample_rate_hz);
            let mask_matches = masks.contains(&mask);
            if rate_matches && mask_matches {
                return AdvertisedTogether;
            }
            // An unenumerated dimension is unknown, never a wildcard match.
            let rate_unknown = !profile.sample_rates_hz.iter().any(|&value| value > 0);
            let mask_unknown = !masks.iter().any(|&value| value != 0);
            unspecified |= (rate_matches || rate_unknown) && (mask_matches || mask_unknown);
        }
        if unspecified { NotFullyEnumerated } else { NotAdvertised }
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
        // SAFETY: caller supplies its live app Context.
        let devices = unsafe { output_devices(self, context) }?;
        // SAFETY: exact array returned by the platform getDevices call.
        unsafe { decode_output_categories(self, devices.ptr) }
    }

    /// Read Android's correlated output profiles (API 31+). Returns None
    /// on older SDKs, not a claim that there are no devices. Empty lists
    /// are preserved and no device IDs, names, inputs, routes or audio
    /// samples are read. Actual stream/route participation still requires
    /// Android's normal runtime checks.
    /// # Safety
    /// Context must be this app's live Context in the current JNI frame.
    pub unsafe fn app_audio_output_profiles(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<Vec<AudioOutputProfiles>>, Error> {
        if self.android_api_level()? < 31 { return Ok(None) }
        // SAFETY: app-owned context and exact framework output flag.
        let devices = unsafe { output_devices(self, context) }?;
        let reader = OutputProfileReader::new(self)?;
        let mut remaining = MAX_PROFILES_TOTAL;
        // SAFETY: exact framework callback array, and typed output objects
        // do not leave this JNI frame. Only copied descriptive rows escape.
        unsafe {
            decode_output_devices(self, devices.ptr, |value, category| {
                reader.profiles(value, category, &mut remaining)
            })
        }.map(Some)
    }
}

unsafe fn output_devices<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<super::super::OwnedRef<'env, 'thread>, Error> {
        // SAFETY: caller supplies its live app Context.
        let manager = unsafe { audio_manager_from_context(env, context) }?;
        let class = env.find_class(MANAGER)?;
        let get_devices = method_id(
            env, &class, c"getDevices", c"(I)[Landroid/media/AudioDeviceInfo;",
            "AudioManager.getDevices",
        )?;
        let (call, delete) = object_calls(env)?;
        let flags = [JValue { int: GET_DEVICES_OUTPUTS }];
        // SAFETY: checked AudioManager receiver and exact public method.
        let raw = unsafe { call(env.ptr.as_ptr(), manager.0.ptr.as_ptr(), get_devices.as_ptr(), flags.as_ptr()) };
        env.owned_ref(raw, delete, "AudioManager.getDevices")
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
    // SAFETY: preserves the same verified output-only array contract.
    unsafe { decode_output_devices(env, devices, |_, category| Ok(category)) }
}

unsafe fn decode_output_devices<T>(
    env: &Env<'_>, devices: NonNull<c_void>,
    mut decode: impl FnMut(NonNull<c_void>, AudioOutputType) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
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
        output.push(decode(value.ptr, AudioOutputType(kind))?);
    }
    Ok(output)
}

/// Resolve profiles of one fresh communication output already checked by
/// the owning app session. Never inspect an input or expose a device ID.
pub(super) unsafe fn communication_output_profiles(
    env: &Env<'_>,
    device: NonNull<c_void>,
    category: i32,
) -> Result<Option<AudioOutputProfiles>, Error> {
    let reader = OutputProfileReader::new(env)?;
    // SAFETY: caller has an owned local ref, then we check exact class.
    if !unsafe { reader.device.is_instance(device) }? {
        return Err(Error::UnexpectedJavaType("communication AudioDeviceInfo"));
    }
    let sink = method_id(env, &reader.device, c"isSink", c"()Z", "AudioDeviceInfo.isSink")?;
    let table = env.ready_table()?;
    // SAFETY: exact BooleanMethodA JNI slot and exact checked class.
    let boolean = unsafe { addr_of!((*table).call_boolean_method_a).read() }
        .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    let is_sink = unsafe { boolean(env.ptr.as_ptr(), device.as_ptr(), sink.as_ptr(), ptr::null()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    if is_sink == 0 { return Ok(None); }
    let mut remaining = MAX_PROFILES_TOTAL;
    // SAFETY: verified live output instance with exact framework class.
    unsafe { reader.profiles(device, AudioOutputType(category), &mut remaining) }.map(Some)
}

struct OutputProfileReader<'env, 'thread> {
    env: &'env Env<'thread>,
    device: super::super::LocalClass<'env, 'thread>,
    list: super::super::LocalClass<'env, 'thread>,
    profile: super::super::LocalClass<'env, 'thread>,
    ints: super::super::LocalClass<'env, 'thread>,
    ids: [NonNull<c_void>; 8],
}
impl<'env, 'thread> OutputProfileReader<'env, 'thread> {
    fn new(env: &'env Env<'thread>) -> Result<Self, Error> {
        let device = env.find_class(DEVICE)?;
        let list = env.find_class(c"java/util/List")?;
        let profile = env.find_class(c"android/media/AudioProfile")?;
        let ints = env.find_class(c"[I")?;
        let ids = [
            method_id(env, &device, c"getAudioProfiles", c"()Ljava/util/List;", "AudioDeviceInfo.getAudioProfiles")?,
            method_id(env, &list, c"size", c"()I", "List.size")?,
            method_id(env, &list, c"get", c"(I)Ljava/lang/Object;", "List.get")?,
            method_id(env, &profile, c"getFormat", c"()I", "AudioProfile.getFormat")?,
            method_id(env, &profile, c"getEncapsulationType", c"()I", "AudioProfile.getEncapsulationType")?,
            method_id(env, &profile, c"getSampleRates", c"()[I", "AudioProfile.getSampleRates")?,
            method_id(env, &profile, c"getChannelMasks", c"()[I", "AudioProfile.getChannelMasks")?,
            method_id(env, &profile, c"getChannelIndexMasks", c"()[I", "AudioProfile.getChannelIndexMasks")?,
        ];
        Ok(Self { env, device, list, profile, ints, ids })
    }

    unsafe fn profiles(&self, device: NonNull<c_void>, category: AudioOutputType, remaining: &mut usize)
        -> Result<AudioOutputProfiles, Error>
    {
        let env = self.env;
        let [get_profiles, size, get, format, encapsulation, rates, positions, indexes] = self.ids;
        let (object, delete) = object_calls(env)?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI slots, checked before contacting the platform list.
        let (int, length, region) = unsafe { (
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).get_array_length).read(),
            addr_of!((*table).get_int_array_region).read(),
        ) };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let region = region.ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
        let native_env = env.ptr.as_ptr();
        // SAFETY: caller validated the device as an AudioDeviceInfo array element.
        let list = env.owned_ref(unsafe { object(native_env, device.as_ptr(), get_profiles.as_ptr(), ptr::null()) },
            delete, "AudioDeviceInfo.getAudioProfiles")?;
        // SAFETY: live JNI object reference; verify before using java.util.List methods.
        if !unsafe { self.list.is_instance(list.ptr) }? {
            return Err(Error::UnexpectedJavaType("AudioProfile List"));
        }
        let checked_int = |receiver: NonNull<c_void>, method: NonNull<c_void>| -> Result<i32, Error> {
            let value = unsafe { int(native_env, receiver.as_ptr(), method.as_ptr(), ptr::null()) };
            if env.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
        };
        let len = checked_int(list.ptr, size)?;
        if !(0..=MAX_PROFILES_PER_DEVICE).contains(&len) || len as usize > *remaining {
            return Err(Error::ArrayTooLarge);
        }
        *remaining -= len as usize;
        let checked_array = |receiver: NonNull<c_void>, method: NonNull<c_void>| -> Result<Vec<i32>, Error> {
            let array = env.owned_ref(unsafe { object(native_env, receiver.as_ptr(), method.as_ptr(), ptr::null()) },
                delete, "AudioProfile int array")?;
            if !unsafe { self.ints.is_instance(array.ptr) }? {
                return Err(Error::UnexpectedJavaType("AudioProfile int[]"));
            }
            let count = unsafe { length(native_env, array.ptr.as_ptr()) };
            if env.exception_pending()? { return Err(Error::PendingException); }
            if !(0..=MAX_PROFILE_VALUES).contains(&count) { return Err(Error::ArrayTooLarge); }
            let mut values = vec![0; count as usize];
            if count != 0 {
                // SAFETY: initialized output sized for the checked int[] range.
                unsafe { region(native_env, array.ptr.as_ptr(), 0, count, values.as_mut_ptr()) };
                if env.exception_pending()? { return Err(Error::PendingException); }
            }
            Ok(values)
        };
        let mut profiles = Vec::with_capacity(len as usize);
        for index in 0..len {
            let args = [JValue { int: index }];
            let item = env.owned_ref(unsafe { object(native_env, list.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) },
                delete, "AudioProfile List element")?;
            if !unsafe { self.profile.is_instance(item.ptr) }? {
                return Err(Error::UnexpectedJavaType("AudioProfile"));
            }
            profiles.push(AudioOutputProfile {
                format: checked_int(item.ptr, format)?,
                encapsulation: checked_int(item.ptr, encapsulation)?,
                sample_rates_hz: checked_array(item.ptr, rates)?,
                position_masks: checked_array(item.ptr, positions)?,
                index_masks: checked_array(item.ptr, indexes)?,
            });
        }
        Ok(AudioOutputProfiles { category, profiles })
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn profiles_never_cross_correlate_rows_or_position_and_index_masks() {
        let info = AudioOutputProfiles {
            category: AudioOutputType(2),
            profiles: vec![
                AudioOutputProfile { format: 2, encapsulation: 0, sample_rates_hz: vec![48_000],
                    position_masks: vec![12], index_masks: vec![] },
                AudioOutputProfile { format: 2, encapsulation: 0, sample_rates_hz: vec![44_100],
                    position_masks: vec![4], index_masks: vec![7] },
            ],
        };
        let request = AudioProfileRequest { format: 2, encapsulation: 0, sample_rate_hz: 48_000,
            channels: AudioProfileChannels::PositionMask(12) };
        assert_eq!(info.assess(request), AudioProfileAssessment::AdvertisedTogether);
        assert_eq!(info.assess(AudioProfileRequest { channels: AudioProfileChannels::PositionMask(4), ..request }),
            AudioProfileAssessment::NotAdvertised);
        assert_eq!(info.assess(AudioProfileRequest { channels: AudioProfileChannels::IndexMask(7), ..request }),
            AudioProfileAssessment::NotFullyEnumerated);
        assert_eq!(info.assess(AudioProfileRequest { encapsulation: 1, ..request }), AudioProfileAssessment::NotAdvertised);
    }
}

#[cfg(test)]
#[test]
fn pcm_request_uses_framework_encoding_and_position_bits() {
    use crate::audio::OutputChannelLayout::*;
    for (layout, expected) in [
        (Mono, 0x4),
        (Stereo, 0xc),
        (QuadBack, 0xcc),
        (Surround51Back, 0xfc),
        (Surround51Side, 0x183c),
        (Surround71, 0x18fc),
    ] {
        let int = AudioProfileRequest::for_pcm::<i16>(48_000, layout).unwrap();
        let float = AudioProfileRequest::for_pcm::<f32>(44_100, layout).unwrap();
        assert_eq!(
            (int.format, int.encapsulation, int.sample_rate_hz, int.channels),
            (2, 0, 48_000, AudioProfileChannels::PositionMask(expected)),
        );
        assert_eq!(
            (float.format, float.encapsulation, float.sample_rate_hz, float.channels),
            (4, 0, 44_100, AudioProfileChannels::PositionMask(expected)),
        );
    }
    assert!(AudioProfileRequest::for_pcm::<i16>(0, Stereo).is_none());
    assert!(AudioProfileRequest::for_pcm::<f32>(i32::MAX as u32 + 1, Stereo).is_none());
    let output = AudioOutputProfiles {
        category: AudioOutputType(2),
        profiles: vec![AudioOutputProfile {
            format: 2,
            encapsulation: 0,
            sample_rates_hz: vec![48_000],
            position_masks: vec![0x183c],
            index_masks: vec![0x3f],
        }],
    };
    let check = |layout| output.assess(AudioProfileRequest::for_pcm::<i16>(48_000, layout).unwrap());
    assert_eq!(check(Surround51Side), AudioProfileAssessment::AdvertisedTogether);
    assert_eq!(check(Surround51Back), AudioProfileAssessment::NotAdvertised);
    assert_eq!(
        output.assess(AudioProfileRequest::for_pcm::<f32>(48_000, Surround51Side).unwrap()),
        AudioProfileAssessment::NotAdvertised,
    );
}
