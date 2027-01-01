//! The adapter is an ordinary BaseAdapter (including its DataSetObservable).
//! Only visible rows cross JNI. No Java object or allocation per logical item.
use super::super::super::{GlobalRefKind, VmGlobalClass};
use super::*;
use super::super::widget_row_layout::RowLayout;
use super::super::widget_list_count::update_list_count;
const LIST: &CStr = c"android/widget/ListView";
const ADAPTER: &CStr = c"android/widget/BaseAdapter";
const ITEMS: &CStr = c"android/widget/AdapterView";
const GROUP: &CStr = c"android/view/ViewGroup";

struct Classes {
    adapter: VmGlobalClass<'static, 'static>,
    tap: Global,
    hold: Global,
    scroll: Global,
    layout: Global,
}
#[derive(Default)]
pub(super) struct Lists {
    classes: std::cell::OnceCell<Classes>,
    current: RefCell<Vec<Rc<List>>>,
    /// Lists removed from the page, so that a late getCount/getView on their
    /// adapter still gets the count its ListView last saw. Bounded; rows dropped.
    retired: RefCell<Vec<Rc<List>>>,
}
struct List {
    id: i32,
    view: Global,
    adapter: Global,
    count: Cell<i32>,
    at_end: Cell<bool>,
    row_layout: RowLayout,
    jump: Cell<Option<u32>>,
    height: i32,
    density: f32,
    // Only accept convertView after matching its identity and layout. The
    // bound also handles a ListView discarding scrap on repeated resizes.
    rows: RefCell<std::collections::VecDeque<Row>>,
}
/// A row view this adapter built, the node it shows, and the nested lists
/// that building it installed (retired with the row).
type Row = (Global, Node, Vec<Rc<List>>);
fn vm() -> Result<&'static Vm<'static>> {
    VM.get().ok_or(Error::InvalidClassName)
}
fn keep(view: &OwnedRef<'_, '_>) -> Result<Global> {
    vm()?
        .keep_reference(view, GlobalRefKind::Strong)
        .map(VmGlobalInstance)
}
fn same(env: &Env<'_>, global: &Global, value: Obj) -> Result<bool> {
    // SAFETY: value is a live View or listener passed to this JNI callback.
    unsafe { global.same_live_object(env, value) }
}
fn native(
    name: &'static CStr,
    sig: &'static CStr,
    code: *mut c_void,
) -> Result<NativeMethod<'static>> {
    NativeMethod::new(
        name,
        sig,
        NonNull::new(code).ok_or(Error::InvalidClassName)?,
    )
    .ok_or(Error::InvalidClassName)
}
impl Classes {
    fn create(j: &Jni<'_, '_>, activity: Obj) -> Result<Self> {
        let vm = vm()?;
        let methods = [
            crate::Method {
                name: "getCount",
                params: &[],
                ret: "I",
            },
            crate::Method {
                name: "getItem",
                params: &["I"],
                ret: "Ljava/lang/Object;",
            },
            crate::Method {
                name: "getItemId",
                params: &["I"],
                ret: "J",
            },
            crate::Method {
                name: "getView",
                params: &["I", "Landroid/view/View;", "Landroid/view/ViewGroup;"],
                ret: "Landroid/view/View;",
            },
        ];
        let dex = crate::dex::registered_subclass(
            "Ldev/lutinrs/ui/Rows;",
            "Landroid/widget/BaseAdapter;",
            &methods,
        );
        // SAFETY: generated class has exactly these virtual natives and a
        // constructor invoking BaseAdapter.<init>; never use AllocObject here.
        let adapter = unsafe {
            let parent = j.0.activity_class_loader(activity)?;
            let class =
                j.0.load_embedded_dex_class(Some(parent.as_raw()), &dex, c"dev.lutinrs.ui.Rows")?;
            class.register_natives(&[
                native(c"getCount", c"()I", count as *mut c_void)?,
                native(c"getItem", c"(I)Ljava/lang/Object;", item as *mut c_void)?,
                native(c"getItemId", c"(I)J", item_id as *mut c_void)?,
                native(
                    c"getView",
                    c"(ILandroid/view/View;Landroid/view/ViewGroup;)Landroid/view/View;",
                    row as *mut c_void,
                )?,
            ])?;
            vm.keep_class(&class)?
        };
        let params = &[
            "Landroid/widget/AdapterView;",
            "Landroid/view/View;",
            "I",
            "J",
        ];
        let tap = j.listener(
            activity,
            c"dev.lutinrs.ui.ItemTap",
            "Landroid/widget/AdapterView$OnItemClickListener;",
            crate::Method {
                name: "onItemClick",
                params,
                ret: "V",
            },
            native(
                c"onItemClick",
                c"(Landroid/widget/AdapterView;Landroid/view/View;IJ)V",
                tap as *mut c_void,
            )?,
        )?;
        let hold = j.listener(
            activity,
            c"dev.lutinrs.ui.ItemHold",
            "Landroid/widget/AdapterView$OnItemLongClickListener;",
            crate::Method {
                name: "onItemLongClick",
                params,
                ret: "Z",
            },
            native(
                c"onItemLongClick",
                c"(Landroid/widget/AdapterView;Landroid/view/View;IJ)Z",
                hold as *mut c_void,
            )?,
        )?;
        let tap = vm.keep_instance(&unsafe { tap.alloc_instance()? })?;
        let hold = vm.keep_instance(&unsafe { hold.alloc_instance()? })?;
        let scroll = j.listener(
            activity,
            c"dev.lutinrs.ui.Scroll",
            "Landroid/view/View$OnScrollChangeListener;",
            crate::Method {
                name: "onScrollChange",
                params: &["Landroid/view/View;", "I", "I", "I", "I"],
                ret: "V",
            },
            native(
                c"onScrollChange",
                c"(Landroid/view/View;IIII)V",
                scrolled as *mut c_void,
            )?,
        )?;
        let scroll = vm.keep_instance(&unsafe { scroll.alloc_instance()? })?;
        let layout = j.listener(
            activity,
            c"dev.lutinrs.ui.ListLayout",
            "Landroid/view/View$OnLayoutChangeListener;",
            crate::Method {
                name: "onLayoutChange",
                params: &[
                    "Landroid/view/View;",
                    "I",
                    "I",
                    "I",
                    "I",
                    "I",
                    "I",
                    "I",
                    "I",
                ],
                ret: "V",
            },
            native(
                c"onLayoutChange",
                c"(Landroid/view/View;IIIIIIII)V",
                laid_out as *mut c_void,
            )?,
        )?;
        let layout = vm.keep_instance(&unsafe { layout.alloc_instance()? })?;
        Ok(Self {
            adapter,
            layout,
            tap,
            hold,
            scroll,
        })
    }
}
impl Lists {
    pub(super) fn remove(&self, node: &Node) {
        if matches!(node.kind, Kind::List { .. }) {
            // Release the borrow first: retiring also retires nested lists.
            let removed = {
                let mut lists = self.current.borrow_mut();
                lists.iter().position(|l| l.id == node.id).map(|i| lists.remove(i))
            };
            if let Some(list) = removed {
                self.retire(list);
            }
        }
        for child in &node.children {
            self.remove(child);
        }
    }
    pub(super) fn refresh(&self, j: &Jni<'_, '_>) -> Result<()> {
        RowLayout::refresh_all(&self.current.borrow(), |list| &list.row_layout, |list| {
            let adapter = list.adapter.local(j.0)?;
            j.void(adapter.0.ptr, ADAPTER, c"notifyDataSetChanged", c"()V", &[])
        })
    }
    pub(super) fn reset(&self) {
        let removed = std::mem::take(&mut *self.current.borrow_mut());
        for list in removed {
            self.retire(list);
        }
    }
    fn retire(&self, list: Rc<List>) {
        // Its row views belong to the removed ListView; release them now,
        // with the lists nested in those rows.
        let rows = std::mem::take(&mut *list.rows.borrow_mut());
        for (_, _, nested) in rows {
            self.retire_nested(nested);
        }
        let mut retired = self.retired.borrow_mut();
        if retired.len() >= 4 {
            retired.remove(0);
        }
        retired.push(list);
    }
    /// Retire lists that a replaced or released row had installed. Only these
    /// exact instances leave `current`; another live row may use the same id.
    fn retire_nested(&self, nested: Vec<Rc<List>>) {
        for inner in nested {
            let removed = {
                let mut lists = self.current.borrow_mut();
                lists.iter().position(|l| Rc::ptr_eq(l, &inner)).map(|i| lists.remove(i))
            };
            if let Some(inner) = removed {
                self.retire(inner);
            }
        }
    }
    pub(super) fn accepts(&self, env: &Env<'_>, receiver: Obj, long: bool) -> Result<bool> {
        let Some(c) = self.classes.get() else {
            return Ok(false);
        };
        same(env, if long { &c.hold } else { &c.tap }, receiver)
    }
    pub(super) fn clicked(&self, env: &Env<'_>, view: Obj, index: u32) -> Result<Option<i32>> {
        for list in self.current.borrow().iter() {
            if list.row_layout.accepts(list.count.get(), index) && same(env, &list.view, view)? {
                return Ok(Some(list.id));
            }
        }
        Ok(None)
    }
    /// An action belongs to its currently attached ListView item, not the
    /// position supplied when an earlier getView built this recycled child.
    pub(super) fn action(&self, j: &Jni<'_, '_>, child: Obj) -> Result<Option<(i32, u32)>> {
        if !j.focus_method(child, c"isAttachedToWindow")? || !j.focus_method(child, c"isEnabled")? {
            return Ok(None);
        }
        let env = j.0;
        let ty = env.find_class(ITEMS)?;
        let mid = method_id(env, &ty, c"getPositionForView", c"(Landroid/view/View;)I", "item position")?;
        let table = env.ready_table()?;
        // getPositionForView also answers for any descendant, so an outer
        // ListView reports its own row for a control inside a nested list's
        // row. Only the nearest ListView above the control owns its action.
        let Some(owner) = self.nearest_list(j, child)? else {
            return Ok(None);
        };
        for list in self.current.borrow().iter().filter(|list| Rc::ptr_eq(list, &owner)) {
            // Positions describe the last layout. Do not act on stale rows
            // between notifyDataSetChanged and the next layout pass.
            if list.row_layout.dirty() { continue; }
            let parent = list.view.local(env)?;
            // SAFETY: the installed ListView is an AdapterView, with a single
            // live View argument and an int result (INVALID_POSITION is -1).
            let index = unsafe {
                let call = addr_of!((*table).call_int_method_a).read()
                    .ok_or(Error::MissingFunction("CallIntMethodA"))?;
                call(env.ptr.as_ptr(), parent.0.ptr.as_ptr(), mid.as_ptr(), [obj(child)].as_ptr())
            };
            if env.exception_pending()? { return Err(Error::PendingException); }
            if index < 0 || !list.row_layout.accepts(list.count.get(), index as u32) { continue; }
            let tag = j.object(child, VIEW, c"getTag", c"()Ljava/lang/Object;")?;
            let integer = c"java/lang/Integer";
            if !unsafe { env.find_class(integer)?.is_instance(tag.ptr) }? { return Ok(None); }
            let action = j.integer(tag.ptr, integer, c"intValue")?;
            return Ok((action > 0).then_some((action, index as u32)));
        }
        Ok(None)
    }
    /// The installed list whose ListView is the closest ancestor of `view`.
    /// The window's root parent is not a View, which ends the walk.
    fn nearest_list(&self, j: &Jni<'_, '_>, view: Obj) -> Result<Option<Rc<List>>> {
        let env = j.0;
        let view_type = env.find_class(VIEW)?;
        let mut parent = j.object(view, VIEW, c"getParent", c"()Landroid/view/ViewParent;")?;
        // Deeper than any real hierarchy (Android warns past a few dozen levels).
        for _ in 0..256 {
            // SAFETY: a live local reference returned by getParent.
            if !unsafe { view_type.is_instance(parent.ptr) }? {
                return Ok(None);
            }
            for list in self.current.borrow().iter() {
                if same(env, &list.view, parent.ptr)? {
                    return Ok(Some(list.clone()));
                }
            }
            parent = j.object(parent.ptr, VIEW, c"getParent", c"()Landroid/view/ViewParent;")?;
        }
        Ok(None)
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn install(
        &self,
        j: &Jni<'_, '_>,
        activity: Obj,
        view: &OwnedRef<'_, '_>,
        id: i32,
        count: u32,
        height: i32,
        density: f32,
        first: u32,
    ) -> Result<()> {
        if self.classes.get().is_none() {
            let _ = self.classes.set(Classes::create(j, activity)?);
        }
        let classes = self.classes.get().ok_or(Error::InvalidClassName)?;
        let class = classes.adapter.local(j.0)?;
        let adapter = unsafe { class.construct_no_args()? };
        let count = count.min(i32::MAX as u32) as i32;
        let list = Rc::new(List {
            id,
            view: keep(view)?,
            adapter: vm()?.keep_instance(&adapter)?,
            count: Cell::new(count),
            at_end: Cell::new(true),
            row_layout: RowLayout::default(),
            jump: Cell::new(None),
            height,
            density,
            rows: RefCell::default(),
        });
        self.current.borrow_mut().push(list);
        let p = view.ptr;
        j.void(
            p,
            LIST,
            c"setDivider",
            c"(Landroid/graphics/drawable/Drawable;)V",
            &[null()],
        )?;
        j.void(p, VIEW, c"setSaveEnabled", c"(Z)V", &[flag(false)])?;
        j.void(
            p,
            VIEW,
            c"addOnLayoutChangeListener",
            c"(Landroid/view/View$OnLayoutChangeListener;)V",
            &[obj(classes.layout.local(j.0)?.0.ptr)],
        )?;
        j.void(
            p,
            VIEW,
            c"setOnScrollChangeListener",
            c"(Landroid/view/View$OnScrollChangeListener;)V",
            &[obj(classes.scroll.local(j.0)?.0.ptr)],
        )?;
        j.void(
            p,
            ITEMS,
            c"setOnItemClickListener",
            c"(Landroid/widget/AdapterView$OnItemClickListener;)V",
            &[obj(classes.tap.local(j.0)?.0.ptr)],
        )?;
        j.void(
            p,
            ITEMS,
            c"setOnItemLongClickListener",
            c"(Landroid/widget/AdapterView$OnItemLongClickListener;)V",
            &[obj(classes.hold.local(j.0)?.0.ptr)],
        )?;
        j.void(
            p,
            LIST,
            c"setAdapter",
            c"(Landroid/widget/ListAdapter;)V",
            &[obj(adapter.0.ptr)],
        )?;
        if first > 0 && count > 0 {
            j.void(
                p,
                LIST,
                c"setSelection",
                c"(I)V",
                &[int(first.min(count as u32 - 1) as i32)],
            )?;
        }
        Ok(())
    }
}
// Never mutate a layout inside ListView's traversal. Only a transition into
// or out of the bottom edge schedules an ordinary coalesced App::wake.
extern "system" fn scrolled(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
) {
    list_event(raw, receiver, view, false);
}
extern "system" fn laid_out(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
) {
    list_event(raw, receiver, view, true);
}
fn list_event(raw: *mut c_void, receiver: *mut c_void, view: *mut c_void, layout: bool) {
    let _ = std::panic::catch_unwind(|| {
        let (Ok(env), Some(receiver), Some(view)) = (
            unsafe { Env::from_raw(raw) },
            NonNull::new(receiver),
            NonNull::new(view),
        ) else {
            return;
        };
        let result = SCREENS.with(|screens| -> Result<()> {
            for screen in screens.borrow().iter().filter_map(Weak::upgrade) {
                let Some(classes) = screen.lists.classes.get() else {
                    continue;
                };
                if !same(
                    &env,
                    if layout {
                        &classes.layout
                    } else {
                        &classes.scroll
                    },
                    receiver,
                )? {
                    continue;
                }
                let lists = screen.lists.current.borrow();
                for list in lists.iter() {
                    if same(&env, &list.view, view)? {
                        // A normal scroll already supplied the live view and
                        // matched this screen's listener and retained list.
                        // Reuse it, rather than promoting Activity and then
                        // looking up the same list by ID and promoting it again.
                        // If an ID is duplicated, retain the original first-ID
                        // lookup behavior (and all layout/reassertion handling).
                        if !layout && list.jump.get().is_none()
                            && lists.iter().find(|candidate| candidate.id == list.id)
                                .is_some_and(|first| Rc::ptr_eq(first, list))
                        {
                            let end = at_end_view(&env, view).unwrap_or_else(|error| {
                                report(&env, &error);
                                false
                            });
                            if list.at_end.replace(end) != end {
                                screen.wake.waker.wake();
                            }
                            break;
                        }
                        let activity = screen.activity.local(&env)?;
                        let frame = Frame {
                            j: Jni(&env),
                            activity: activity.0.ptr,
                            screen: &screen,
                        };
                        if layout {
                            list.row_layout.complete();
                            if let Some(index) = list.jump.take() {
                                // AbsListView may restore its old anchor during handleDataChanged.
                                // Reassert an explicit request once after that traversal.
                                let end = index + 1 == list.count.get() as u32;
                                if (end && !frame.at_end(list.id))
                                    || (!end && frame.first_visible(list.id) != index)
                                {
                                    frame.scroll_list(list.id, index);
                                    return Ok(());
                                }
                            }
                        } else if list.jump.get().is_some() {
                            return Ok(());
                        }
                        let end = frame.at_end(list.id);
                        if list.at_end.replace(end) != end {
                            screen.wake.waker.wake();
                        }
                        break;
                    }
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            report(&env, &e);
        }
    });
}
extern "system" fn tap(
    raw: *mut c_void,
    receiver: *mut c_void,
    parent: *mut c_void,
    _row: *mut c_void,
    index: i32,
    _id: i64,
) {
    if let Some(view) = NonNull::new(parent) {
        dispatch(raw, receiver, Event::Row(view, index as u32, false));
    }
}
extern "system" fn hold(
    raw: *mut c_void,
    receiver: *mut c_void,
    parent: *mut c_void,
    _row: *mut c_void,
    index: i32,
    _id: i64,
) -> u8 {
    if let Some(view) = NonNull::new(parent) {
        dispatch(raw, receiver, Event::Row(view, index as u32, true));
    }
    1
}
extern "system" fn item(_: *mut c_void, _: *mut c_void, _: i32) -> *mut c_void {
    ptr::null_mut()
}
extern "system" fn item_id(_: *mut c_void, _: *mut c_void, index: i32) -> i64 {
    index.into()
}
/// The owning screen, the list, and whether it is still mounted.
type Adapted = (Rc<Screen>, Rc<List>, bool);
/// The list an adapter callback is for, cloned out of every RefCell so that
/// building a row may install a nested ListView (which borrows `current`
/// mutably) without a BorrowMutError. A comparison that fails is returned
/// only if no other list matches.
fn find_adapter(env: &Env<'_>, receiver: Obj) -> Result<Option<Adapted>> {
    let Ok(screens) = SCREENS
        .with(|s| s.try_borrow().map(|s| s.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()))
    else {
        report(env, &"adapter callback while the screen list is being changed");
        return Ok(None);
    };
    let mut failure = None;
    for screen in screens {
        for (lists, live) in [(&screen.lists.current, true), (&screen.lists.retired, false)] {
            let Ok(candidates) = lists.try_borrow().map(|l| l.clone()) else {
                report(env, &"adapter callback while its lists are being changed");
                continue;
            };
            for list in candidates {
                match same(env, &list.adapter, receiver) {
                    Ok(true) => return Ok(Some((Rc::clone(&screen), list, live))),
                    Ok(false) => {}
                    Err(e) => {
                        failure.get_or_insert(e);
                    }
                }
            }
        }
    }
    failure.map_or(Ok(None), Err)
}
extern "system" fn count(raw: *mut c_void, receiver: *mut c_void) -> i32 {
    std::panic::catch_unwind(|| {
        let (Ok(env), Some(receiver)) = (unsafe { Env::from_raw(raw) }, NonNull::new(receiver))
        else {
            return 0;
        };
        // A removed list keeps answering with the count its ListView last saw.
        find_adapter(&env, receiver).map_or_else(
            |e| {
                report(&env, &e);
                0
            },
            |found| found.map_or(0, |(_, list, _)| list.count.get()),
        )
    })
    .unwrap_or(0)
}
// ListView throws (in framework code Rust cannot catch) when getView returns
// null, so every failure below still answers with a View.
extern "system" fn row(
    raw: *mut c_void,
    receiver: *mut c_void,
    index: i32,
    convert: *mut c_void,
    parent: *mut c_void,
) -> *mut c_void {
    // SAFETY: these arguments come only from the registered JNI native.
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return convert;
    };
    let mut height = -2;
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(receiver) = NonNull::new(receiver) else {
            return Ok(None);
        };
        let Some((screen, list, live)) = find_adapter(&env, receiver)? else {
            return Ok(None);
        };
        height = list.height;
        if !live {
            return Ok(None);
        }
        build_list_row(&env, &screen, &list, index, convert).map(Some)
    }));
    match built {
        Ok(Ok(Some(view))) => return view,
        Ok(Ok(None)) => {}
        Ok(Err(e)) => report(&env, &e),
        Err(_) => report(&env, &"getView panicked"),
    }
    std::panic::catch_unwind(|| {
        let Some(parent) = NonNull::new(parent) else {
            return convert;
        };
        empty_row(&Jni(&env), parent, height).map_or_else(
            |e| {
                report(&env, &e);
                convert
            },
            |view| LocalInstance(view).into_raw(),
        )
    })
    .unwrap_or(convert)
}
fn empty_row<'a, 't>(j: &Jni<'a, 't>, parent: Obj, height: i32) -> Result<OwnedRef<'a, 't>> {
    let context = j.object(parent, VIEW, c"getContext", c"()Landroid/content/Context;")?;
    let view = j.construct(VIEW, c"(Landroid/content/Context;)V", &[obj(context.ptr)])?;
    row_params(j, view.ptr, height)?;
    Ok(view)
}
fn row_params(j: &Jni<'_, '_>, view: Obj, height: i32) -> Result<()> {
    let params = j.construct(
        c"android/widget/AbsListView$LayoutParams",
        c"(II)V",
        &[int(-1), int(height)],
    )?;
    j.void(
        view,
        VIEW,
        c"setLayoutParams",
        c"(Landroid/view/ViewGroup$LayoutParams;)V",
        &[obj(params.ptr)],
    )
}
fn build_list_row(
    env: &Env<'_>,
    screen: &Screen,
    list: &List,
    index: i32,
    convert: *mut c_void,
) -> Result<*mut c_void> {
    let activity = screen.activity.local(env)?;
    let frame = Frame {
        j: Jni(env),
        activity: activity.0.ptr,
        screen,
    };
    let node = screen
        .app
        .try_borrow()
        .ok()
        .filter(|_| (0..list.count.get()).contains(&index))
        .map_or_else(Node::space, |app| app.row(list.id, index as u32));
    let mut rows = list.rows.borrow_mut();
    if let Some(view) = NonNull::new(convert) {
        let mut replaced = None;
        for (i, (global, prev, _)) in rows.iter_mut().enumerate() {
            if same(env, global, view)? {
                if compatible(prev, &node) {
                    // A click posted by the old item must not reach its successor.
                    let bound = (|| {
                        if has_action(prev) {
                            frame.j.void(view, VIEW, c"cancelPendingInputEvents", c"()V", &[])?;
                        }
                        bind(&frame, view, prev, &node, list.density)
                    })();
                    if let Err(e) = bound {
                        // Half bound: never offer this view as a match again.
                        if let Some((_, _, nested)) = rows.remove(i) {
                            screen.lists.retire_nested(nested);
                        }
                        return Err(e);
                    }
                    *prev = node;
                    return Ok(convert);
                }
                replaced = Some(i);
                break;
            }
        }
        // ListView drops this convertView for the new row returned below. A
        // row that is never compatible (one holding a nested list) would
        // otherwise leave its stale entry and nested lists behind every time.
        if let Some((_, _, nested)) = replaced.and_then(|i| rows.remove(i)) {
            screen.lists.retire_nested(nested);
        }
    }
    let installed = screen.lists.current.borrow().len();
    let built = (|| {
        let view = frame.build_row(&node, list.density)?;
        row_params(&frame.j, view.ptr, list.height)?;
        let global = keep(&view)?;
        Ok((view, global))
    })();
    let nested = screen.lists.current.borrow().get(installed..).map(<[_]>::to_vec).unwrap_or_default();
    let (view, global) = match built {
        Ok(built) => built,
        Err(e) => {
            // The row is never returned: nothing can reach the lists it installed.
            screen.lists.retire_nested(nested);
            return Err(e);
        }
    };
    if rows.len() >= 96 {
        evict_row(&frame.j, screen, &mut rows)?;
    }
    rows.push_back((global, node, nested));
    Ok(LocalInstance(view).into_raw())
}
/// Frees room in a full row cache. A row whose view is off the window is
/// dropped with its nested lists, which nothing on screen uses; a convertView
/// that comes back later is simply rebuilt. Only when every kept row is still
/// attached is the oldest dropped with its nested lists left installed.
fn evict_row(j: &Jni<'_, '_>, screen: &Screen, rows: &mut std::collections::VecDeque<Row>) -> Result<()> {
    for i in 0..rows.len() {
        let view = rows[i].0.local(j.0)?;
        if !j.focus_method(view.0.ptr, c"isAttachedToWindow")? {
            if let Some((_, _, nested)) = rows.remove(i) {
                screen.lists.retire_nested(nested);
            }
            return Ok(());
        }
    }
    rows.pop_front();
    Ok(())
}
fn has_action(n: &Node) -> bool {
    n.row_action > 0 || n.children.iter().any(has_action)
}
fn compatible(a: &Node, b: &Node) -> bool {
    matches!(
        a.kind,
        Kind::Text | Kind::Row | Kind::Column | Kind::Space | Kind::Canvas(_) | Kind::AppIcon(_)
    ) && std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind)
        && a.width == b.width
        && a.height == b.height
        && a.weight == b.weight
        // Changing this may change both the child's minimum and layout size.
        && a.touch_target == b.touch_target
        && a.padding == b.padding
        && a.margin == b.margin
        && a.radius == b.radius
        && a.align == b.align
        && a.size == b.size
        && a.font_weight == b.font_weight
        && a.line_height == b.line_height
        && a.tabular == b.tabular
        && a.ripple == b.ripple
        && a.shadow == b.shadow
        && a.hide_ime == b.hide_ime
        && a.mono == b.mono
        && a.multiline == b.multiline
        && a.lines == b.lines
        && a.enabled == b.enabled
        && a.draggable == b.draggable
        && a.row_action == b.row_action
        && (a.id > 0) == (b.id > 0)
        && (a.background == b.background || (a.id == 0 && a.row_action == 0 && a.radius == 0.))
        && a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(a, b)| compatible(a, b))
}
// Both the child preflight and the setter path use the same predicates.
// Only called for rows built by this adapter that already passed compatible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RowChanges {
    description: bool,
    canvas: bool,
    icon: bool,
    id: bool,
    background: bool,
    text_color: bool,
    content: bool,
}
impl RowChanges {
    fn between(a: &Node, b: &Node) -> Self {
        let text = matches!(a.kind, Kind::Text);
        Self {
            description: a.description != b.description,
            canvas: matches!((&a.kind, &b.kind), (Kind::Canvas(old), Kind::Canvas(new)) if old != new),
            icon: matches!((&a.kind, &b.kind), (Kind::AppIcon(old), Kind::AppIcon(new)) if old != new),
            id: b.row_action == 0 && a.id != b.id,
            background: a.background != b.background,
            text_color: text && a.color != b.color,
            content: text && (a.text != b.text || a.spans != b.spans),
        }
    }
    fn any(self) -> bool {
        self != Self::default()
    }
}

