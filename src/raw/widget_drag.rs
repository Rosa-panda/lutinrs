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
    density:f32,
}
impl Jni<'_, '_> {
    pub(super) fn integer(&self, receiver: Obj, class: &CStr, name: &CStr) -> Result<i32> {
        let ty = self.0.find_class(class)?;
        self.integer_on(receiver, &ty, name)
    }
    // Use the already-held class only with a matching live receiver.
    pub(super) fn integer_on(&self, receiver: Obj, ty: &LocalClass<'_, '_>, name: &CStr) -> Result<i32> {
        let env = self.0;
        let method = method_id(env, ty, name, c"()I", "UI integer getter")?;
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
    // Android can pause or reconfigure the Activity without delivering the
    // final MOVE/UP. End a pointer preview before its view loses the listener.
    pub(super) fn cancel_pointer(&self, env: &Env<'_>) -> Result<()> {
        let Some(start) = self.gesture.take().filter(|s| self.layout.pointer(s.id)) else {
            return Ok(());
        };
        let listener = self.touch.borrow().as_ref().map(|g| g.local(env)).transpose()?;
        let Some(listener) = listener else { return Ok(()) };
        let j = Jni(env);
        let activity = self.activity.local(env)?;
        let view = j.lookup(activity.0.ptr, start.id)?;
        let point = crate::ui::Pointer {
            phase: crate::ui::PointerPhase::Cancel,
            x: start.x / start.density,
            y: start.y / start.density,
            width: j.integer(view.ptr, VIEW, c"getWidth")? as f32 / start.density,
            height: j.integer(view.ptr, VIEW, c"getHeight")? as f32 / start.density,
        };
        deliver(env, listener.0.ptr, Event::Pointer(view.ptr, point))
    }
    fn track(&self, env: &Env<'_>, receiver: Obj, view: Obj, event: Obj) -> Result<()> {
        let j = Jni(env);
        let action = j.integer(event, MOTION, c"getActionMasked")?;
        let prior = self.gesture.take();
        let id = j.integer(view, VIEW, c"getId")?;
        let pointer=self.layout.pointer(id);
        let (x, y) = (j.coordinate(event, c"getX")?, j.coordinate(event, c"getY")?);
        let emit=|phase,density:f32|->Result<()> {
            let pointer=crate::ui::Pointer{phase,x:x/density,y:y/density,width:j.integer(view,VIEW,c"getWidth")? as f32/density,height:j.integer(view,VIEW,c"getHeight")? as f32/density};
            deliver(env,receiver,Event::Pointer(view,pointer))
        };
        let capture=|disallow:bool|->Result<()> {
            let parent=j.object(view,VIEW,c"getParent",c"()Landroid/view/ViewParent;")?;
            j.void(parent.ptr,c"android/view/ViewParent",c"requestDisallowInterceptTouchEvent",c"(Z)V",&[flag(disallow)])
        };
        use crate::ui::PointerPhase::*;
        // Any second finger, CANCEL, malformed event or interrupted gesture
        // invalidates this stream. A later UP must not trigger a click.
        if !matches!(action, 0..=2) || j.integer(event, MOTION, c"getPointerCount")? != 1 {
            if let Some(start)=prior.filter(|s|s.id==id && pointer){capture(false)?;emit(Cancel,start.density)?;}
            return Ok(());
        }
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
            let density=unsafe{env.app_resource_metrics(activity.0.ptr)}?.density;
            self.gesture.set(Some(Start {
                density,
                id,
                x,
                y,
                threshold,
                moved: false,
            }));
            if pointer {capture(true)?;emit(Down,density)?;}
            return Ok(());
        }
        let Some(mut start) = prior.filter(|s| s.id == id) else {
            return Ok(());
        };
        let (dx, dy) = (x - start.x, y - start.y);
        if pointer {
            if action==1 {capture(false)?; return emit(Up,start.density);}
            if !start.moved && dx.hypot(dy)>start.threshold {
                if dy.abs()>dx.abs(){capture(false)?;return emit(Cancel,start.density);}
                start.moved=true;
            }
            self.gesture.set(Some(start));return emit(Move,start.density);
        }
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
