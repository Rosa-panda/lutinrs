use lutin_android_bridge::native::{
    ActivityEvent, NativeActivityContext, NativeActivityError, NativeActivityHandler,
};
use lutin_android_bridge::rust_native_activity;

struct DirectConsumer {
    submitted: bool,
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
                // These JNI handles cannot outlive the live Android main callback.
                let env = context.env()?;
                submit(&env, context.activity()?)
            })();
            match result {
                Ok(()) => self.submitted = true,
                Err(error) => log::error!("Could not submit bridge callback: {error:?}"),
            }
        }
    }
}

rust_native_activity!(DirectConsumer);
