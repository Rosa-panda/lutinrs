//! The adapter is an ordinary BaseAdapter (including its DataSetObservable).
//! Only visible rows cross JNI. No Java object or allocation per logical item.
use super::super::super::{GlobalRefKind, VmGlobalClass};
use super::*;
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
}
struct List {
    id: i32,
    view: Global,
    adapter: Global,
    count: Cell<i32>,
    at_end: Cell<bool>,
    dirty: Cell<bool>,
    jump: Cell<Option<u32>>,
    height: i32,
    density: f32,
    // Only accept convertView after matching its identity and layout. The
    // bound also handles a ListView discarding scrap on repeated resizes.
    rows: RefCell<std::collections::VecDeque<(Global, Node)>>,
}
fn vm() -> Result<&'static Vm<'static>> {
    VM.get().ok_or(Error::InvalidClassName)
}
fn keep(view: &OwnedRef<'_, '_>) -> Result<Global> {
    vm()?
        .keep_reference(view, GlobalRefKind::Strong)
        .map(VmGlobalInstance)
}
fn same(env: &Env<'_>, global: &Global, value: Obj) -> Result<bool> {
    unsafe { env.is_same_object(global.local(env)?.0.ptr, value) }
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
            let mut lists = self.current.borrow_mut();
            if let Some(i) = lists.iter().position(|l| l.id == node.id) {
                lists.remove(i);
            }
        }
        for child in &node.children {
            self.remove(child);
        }
    }
    pub(super) fn refresh(&self, j: &Jni<'_, '_>) -> Result<()> {
        for list in self.current.borrow().iter() {
            let adapter = list.adapter.local(j.0)?;
            j.void(adapter.0.ptr, ADAPTER, c"notifyDataSetChanged", c"()V", &[])?;
        }
        Ok(())
    }
    pub(super) fn reset(&self) {
        self.current.borrow_mut().clear();
    }
    pub(super) fn accepts(&self, env: &Env<'_>, receiver: Obj, long: bool) -> Result<bool> {
        let Some(c) = self.classes.get() else {
            return Ok(false);
        };
        same(env, if long { &c.hold } else { &c.tap }, receiver)
    }
    pub(super) fn clicked(&self, env: &Env<'_>, view: Obj, index: u32) -> Result<Option<i32>> {
        for list in self.current.borrow().iter() {
            if index < list.count.get() as u32 && same(env, &list.view, view)? {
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
        for list in self.current.borrow().iter() {
            // Positions describe the last layout. Do not act on stale rows
            // between notifyDataSetChanged and the next layout pass.
            if list.dirty.get() { continue; }
            let parent = list.view.local(env)?;
            // SAFETY: the installed ListView is an AdapterView, with a single
            // live View argument and an int result (INVALID_POSITION is -1).
            let index = unsafe {
                let call = addr_of!((*table).call_int_method_a).read()
                    .ok_or(Error::MissingFunction("CallIntMethodA"))?;
                call(env.ptr.as_ptr(), parent.0.ptr.as_ptr(), mid.as_ptr(), [obj(child)].as_ptr())
            };
            if env.exception_pending()? { return Err(Error::PendingException); }
            if !(0..list.count.get()).contains(&index) { continue; }
            let tag = j.object(child, VIEW, c"getTag", c"()Ljava/lang/Object;")?;
            let integer = c"java/lang/Integer";
            if !unsafe { env.find_class(integer)?.is_instance(tag.ptr) }? { return Ok(None); }
            let action = j.integer(tag.ptr, integer, c"intValue")?;
            return Ok((action > 0).then_some((action, index as u32)));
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
            dirty: Cell::new(false),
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
                for list in screen.lists.current.borrow().iter() {
                    if same(&env, &list.view, view)? {
                        let activity = screen.activity.local(&env)?;
                        let frame = Frame {
                            j: Jni(&env),
                            activity: activity.0.ptr,
                            screen: &screen,
                        };
                        if layout {
                            list.dirty.set(false);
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
fn with_adapter<T: Default>(
    raw: *mut c_void,
    receiver: *mut c_void,
    run: impl FnOnce(&Env<'_>, &Screen, &List) -> Result<T>,
) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (Ok(env), Some(receiver)) = (unsafe { Env::from_raw(raw) }, NonNull::new(receiver))
        else {
            return T::default();
        };
        let result = SCREENS.with(|s| -> Result<T> {
            for screen in s.borrow().iter().filter_map(Weak::upgrade) {
                for list in screen.lists.current.borrow().iter() {
                    if same(&env, &list.adapter, receiver)? {
                        return run(&env, &screen, list);
                    }
                }
            }
            Ok(T::default())
        });
        result.unwrap_or_else(|e| {
            report(&env, &e);
            T::default()
        })
    }))
    .unwrap_or_default()
}
extern "system" fn count(raw: *mut c_void, receiver: *mut c_void) -> i32 {
    with_adapter(raw, receiver, |_, _, list| Ok(list.count.get()))
}
extern "system" fn row(
    raw: *mut c_void,
    receiver: *mut c_void,
    index: i32,
    convert: *mut c_void,
    _parent: *mut c_void,
) -> *mut c_void {
    with_adapter(raw, receiver, |env, screen, list| {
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
            for (global, prev) in rows.iter_mut() {
                if same(env, global, view)? {
                    if compatible(prev, &node) {
                        // A click posted by the old item must not reach its successor.
                        if has_action(prev) {
                            frame.j.void(view, VIEW, c"cancelPendingInputEvents", c"()V", &[])?;
                        }
                        bind(&frame, view, prev, &node,list.density)?;
                        *prev = node;
                        return Ok(convert);
                    }
                    break;
                }
            }
        }
        let view = frame.build_row(&node, list.density)?;
        let params = frame.j.construct(
            c"android/widget/AbsListView$LayoutParams",
            c"(II)V",
            &[int(-1), int(list.height)],
        )?;
        frame.j.void(
            view.ptr,
            VIEW,
            c"setLayoutParams",
            c"(Landroid/view/ViewGroup$LayoutParams;)V",
            &[obj(params.ptr)],
        )?;
        if rows.len() >= 96 {
            rows.pop_front();
        }
        rows.push_back((keep(&view)?, node));
        Ok(LocalInstance(view).into_raw())
    })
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
fn bind(frame: &Frame<'_, '_>, p: Obj, a: &Node, b: &Node,density:f32) -> Result<()> {
    let j = &frame.j;
    if a.description!=b.description {j.description(p,b)?;}
    if let (Kind::Canvas(old),Kind::Canvas(new))=(&a.kind,&b.kind) {
        if old!=new {frame.screen.drawings.bind(frame,p,new,density,false)?;}
    }
    if let (Kind::AppIcon(old), Kind::AppIcon(new)) = (&a.kind, &b.kind) {
        if old != new {
            frame.bind_icon(p, new)?;
        }
    }
    if b.row_action == 0 && a.id != b.id {
        j.void(p, VIEW, c"setId", c"(I)V", &[int(b.id)])?;
    }
    if a.background != b.background {
        j.void(
            p,
            VIEW,
            c"setBackgroundColor",
            c"(I)V",
            &[int(b.background.unwrap_or(0) as i32)],
        )?;
    }
    if matches!(a.kind, Kind::Text) {
        if a.color != b.color {
            j.void(p, TEXT, c"setTextColor", c"(I)V", &[int(b.color as i32)])?;
        }
        if a.text != b.text || a.spans != b.spans {
            j.content(p, b)?;
        }
    }
    if !b.children.is_empty() {
        let env = j.0;
        let ty = env.find_class(GROUP)?;
        let method = method_id(
            env,
            &ty,
            c"getChildAt",
            c"(I)Landroid/view/View;",
            "getChildAt",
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
            for (i, (old, new)) in a.children.iter().zip(&b.children).enumerate() {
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
                bind(frame, child.ptr, old, new,density)?;
            }
        }
    }
    Ok(())
}
impl Frame<'_, '_> {
    fn on_list<T: Default>(&self, id: i32, run: impl FnOnce(&List, Obj) -> Result<T>) -> T {
        let Some(list) = self
            .screen
            .lists
            .current
            .borrow()
            .iter()
            .find(|l| l.id == id)
            .cloned()
        else {
            return T::default();
        };
        list.view
            .local(self.j.0)
            .and_then(|view| run(&list, view.0.ptr))
            .unwrap_or_else(|e| {
                report(self.j.0, &e);
                T::default()
            })
    }
    pub(super) fn change_list(&self, id: i32, count: u32) {
        self.on_list(id, |list, _| {
            let adapter = list.adapter.local(self.j.0)?;
            let count = count.min(i32::MAX as u32);
            let old = list.count.replace(count as i32);
            list.dirty.set(true);
            if count == 0 {
                list.jump.set(None);
            } else if let Some(index) = list.jump.get() {
                list.jump.set(Some(index.min(count - 1)));
            } else if count < old as u32 && self.first_visible(id) >= count {
                list.jump.set(Some(count - 1));
            }
            self.j
                .void(adapter.0.ptr, ADAPTER, c"notifyDataSetChanged", c"()V", &[])?;
            self.screen.layout.count_written(id, count);
            Ok(())
        })
    }
    pub(super) fn scroll_list(&self, id: i32, index: u32) {
        self.on_list(id, |list, p| {
            if list.count.get() == 0 {
                return Ok(());
            }
            let index = index.min(list.count.get() as u32 - 1);
            if list.dirty.get() {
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
        self.on_list(id, |_, p| {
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
        })
    }
    pub(super) fn at_end(&self, id: i32) -> bool {
        self.on_list(id, |_, p| {
            let env = self.j.0;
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
        })
    }
}
