//! Optional Android audio effects for an app-owned AAudio input session.
use super::{
    super::{Env, Error, JValue, OwnedRef},
    calls::method_id,
};
use crate::audio::{AudioError, AudioInputStream};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEffect {
    EchoCancellation,
    NoiseSuppression,
    AutomaticGain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEffectStatus {
    Enabled,
    Unavailable,
    Rejected(i32),
    NotEnabled,
}

struct Effect<'env, 'thread> {
    object: OwnedRef<'env, 'thread>,
    release: NonNull<c_void>,
}
impl Drop for Effect<'_, '_> {
    fn drop(&mut self) {
        let env = self.object.env;
        // Release even when an application exception is pending: AudioEffect
        // instances are a limited platform resource, and waiting for the
        // finalizer can make later `create` calls return null. The helper
        // saves and clears the pending exception, runs release(), clears
        // anything release() threw, then rethrows the original exception.
        let _ = env.with_preserved_drop_exception(|| {
            let Ok(table) = env.ready_table() else { return };
            // SAFETY: release()V was resolved on this exact live AudioEffect
            // class, and no exception is pending inside this closure.
            if let Some(call) = unsafe { addr_of!((*table).call_void_method_a).read() } {
                unsafe {
                    call(
                        env.ptr.as_ptr(),
                        self.object.ptr.as_ptr(),
                        self.release.as_ptr(),
                        ptr::null(),
                    )
                };
            }
        });
    }
}

/// Scope to one attached worker and JNI frame. Effects are released before
/// the stream closes. Never stack platform effects with an SDK's own DSP.
pub struct ProcessedVoiceInput<'env, 'thread> {
    effects: [Option<Effect<'env, 'thread>>; 3],
    input: AudioInputStream,
    env: &'env Env<'thread>,
}
impl<'env, 'thread> ProcessedVoiceInput<'env, 'thread> {
    /// Open a voice input with its own Android effect session. Requires the
    /// same permission/consent as `AudioInputStream::open`. This does not start it.
    pub fn open(env: &'env Env<'thread>, rate: u32) -> Result<Self, AudioError> {
        Ok(Self {
            effects: [None, None, None],
            input: AudioInputStream::open(rate, true)?,
            env,
        })
    }
    /// Enable one system effect, then read back actual state. Unavailable is
    /// normal on some devices. JNI errors preserve a pending exception.
    pub fn enable(&mut self, kind: VoiceEffect) -> Result<VoiceEffectStatus, Error> {
        let env = self.env;
        let (class_name, descriptor) = match kind {
            VoiceEffect::EchoCancellation => (
                c"android/media/audiofx/AcousticEchoCanceler",
                c"(I)Landroid/media/audiofx/AcousticEchoCanceler;",
            ),
            VoiceEffect::NoiseSuppression => (
                c"android/media/audiofx/NoiseSuppressor",
                c"(I)Landroid/media/audiofx/NoiseSuppressor;",
            ),
            VoiceEffect::AutomaticGain => (
                c"android/media/audiofx/AutomaticGainControl",
                c"(I)Landroid/media/audiofx/AutomaticGainControl;",
            ),
        };
        let class = env.find_class(class_name)?;
        let release = method_id(env, &class, c"release", c"()V", "AudioEffect.release")?;
        let set = method_id(
            env,
            &class,
            c"setEnabled",
            c"(Z)I",
            "AudioEffect.setEnabled",
        )?;
        let get = method_id(env, &class, c"getEnabled", c"()Z", "AudioEffect.getEnabled")?;
        let table = env.ready_table()?;
        // SAFETY: fixed JNI slots and descriptors, local class and effect
        // references in this frame. No arbitrary session id is accepted.
        unsafe {
            let call_int = addr_of!((*table).call_int_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            let call_bool = addr_of!((*table).call_boolean_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            let slot = &mut self.effects[kind as usize];
            if slot.is_none() {
                let resolve = addr_of!((*table).get_static_method_id)
                    .read()
                    .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
                let create = addr_of!((*table).call_static_object_method_a)
                    .read()
                    .ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
                let delete = addr_of!((*table).delete_local_ref)
                    .read()
                    .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
                let id = resolve(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    c"create".as_ptr(),
                    descriptor.as_ptr(),
                );
                let id = env.checked_pointer(id, "AudioEffect.create")?;
                let Some(session) = self.input.effect_session_id() else {
                    return Ok(VoiceEffectStatus::Unavailable);
                };
                let args = [JValue { int: session.get() }];
                let raw = create(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    id.as_ptr(),
                    args.as_ptr(),
                );
                if raw.is_null() && !env.exception_pending()? {
                    return Ok(VoiceEffectStatus::Unavailable);
                }
                *slot = Some(Effect {
                    object: env.owned_ref(raw, delete, "AudioEffect.create")?,
                    release,
                });
            }
            let receiver = slot
                .as_ref()
                .ok_or(Error::NullResult("AudioEffect"))?
                .object
                .ptr
                .as_ptr();
            let args = [JValue { boolean: 1 }];
            let result = call_int(env.ptr.as_ptr(), receiver, set.as_ptr(), args.as_ptr());
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            if result != 0 {
                return Ok(VoiceEffectStatus::Rejected(result));
            }
            let enabled = call_bool(env.ptr.as_ptr(), receiver, get.as_ptr(), ptr::null());
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            Ok(if enabled != 0 {
                VoiceEffectStatus::Enabled
            } else {
                VoiceEffectStatus::NotEnabled
            })
        }
    }
    pub fn start(&mut self) -> Result<(), AudioError> {
        self.input.start()
    }
    pub fn read<'a>(
        &mut self,
        pcm: &'a mut [i16],
        timeout: Duration,
    ) -> Result<&'a [i16], AudioError> {
        self.input.read(pcm, timeout)
    }
    pub fn xruns(&self) -> Option<u32> {
        self.input.xruns()
    }
    pub fn stop(&mut self) -> Result<(), AudioError> {
        self.input.stop()
    }
}
