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

// Preserve the native getter's short-circuit order: cancellation actions
// need no pointer-count query, and a normal action must have one pointer.
fn invalid_pointer_event<E>(
    action: i32, position: (f32, f32),
    pointer_count: impl FnOnce() -> std::result::Result<i32, E>,
) -> std::result::Result<bool, E> {
    Ok(!matches!(action, 0..=2) || pointer_count()? != 1
        || !position.0.is_finite() || !position.1.is_finite())
}

// A malformed one-finger event retires the existing preview just like
// ACTION_CANCEL or a second finger. Never pass its nonfinite position to
// the app; the accepted DOWN position is a safe cancellation fallback.
fn retire_invalid_preview<E>(
    prior: Option<Start>, id: i32, pointer: bool, position: (f32, f32),
    release: impl FnOnce() -> std::result::Result<(), E>,
    cancel: impl FnOnce(f32, (f32, f32)) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    if let Some(start) = prior.filter(|s| s.id == id && pointer) {
        let position = if position.0.is_finite() && position.1.is_finite() {
            position
        } else {
            (start.x, start.y)
        };
        release()?;
        cancel(start.density, position)?;
    }
    Ok(())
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
    fn coordinate_on(&self, event: Obj, ty: &LocalClass<'_, '_>, name: &CStr) -> Result<f32> {
        let env = self.0;
        let method = method_id(env, ty, name, c"()F", "MotionEvent coordinate")?;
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
    // The App saw Down, so it always gets Cancel: the view's size is best
    // effort (0 when the view can no longer be found or read), and delivery
    // does not depend on that view still being the one mounted under the ID.
    pub(super) fn cancel_pointer(&self, env: &Env<'_>) -> Result<()> {
        let Some(start) = self.gesture.take().filter(|s| self.layout.pointer(s.id)) else {
            return Ok(());
        };
        let j = Jni(env);
        let activity = self.activity.local(env)?;
        let size = (|| -> Result<(f32, f32)> {
            let view = j.lookup(activity.0.ptr, start.id)?;
            let view_type = env.find_class(VIEW)?;
            Ok((
                j.integer_on(view.ptr, &view_type, c"getWidth")? as f32,
                j.integer_on(view.ptr, &view_type, c"getHeight")? as f32,
            ))
        })();
        let (width, height) = size.unwrap_or_else(|e| {
            report(env, &e);
            (0., 0.)
        });
        let point = crate::ui::Pointer {
            phase: crate::ui::PointerPhase::Cancel,
            x: start.x / start.density,
            y: start.y / start.density,
            width: width / start.density,
            height: height / start.density,
        };
        let frame = Frame {
            j,
            activity: activity.0.ptr,
            screen: self,
        };
        let ui = Ui(&frame);
        // Borrowed only while the App itself is running; there is nobody
        // else to tell then, as with every other event.
        let Ok(mut app) = self.app.try_borrow_mut() else {
            return Ok(());
        };
        match app.pointer(start.id, point, &ui) {
            Update::None => {}
            Update::Finish => ui.finish(),
            Update::Rebuild => frame.render(app.view())?,
        }
        drop(app);
        self.schedule(env)
    }
    fn track(&self, env: &Env<'_>, receiver: Obj, view: Obj, event: Obj) -> Result<()> {
        let j = Jni(env);
        // Both callback arguments are live framework instances. Retain the
        // two classes in this callback only; no JNI class survives an event.
        let motion_type = env.find_class(MOTION)?;
        let action = j.integer_on(event, &motion_type, c"getActionMasked")?;
        let prior = self.gesture.take();
        let view_type = env.find_class(VIEW)?;
        let id = j.integer_on(view, &view_type, c"getId")?;
        let pointer=self.layout.pointer(id);
        let (x, y) = (j.coordinate_on(event, &motion_type, c"getX")?, j.coordinate_on(event, &motion_type, c"getY")?);
        let emit_at=|phase,density:f32,(x,y):(f32,f32)|->Result<()> {
            let pointer=crate::ui::Pointer{phase,x:x/density,y:y/density,width:j.integer_on(view,&view_type,c"getWidth")? as f32/density,height:j.integer_on(view,&view_type,c"getHeight")? as f32/density};
            deliver(env,receiver,Event::Pointer(view,pointer))
        };
        let emit=|phase,density|emit_at(phase,density,(x,y));
        let capture=|disallow:bool|->Result<()> {
            let parent=j.object(view,VIEW,c"getParent",c"()Landroid/view/ViewParent;")?;
            j.void(parent.ptr,c"android/view/ViewParent",c"requestDisallowInterceptTouchEvent",c"(Z)V",&[flag(disallow)])
        };
        use crate::ui::PointerPhase::*;
        // Any second finger, CANCEL, malformed event or interrupted gesture
        // invalidates this stream. A later UP must not trigger a click.
        if invalid_pointer_event(action, (x,y), || j.integer_on(event, &motion_type, c"getPointerCount"))? {
            // `prior` was taken above: no later UP can finish this gesture.
            return retire_invalid_preview(prior,id,pointer,(x,y),
                || capture(false), |density, position| emit_at(Cancel,density,position));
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
                // Hand a vertical start to an enclosing scroller, but only
                // when one can actually scroll; otherwise (a full-screen pad,
                // a vertical slider) the stroke stays with the pointer node.
                if dy.abs()>dx.abs() && yields_vertical(&j,view).unwrap_or_else(|e|{report(env,&e);true}) {
                    capture(false)?;return emit(Cancel,start.density);
                }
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
            let w = j.integer_on(view, &view_type, c"getWidth")?;
            let h = j.integer_on(view, &view_type, c"getHeight")?;
            if w > 0 && h > 0 {
                deliver(
                    env,
                    receiver,
                    Event::Drag(view, dx / w as f32, dy / h as f32),
                )?;
            }
        } else {
            // Use the framework click path, including accessibility feedback.
            let mid = method_id(env, &view_type, c"performClick", c"()Z", "View.performClick")?;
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
// Whether a View above `view` can scroll vertically in either direction now.
// The window's root parent is not a View, which ends the walk.
fn yields_vertical(j: &Jni<'_, '_>, view: Obj) -> Result<bool> {
    let view_type = j.0.find_class(VIEW)?;
    let mut parent = j.object(view, VIEW, c"getParent", c"()Landroid/view/ViewParent;")?;
    // Deeper than any real hierarchy (Android warns past a few dozen levels).
    for _ in 0..256 {
        // SAFETY: a live local reference returned by getParent.
        if !unsafe { view_type.is_instance(parent.ptr) }? {
            return Ok(false);
        }
        for direction in [-1, 1] {
            if j.bool_arg(parent.ptr, VIEW, c"canScrollVertically", c"(I)Z", int(direction))? {
                return Ok(true);
            }
        }
        parent = j.object(parent.ptr, VIEW, c"getParent", c"()Landroid/view/ViewParent;")?;
    }
    Ok(true)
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

#[cfg(test)]
#[test]
fn invalid_pointer_preview_releases_before_finite_cancel_once() {
    use std::cell::RefCell;
    let start = Start { id: 7, x: 3., y: 5., moved: true, threshold: 4., density: 2. };
    let run = |prior, id, pointer, position, release_fails| {
        let log = RefCell::new(Vec::new());
        let result = retire_invalid_preview(prior, id, pointer, position, || {
            log.borrow_mut().push((0, 0., (0., 0.)));
            if release_fails { Err("release") } else { Ok(()) }
        }, |density, position| {
            log.borrow_mut().push((1, density, position));
            Ok(())
        });
        (result, log.into_inner())
    };
    for position in [(f32::NAN, 12.), (12., f32::INFINITY), (f32::NEG_INFINITY, f32::NAN)] {
        assert_eq!(run(Some(start), 7, true, position, false),
            (Ok(()), vec![(0, 0., (0., 0.)), (1, 2., (3., 5.))]));
    }
    assert_eq!(run(Some(start), 7, true, (8., 9.), false),
        (Ok(()), vec![(0, 0., (0., 0.)), (1, 2., (8., 9.))]));
    assert_eq!(run(Some(start), 7, true, (8., 9.), true),
        (Err("release"), vec![(0, 0., (0., 0.))]));
    assert_eq!(run(Some(start), 8, true, (f32::NAN, 2.), false), (Ok(()), vec![]));
    assert_eq!(run(Some(start), 7, false, (f32::NAN, 2.), false), (Ok(()), vec![]));
    assert_eq!(run(None, 7, true, (f32::NAN, 2.), false), (Ok(()), vec![]));
    // Screen::track takes the gesture before dispatch. Repeated malformed
    // events retain no active preview to cancel, and cannot later click.
    let gesture = std::cell::Cell::new(Some(start));
    assert_eq!(run(gesture.take(), 7, true, (f32::NAN, 2.), false).1.len(), 2);
    assert_eq!(run(gesture.take(), 7, true, (f32::NAN, 2.), false).1.len(), 0);
}

#[cfg(test)]
#[test]
fn malformed_pointer_event_is_invalid_without_changing_normal_actions() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    for action in [-1, 3, 5, 6, 8] {
        assert_eq!(invalid_pointer_event(action, (4., 5.), || {
            calls.set(calls.get()+1); Ok::<_, ()>(1)
        }), Ok(true));
    }
    assert_eq!(calls.get(), 0);
    for action in 0..=2 {
        for count in [0, 1, 2] {
            for position in [(4., 5.), (f32::NAN, 5.), (4., f32::INFINITY)] {
                let old_finite = count == 1 && position.0.is_finite() && position.1.is_finite();
                assert_eq!(invalid_pointer_event(action, position, || Ok::<_, ()>(count)), Ok(!old_finite));
            }
        }
    }
    assert_eq!(invalid_pointer_event(2, (f32::NAN, 5.), || Err::<i32,_>("native error")), Err("native error"));
}
