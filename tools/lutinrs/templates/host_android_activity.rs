use android_activity::{AndroidApp, MainEvent, PollEvent};
use lutin_android_bridge::raw::Vm;

fn submit_host(app: &AndroidApp) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: android-activity supplies the live VM and global Activity reference.
    let vm = unsafe { Vm::from_raw(app.vm_as_ptr()) }?;
    let activity = NonNull::new(app.activity_as_ptr()).ok_or("null NativeActivity reference")?;
    vm.with_attached_env(|env| submit(env, activity))?
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    initialize_logger();
    let mut done = false;
    let mut submitted = false;
    while !done {
        app.poll_events(None, |event| match event {
            PollEvent::Main(MainEvent::Resume { .. }) if !submitted => match submit_host(&app) {
                Ok(()) => submitted = true,
                Err(error) => log::error!("Could not submit bridge callback: {error:?}"),
            },
            PollEvent::Main(MainEvent::Destroy) => done = true,
            _ => {}
        });
    }
}