// Keep container traversal unchanged; only skip a leaf whose original
// bind would have issued no setters. Compute the local flags once,
// before resolving the native child, and pass them into its binder.
fn binding_children<'a>(a: &'a Node, b: &'a Node) -> impl Iterator<Item = (usize, (&'a Node, &'a Node), RowChanges)> {
    a.children.iter().zip(&b.children).enumerate().filter_map(|(i, (a, b))| {
        let changes = RowChanges::between(a, b);
        (!b.children.is_empty() || changes.any()).then_some((i, (a, b), changes))
    })
}

#[derive(Clone, Copy)]
struct BindingStep {
    child: usize,
    changes: RowChanges,
    span: usize,
}

// Append in reverse sibling order with the parent last, then reverse once.
// No allocation is necessary when the complete nested row is unchanged.
fn plan_binding(a: &Node, b: &Node, child: usize, steps: &mut Vec<BindingStep>) {
    let start = steps.len();
    let changes = RowChanges::between(a, b);
    for (index, (old, new)) in a.children.iter().zip(&b.children).enumerate().rev() {
        plan_binding(old, new, index, steps);
    }
    let descendants = steps.len() - start;
    if changes.any() || descendants != 0 {
        steps.push(BindingStep { child, changes, span: descendants + 1 });
    }
}

