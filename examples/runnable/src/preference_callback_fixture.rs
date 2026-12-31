//! Foreground ART fixture for one disposable app-private preferences file.
use core::{cell::{Cell, RefCell}, ffi::c_void, ptr::{self, NonNull}};
use std::sync::OnceLock;
use lutin_android_bridge::raw::{Env, Vm, android::{AppPreferenceChange, AppPreferenceSubscription}};

static FIXTURE_VM: OnceLock<Vm<'static>> = OnceLock::new();
const WORKER_PREFS: &str = "lutinrs-ci-worker-preference-listener";

struct WorkerFixture {
    subscription: AppPreferenceSubscription<'static, 'static>,
    raw_calls: Cell<u32>,
    admitted: Cell<u32>,
    rejected: Cell<u32>,
    malformed: Cell<bool>,
}

thread_local! {
    static LIVE: Cell<*const AppPreferenceSubscription<'static, 'static>> = const { Cell::new(ptr::null()) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
    static EVENTS: Cell<u32> = const { Cell::new(0) };
    static WORKER: RefCell<Option<WorkerFixture>> = const { RefCell::new(None) };
}
struct ClearGate;
impl Drop for ClearGate {
    fn drop(&mut self) { LIVE.with(|slot| slot.set(ptr::null())); }
}

unsafe extern "system" fn changed(raw: *mut c_void, receiver: *mut c_void, source: *mut c_void, key: *mut c_void) {
    let (Ok(env), Some(receiver), Some(source)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(receiver), NonNull::new(source),
    ) else { return; };
    let Ok(Some(main)) = env.android_main_thread() else { return; };
    if WORKER.with(|slot| {
        let slot = slot.borrow();
        let Some(state) = slot.as_ref() else { return false; };
        state.raw_calls.set(state.raw_calls.get() + 1);
        let mut scratch = [0x1234; 24];
        let key = NonNull::new(key);
        // SAFETY: exact arguments of the live Rust-generated listener.
        let disposition = match unsafe { state.subscription.read_change(&main, receiver, source, key, &mut scratch) } {
            Ok(AppPreferenceChange::Key(units)) if "worker-active".encode_utf16().eq(units.iter().copied()) => 1,
            Ok(AppPreferenceChange::Unrelated) => 2,
            _ => 0,
        };
        match disposition {
            1 => state.admitted.set(state.admitted.get() + 1),
            2 if scratch == [0x1234; 24] => state.rejected.set(state.rejected.get() + 1),
            _ => state.malformed.set(true),
        }
        true
    }) { return; }
    CALLS.with(|counter| counter.set(counter.get() + 1));
    LIVE.with(|slot| {
        // SAFETY: verify registers this immutable scope pointer only for
        // the synchronous main-thread editors and clears it before reuse.
        let Some(subscription) = (unsafe { slot.get().as_ref() }) else { return; };
        let key = NonNull::new(key);
        let mut scratch = [0x1234; 6];
        if unsafe { subscription.read_change(&main, source, source, key, &mut scratch) }
            != Ok(AppPreferenceChange::Unrelated)
            || unsafe { subscription.read_change(&main, receiver, receiver, key, &mut scratch) }
            != Ok(AppPreferenceChange::Unrelated)
            || scratch != [0x1234; 6]
        {
            return;
        }
        let (bit, used) = match unsafe { subscription.read_change(&main, receiver, source, key, &mut scratch) } {
            Ok(AppPreferenceChange::Key(&[0x754c, 0xd83e, 0xdd80])) => (1, 3),
            Ok(AppPreferenceChange::Key(&[])) => (2, 0),
            Ok(AppPreferenceChange::KeyTooLong { required_utf16_units: 8 }) => (4, 0),
            Ok(AppPreferenceChange::Cleared) => (8, 0),
            _ => return,
        };
        if scratch[used..].iter().any(|&unit| unit != 0x1234) { return; }
        EVENTS.with(|bits| bits.set(bits.get() | bit));
    });
}

fn verify(env: &Env<'_>, activity: NonNull<c_void>) -> Result<(), Box<dyn std::error::Error>> {
    let main = env.android_main_thread()?.ok_or("not Android main thread")?;
    let vm = env.java_vm()?;
    let loader = unsafe { env.activity_class_loader(activity) }?;
    let class = unsafe { env.bind_preferences_listener_class(
        Some(loader.as_raw()), "Ldev/lutinrs/runnable/OwnPreferencesListener;",
        include_bytes!(concat!(env!("OUT_DIR"), "/preferences-listener.dex")),
        changed,
    ) }?;
    const OWN: &str = "lutinrs-ci-private-preference-listener";
    const OTHER: &str = "lutinrs-ci-other-private-preference-listener";
    let prefs = unsafe { env.app_preferences(activity, OWN) }?;
    let unrelated = unsafe { env.app_preferences(activity, OTHER) }?;
    for p in [&prefs, &unrelated] {
        let mut reset = p.edit()?;
        reset.clear()?;
        reset.apply()?;
    }
    // Android 11 (API 30) added the null-key notification for clear() (for
    // apps targeting 30+, as this fixture APK does). Older releases report
    // only the three put calls (bits 1, 2 and 4).
    let (calls, events) = if env.android_api_level()? >= 30 { (4, 15) } else { (3, 7) };
    let mut subscription = unsafe { main.prepare_preference_listener(&vm, activity, OWN, &class) }?;
    CALLS.with(|n| n.set(0));
    EVENTS.with(|bits| bits.set(0));
    subscription.activate(&main)?;
    {
        let _scope = ClearGate;
        LIVE.with(|slot| {
            let borrowed: *const AppPreferenceSubscription<'_, '_> = &subscription;
            slot.set(borrowed.cast::<AppPreferenceSubscription<'static, 'static>>());
        });
        let mut other = unrelated.edit()?;
        other.put_int("not observed", 1)?;
        other.apply()?;
        for key in ["界🦀", "", "too-long"] {
            let mut edit = prefs.edit()?;
            edit.put_int(key, 1)?;
            edit.apply()?;
        }
        let mut clear = prefs.edit()?;
        clear.clear()?;
        clear.apply()?;
        if CALLS.with(Cell::get) != calls || EVENTS.with(Cell::get) != events {
            return Err("private preference key/clear callback mismatch".into());
        }
    }
    subscription.close(&main)?;
    subscription.close(&main)?;
    let mut edit = prefs.edit()?;
    edit.put_int("after close", 1)?;
    edit.apply()?;
    if CALLS.with(Cell::get) != calls { return Err("preference listener stayed registered".into()); }
    for p in [&prefs, &unrelated] {
        let mut reset = p.edit()?;
        reset.clear()?;
        reset.apply()?;
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyPrivatePreferenceListener(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    match verify(&env, activity) {
        Ok(()) => 0,
        Err(error) => {
            log::error!("SharedPreferences listener fixture: {error}");
            2
        }
    }
}

fn worker_listener_phase(
    env: &Env<'_>, activity: NonNull<c_void>, stage: i32,
) -> Result<(), Box<dyn std::error::Error>> {
    let main = env.android_main_thread()?.ok_or("expected main-thread phase")?;
    match stage {
        0 => {
            let current = env.java_vm()?;
            // SAFETY: Android's single ART VM outlives all fixture calls in
            // this disposable process; no JavaVM ownership or destruction.
            let candidate: Vm<'static> = unsafe { Vm::from_raw(current.as_raw()) }?;
            let _ = FIXTURE_VM.set(candidate);
            let vm = FIXTURE_VM.get().ok_or("missing Android VM")?;
            if vm.as_raw() != current.as_raw() { return Err("fixture VM changed".into()); }
            let prefs = unsafe { env.app_preferences(activity, WORKER_PREFS) }?;
            let mut reset = prefs.edit()?;
            reset.clear()?;
            reset.apply()?;
            let loader = unsafe { env.activity_class_loader(activity) }?;
            let class = unsafe { env.bind_preferences_listener_class(
                Some(loader.as_raw()), "Ldev/lutinrs/runnable/OwnPreferencesListener;",
                include_bytes!(concat!(env!("OUT_DIR"), "/preferences-listener.dex")), changed,
            ) }?;
            let mut sub = unsafe { main.prepare_preference_listener(vm, activity, WORKER_PREFS, &class) }?;
            sub.activate(&main)?;
            WORKER.with(|slot| -> Result<(), Box<dyn std::error::Error>> {
                let mut current = slot.borrow_mut();
                if current.is_some() { return Err("fixture listener already installed".into()); }
                *current = Some(WorkerFixture {
                    subscription: sub, raw_calls: Cell::new(0), admitted: Cell::new(0),
                    rejected: Cell::new(0), malformed: Cell::new(false),
                });
                Ok(())
            })
        }
        1..=3 => WORKER.with(|slot| -> Result<(), Box<dyn std::error::Error>> {
            let mut current = slot.borrow_mut();
            let state = current.as_mut().ok_or("fixture listener not installed")?;
            let (calls, rejected) = if stage == 3 { (2, 1) } else { (1, 0) };
            if state.raw_calls.get() != calls || state.admitted.get() != 1
                || state.rejected.get() != rejected || state.malformed.get()
            {
                return Err(format!("worker preference phase {stage}: raw {}, admitted {}, fenced {}, malformed {}",
                    state.raw_calls.get(), state.admitted.get(), state.rejected.get(), state.malformed.get()).into());
            }
            if stage == 2 { state.subscription.close(&main)?; }
            Ok(())
        }),
        4 => {
            let state = WORKER.with(|slot| slot.borrow_mut().take());
            if let Some(mut state) = state { state.subscription.close(&main)?; }
            let prefs = unsafe { env.app_preferences(activity, WORKER_PREFS) }?;
            let mut reset = prefs.edit()?;
            reset.clear()?;
            reset.apply()?;
            Ok(())
        }
        _ => Err("unknown worker preference phase".into()),
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_workerPreferenceListenerPhase(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, stage: i32,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    match worker_listener_phase(&env, activity, stage) {
        Ok(()) => 0,
        Err(error) => {
            log::error!("worker preference listener fixture: {error}");
            2
        }
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_commitWorkerPreference(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, stage: i32,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    if !matches!(env.android_main_thread(), Ok(None)) { return 2; }
    let key = match stage {
        1 => "worker-active",
        2 => "worker-queued",
        3 => "worker-after-close",
        _ => return 3,
    };
    let Ok(prefs) = (unsafe { env.app_preferences(activity, WORKER_PREFS) }) else { return 4; };
    let Ok(mut editor) = prefs.edit() else { return 5; };
    if editor.put_int(key, stage).is_err() { return 6; }
    if matches!(editor.commit(), Ok(true)) { 0 } else { 7 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyBoundedPreferenceString(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, wrong_type: u8,
) -> i32 {
    use lutin_android_bridge::raw::{Error, android::PreferenceStringRead};
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    let Ok(prefs) = (unsafe { env.app_preferences(activity, "lutinrs-ci-preference-string") }) else { return 2; };
    let mut scratch = [0x9876; 6];
    if wrong_type != 0 {
        if !matches!(prefs.string_utf16_into("integer", &mut scratch), Err(Error::PendingException))
            || scratch != [0x9876; 6]
        {
            return 3;
        }
        // Leave the original Java ClassCastException pending across JNI.
        return 0;
    }
    if prefs.string_utf16_into("missing", &mut scratch) != Ok(PreferenceStringRead::Missing)
        || prefs.string_utf16_into("value", &mut scratch[..2])
            != Ok(PreferenceStringRead::TooLong { required_utf16_units: 3 })
        || prefs.string_utf16_into("empty", &mut scratch[..0]) != Ok(PreferenceStringRead::Value(&[]))
        || scratch != [0x9876; 6]
    {
        return 4;
    }
    if prefs.string_utf16_into("value", &mut scratch)
            != Ok(PreferenceStringRead::Value(&[0x754c, 0xd83e, 0xdd80]))
        || scratch[3..] != [0x9876; 3]
    {
        return 5;
    }
    0
}
