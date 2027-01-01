//! Notifications posted from any thread. Holds the application Context, never
//! the Activity.
use super::*;
use crate::{
    raw::android::MainThread,
    ui::services::{post, NotificationManager, Post},
};
use std::sync::Arc;

// An already-attached JNI caller may be unwinding a Java exception.
// Decline the operation before acquiring any local reference or using
// report(), which clears operation-owned exceptions. Do not take
// ownership of an exception that was already pending on entry.
fn when_jni_clean<T, E>(
    pending: std::result::Result<bool, E>,
    run: impl FnOnce() -> Option<T>,
) -> Option<T> {
    match pending {
        Ok(false) => run(),
        _ => None,
    }
}

struct Poster(Global);
impl Poster {
    fn run<T>(&self, run: impl FnOnce(&Env<'_>, &MainThread<'_, '_>, Obj) -> Result<T>) -> Option<T> {
        let vm = VM.get()?;
        vm.with_attached_env(|env| {
            when_jni_clean(env.exception_pending(), || {
                let context = self.0.local(env);
                // NotificationManager is callable from any thread.
                let result = context.and_then(|c| run(env, &MainThread::unchecked(env), c.0.ptr));
                result.map_err(|e| report(env, &e)).ok()
            })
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
    pub(super) fn poster(&self) -> Result<NotificationManager> {
        let vm = VM.get().ok_or(Error::NullVm)?;
        let app = self.j.object(
            self.activity,
            ACTIVITY,
            c"getApplicationContext",
            c"()Landroid/content/Context;",
        )?;
        Ok(NotificationManager(Some(Arc::new(Poster(vm.keep_instance(&LocalInstance(app))?)))))
    }
}

#[cfg(test)]
#[test]
fn notifier_never_enters_the_report_path_with_a_preexisting_exception() {
    use std::cell::Cell;
    let calls=Cell::new(0);
    let operation=|| {
        calls.set(calls.get()+1);
        Some(42)
    };
    assert_eq!(when_jni_clean(Ok::<_,()>(true),operation),None);
    assert_eq!(when_jni_clean(Err::<bool,_>(()),operation),None);
    assert_eq!(calls.get(),0);
    assert_eq!(when_jni_clean(Ok::<_,()>(false),operation),Some(42));
    assert_eq!(calls.get(),1);
    // An error originating in this clean-entry operation may still use
    // the existing operation-owned error/report path and return None.
    assert_eq!(when_jni_clean(Ok::<_,()>(false),|| {
        calls.set(calls.get()+1);
        None::<i32>
    }),None);
    assert_eq!(calls.get(),2);
}
