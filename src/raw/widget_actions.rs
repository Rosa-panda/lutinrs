//! Android listeners owned by one screen, never by the application model.
use super::*;
use std::{cell::OnceCell,collections::{HashMap,HashSet}};
#[derive(Default)]
pub(super) struct Actions {
    pub(super) long:OnceCell<Global>,
    watcher:OnceCell<super::super::super::VmGlobalClass<'static,'static>>,
    editors:RefCell<HashMap<i32,Global>>,
    changed:RefCell<HashSet<i32>>,
}
impl Actions {
    pub(super) fn remove(&self,node:&Node){
        if node.on_edit {self.editors.borrow_mut().remove(&node.id); self.changed.borrow_mut().remove(&node.id);}
        for child in &node.children{self.remove(child);}
    }
    pub(super) fn reset(&self){self.editors.borrow_mut().clear();self.changed.borrow_mut().clear();}
    /// The program replaced this field's text (`Ui::set_text` or a declarative
    /// patch). A user edit still queued from before, for example an IME commit
    /// while paused, now describes text that is gone: delivering it would read
    /// the program's own text back as `App::edited`.
    pub(super) fn overwritten(&self,id:i32){self.changed.borrow_mut().remove(&id);}
    pub(super) fn deliver(&self,app:&mut dyn App,ui:&Ui)->Update {
        deliver_edit_ids(&self.changed, |id| {
            ui.read(id).map_or(Update::None, |s| app.edited(id,&s,ui))
        })
    }
}
// Ordinary text edits usually touch one field per wake. Recycle that
// small emptied set, without holding its RefCell across app callbacks.
const MAX_RECYCLED_EDIT_IDS: usize = 256;
fn deliver_edit_ids(changed: &RefCell<HashSet<i32>>, mut deliver: impl FnMut(i32) -> Update) -> Update {
    if changed.borrow().is_empty() { return Update::None; }
    let mut batch = changed.take();
    let mut update = Update::None;
    for id in batch.drain() {
        match deliver(id) {
            Update::Finish => { update = Update::Finish; break; }
            Update::Rebuild => update = Update::Rebuild,
            Update::None => {}
        }
    }
    // Dropping Drain after Finish discards the remainder, as the old
    // consuming iterator did. A re-entrant notification must stay queued.
    if batch.capacity() <= MAX_RECYCLED_EDIT_IDS {
        let mut pending = changed.borrow_mut();
        if pending.is_empty() && pending.capacity() < batch.capacity() {
            *pending = batch;
        }
    }
    update
}
impl Frame<'_, '_> {
    pub(super) fn bind_long(&self,view:Obj,enabled:bool)->Result<()> {
        let long=&self.screen.actions.long;
        if enabled && long.get().is_none(){
            let class=self.j.listener(self.activity,c"dev.lutinrs.ui.Hold","Landroid/view/View$OnLongClickListener;",crate::Method{name:"onLongClick",params:&["Landroid/view/View;"],ret:"Z"},NativeMethod::new(c"onLongClick",c"(Landroid/view/View;)Z",NonNull::new(hold as *mut c_void).unwrap()).ok_or(Error::InvalidClassName)?)?;
            let _=long.set(VM.get().ok_or(Error::NullVm)?.keep_instance(&unsafe{class.alloc_instance()?})?);
        }
        let listener=if enabled{Some(long.get().ok_or(Error::InvalidClassName)?.local(self.j.0)?)}else{None};
        self.j.void(view,VIEW,c"setOnLongClickListener",c"(Landroid/view/View$OnLongClickListener;)V",&[listener.as_ref().map_or_else(null,|l|obj(l.0.ptr))])?;
        self.j.void(view,VIEW,c"setLongClickable",c"(Z)V",&[flag(enabled)])
    }
    pub(super) fn bind_edit(&self,view:Obj,n:&Node)->Result<()> {
        let a=&self.screen.actions;
        let env=self.j.0;
        if let Some(previous)=a.editors.borrow_mut().remove(&n.id){
            self.j.void(view,TEXT,c"removeTextChangedListener",c"(Landroid/text/TextWatcher;)V",&[obj(previous.local(env)?.0.ptr)])?;
            a.changed.borrow_mut().remove(&n.id);
        }
        if !n.on_edit {return Ok(());}
        let vm=VM.get().ok_or(Error::NullVm)?;
        if a.watcher.get().is_none(){
            let args=&["Ljava/lang/CharSequence;","I","I","I"];
            let dex=crate::interface("Ldev/lutinrs/ui/Edits;","Landroid/text/TextWatcher;",&[
                crate::Method{name:"beforeTextChanged",params:args,ret:"V"},crate::Method{name:"onTextChanged",params:args,ret:"V"},crate::Method{name:"afterTextChanged",params:&["Landroid/text/Editable;"],ret:"V"}]).map_err(|_|Error::InvalidClassName)?;
            // SAFETY: stateless interface, exact native descriptors below.
            unsafe {
                let parent=env.activity_class_loader(self.activity)?;
                let class=env.load_embedded_dex_class(Some(parent.as_raw()),&dex,c"dev.lutinrs.ui.Edits")?;
                let method=|name,sig,code|NativeMethod::new(name,sig,NonNull::new(code).unwrap()).ok_or(Error::InvalidClassName);
                class.register_natives(&[method(c"beforeTextChanged",c"(Ljava/lang/CharSequence;III)V",ignore as *mut c_void)?,method(c"onTextChanged",c"(Ljava/lang/CharSequence;III)V",ignore as *mut c_void)?,method(c"afterTextChanged",c"(Landroid/text/Editable;)V",edited as *mut c_void)?])?;
                let _=a.watcher.set(vm.keep_class(&class)?);
            }
        }
        let class=a.watcher.get().ok_or(Error::InvalidClassName)?.local(env)?;
        let instance=unsafe{class.alloc_instance()?};
        self.j.void(view,TEXT,c"addTextChangedListener",c"(Landroid/text/TextWatcher;)V",&[obj(instance.0.ptr)])?;
        a.editors.borrow_mut().insert(n.id,vm.keep_instance(&instance)?);
        Ok(())
    }
}
extern "system" fn ignore(_:*mut c_void,_:*mut c_void,_:*mut c_void,_:i32,_:i32,_:i32){}
extern "system" fn edited(raw:*mut c_void,receiver:*mut c_void,_:*mut c_void){
    let _=std::panic::catch_unwind(||{
        let (Ok(env),Some(receiver))=(unsafe{Env::from_raw(raw)},NonNull::new(receiver))else{return};
        let result=SCREENS.with(|screens|->Result<()>{
            for screen in screens.borrow().iter().filter_map(Weak::upgrade){
                // All imperative writes and declarative patches happen within
                // an App callback. Ignore their synchronous TextWatcher echoes.
                // A real edit while paused (an IME commit after onPause, a
                // non-focused multi-window) is queued: the wake is deferred and
                // delivered on resume.
                if screen.app.try_borrow_mut().is_err(){continue;}
                for (&id,listener) in screen.actions.editors.borrow().iter(){
                    if unsafe{env.is_same_object(listener.local(&env)?.0.ptr,receiver)}? {
                        screen.actions.changed.borrow_mut().insert(id);
                        screen.wake.waker.wake();return Ok(());
                    }
                }
            }Ok(())
        });
        if let Err(e)=result{report(&env,&e);}
    });
}
extern "system" fn hold(raw:*mut c_void,receiver:*mut c_void,view:*mut c_void)->u8 {
    if let Some(view)=NonNull::new(view){dispatch(raw,receiver,Event::Long(view));}
    1
}

