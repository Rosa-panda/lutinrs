//! Foreground ART fixture for one disposable app-private preferences file.
use core::{cell::Cell, ffi::c_void, ptr::{self, NonNull}};
use lutin_android_bridge::raw::{Env, android::{AppPreferenceChange, AppPreferenceSubscription}};

thread_local! {
    static LIVE: Cell<*const AppPreferenceSubscription<'static, 'static>> = const { Cell::new(ptr::null()) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
    static EVENTS: Cell<u32> = const { Cell::new(0) };
}
struct ClearGate;
impl Drop for ClearGate {
    fn drop(&mut self) { LIVE.with(|slot| slot.set(ptr::null())); }
}

unsafe extern "system" fn changed(raw: *mut c_void, receiver: *mut c_void, source: *mut c_void, key: *mut c_void) {
    CALLS.with(|counter| counter.set(counter.get() + 1));
    let (Ok(env), Some(receiver), Some(source)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(receiver), NonNull::new(source),
    ) else { return; };
    let Ok(Some(main)) = env.android_main_thread() else { return; };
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
        if CALLS.with(Cell::get) != 4 || EVENTS.with(Cell::get) != 15 {
            return Err("private preference key/clear callback mismatch".into());
        }
    }
    subscription.close(&main)?;
    subscription.close(&main)?;
    let mut edit = prefs.edit()?;
    edit.put_int("after close", 1)?;
    edit.apply()?;
    if CALLS.with(Cell::get) != 4 { return Err("preference listener stayed registered".into()); }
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
