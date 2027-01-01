//! Explicit app-owned audio focus without communication mode or routing.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    intent::new_key,
    calls::method_id, communication_audio::{make, mutate, object},
    FocusChange, FocusDecision, MainThread,
};
use core::{ffi::{c_void, CStr}, ptr::{addr_of, NonNull}, sync::atomic::{AtomicUsize, Ordering}};

static GENERATION: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum AppFocusGain {
    Gain = 1,
    Transient = 2,
    TransientMayDuck = 3,
    TransientExclusive = 4,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum AppFocusUsage {
    Media = 1,
    VoiceCommunication = 2,
    Game = 14,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum AppFocusContent {
    Unknown = 0,
    Speech = 1,
    Music = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppFocusOptions {
    pub gain: AppFocusGain,
    pub usage: AppFocusUsage,
    pub content: AppFocusContent,
    pub accept_delayed_gain: bool,
    pub pause_when_ducked: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppFocusCallbackToken(usize);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppFocusState {
    Prepared,
    Granted,
    Delayed,
    Suspended,
    Duck,
    CleanupRequired,
    Closed,
}
impl AppFocusState {
    fn accepts_callback(self) -> bool {
        matches!(self, Self::Granted | Self::Delayed | Self::Suspended | Self::Duck)
    }
    fn on_callback(self, change: FocusChange) -> Self {
        match change {
            FocusChange::Gain => Self::Granted,
            FocusChange::Loss => Self::CleanupRequired,
            FocusChange::LossTransient => Self::Suspended,
            FocusChange::LossCanDuck => Self::Duck,
            FocusChange::Unknown(_) => Self::Suspended,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AppFocusError {
    Bridge(Error),
    GenerationExhausted,
    RequestAlreadyAttempted,
    WrongOrInactiveCallback,
    AbandonRejected(i32),
    OutputUnavailable,
}
impl From<Error> for AppFocusError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for AppFocusError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
            Self::GenerationExhausted => f.write_str("app audio focus generations exhausted"),
            Self::RequestAlreadyAttempted => f.write_str("audio focus request is one-shot"),
            Self::WrongOrInactiveCallback => f.write_str("audio focus callback is inactive or does not own this request"),
            Self::AbandonRejected(code) => write!(f, "Android did not abandon this focus request ({code})"),
            Self::OutputUnavailable => f.write_str("app audio focus cannot attach this output"),
        }
    }
}
impl std::error::Error for AppFocusError {}

/// Old name of [`AudioFocusRequest`].
#[deprecated(note = "renamed to AudioFocusRequest")]
pub type AppAudioFocusRequest<'owner, 'vm> = AudioFocusRequest<'owner, 'vm>;

/// Exact app-owned AudioFocusRequest, independent of Android mode and routes.
#[must_use = "explicitly abandon this app's focus request"]
#[doc(alias = "android.media.AudioFocusRequest")]
#[doc(alias = "AppAudioFocusRequest")]
pub struct AudioFocusRequest<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    manager: VmGlobalInstance<'owner, 'vm>,
    request: VmGlobalInstance<'owner, 'vm>,
    listener: VmGlobalInstance<'owner, 'vm>,
    token: AppFocusCallbackToken,
    state: AppFocusState,
    #[cfg(target_os = "android")]
    output: crate::audio::SessionRenderGate,
}

impl MainThread<'_, '_> {
    /// Construct one focus-only request. Always `Some` on supported devices.
    /// This does not request focus, set mode, route, or play audio.
    ///
    /// # Safety
    /// Context is app-owned and live in this frame. The listener must be
    /// this app's exact OnAudioFocusChangeListener. Do not reuse it in a
    /// separate outstanding AudioManager request; Android keys requests by
    /// listener. The app must choose when its foreground feature may start.
    pub unsafe fn prepare_app_audio_focus<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        context: NonNull<c_void>,
        listener: &LocalInstance<'_, '_>,
        options: AppFocusOptions,
    ) -> Result<Option<AudioFocusRequest<'owner, 'vm>>, AppFocusError> {
        let env = self.env();
        vm.check_env(env)?;
        if listener.0.env.ptr != env.ptr {
            return Err(Error::WrongVm.into());
        }
        let listener_class = env.find_class(c"android/media/AudioManager$OnAudioFocusChangeListener")?;
        let actual = NonNull::new(listener.as_raw()).ok_or(Error::NullResult("app audio focus listener"))?;
        if !unsafe { listener_class.is_instance(actual) }? {
            return Err(AppFocusError::WrongOrInactiveCallback);
        }
        let token = GENERATION.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .map(|old| AppFocusCallbackToken(old + 1)).map_err(|_| AppFocusError::GenerationExhausted)?;
        let context_class = env.find_class(c"android/content/Context")?;
        let service = method_id(env, &context_class, c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;", "audio focus service")?;
        let audio = new_key(env, "audio")?;
        let manager = unsafe { object(env, context, service, &[JValue { object: audio.ptr.as_ptr() }], "audio service") }?;

        let attrs_class = env.find_class(c"android/media/AudioAttributes$Builder")?;
        let attrs = unsafe { make(env, &attrs_class, c"()V", &[]) }?;
        let attrs = unsafe { mutate(env, attrs, &attrs_class, c"setUsage",
            c"(I)Landroid/media/AudioAttributes$Builder;", &[JValue { int: options.usage as i32 }]) }?;
        let attrs = unsafe { mutate(env, attrs, &attrs_class, c"setContentType",
            c"(I)Landroid/media/AudioAttributes$Builder;", &[JValue { int: options.content as i32 }]) }?;
        let build = method_id(env, &attrs_class, c"build", c"()Landroid/media/AudioAttributes;", "audio attributes")?;
        let attrs = unsafe { object(env, attrs.ptr, build, &[], "audio attributes") }?;

        let request_class = env.find_class(c"android/media/AudioFocusRequest$Builder")?;
        let request = unsafe { make(env, &request_class, c"(I)V", &[JValue { int: options.gain as i32 }]) }?;
        let request = unsafe { mutate(env, request, &request_class, c"setAudioAttributes",
            c"(Landroid/media/AudioAttributes;)Landroid/media/AudioFocusRequest$Builder;",
            &[JValue { object: attrs.ptr.as_ptr() }]) }?;
        let request = unsafe { mutate(env, request, &request_class, c"setWillPauseWhenDucked",
            c"(Z)Landroid/media/AudioFocusRequest$Builder;", &[JValue { boolean: u8::from(options.pause_when_ducked) }]) }?;
        let request = unsafe { mutate(env, request, &request_class, c"setAcceptsDelayedFocusGain",
            c"(Z)Landroid/media/AudioFocusRequest$Builder;", &[JValue { boolean: u8::from(options.accept_delayed_gain) }]) }?;
        let handler = env.app_main_handler()?;
        let request = unsafe { mutate(env, request, &request_class, c"setOnAudioFocusChangeListener",
            c"(Landroid/media/AudioManager$OnAudioFocusChangeListener;Landroid/os/Handler;)Landroid/media/AudioFocusRequest$Builder;",
            &[JValue { object: listener.as_raw() }, JValue { object: handler.as_raw() }]) }?;
        let build = method_id(env, &request_class, c"build", c"()Landroid/media/AudioFocusRequest;", "audio focus request")?;
        let request = unsafe { object(env, request.ptr, build, &[], "audio focus request") }?;
        Ok(Some(AudioFocusRequest {
            vm,
            manager: vm.keep_instance(&LocalInstance(manager))?,
            request: vm.keep_instance(&LocalInstance(request))?,
            listener: vm.keep_instance(listener)?,
            token,
            state: AppFocusState::Prepared,
            #[cfg(target_os = "android")]
            output: crate::audio::SessionRenderGate::default(),
        }))
    }
}

impl AudioFocusRequest<'_, '_> {
    pub const fn state(&self) -> AppFocusState { self.state }
    /// Capture when installing the app's listener, not after another request.
    pub const fn callback_token(&self) -> AppFocusCallbackToken { self.token }

    /// Attach this app's own AAudio gate while its callback stays suspended.
    /// This never starts a stream. The lease retires it on permanent focus
    /// loss or abandon, including a failed Android cleanup.
    #[cfg(target_os = "android")]
    pub fn attach_owned_output(
        &mut self, main: &MainThread<'_, '_>, control: crate::audio::AudioRenderControl,
    ) -> Result<(), AppFocusError> {
        self.vm.check_env(main.env())?;
        if matches!(self.state, AppFocusState::CleanupRequired | AppFocusState::Closed)
            || !self.output.attach(control)
        {
            return Err(AppFocusError::OutputUnavailable);
        }
        Ok(())
    }

    /// Admit fresh PCM only after focus grant and explicit application arm.
    /// The real-time callback must acknowledge the new era before readiness.
    #[cfg(target_os = "android")]
    pub fn arm_owned_output(&mut self, main: &MainThread<'_, '_>)
        -> Result<crate::audio::AppOutputPermit, AppFocusError>
    {
        self.vm.check_env(main.env())?;
        Ok(self.output.arm(self.state == AppFocusState::Granted))
    }

    #[cfg(target_os = "android")]
    pub fn owned_output_ready(&self) -> bool {
        self.state == AppFocusState::Granted && self.output.ready()
    }

    /// Explicitly close the PCM gate without setting a route or abandoning focus.
    #[cfg(target_os = "android")]
    pub fn suspend_owned_output(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppFocusError> {
        self.vm.check_env(main.env())?;
        self.output.suspend();
        Ok(())
    }

    /// Explicitly ask Android for focus once. Android 15+ may require the
    /// top app or a foreground service. Even failure can leave local
    /// AudioManager registration; abandon the exact request to clean it up.
    pub fn request(&mut self, main: &MainThread<'_, '_>) -> Result<FocusDecision, AppFocusError> {
        let env = main.env();
        self.vm.check_env(env)?;
        if self.state != AppFocusState::Prepared {
            return Err(AppFocusError::RequestAlreadyAttempted);
        }
        self.state = AppFocusState::CleanupRequired;
        let code = self.focus_call(env, c"requestAudioFocus")?;
        Ok(match code {
            1 => { self.state = AppFocusState::Granted; FocusDecision::Granted }
            2 => { self.state = AppFocusState::Delayed; FocusDecision::Delayed }
            0 => FocusDecision::Denied,
            other => FocusDecision::Unknown(other),
        })
    }

    /// Accept only a live callback from the original listener and token.
    /// It updates local eligibility, not the system mode or media engine.
    ///
    /// # Safety
    /// receiver is the live exact JNI listener of this callback; token was
    /// saved when the application installed that listener.
    pub unsafe fn observe(
        &mut self, main: &MainThread<'_, '_>, token: AppFocusCallbackToken,
        receiver: NonNull<c_void>, change: i32,
    ) -> Result<FocusChange, AppFocusError> {
        let env = main.env();
        self.vm.check_env(env)?;
        if token != self.token || !self.state.accepts_callback() {
            return Err(AppFocusError::WrongOrInactiveCallback);
        }
        let listener = self.listener.local(env)?;
        let expected = NonNull::new(listener.as_raw()).ok_or(Error::NullResult("app audio focus listener"))?;
        if !unsafe { env.is_same_object(expected, receiver) }? {
            return Err(AppFocusError::WrongOrInactiveCallback);
        }
        let change = FocusChange::from(change);
        self.state = self.state.on_callback(change);
        #[cfg(target_os = "android")]
        self.output.on_focus_notice(change);
        Ok(change)
    }

    /// Explicitly remove this exact focus request only. A rejected cleanup
    /// retains the resources for retry and keeps callback eligibility closed.
    pub fn abandon(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppFocusError> {
        self.abandon_on_env(main.env())
    }

    fn abandon_on_env(&mut self, env: &Env<'_>) -> Result<(), AppFocusError> {
        self.vm.check_env(env)?;
        #[cfg(target_os = "android")]
        self.output.retire();
        if matches!(self.state, AppFocusState::Prepared | AppFocusState::Closed) {
            self.state = AppFocusState::Closed;
            return Ok(());
        }
        self.state = AppFocusState::CleanupRequired;
        let status = self.focus_call(env, c"abandonAudioFocusRequest")?;
        if status != 1 {
            return Err(AppFocusError::AbandonRejected(status));
        }
        self.state = AppFocusState::Closed;
        Ok(())
    }

    fn focus_call(&self, env: &Env<'_>, name: &CStr) -> Result<i32, Error> {
        let class = env.find_class(c"android/media/AudioManager")?;
        let method = method_id(env, &class, name, c"(Landroid/media/AudioFocusRequest;)I", "app audio focus request")?;
        let manager = self.manager.local(env)?;
        let request = self.request.local(env)?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [JValue { object: request.as_raw() }];
        let code = unsafe { call(env.ptr.as_ptr(), manager.as_raw(), method.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? { Err(Error::PendingException) } else { Ok(code) }
    }
}

impl Drop for AudioFocusRequest<'_, '_> {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        self.output.retire();
        // Explicit abandon is the reporting path. Best effort for an
        // unexpectedly dropped active request, with no mode/route changes.
        if !matches!(self.state, AppFocusState::Prepared | AppFocusState::Closed) {
            let vm = self.vm;
            let _ = vm.with_attached_env(|env| self.abandon_on_env(env));
        }
    }
}