fn nested_binding_plan(a: &Node, b: &Node) -> Option<Vec<BindingStep>> {
    // Keep the cheap, allocation-free original binding for flat rows.
    if b.children.iter().all(|child| child.children.is_empty()) {
        return None;
    }
    let mut steps = Vec::new();
    plan_binding(a, b, 0, &mut steps);
    steps.reverse();
    Some(steps)
}

type ChildBinding<'a> = (usize, (&'a Node, &'a Node), RowChanges, Option<&'a [BindingStep]>);

fn next_planned_child<'a>(a: &'a Node, b: &'a Node, steps: &mut &'a [BindingStep]) -> Option<ChildBinding<'a>> {
    let step = steps.first()?;
    let children = &steps[1..step.span];
    *steps = &steps[step.span..];
    Some((step.child, (&a.children[step.child], &b.children[step.child]), step.changes, Some(children)))
}

// One recycled row may contain many changed ViewGroups. Resolve the
// framework child getter lazily once and hold its local class for the
// complete binding; no JNI lookup is added for an unchanged row.
fn row_child_method<C, M: Copy, E>(
    cached: &mut Option<(C, M)>,
    find: impl FnOnce() -> std::result::Result<C, E>,
    lookup: impl FnOnce(&C) -> std::result::Result<M, E>,
) -> std::result::Result<M, E> {
    if let Some((_, method)) = cached { return Ok(*method); }
    let class = find()?;
    let method = lookup(&class)?;
    *cached = Some((class, method));
    Ok(method)
}

