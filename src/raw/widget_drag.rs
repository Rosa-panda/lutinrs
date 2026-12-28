//! One-finger drag on opt-in clickable nodes. Leave normal widgets alone.
use super::*;
const MOTION: &CStr = c"android/view/MotionEvent";

#[derive(Clone, Copy)]
pub(super) struct Start {
    id: i32,
    x: f32,
    y: f32,
    moved: bool,
    threshold: f32,
}
impl Jni<'_, '_> {
    pub(super) fn integer(&self, receiver: Obj, class: &CStr, name: &CStr) -> Result<i32> {
        let env = self.0;
        let ty = env.find_class(class)?;
        let method = method_id(env, &ty, name, c"()I", "UI integer getter")?;
        let table = env.ready_table()?;
        // SAFETY: zero-arg integer getter on the matching callback argument.
        let n = unsafe {
            let call = addr_of!((*table).call_int_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            call(
                env.ptr.as_ptr(),
                receiver.as_ptr(),
                method.as_ptr(),
                ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(n)
    }
    fn coordinate(&self, event: Obj, name: &CStr) -> Result<f32> {
        let env = self.0;
        let ty = env.find_class(MOTION)?;
        let method = method_id(env, &ty, name, c"()F", "MotionEvent coordinate")?;
        let table = env.ready_table()?;
        // SAFETY: MotionEvent.getX/getY for pointer zero, no index argument.
        let value = unsafe {
            let call = addr_of!((*table).call_float_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallFloatMethodA"))?;
            call(
                env.ptr.as_ptr(),
                event.as_ptr(),
                method.as_ptr(),
                ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(value)
    }
}
impl Screen {
    pub(super) fn drag_listener(&self, env: &Env<'_>, activity: Obj) -> Result<()> {
        if self.touch.borrow().is_some() {
            return Ok(());
        }
        let class = Jni(env).listener(
            activity,
            c"dev.lutinrs.ui.Drag",
            "Landroid/view/View$OnTouchListener;",
            crate::Method {
                name: "onTouch",
                params: &["Landroid/view/View;", "Landroid/view/MotionEvent;"],
                ret: "Z",
            },
            NativeMethod::new(
                c"onTouch",
                c"(Landroid/view/View;Landroid/view/MotionEvent;)Z",
                NonNull::new(touch as *mut c_void).unwrap(),
            )
            .ok_or(Error::InvalidClassName)?,
        )?;
        // SAFETY: generated stateless native listener with no constructor.
        let instance = unsafe { class.alloc_instance() }?;
        self.touch.replace(Some(
            VM.get().ok_or(Error::NullVm)?.keep_instance(&instance)?,
        ));
        Ok(())
    }
    fn track(&self, env: &Env<'_>, receiver: Obj, view: Obj, event: Obj) -> Result<()> {
        let j = Jni(env);
        let action = j.integer(event, MOTION, c"getActionMasked")?;
        let prior = self.gesture.take();
        // Any second finger, CANCEL, malformed event or interrupted gesture
        // invalidates this stream. A later UP must not trigger a click.
        if !matches!(action, 0..=2) || j.integer(event, MOTION, c"getPointerCount")? != 1 {
            return Ok(());
        }
        let id = j.integer(view, VIEW, c"getId")?;
        let (x, y) = (j.coordinate(event, c"getX")?, j.coordinate(event, c"getY")?);
        if !x.is_finite() || !y.is_finite() {
            return Ok(());
        }
        if action == 0 {
            let activity = self.activity.local(env)?;
            let config = j.static_object(
                c"android/view/ViewConfiguration",
                c"get",
                c"(Landroid/content/Context;)Landroid/view/ViewConfiguration;",
                &[obj(activity.0.ptr)],
            )?;
            let threshold = j
                .integer(
                    config.ptr,
                    c"android/view/ViewConfiguration",
                    c"getScaledTouchSlop",
                )?
                .max(1) as f32;
            self.gesture.set(Some(Start {
                id,
                x,
                y,
                threshold,
                moved: false,
            }));
            return Ok(());
        }
        let Some(mut start) = prior.filter(|s| s.id == id) else {
            return Ok(());
        };
        let (dx, dy) = (x - start.x, y - start.y);
        start.moved |= dx.hypot(dy) > start.threshold;
        if action == 2 {
            self.gesture.set(Some(start));
            return Ok(());
        }
        if start.moved {
            let w = j.integer(view, VIEW, c"getWidth")?;
            let h = j.integer(view, VIEW, c"getHeight")?;
            if w > 0 && h > 0 {
                deliver(
                    env,
                    receiver,
                    Event::Drag(view, dx / w as f32, dy / h as f32),
                )?;
            }
        } else {
            // Use the framework click path, including accessibility feedback.
            let ty = env.find_class(VIEW)?;
            let mid = method_id(env, &ty, c"performClick", c"()Z", "View.performClick")?;
            let table = env.ready_table()?;
            unsafe {
                let call = addr_of!((*table).call_boolean_method_a)
                    .read()
                    .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
                call(env.ptr.as_ptr(), view.as_ptr(), mid.as_ptr(), ptr::null());
            }
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(())
    }
}
extern "system" fn touch(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    event: *mut c_void,
) -> u8 {
    std::panic::catch_unwind(|| {
        // SAFETY: exact native OnTouchListener callback, all handles local.
        let (Ok(env), Some(receiver), Some(view), Some(event)) = (
            unsafe { Env::from_raw(raw) },
            NonNull::new(receiver),
            NonNull::new(view),
            NonNull::new(event),
        ) else {
            return 0;
        };
        let list = SCREENS.with(|s| {
            s.borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        });
        for screen in list {
            if screen.resumed.get() && screen.is_touch_receiver(&env, receiver).unwrap_or(false) {
                if let Err(e) = screen.track(&env, receiver, view, event) {
                    screen.gesture.set(None);
                    report(&env, &e)
                }
                return 1;
            }
        }
        0
    })
    .unwrap_or(0)
}
impl Screen {
    pub(super) fn is_touch_receiver(&self, env: &Env<'_>, receiver: Obj) -> Result<bool> {
        let listener = self.touch.borrow();
        let Some(listener) = listener.as_ref() else {
            return Ok(false);
        };
        unsafe { env.is_same_object(listener.local(env)?.0.ptr, receiver) }
    }
}
