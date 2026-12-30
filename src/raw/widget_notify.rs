//! Notifications posted from any thread. Holds the application Context, never
//! the Activity.
use super::*;
use crate::{
    raw::android::MainThread,
    ui::services::{post, Notifier, Post},
};
use std::sync::Arc;

struct Poster(Global);
impl Poster {
    fn run<T>(&self, run: impl FnOnce(&Env<'_>, &MainThread<'_, '_>, Obj) -> Result<T>) -> Option<T> {
        let vm = VM.get()?;
        vm.with_attached_env(|env| {
            let context = self.0.local(env);
            // NotificationManager is callable from any thread.
            let result = context.and_then(|c| run(env, &MainThread::unchecked(env), c.0.ptr));
            result.map_err(|e| report(env, &e)).ok()
        })
        .ok()?
    }
}
impl Post for Poster {
    fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> bool {
        // SAFETY: the retained application Context lives as long as the process.
        self.run(|env, main, context| unsafe { post(env, main, context, id, channel, title, text) })
            .unwrap_or(false)
    }
    fn cancel(&self, id: i32) {
        // SAFETY: as above.
        self.run(|_, main, context| unsafe { main.cancel_notification(context, id) });
    }
}
impl Frame<'_, '_> {
    pub(super) fn poster(&self) -> Result<Notifier> {
        let vm = VM.get().ok_or(Error::NullVm)?;
        let app = self.j.object(
            self.activity,
            ACTIVITY,
            c"getApplicationContext",
            c"()Landroid/content/Context;",
        )?;
        Ok(Notifier(Some(Arc::new(Poster(vm.keep_instance(&LocalInstance(app))?)))))
    }
}
