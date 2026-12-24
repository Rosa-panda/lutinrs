use lutin_android_bridge::native::{
    ActivityEvent, ActivityWindow, NativeActivityContext, NativeActivityError, NativeActivityHandler,
    NativeWindow, PixelFormat, PixelRect, SurfaceEvent,
};
use lutin_android_bridge::rust_native_activity;

struct DirectConsumer {
    submitted: bool,
}

fn post_visible_frame(
    window: &ActivityWindow<'_>,
    event: SurfaceEvent,
) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: this reference comes from the live frame of our own Activity.
    // No NativeWindow or locked buffer escapes this synchronous callback.
    let mut window = unsafe { NativeWindow::retain_raw(window.as_raw()) };
    if event == SurfaceEvent::Created {
        window.set_buffers_geometry(0, 0, Some(PixelFormat::Rgba8888))?;
    }
    let mut buffer = window.lock()?;
    let layout = buffer.layout();
    let width = i32::try_from(layout.width())?;
    let height = i32::try_from(layout.height())?;
    let margin = width / 3;
    let stripe = PixelRect::new(margin, 0, width - margin, height)
        .ok_or("unexpected first-frame rectangle")?;
    buffer.fill_rgba8888_redraw([0x19, 0x26, 0x38, 0xff])?;
    buffer.fill_rgba8888_region(stripe, [0xfb, 0xb9, 0x5c, 0xff])?;
    buffer.post()?;
    log::info!(
        "Native first-frame submitted surface={event:?} width={} height={}",
        layout.width(),
        layout.height()
    );
    Ok(())
}

impl NativeActivityHandler for DirectConsumer {
    fn create(
        _context: &NativeActivityContext<'_>,
        _saved_state: &[u8],
    ) -> Result<Self, NativeActivityError> {
        initialize_logger();
        Ok(Self { submitted: false })
    }

    fn event(&mut self, context: &NativeActivityContext<'_>, event: ActivityEvent<'_>) {
        if matches!(event, ActivityEvent::Resume) && !self.submitted {
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let env = context.env()?;
                submit(&env, context.activity()?)
            })();
            match result {
                Ok(()) => self.submitted = true,
                Err(error) => log::error!("Could not submit bridge callback: {error:?}"),
            }
        }
        if let ActivityEvent::Surface(
            event @ (SurfaceEvent::Created | SurfaceEvent::Resized | SurfaceEvent::RedrawNeeded),
            window,
        ) = event {
            if let Err(error) = post_visible_frame(&window, event) {
                log::error!("Native first-frame failed: {error}");
            }
        }
    }
}

rust_native_activity!(DirectConsumer);