#[test]
fn edit_delivery_recycles_small_batches_without_losing_reentrant_ids() {
    let changed = RefCell::new(HashSet::new());
    let mut seen = Vec::new();
    changed.borrow_mut().extend([1, 1, 2]);
    assert_eq!(deliver_edit_ids(&changed, |id| {
        seen.push(id);
        changed.borrow_mut().insert(3);
        Update::Rebuild
    }), Update::Rebuild);
    seen.sort_unstable();
    assert_eq!(seen, [1, 2]);
    assert_eq!(*changed.borrow(), HashSet::from([3]));
    assert_eq!(deliver_edit_ids(&changed, |id| {
        assert_eq!(id, 3);
        Update::None
    }), Update::None);
    let capacity = changed.borrow().capacity();
    assert!(capacity > 0 && capacity <= MAX_RECYCLED_EDIT_IDS);
    changed.borrow_mut().extend([1, 2, 3]);
    let mut callbacks = 0;
    assert_eq!(deliver_edit_ids(&changed, |_| {
        callbacks += 1;
        Update::Finish
    }), Update::Finish);
    assert_eq!(callbacks, 1);
    assert!(changed.borrow().is_empty());
    assert_eq!(changed.borrow().capacity(), capacity);
    changed.borrow_mut().extend([4, 5]);
    assert_eq!(deliver_edit_ids(&changed, |_| {
        changed.borrow_mut().insert(42);
        Update::Finish
    }), Update::Finish);
    assert_eq!(*changed.borrow(), HashSet::from([42]));
    assert_eq!(deliver_edit_ids(&changed, |_| Update::None), Update::None);
    changed.borrow_mut().extend(0..1000);
    assert!(changed.borrow().capacity() > MAX_RECYCLED_EDIT_IDS);
    assert_eq!(deliver_edit_ids(&changed, |_| Update::None), Update::None);
    assert_eq!(changed.borrow().capacity(), 0);
}
