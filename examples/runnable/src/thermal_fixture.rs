//! Read-only thermal callback verification on the disposable CI emulator.
use core::ffi::c_void;
use lutin_android_bridge::native::{
    FdInterest, FdToken, NativeLooper, NativeThermalMonitor, NativeThermalStatus, PollEvent,
    ThermalNotifications,
};
use std::time::{Duration, Instant};

fn wait_status(
    looper: &mut NativeLooper, notifications: &mut ThermalNotifications,
    token: FdToken, wanted: NativeThermalStatus, after: u32,
) -> Result<u32, i32> {
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let wait = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(200));
        match looper.poll_once(wait).map_err(|_| 5)?.event {
            PollEvent::Ready { token: seen, events }
                if seen == token && events.readable() && !events.error() => {
                    if let Some(snapshot) = notifications.try_take_latest().map_err(|_| 6)? {
                        if snapshot.closed { return Err(7); }
                        if snapshot.status == Some(wanted) && snapshot.sequence > after {
                            return Ok(snapshot.sequence);
                        }
                    }
                }
            PollEvent::Woken | PollEvent::Timeout | PollEvent::Stale => {}
            _ => return Err(8),
        }
    }
    Err(9)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyThermalCallbackFixture(
    _: *mut c_void, _: *mut c_void, session: i32,
) -> i32 {
    if session <= 0 || !super::is_virtual_smoke_device() { return 1; }
    android_logger::init_once(android_logger::Config::default()
        .with_tag("lutinrs-demo").with_max_level(log::LevelFilter::Info));
    match std::thread::spawn(move || -> Result<(), i32> {
        let mut looper = NativeLooper::prepare().map_err(|_| 2)?;
        let (mut monitor, mut notifications) = NativeThermalMonitor::open_with_notifications().map_err(|_| 3)?;
        let fd = notifications.try_clone_poll_fd().map_err(|_| 4)?;
        let token = looper.register(fd, FdInterest::Read).map_err(|_| 4)?;
        let seed = wait_status(&mut looper, &mut notifications, token, NativeThermalStatus::None, 0)?;
        log::info!("LutinRS thermal CI session {session} seeded");
        let light = wait_status(&mut looper, &mut notifications, token, NativeThermalStatus::Light, seed)?;
        log::info!("LutinRS thermal CI session {session} delivered light");
        wait_status(&mut looper, &mut notifications, token, NativeThermalStatus::Moderate, light)?;
        monitor.stop().map_err(|_| 10)?;
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 11,
    }
}
