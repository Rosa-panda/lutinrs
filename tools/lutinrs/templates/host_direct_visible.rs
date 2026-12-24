use core::mem::MaybeUninit;
use lutin_android_bridge::native::{
    ActivityEvent, ActivityWindow, NativeActivityContext, NativeActivityError, NativeActivityHandler,
    NativeWindow, PixelFormat, SurfaceEvent,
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
    if layout.format() != PixelFormat::Rgba8888 {
        return Err("unexpected first-frame pixel format".into());
    }
    let margin = layout.width() / 3;
    let stripe = margin..layout.width() - margin;
    let background = [0x19_u8, 0x26, 0x38, 0xff].map(MaybeUninit::new);
    let accent = [0xfb_u8, 0xb9, 0x5c, 0xff].map(MaybeUninit::new);
    for row in 0..layout.height() {
        let row = buffer.row_mut(row).ok_or("unexpected first-frame row geometry")?;
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = if stripe.contains(&x) { accent } else { background };
        }
    }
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
