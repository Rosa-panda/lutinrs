//! The Android side of `ui::Waker`: one Runnable per Activity, posted to its
//! main-thread Handler from any thread.
use super::*;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc};

pub(super) struct Wake {
    runnable: Arc<Global>,
    pub(super) waker: crate::task::Waker,
    /// Set on destroy: workers may outlive the Activity.
    closed: Arc<AtomicBool>,
    /// Arrived while paused, delivered on resume.
    pub(super) missed: Cell<bool>,
}
impl Wake {
    pub(super) fn new(env: &Env<'_>, activity: Obj, vm: &'static Vm<'static>) -> Result<Self> {
        let class = Jni(env).listener(
            activity,
            c"dev.lutinrs.ui.Wake",
            "Ljava/lang/Runnable;",
            crate::Method {
                name: "run",
                params: &[],
                ret: "V",
            },
            NativeMethod::new(c"run", c"()V", NonNull::new(wake as *mut c_void).unwrap())
                .ok_or(Error::InvalidClassName)?,
        )?;
        // SAFETY: a stateless generated listener needs no Java constructor.
        let runnable = Arc::new(vm.keep_instance(&unsafe { class.alloc_instance() }?)?);
        let handler = env.app_main_handler()?.retain(vm)?;
        let closed = Arc::new(AtomicBool::new(false));
        let (target, stopped) = (runnable.clone(), closed.clone());
        let waker = crate::task::Waker::new(Box::new(move |delay| {
            if stopped.load(Ordering::Acquire) {
                return false;
            }
            vm.with_attached_env(|env| {
                let post = || -> Result<bool> {
                    let handler = handler.local(env)?;
                    let target = target.local(env)?;
                    // SAFETY: the generated class implements Runnable.
                    unsafe { handler.post_delayed(&target, delay) }
                };
                post().unwrap_or_else(|e| {
                    report(env, &e);
                    false
                })
            })
            .unwrap_or(false)
        }));
        Ok(Self {
            runnable,
            waker,
            closed,
            missed: Cell::new(false),
        })
    }
    pub(super) fn is(&self, env: &Env<'_>, receiver: Obj) -> Result<bool> {
        // SAFETY: both references are live in this callback's JNI frame.
        unsafe { env.is_same_object(self.runnable.local(env)?.0.ptr, receiver) }
    }
    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
    /// Android runs the Runnable even while paused. Note it for `resume`.
    pub(super) fn defer(&self) {
        self.missed.set(true);
    }
    pub(super) fn resume(&self) {
        if self.missed.replace(false) {
            self.waker.begin_delivery();
            self.waker.wake();
        }
    }
}
extern "system" fn wake(env: *mut c_void, receiver: *mut c_void) {
    dispatch(env, receiver, Event::Wake)
}