struct RowBind<'a, 't> {
    density: f32,
    child_method: Option<(LocalClass<'a, 't>, Obj)>,
}

fn bind(frame: &Frame<'_, '_>, p: Obj, a: &Node, b: &Node, density:f32) -> Result<()> {
    let mut row = RowBind { density, child_method: None };
    if let Some(plan) = nested_binding_plan(a, b) {
        return match plan.first() {
            Some(root) => bind_with_changes(frame, p, a, b, root.changes, Some(&plan[1..]), &mut row),
            None => Ok(()),
        };
    }
    bind_with_changes(frame, p, a, b, RowChanges::between(a, b), None, &mut row)
}

// Compatible rows can update an anonymous view's background without
// rebuilding its layout. Refresh the elevation only if the surface formula
// would produce a different native value for the new background.
fn row_background_elevation(a: &Node, b: &Node, density: f32) -> Option<f32> {
    let before = layout::surface_elevation(a.shadow, density, a.background.unwrap_or(0));
    let after = layout::surface_elevation(b.shadow, density, b.background.unwrap_or(0));
    (before.to_bits() != after.to_bits()).then_some(after)
}

fn bind_with_changes<'a, 't>(frame: &Frame<'a, 't>, p: Obj, a: &Node, b: &Node, changes: RowChanges, plan: Option<&[BindingStep]>, row: &mut RowBind<'a, 't>) -> Result<()> {
    let j = &frame.j;
    if changes.description {j.description(p,b)?;}
    if changes.canvas {
        if let Kind::Canvas(new) = &b.kind {frame.screen.drawings.bind(frame,p,new,row.density,false)?;}
    }
    if changes.icon {
        if let Kind::AppIcon(new) = &b.kind {frame.bind_icon(p,new)?;}
    }
    if changes.id {
        j.void(p, VIEW, c"setId", c"(I)V", &[int(b.id)])?;
    }
    if changes.background {
        j.void(
            p,
            VIEW,
            c"setBackgroundColor",
            c"(I)V",
            &[int(b.background.unwrap_or(0) as i32)],
        )?;
        if let Some(elevation) = row_background_elevation(a, b, row.density) {
            j.void(p, VIEW, c"setElevation", c"(F)V", &[float(elevation)])?;
        }
    }
    if changes.text_color {
        j.void(p, TEXT, c"setTextColor", c"(I)V", &[int(b.color as i32)])?;
    }
    if changes.content {
        j.content(p, b)?;
    }
    // Walk only the changed branches in a nested row. Flat rows retain the
    // direct leaf filter. Both deliver setters in the original preorder.
    let mut planned = plan.unwrap_or_default();
    let mut direct = binding_children(a, b);
    let mut children = std::iter::from_fn(|| {
        if plan.is_some() {
            next_planned_child(a, b, &mut planned)
        } else {
            direct.next().map(|(i, pair, changes)| (i, pair, changes, None))
        }
    }).peekable();
    if children.peek().is_some() {
        let env = j.0;
        let method = row_child_method(
            &mut row.child_method,
            || env.find_class(GROUP),
            |ty| method_id(env, ty, c"getChildAt", c"(I)Landroid/view/View;", "getChildAt"),
        )?;
        let table = env.ready_table()?;
        // SAFETY: compatible checked that this is the same LinearLayout tree.
        unsafe {
            let call = addr_of!((*table).call_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            for (i, (old, new), changes, plan) in children {
                let child = env.owned_ref(
                    call(
                        env.ptr.as_ptr(),
                        p.as_ptr(),
                        method.as_ptr(),
                        [int(i as i32)].as_ptr(),
                    ),
                    delete,
                    "row child",
                )?;
                bind_with_changes(frame, child.ptr, old, new, changes, plan, row)?;
            }
        }
    }
    Ok(())
}
impl Frame<'_, '_> {
    fn list_for_id(&self, id: i32) -> Option<Rc<List>> {
        // Rows retire their nested lists when replaced, but an id can still be
        // installed twice (two rows, or a row past the 96 kept); the newest
        // instance is the one the latest build showed.
        self.screen.lists.current.borrow().iter().rev().find(|l| l.id == id).cloned()
    }

    fn on_list<T: Default>(&self, id: i32, run: impl FnOnce(&List, Obj) -> Result<T>) -> T {
        let Some(list) = self.list_for_id(id) else { return T::default() };
        list.view
            .local(self.j.0)
            .and_then(|view| run(&list, view.0.ptr))
            .unwrap_or_else(|e| {
                report(self.j.0, &e);
                T::default()
            })
    }

    fn change_list_on(&self, list: &List, view: Obj, count: u32) -> Result<()> {
        let adapter = list.adapter.local(self.j.0)?;
        update_list_count(
            &list.count,
            &list.jump,
            count,
            || self.first_visible_on(view),
            || list.row_layout.invalidate(),
            || self.j.void(adapter.0.ptr, ADAPTER, c"notifyDataSetChanged", c"()V", &[]),
            |next| self.screen.layout.count_written(list.id, next),
        )
    }

    // Imperative Ui::list_changed retains its existing report-and-return API.
    pub(super) fn change_list(&self, id: i32, count: u32) {
        self.on_list(id, |list, view| self.change_list_on(list, view, count));
    }

    // A declarative patch must not swallow an adapter failure. Let the
    // existing reconciliation error path repair the partially applied mount.
    pub(super) fn patch_list_count(&self, id: i32, count: u32) -> Result<()> {
        let list = self.list_for_id(id).ok_or(Error::NullResult("mounted ListView"))?;
        let view = list.view.local(self.j.0)?;
        self.change_list_on(&list, view.0.ptr, count)
    }
    pub(super) fn scroll_list(&self, id: i32, index: u32) {
        self.on_list(id, |list, p| {
            if list.count.get() == 0 {
                return Ok(());
            }
            let index = index.min(list.count.get() as u32 - 1);
            if list.row_layout.dirty() {
                list.jump.set(Some(index));
            }
            self.j.void(
                p,
                LIST,
                c"setSelectionFromTop",
                c"(II)V",
                &[int(index as i32), int(0)],
            )
        })
    }
    pub(super) fn first_visible(&self, id: i32) -> u32 {
        self.on_list(id, |_, p| self.first_visible_on(p))
    }

    fn first_visible_on(&self, p: Obj) -> Result<u32> {
        let env = self.j.0;
        let ty = env.find_class(ITEMS)?;
        let mid = method_id(
            env,
            &ty,
            c"getFirstVisiblePosition",
            c"()I",
            "first visible",
        )?;
        let table = env.ready_table()?;
        let result = unsafe {
            let call = addr_of!((*table).call_int_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            call(env.ptr.as_ptr(), p.as_ptr(), mid.as_ptr(), ptr::null())
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(result.max(0) as u32)
    }
    pub(super) fn at_end(&self, id: i32) -> bool {
        self.on_list(id, |_, p| at_end_view(self.j.0, p))
    }
}

// A live ListView already checked by the caller; the method belongs to View.
fn at_end_view(env: &Env<'_>, p: Obj) -> Result<bool> {
    let ty = env.find_class(VIEW)?;
    let mid = method_id(env, &ty, c"canScrollVertically", c"(I)Z", "scrollable")?;
    let table = env.ready_table()?;
    let result = unsafe {
        let call = addr_of!((*table).call_boolean_method_a)
            .read()
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        call(
            env.ptr.as_ptr(),
            p.as_ptr(),
            mid.as_ptr(),
            [int(1)].as_ptr(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(result == 0)
}


#[cfg(test)]
#[test]
fn sparse_nested_binding_plan_keeps_only_changed_ancestor_paths() {
    let a = Node::column((0..12).map(|_| Node::row((0..8).map(|_| Node::column(vec![
        Node::text("same"), Node::text("same"),
    ])).collect())).collect());
    assert_eq!(nested_binding_plan(&a,&a).unwrap().capacity(),0);
    let mut b = a.clone();
    b.children[3].children[4].children[1].text = "one".into();
    b.children[10].children[2].children[0].text = "two".into();
    assert!(compatible(&a,&b));
    let steps = nested_binding_plan(&a,&b).unwrap();
    assert_eq!(steps.len(),7); // root and two disjoint three-edge paths
    assert_eq!(steps.iter().map(|s| (s.child,s.span)).collect::<Vec<_>>(),
        [(0,7),(3,3),(4,2),(1,1),(10,3),(2,2),(0,1)]);
    assert!(nested_binding_plan(&Node::row(vec![Node::text("a")]), &Node::row(vec![Node::text("b")])).is_none());
}

#[cfg(test)]
#[test]
fn unchanged_row_leaves_do_not_need_native_child_lookup() {
    fn old_local(a: &Node, b: &Node) -> Vec<&'static str> {
        let mut ops = Vec::new();
        if a.description != b.description { ops.push("description"); }
        if matches!((&a.kind, &b.kind), (Kind::Canvas(old), Kind::Canvas(new)) if old != new) { ops.push("canvas"); }
        if matches!((&a.kind, &b.kind), (Kind::AppIcon(old), Kind::AppIcon(new)) if old != new) { ops.push("icon"); }
        if b.row_action == 0 && a.id != b.id { ops.push("id"); }
        if a.background != b.background { ops.push("background"); }
        if matches!(a.kind, Kind::Text) {
            if a.color != b.color { ops.push("color"); }
            if a.text != b.text || a.spans != b.spans { ops.push("content"); }
        }
        ops
    }
    fn new_local(c: RowChanges) -> Vec<&'static str> {
        [(c.description,"description"), (c.canvas,"canvas"), (c.icon,"icon"), (c.id,"id"),
            (c.background,"background"), (c.text_color,"color"), (c.content,"content")]
            .into_iter().filter_map(|(changed,name)| changed.then_some(name)).collect()
    }
    fn visit_old(a:&Node,b:&Node,path:&mut Vec<usize>,ops:&mut Vec<(Vec<usize>,&'static str)>,lookups:&mut usize) {
        ops.extend(old_local(a,b).into_iter().map(|op| (path.clone(),op)));
        for (i,(a,b)) in a.children.iter().zip(&b.children).enumerate() {
            *lookups+=1;
            path.push(i);
            visit_old(a,b,path,ops,lookups);
            path.pop();
        }
    }
    fn visit_new(a:&Node,b:&Node,changes:RowChanges,path:&mut Vec<usize>,
        ops:&mut Vec<(Vec<usize>,&'static str)>,lookups:&mut usize) {
        ops.extend(new_local(changes).into_iter().map(|op| (path.clone(),op)));
        for (i,(a,b),changes) in binding_children(a,b) {
            *lookups+=1;
            path.push(i);
            visit_new(a,b,changes,path,ops,lookups);
            path.pop();
        }
    }
    fn visit_sparse<'a>(a:&'a Node,b:&'a Node,changes:RowChanges,mut plan:&'a [BindingStep],path:&mut Vec<usize>,
        ops:&mut Vec<(Vec<usize>,&'static str)>,lookups:&mut usize) {
        ops.extend(new_local(changes).into_iter().map(|op| (path.clone(),op)));
        while let Some((i,(a,b),changes,children)) = next_planned_child(a,b,&mut plan) {
            *lookups += 1;
            path.push(i);
            visit_sparse(a,b,changes,children.unwrap(),path,ops,lookups);
            path.pop();
        }
    }
    fn compare(a:&Node,b:&Node,expected:Option<(usize,usize)>) {
        assert!(compatible(a,b));
        let (mut old,mut new,mut n_old,mut n_new)=(Vec::new(),Vec::new(),0,0);
        visit_old(a,b,&mut Vec::new(),&mut old,&mut n_old);
        visit_new(a,b,RowChanges::between(a,b),&mut Vec::new(),&mut new,&mut n_new);
        assert_eq!(old,new);
        if let Some(expected)=expected {assert_eq!((n_old,n_new),expected);}
        assert!(n_new<=n_old);
        if let Some(plan) = nested_binding_plan(a,b) {
            let (mut sparse,mut n_sparse) = (Vec::new(),0);
            if let Some(root) = plan.first() {
                assert_eq!(root.span, plan.len());
                visit_sparse(a,b,root.changes,&plan[1..],&mut Vec::new(),&mut sparse,&mut n_sparse);
            } else { assert_eq!(plan.capacity(),0); }
            assert_eq!(old,sparse);
            assert!(n_sparse<=n_new);
            if old.is_empty() { assert_eq!(n_sparse,0); }
        }
    }
    let a=Node::row((0..100).map(|i|Node::text(i.to_string())).collect());
    compare(&a,&a.clone(),Some((100,0)));
    let mut b=a.clone();
    b.children[55].text="changed".into();
    compare(&a,&b,Some((100,1)));
    let a=Node::column(vec![
        Node::text("old").id(7).description("old"),
        Node::space(),
        Node::canvas(|_|{}).revision("old"),
        Node::app_icon("old"),
        Node::rich([crate::ui::Span::new("same")]),
        Node::row((0..16).map(|i|Node::text(i.to_string())).collect()),
        Node::text("tap").row_action(17),
    ]);
    let mut b=a.clone();
    b.children[0].text="new".into(); b.children[0].color=0x01020304;
    b.children[0].id=8; b.children[0].description="new".into();
    b.children[1].background=Some(0x08090a0b);
    b.children[2]=Node::canvas(|_|{}).revision("new");
    b.children[3]=Node::app_icon("new");
    b.children[4].spans[0].color=Some(0xaabbccdd);
    b.children[5].children[9].description="nested".into();
    compare(&a,&b,Some((23,7)));
    // A fresh closure with equal revision is deliberately considered the
    // same by Drawing::eq; a fresh unversioned closure remains different.
    let a=Node::canvas(|_|{}).revision("same");
    let b=Node::canvas(|_|{}).revision("same");
    compare(&a,&b,Some((0,0)));
    let a=Node::row(vec![Node::canvas(|_|{})]);
    let b=Node::row(vec![Node::canvas(|_|{})]);
    compare(&a,&b,Some((1,1)));
    let mut bad=a.clone(); bad.children[0].size=f32::NAN;
    assert!(!compatible(&a,&bad));
    assert!(has_action(&Node::row(vec![Node::text("tap").row_action(17)])));
    let (mut deep_a,mut deep_b)=(Node::text("old"),Node::text("new"));
    for _ in 0..80 {
        deep_a=Node::column(vec![deep_a]); deep_b=Node::column(vec![deep_b]);
    }
    compare(&deep_a,&deep_b,Some((80,80)));
    compare(&deep_a,&deep_a.clone(),Some((80,79)));
    let a=Node::row((0..130).map(|_|Node::text("old")).collect());
    let b=Node::row((0..130).map(|_|Node::text("new")).collect());
    compare(&a,&b,Some((130,130)));
}

#[cfg(test)]
#[test]
fn changed_touch_target_requires_rebuilding_recycled_row() {
    let ordinary = Node::row(vec![Node::text("old").width(20).height(20)]);
    let target = Node::row(vec![Node::text("new").width(20).height(20).touch_target()]);
    assert!(!compatible(&ordinary, &target));
    assert!(!compatible(&target, &ordinary));
    let same_geometry = Node::row(vec![Node::text("next").width(20).height(20).touch_target()]);
    assert!(compatible(&target, &same_geometry));
    assert!(!compatible(
        &Node::column(vec![ordinary.clone()]),
        &Node::column(vec![target.clone()]),
    ));
    assert!(!compatible(&ordinary, &ordinary.clone().touch_target()));
    assert!(compatible(&ordinary, &ordinary.clone()));
}

#[cfg(test)]
#[test]
fn row_child_lookup_holds_one_class_per_binding_and_retries_failures() {
    struct Class<'a>(&'a Cell<usize>);
    impl Drop for Class<'_> { fn drop(&mut self) { self.0.set(self.0.get()+1); } }
    let drops=Cell::new(0);
    let finds=Cell::new(0);
    let lookups=Cell::new(0);
    let mut cached=None;
    let find=|| { finds.set(finds.get()+1); Ok::<_, i32>(Class(&drops)) };
    assert_eq!(row_child_method(&mut cached, || Err::<Class<'_>, _>(1), |_| Ok(7)), Err(1));
    assert!(cached.is_none());
    assert_eq!(row_child_method(&mut cached, find, |_| Err::<usize, _>(2)), Err(2));
    assert_eq!(drops.get(), 1);
    for _ in 0..1000 {
        assert_eq!(row_child_method(&mut cached, find, |_| {
            lookups.set(lookups.get()+1);
            Ok(7)
        }), Ok(7));
    }
    assert_eq!((finds.get(), lookups.get(), drops.get()), (2,1,1));
    drop(cached);
    assert_eq!(drops.get(),2);
}

#[test]
fn row_child_lookup_is_once_for_many_changed_nested_groups() {
    let a = Node::column((0..12).map(|_| Node::row((0..8).map(|_| Node::column(vec![
        Node::text("old"), Node::text("same"),
    ])).collect())).collect());
    let mut b = a.clone();
    for group in &mut b.children {
        for row in &mut group.children {
            row.children[0].text = "new".into();
        }
    }
    assert!(compatible(&a, &b));
    let dense = nested_binding_plan(&a, &b).unwrap();
    assert_eq!(dense.iter().filter(|s| s.span > 1).count(), 109);
    let same = nested_binding_plan(&a, &a).unwrap();
    assert!(same.is_empty());
    let mut sparse = a.clone();
    sparse.children[3].children[4].children[0].text = "new".into();
    sparse.children[10].children[2].children[0].text = "new".into();
    let sparse = nested_binding_plan(&a, &sparse).unwrap();
    assert_eq!(sparse.iter().filter(|s| s.span > 1).count(), 5);
    for steps in [same, sparse, dense] {
        let mut cached = None;
        let mut classes = 0;
        let mut methods = 0;
        for _ in steps.iter().filter(|s| s.span > 1) {
            assert_eq!(row_child_method(&mut cached, || { classes += 1; Ok::<_, ()>(()) },
                |_| { methods += 1; Ok(1) }), Ok(1));
        }
        let expected = usize::from(!steps.is_empty());
        assert_eq!((classes, methods), (expected, expected));
    }
}

#[cfg(test)]
#[test]
fn recycled_background_changes_recompute_shadow_without_rebuilding() {
    let row = |bg, shadow| Node::text("label").background(bg).shadow(shadow);
    let light = row(0xffff_ffff, 8.);
    let dark = row(0xff00_0000, 8.);
    let other_light = row(0xffee_eeee, 8.);
    let density = 2.5;
    assert!(compatible(&light, &dark));
    assert!(compatible(&dark, &light));
    assert!(RowChanges::between(&light, &dark).background);
    assert_eq!(row_background_elevation(&light, &dark, density), Some(8. * density * 0.12));
    assert_eq!(row_background_elevation(&dark, &light, density), Some(8. * density));
    assert_eq!(row_background_elevation(&light, &other_light, density), None);
    assert_eq!(row_background_elevation(&row(0xff00_0000, 0.), &row(0xffff_ffff, 0.), density), None);
    let transparent = Node::text("label").shadow(8.);
    assert!(compatible(&transparent, &light));
    assert_eq!(row_background_elevation(&transparent, &light, density), Some(8. * density));
}
