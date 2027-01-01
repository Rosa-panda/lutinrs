//! Notifications posted from any thread. Holds the application Context, never
//! the Activity.
use super::*;
use crate::{
    raw::android::MainThread,
    ui::{
        services::{post, NotificationManager, Post},
        UiError,
    },
};
use std::sync::Arc;

// An already-attached JNI caller may be unwinding a Java exception.
// Decline the operation before acquiring any local reference or using
// report(), which clears operation-owned exceptions. Do not take
// ownership of an exception that was already pending on entry.
fn when_jni_clean<T, E>(
    pending: std::result::Result<bool, E>,
    busy: T,
    run: impl FnOnce() -> T,
) -> T {
    match pending {
        Ok(false) => run(),
        _ => busy,
    }
}

struct Poster(Global);
impl Poster {
    fn run<T>(
        &self,
        run: impl FnOnce(&Env<'_>, &MainThread<'_, '_>, Obj) -> std::result::Result<T, UiError>,
    ) -> std::result::Result<T, UiError> {
        let vm = VM.get().ok_or(UiError::Jni(Error::NullVm))?;
        vm.with_attached_env(|env| {
            // The exception is the caller's: leave it in place.
            when_jni_clean(env.exception_pending(), Err(UiError::Jni(Error::PendingException)), || {
                let context = self.0.local(env).map_err(|e| UiError::from_android(env, e))?;
                // NotificationManager is callable from any thread.
                run(env, &MainThread::unchecked(env), context.0.ptr)
            })
        })
        .map_err(UiError::Jni)?
    }
}
impl Post for Poster {
    fn notify(&self, id: i32, channel: &str, title: &str, text: &str) -> std::result::Result<(), UiError> {
        // SAFETY: the retained application Context lives as long as the process.
        self.run(|env, main, context| unsafe { post(env, main, context, id, channel, title, text) })
    }
    fn cancel(&self, id: i32) {
        // SAFETY: as above.
        let result = self.run(|env, main, context| {
            unsafe { main.cancel_notification(context, id) }.map_err(|e| UiError::from_android(env, e))
        });
        if let Err(error) = result {
            if let Ok(message) = std::ffi::CString::new(format!("UI: cancel notification {id}: {error:?}")) {
                // SAFETY: NUL-terminated tag and message, Android's logging call.
                unsafe { __android_log_write(6, c"LutinRS".as_ptr(), message.as_ptr()) };
            }
        }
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
    assert_eq!(when_jni_clean(Ok::<_,()>(true),None,operation),None);
    assert_eq!(when_jni_clean(Err::<bool,_>(()),None,operation),None);
    assert_eq!(calls.get(),0);
    assert_eq!(when_jni_clean(Ok::<_,()>(false),None,operation),Some(42));
    assert_eq!(calls.get(),1);
    // An error originating in this clean-entry operation may still use
    // the existing operation-owned error/report path and return None.
    assert_eq!(when_jni_clean(Ok::<_,()>(false),None,|| {
        calls.set(calls.get()+1);
        None::<i32>
    }),None);
    assert_eq!(calls.get(),2);
}
