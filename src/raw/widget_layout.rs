use super::*;
use crate::ui::{
    diff::{self, Op},
    outline::clickable,
    vector::Drawing,
    Picture,
};
use crate::ui::{Edges, InputType, PointerMemo, SystemBars};
use std::collections::VecDeque;
#[path = "widget_bars.rs"]
mod bars;
#[path = "widget_pages.rs"]
mod pages;

// A memo belongs to exactly one mounted declaration. The imperative
// text, image, canvas and list-count writes below leave IDs, pointer and enabled
// flags untouched; any replacement creates a fresh memo.
type Mounted = (Global, Node, f32, f32, PointerMemo);

#[derive(Default)]
pub(super) struct State {
    mounted: RefCell<Option<Mounted>>,
    text_writes: RefCell<diff::TextWriteMemo>,
    insets: std::cell::OnceCell<Global>,
    keyboard: Cell<bool>,
    icons: RefCell<VecDeque<(String, Option<Picture>)>>,
    pages: pages::History,
    themed: RefCell<Option<(bool, Global)>>,
    /// Click and checked-change listeners for Switches; see `toggle_changed`.
    toggle: std::cell::OnceCell<(Global, Global)>,
}
const SCROLL: &CStr = c"android/widget/ScrollView";
const SCROLL_X: &CStr = c"android/widget/HorizontalScrollView";
const EDIT: &CStr = c"android/widget/EditText";
const GROUP: &CStr = c"android/view/ViewGroup";
const BUTTON: &CStr = c"android/widget/Button";
const PARAMS: &CStr = c"android/widget/LinearLayout$LayoutParams";
const FRAME_PARAMS: &CStr = c"android/widget/FrameLayout$LayoutParams";

// A reconciliation can touch hundreds of existing ViewGroup children.
// Cache only these fixed SDK methods in one patch, retaining the class
// local until all recursive calls and repairs have returned.
#[derive(Clone, Copy)]
enum GroupPatchMethod { Child, Remove, Add }
impl GroupPatchMethod {
    fn descriptor(self) -> (&'static CStr, &'static CStr, &'static str) {
        match self {
            Self::Child => (c"getChildAt", c"(I)Landroid/view/View;", "getChildAt"),
            Self::Remove => (c"removeViewAt", c"(I)V", "UI method"),
            Self::Add => (c"addView", c"(Landroid/view/View;I)V", "UI method"),
        }
    }
}
struct GroupPatchMethods<C, M> {
    class: Option<C>,
    methods: [Option<M>; 3],
}
impl<C, M: Copy> GroupPatchMethods<C, M> {
    fn new() -> Self { Self { class: None, methods: [None; 3] } }
    fn resolve<E>(
        &mut self, op: GroupPatchMethod, find: impl FnOnce() -> std::result::Result<C, E>,
        lookup: impl FnOnce(&C, &CStr, &CStr, &'static str) -> std::result::Result<M,E>,
    ) -> std::result::Result<M,E> {
        let slot = &mut self.methods[op as usize];
        if let Some(method) = *slot { return Ok(method); }
        let class = match &mut self.class {
            Some(class) => class,
            empty @ None => empty.insert(find()?),
        };
        let (name, sig, operation) = op.descriptor();
        let method = lookup(class, name, sig, operation)?;
        *slot = Some(method);
        Ok(method)
    }
}

// A mounted switch is reused only under the same density/theme. The
// owned thumb has constant geometry/color. The track only varies with
// its effective color; Android propagates checked/enabled drawable state
// to the installed drawables, and setChecked must still be called.
fn switch_drawable_updates(old: Option<&Node>, color: u32) -> (bool, bool) {
    let previous = old.and_then(|node| match node.kind {
        Kind::Switch(true) => Some(node.color),
        Kind::Switch(false) => Some(node.background.unwrap_or(0xff888888)),
        _ => None,
    });
    (previous != Some(color), previous.is_none())
}

fn find(node: &Node, id: i32) -> Option<&Node> {
    if node.id == id {
        Some(node)
    } else {
        node.children.iter().find_map(|child| find(child, id))
    }
}
fn system_bars(root: &Node) -> SystemBars {
    root.bars
        .unwrap_or_else(|| SystemBars::new(root.background.unwrap_or(0xffffffff)))
}

// A patch is meaningful only when native layout metrics and theme agree.
// Avoid constructing a full diff for a screen that must be remounted.
fn reconcile_plan<'a>(
    previous: &'a Node, next: &'a Node, same_metrics: bool, config: bool,
) -> Option<Vec<Op<'a>>> {
    if !same_metrics || system_bars(previous).dark_icons != system_bars(next).dark_icons {
        return None;
    }
    fn structural(ops: &[Op<'_>]) -> bool {
        ops.iter().any(|op| match op {
            Op::Child(_, nested) => structural(nested),
            Op::Insert(..) | Op::Remove(..) => true,
            _ => false,
        })
    }
    diff::plan(previous, next).filter(|ops| !(config && structural(ops)))
}

fn unchanged_mount(previous: &Node, next: &Node, ops: &[Op<'_>], config: bool) -> bool {
    !config && ops.is_empty()
        && previous.background == next.background
        && previous.bars == next.bars
}

impl State {
    pub(super) fn pointer(&self,id:i32)->bool {
        let Ok(mounted) = self.mounted.try_borrow() else { return false; };
        let Some((_, root, _, _, memo)) = mounted.as_ref() else { return false; };
        // Keep the original first-preorder result and never consult the
        // memo when the live declaration is unavailable or borrowed.
        memo.get(id, || find(root,id).is_some_and(|n|n.pointer && n.enabled))
    }
    pub(super) fn search_button(&self, id: i32) -> Option<i32> {
        // Resolve against the current declaration, not the one that built the view.
        let mounted = self.mounted.try_borrow().ok()?;
        let (_, tree, ..) = mounted.as_ref()?;
        let edit = find(tree, id)?;
        let target = edit.search_action;
        (edit.enabled && target > 0 && find(tree, target).is_none_or(|n| n.enabled))
            .then_some(target)
    }
    pub(super) fn count_written(&self, id: i32, count: u32) {
        fn update(n: &mut Node, id: i32, count: u32) -> bool {
            if let Kind::List { count: old, .. } = &mut n.kind {
                if n.id == id {
                    *old = count;
                    return true;
                }
            }
            n.children.iter_mut().any(|child| update(child, id, count))
        }
        if let Ok(mut mounted) = self.mounted.try_borrow_mut() {
            if let Some((_, tree, ..)) = mounted.as_mut() {
                update(tree, id, count);
            }
        }
    }
    /// Give the lists of a fresh description the counts they are mounted with.
    pub(super) fn refresh_counts(&self, page: &mut Node) {
        fn update(n: &mut Node, tree: &Node) {
            if let Kind::List { count, .. } = &mut n.kind {
                if let Some(Kind::List { count: now, .. }) = find(tree, n.id).map(|n| &n.kind) {
                    *count = *now;
                }
            }
            n.children.iter_mut().for_each(|child| update(child, tree));
        }
        if let Ok(mounted) = self.mounted.try_borrow() {
            if let Some((_, tree, ..)) = mounted.as_ref() {
                update(page, tree);
            }
        }
    }
    pub(super) fn density(&self) -> Option<f32> {
        self.mounted.try_borrow().ok()?.as_ref().map(|(_, _, density, ..)| *density)
    }
    pub(super) fn canvas_density(&self, id: i32) -> Option<f32> {
        let mounted = self.mounted.try_borrow().ok()?;
        let (_, tree, density, ..) = mounted.as_ref()?;
        (id > 0 && matches!(find(tree, id)?.kind, Kind::Canvas(Drawing::Dynamic(..))))
            .then_some(*density)
    }
    pub(super) fn canvas_written(&self, id: i32, drawing: &Drawing) {
        fn update(n: &mut Node, id: i32, drawing: &Drawing) -> bool {
            if n.id == id && matches!(n.kind, Kind::Canvas(Drawing::Dynamic(..))) {
                // The previous revision no longer describes what is on screen.
                n.kind = Kind::Canvas(drawing.clone());
                return true;
            }
            n.children.iter_mut().any(|child| update(child, id, drawing))
        }
        if let Ok(mut mounted) = self.mounted.try_borrow_mut() {
            if let Some((_, tree, ..)) = mounted.as_mut() {
                update(tree, id, drawing);
            }
        }
    }
    pub(super) fn text_written(&self, id: i32, text: &str) {
        if let Ok(mut mounted) = self.mounted.try_borrow_mut() {
            if let Some((_, tree, ..)) = mounted.as_mut() {
                self.text_writes.borrow_mut().write(tree, id, text);
            }
        }
    }
}
fn target(n:&Node)->bool {n.touch_target || matches!(n.kind,Kind::Button|Kind::Switch(_)) || (n.id>0 && matches!(n.kind,Kind::Canvas(_)|Kind::Image(_)|Kind::AppIcon(_)))}
fn target_size(n:&Node,v:i32)->i32 {if target(n)&&v>0 {v.max(48)}else{v}}
fn light(bg: u32) -> bool {
    ((bg >> 16) & 255) * 299 + ((bg >> 8) & 255) * 587 + (bg & 255) * 114 > 150_000
}

// Both initial surface creation and recycled-row background changes must
// use the same contrast-dependent elevation and DP-to-pixel calculation.
pub(super) fn surface_elevation(shadow: f32, density: f32, bg: u32) -> f32 {
    shadow * density * if light(bg) { 1. } else { 0.12 }
}
impl<'a, 't> Jni<'a, 't> {
    pub(super) fn description(&self,p:Obj,n:&Node)->Result<()> {
        let value=new_key(self.0,&n.description)?;
        self.void(p,VIEW,c"setContentDescription",c"(Ljava/lang/CharSequence;)V",&[if n.description.is_empty(){null()}else{obj(value.ptr)}])
    }
    fn image(&self, view: Obj, picture: &crate::ui::Picture) -> Result<()> {
        let env = self.0;
        let bitmap = env.find_class(c"android/graphics/Bitmap")?;
        let config = env.find_class(c"android/graphics/Bitmap$Config")?;
        let table = env.ready_table()?;
        // SAFETY: resolve public ARGB_8888 and createBitmap(int,int,Config).
        // The new mutable bitmap is not published until all rows are copied.
        let pixels = unsafe {
            let field = addr_of!((*table).get_static_field_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticFieldID"))?;
            let read = addr_of!((*table).get_static_object_field)
                .read()
                .ok_or(Error::MissingFunction("GetStaticObjectField"))?;
            let resolve = addr_of!((*table).get_static_method_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
            let create = addr_of!((*table).call_static_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let ty = config.0.ptr.as_ptr();
            let id = env.checked_pointer(
                field(
                    env.ptr.as_ptr(),
                    ty,
                    c"ARGB_8888".as_ptr(),
                    c"Landroid/graphics/Bitmap$Config;".as_ptr(),
                ),
                "ARGB_8888",
            )?;
            let fmt = env.owned_ref(
                read(env.ptr.as_ptr(), ty, id.as_ptr()),
                delete,
                "Bitmap.Config",
            )?;
            let ty = bitmap.0.ptr.as_ptr();
            let id = env.checked_pointer(
                resolve(
                    env.ptr.as_ptr(),
                    ty,
                    c"createBitmap".as_ptr(),
                    c"(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;".as_ptr(),
                ),
                "createBitmap",
            )?;
            let args = [
                int(picture.width as i32),
                int(picture.height as i32),
                obj(fmt.ptr),
            ];
            env.owned_ref(
                create(env.ptr.as_ptr(), ty, id.as_ptr(), args.as_ptr()),
                delete,
                "createBitmap",
            )?
        };
        // SAFETY: fresh, zero-initialized, CPU-only allocation; the library
        // checks native stride and unlocks before setImageBitmap can draw it.
        unsafe {
            env.with_app_rgba_bitmap_rows_mut(pixels.ptr, 20 * 1024 * 1024, |mut rows| {
                if rows.width() != picture.width || rows.height() != picture.height {
                    return Err(Error::ArrayAllocationFailed);
                }
                rows.copy_from_packed_rgba(&picture.pixels).map_err(|_| Error::ArrayAllocationFailed)
            })
        }
        .map_err(|_| Error::ArrayAllocationFailed)??;
        // ImageView defaults to FIT_CENTER, including upscaling small images.
        self.void(
            view,
            c"android/widget/ImageView",
            c"setImageBitmap",
            c"(Landroid/graphics/Bitmap;)V",
            &[obj(pixels.ptr)],
        )
    }
    fn ripple(&self, content: Obj, color: u32, radius: f32) -> Result<OwnedRef<'a, 't>> {
        let colors = self.static_object(
            c"android/content/res/ColorStateList",
            c"valueOf",
            c"(I)Landroid/content/res/ColorStateList;",
            &[int(color as i32)],
        )?;
        let mask = self.construct(DRAWABLE, c"()V", &[])?;
        self.void(mask.ptr, DRAWABLE, c"setColor", c"(I)V", &[int(-1)])?;
        self.void(
            mask.ptr,
            DRAWABLE,
            c"setCornerRadius",
            c"(F)V",
            &[float(radius)],
        )?;
        self.construct(c"android/graphics/drawable/RippleDrawable",c"(Landroid/content/res/ColorStateList;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;)V",&[obj(colors.ptr),obj(content),obj(mask.ptr)])
    }
    fn background(&self, view: Obj, bg: u32, radius: f32, ripple: Option<u32>) -> Result<()> {
        if radius == 0. && ripple.is_none() {
            return self.void(
                view,
                VIEW,
                c"setBackgroundColor",
                c"(I)V",
                &[int(bg as i32)],
            );
        }
        let shape = self.construct(DRAWABLE, c"()V", &[])?;
        self.void(shape.ptr, DRAWABLE, c"setColor", c"(I)V", &[int(bg as i32)])?;
        self.void(
            shape.ptr,
            DRAWABLE,
            c"setCornerRadius",
            c"(F)V",
            &[float(radius)],
        )?;
        let drawable = if let Some(color) = ripple {
            self.ripple(shape.ptr, color, radius)?
        } else {
            shape
        };
        self.void(
            view,
            VIEW,
            c"setBackground",
            c"(Landroid/graphics/drawable/Drawable;)V",
            &[obj(drawable.ptr)],
        )
    }
    fn ellipsize(&self, view: Obj) -> Result<()> {
        let env = self.0;
        let ty = env.find_class(c"android/text/TextUtils$TruncateAt")?;
        let table = env.ready_table()?;
        // SAFETY: END is a public static enum constant with this exact type.
        let end = unsafe {
            let get = addr_of!((*table).get_static_field_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticFieldID"))?;
            let read = addr_of!((*table).get_static_object_field)
                .read()
                .ok_or(Error::MissingFunction("GetStaticObjectField"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let id = get(
                env.ptr.as_ptr(),
                ty.0.ptr.as_ptr(),
                c"END".as_ptr(),
                c"Landroid/text/TextUtils$TruncateAt;".as_ptr(),
            );
            let id = env.checked_pointer(id, "TruncateAt.END")?;
            env.owned_ref(
                read(env.ptr.as_ptr(), ty.0.ptr.as_ptr(), id.as_ptr()),
                delete,
                "TruncateAt.END",
            )?
        };
        self.void(
            view,
            TEXT,
            c"setEllipsize",
            c"(Landroid/text/TextUtils$TruncateAt;)V",
            &[obj(end.ptr)],
        )
    }
    fn editor_input(&self, p: Obj, old: Option<&Node>, n: &Node) -> Result<()> {
        // android.text.InputType: only the text class accepts text flags.
        const CLASS_TEXT: i32 = 1;
        const CLASS_NUMBER: i32 = 2;
        const URI: i32 = 0x10;
        const MULTI_LINE: i32 = 0x20000;
        const NO_SUGGESTIONS: i32 = 0x80000;
        let text = CLASS_TEXT | if n.multiline { MULTI_LINE } else { 0 };
        let hint = match n.input_type {
            InputType::Text => text,
            InputType::Uri => text | URI | NO_SUGGESTIONS,
            InputType::Number if !n.multiline => CLASS_NUMBER,
            InputType::Plain | InputType::Number => text | NO_SUGGESTIONS,
        };
        if old.is_none_or(|a| a.multiline != n.multiline) {
            // Single-line editors scroll horizontally. Changing the transformation
            // can replace the Editable, so retain both ends of a live selection.
            let selection = if old.is_some() {
                Some((
                    self.integer(p, TEXT, c"getSelectionStart")?,
                    self.integer(p, TEXT, c"getSelectionEnd")?,
                ))
            } else {
                None
            };
            self.void(p, TEXT, c"setSingleLine", c"(Z)V", &[flag(!n.multiline)])?;
            if let Some((start, end)) = selection {
                let len = self.integer(p, TEXT, c"length")?;
                if start >= 0 && end >= 0 && start.max(end) <= len {
                    self.void(p, EDIT, c"setSelection", c"(II)V", &[int(start), int(end)])?;
                }
            }
        }
        if old.is_none() {
            // Keep the original text key listener even for a numeric keyboard:
            // a DigitsKeyListener would silently strip characters from pastes.
            self.void(p, TEXT, c"setInputType", c"(I)V", &[int(text)])?;
            if hint == text {
                return Ok(());
            }
        }
        // Change only the IME hint, not the listener, typeface or draft.
        self.void(p, TEXT, c"setRawInputType", c"(I)V", &[int(hint)])
    }
    fn text_style(&self, p: Obj, n: &Node) -> Result<()> {
        if matches!(n.kind, Kind::Button) {
            self.void(p, TEXT, c"setAllCaps", c"(Z)V", &[flag(false)])?;
            self.void(
                p,
                VIEW,
                c"setStateListAnimator",
                c"(Landroid/animation/StateListAnimator;)V",
                &[null()],
            )?;
            self.void(p, VIEW, c"setElevation", c"(F)V", &[float(0.)])?;
            self.void(p, TEXT, c"setMinWidth", c"(I)V", &[int(0)])?;
            self.void(p, VIEW, c"setMinimumWidth", c"(I)V", &[int(0)])?;
        }
        if matches!(n.kind, Kind::Edit) {
            // Drafts belong to App::pause; do not parcel unbounded text or
            // restore stale editor IDs over a different note after recreation.
            self.void(p, VIEW, c"setSaveEnabled", c"(Z)V", &[flag(false)])?;
            self.editor_input(p, None, n)?;
            self.string(p, c"setHint", &n.hint)?;
            self.void(
                p,
                TEXT,
                c"setHintTextColor",
                c"(I)V",
                &[int(((n.color & 0xffffff) | 0x88000000) as i32)],
            )?;
        }
        let gravity = match n.align {
            Align::Left => 3,
            Align::Center => 1,
            Align::Right => 5,
        } | if n.multiline { 48 } else { 16 };
        self.void(p, TEXT, c"setGravity", c"(I)V", &[int(gravity)])?;
        self.void(p, TEXT, c"setTextSize", c"(F)V", &[float(n.size)])?;
        self.void(p, TEXT, c"setTextColor", c"(I)V", &[int(n.color as i32)])?;
        self.void(p, TEXT, c"setIncludeFontPadding", c"(Z)V", &[flag(false)])?;
        self.typography(p, None, n)?;
        if n.lines > 0 {
            self.void(p, TEXT, c"setMaxLines", c"(I)V", &[int(n.lines)])?;
            if !matches!(n.kind, Kind::Edit) {
                self.ellipsize(p)?;
            }
        }
        self.content(p, n)
    }
    fn child(&self, p: Obj, index: usize) -> Result<OwnedRef<'a, 't>> {
        self.patch_child(&mut GroupPatchMethods::new(), p, index)
    }
    fn patch_method(&self, methods: &mut GroupPatchMethods<LocalClass<'a, 't>, Obj>, op: GroupPatchMethod) -> Result<Obj> {
        methods.resolve(op, || self.0.find_class(GROUP),
            |class, name, sig, operation| method_id(self.0, class, name, sig, operation))
    }
    fn patch_void(&self, methods: &mut GroupPatchMethods<LocalClass<'a, 't>, Obj>, p: Obj, op: GroupPatchMethod, args: &[JValue]) -> Result<()> {
        let method = self.patch_method(methods, op)?;
        self.call_resolved_void(p, method, args)
    }
    fn patch_child(&self, methods: &mut GroupPatchMethods<LocalClass<'a, 't>, Obj>, p: Obj, index: usize) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let method = self.patch_method(methods, GroupPatchMethod::Child)?;
        let table = env.ready_table()?;
        // SAFETY: the plan addresses only child slots of our own native ViewGroups.
        unsafe {
            let call = addr_of!((*table).call_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            env.owned_ref(
                call(
                    env.ptr.as_ptr(),
                    p.as_ptr(),
                    method.as_ptr(),
                    [int(index as i32)].as_ptr(),
                ),
                delete,
                "UI child",
            )
        }
    }
    pub(super) fn focus_method(&self, p: Obj, method: &CStr) -> Result<bool> {
        let env = self.0;
        let ty = env.find_class(VIEW)?;
        let mid = method_id(env, &ty, method, c"()Z", "View focus")?;
        let table = env.ready_table()?;
        let result = unsafe {
            let call = addr_of!((*table).call_boolean_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            call(env.ptr.as_ptr(), p.as_ptr(), mid.as_ptr(), ptr::null())
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(result != 0)
    }
}

struct Layout<'a, 't> {
    screen: &'a Screen,
    j: Jni<'a, 't>,
    activity: Obj,
    /// The Activity seen through a light or dark theme, for new views.
    context: Obj,
    dark: bool,
    listener: Obj,
    keys: Obj,
    density: f32,
    config: bool,
    row: bool,
}
impl<'a, 't> Layout<'a, 't> {
    fn px(&self, dp: i32) -> i32 {
        (dp as f32 * self.density).round() as i32
    }
    fn dimension(&self, dp: i32) -> JValue {
        int(match dp {
            Node::HAIRLINE => 1,
            _ if dp < 0 => dp.max(-2),
            _ => self.px(dp),
        })
    }
    fn sides(&self, e: Edges) -> [JValue; 4] {
        [e.left, e.top, e.right, e.bottom].map(|v| int(self.px(v)))
    }
    fn params(&self, frame: bool, child: &Node) -> Result<OwnedRef<'a, 't>> {
        let w = self.dimension(target_size(child,child.width));
        // Plain View measures WRAP_CONTENT as the entire available span.
        // A horizontal spacer must not stretch the row vertically.
        let h = if matches!(child.kind, Kind::Space) && child.height == -2 {
            int(0)
        } else {
            self.dimension(target_size(child,child.height))
        };
        let params = if frame {
            self.j.construct(FRAME_PARAMS, c"(II)V", &[w, h])?
        } else {
            self.j
                .construct(PARAMS, c"(IIF)V", &[w, h, float(child.weight)])?
        };
        self.j.void(
            params.ptr,
            c"android/view/ViewGroup$MarginLayoutParams",
            c"setMargins",
            c"(IIII)V",
            &self.sides(child.margin),
        )?;
        Ok(params)
    }
    fn add(&self, parent: Obj, frame: bool, child: &Node, index: i32) -> Result<()> {
        let view = self.build(child)?;
        let params = self.params(frame, child)?;
        self.j.void(
            parent,
            GROUP,
            c"addView",
            c"(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;)V",
            &[obj(view.ptr), int(index), obj(params.ptr)],
        )
    }
    fn frame(&self) -> Frame<'a, 't> {
        Frame {
            j: Jni(self.j.0),
            activity: self.activity,
            screen: self.screen,
        }
    }
    fn set(&self, p: Obj, frame: bool, a: &Node, b: &Node) -> Result<()> {
        let j = &self.j;
        if a.touch_target!=b.touch_target || a.width != b.width
            || a.height != b.height
            || a.margin != b.margin
            || a.weight != b.weight
        {
            let params = self.params(frame, b)?;
            j.void(
                p,
                VIEW,
                c"setLayoutParams",
                c"(Landroid/view/ViewGroup$LayoutParams;)V",
                &[obj(params.ptr)],
            )?;
        }
        let clickable = clickable(b);
        if a.background != b.background
            || a.radius != b.radius
            || a.ripple != b.ripple
            || a.shadow != b.shadow
        {
            self.surface(p, b, clickable)?;
        }
        if a.list_divider != b.list_divider && matches!(b.kind, Kind::List { .. }) {
            self.divider(p, b)?;
        }
        if a.hide_ime != b.hide_ime {
            self.visibility(p, b)?;
        }
        if a.ripple != b.ripple
            || a.padding != b.padding
            || a.background != b.background
            || a.radius != b.radius
        {
            j.void(p, VIEW, c"setPadding", c"(IIII)V", &self.sides(b.padding))?;
        }
        if a.enabled != b.enabled {
            j.void(p, VIEW, c"setEnabled", c"(Z)V", &[flag(b.enabled)])?;
        }
        if (a.draggable || a.pointer) && a.enabled != b.enabled || a.draggable!=b.draggable || a.pointer!=b.pointer {
            self.drag(p, (b.pointer || (clickable && b.draggable)) && b.enabled)?;
        }
        self.extras(p,Some(a),b)?;
        match &b.kind {
            Kind::Canvas(drawing)=>{
                if !matches!(&a.kind,Kind::Canvas(old) if old==drawing){self.screen.drawings.bind(&self.frame(),p,drawing,self.density,false)?;}
            }
            Kind::Edit | Kind::Button | Kind::Text => {
                let editor = matches!(b.kind, Kind::Edit);
                let mode_changed =
                    editor && (a.input_type != b.input_type || a.multiline != b.multiline);
                let search_changed = editor && ((a.search_action > 0) != (b.search_action > 0));
                if editor {
                    if a.hint != b.hint {
                        j.string(p, c"setHint", &b.hint)?;
                    }
                    if a.color != b.color {
                        j.void(
                            p,
                            TEXT,
                            c"setHintTextColor",
                            c"(I)V",
                            &[int(((b.color & 0xffffff) | 0x88000000) as i32)],
                        )?;
                    }
                    if mode_changed {
                        j.editor_input(p, Some(a), b)?;
                    }
                    if search_changed || a.input_type != b.input_type {
                        self.frame().bind_search(p, b.search_action > 0, b.input_type == InputType::Uri)?;
                    }
                }
                if a.color != b.color {
                    j.void(p, TEXT, c"setTextColor", c"(I)V", &[int(b.color as i32)])?;
                }
                if a.size != b.size {
                    j.void(p, TEXT, c"setTextSize", c"(F)V", &[float(b.size)])?;
                }
                j.typography(p, Some(a), b)?;
                if a.align != b.align || a.multiline != b.multiline {
                    let gravity = match b.align {
                        Align::Left => 3,
                        Align::Center => 1,
                        Align::Right => 5,
                    } | if b.multiline { 48 } else { 16 };
                    j.void(p, TEXT, c"setGravity", c"(I)V", &[int(gravity)])?;
                }
                // setSingleLine also resets the native line limit.
                if a.lines != b.lines || (editor && a.multiline != b.multiline && b.lines > 0) {
                    let lines = if b.lines > 0 {
                        b.lines
                    } else if editor && !b.multiline {
                        1
                    } else {
                        i32::MAX
                    };
                    j.void(p, TEXT, c"setMaxLines", c"(I)V", &[int(lines)])?;
                    if !matches!(b.kind, Kind::Edit) {
                        if b.lines > 0 {
                            j.ellipsize(p)?;
                        } else {
                            j.void(
                                p,
                                TEXT,
                                c"setEllipsize",
                                c"(Landroid/text/TextUtils$TruncateAt;)V",
                                &[null()],
                            )?;
                        }
                    }
                }
                // A configuration change can arrive after autosave, while a newer
                // edit is still in the IME. Never replay the saved text then.
                if (a.text != b.text
                    || a.spans != b.spans
                    || (a.mono != b.mono && !b.spans.is_empty()))
                    && !(self.config && editor)
                {
                    let written = j.content_written(p, b)?;
                    if written && editor {
                        self.screen.actions.overwritten(b.id);
                    }
                }
                // Refresh the active IME only after both its hint and action are final.
                if (mode_changed || search_changed) && j.focus_method(p, c"hasFocus")? {
                    self.frame().restart_input(p)?;
                }
            }
            Kind::Image(pic) => {
                if !matches!(&a.kind,Kind::Image(old) if std::sync::Arc::ptr_eq(&old.pixels,&pic.pixels))
                {
                    j.image(p, pic)?;
                }
            }
            Kind::AppIcon(pkg) => {
                if !matches!(&a.kind,Kind::AppIcon(old) if old==pkg) {
                    self.frame().bind_icon(p, pkg)?;
                }
            }
            Kind::List { count, .. } if !matches!(a.kind, Kind::List { count: n, .. } if n == *count) => {
                self.frame().patch_list_count(b.id, *count)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn apply(&self, p: Obj, frame: bool, n: &Node, ops: &[Op<'_>], methods: &mut GroupPatchMethods<LocalClass<'a, 't>, Obj>) -> Result<()> {
        let j = &self.j;
        let scroll = matches!(n.kind, Kind::Scroll | Kind::ScrollX);
        for op in ops {
            match op {
                Op::Duplicate => report(j.0, &"Duplicate sibling key/ID; using position"),
                Op::Set(a, b) => self.set(p, frame, a, b)?,
                Op::Child(i, nested) => {
                    self.apply(j.patch_child(methods, p, *i)?.ptr, scroll, &n.children[*i], nested, methods)?
                }
                Op::Insert(i, child) => self.add(p, scroll, child, *i as i32)?,
                Op::Remove(i, old) => {
                    let v = j.patch_child(methods, p, *i)?;
                    if j.focus_method(v.ptr, c"hasFocus")? {
                        self.frame().hide_keyboard();
                    }
                    self.screen.lists.remove(old);
                    self.screen.actions.remove(old);
                    j.patch_void(methods, p, GroupPatchMethod::Remove, &[int(*i as i32)])?;
                }
                Op::Move(from, to) => {
                    let v = j.patch_child(methods, p, *from)?;
                    let focus = if j.focus_method(v.ptr, c"hasFocus")? {
                        Some(j.object(v.ptr, VIEW, c"findFocus", c"()Landroid/view/View;")?)
                    } else {
                        None
                    };
                    j.patch_void(methods, p, GroupPatchMethod::Remove, &[int(*from as i32)])?;
                    j.patch_void(methods, p, GroupPatchMethod::Add, &[obj(v.ptr), int(*to as i32)])?;
                    if let Some(focus) = focus {
                        j.focus_method(focus.ptr, c"requestFocus")?;
                    }
                }
            }
        }
        Ok(())
    }
    fn extras(&self,p:Obj,a:Option<&Node>,n:&Node)->Result<()> {
        let j=&self.j;
        if a.map_or("",|o|o.description.as_str())!=n.description {
            j.description(p,n)?;
        }
        if a.is_some_and(target)!=target(n){
            let size=if target(n){self.px(48)}else{0};
            for name in [c"setMinimumWidth",c"setMinimumHeight"]{j.void(p,VIEW,name,c"(I)V",&[int(size)])?;}
        }
        if a.is_some_and(|o|o.selected)!=n.selected {j.void(p,VIEW,c"setSelected",c"(Z)V",&[flag(n.selected)])?;}
        if a.is_some_and(|o|o.long_click)!=n.long_click && n.id>0 && !self.row {self.frame().bind_long(p,n.long_click)?;}
        if a.is_some_and(|o|o.on_edit)!=n.on_edit && matches!(n.kind,Kind::Edit){self.frame().bind_edit(p,n)?;}
        if let Kind::Switch(checked)=n.kind {
            let switch=c"android/widget/Switch";
            if a.is_none(){
                j.void(p,switch,c"setShowText",c"(Z)V",&[flag(false)])?;
                j.void(p,switch,c"setSwitchMinWidth",c"(I)V",&[int(self.px(52))])?;
                j.void(p,TEXT,c"setGravity",c"(I)V",&[int(17)])?;
            }
            // Our own setChecked must not look like a user toggle to `toggle_changed`.
            let _own = OwnToggle::begin();
            j.void(p,switch,c"setChecked",c"(Z)V",&[flag(checked)])?;
            drop(_own);
            let color=if checked{n.color}else{n.background.unwrap_or(0xff888888)};
            // The thumb fills the track's height; its own inset leaves the rim.
            let (track, thumb) = switch_drawable_updates(a, color);
            for (method,w,h,bg,rim,refresh) in [(c"setTrackDrawable",52,28,color,0,track),(c"setThumbDrawable",20,20,0xffffffff,4,thumb)]{
                if !refresh {continue;}
                let shape=j.construct(DRAWABLE,c"()V",&[])?;
                j.void(shape.ptr,DRAWABLE,c"setColor",c"(I)V",&[int(bg as i32)])?;
                j.void(shape.ptr,DRAWABLE,c"setCornerRadius",c"(F)V",&[float(14.*self.density)])?;
                j.void(shape.ptr,DRAWABLE,c"setSize",c"(II)V",&[int(self.px(w)),int(self.px(h))])?;
                let shape=j.construct(c"android/graphics/drawable/InsetDrawable",c"(Landroid/graphics/drawable/Drawable;I)V",&[obj(shape.ptr),int(self.px(rim))])?;
                j.void(p,switch,method,c"(Landroid/graphics/drawable/Drawable;)V",&[obj(shape.ptr)])?;
            }
        }
        Ok(())
    }
    fn drag(&self, p: Obj, enabled: bool) -> Result<()> {
        if !enabled {
            return self.j.void(
                p,
                VIEW,
                c"setOnTouchListener",
                c"(Landroid/view/View$OnTouchListener;)V",
                &[null()],
            );
        }
        self.screen.drag_listener(self.j.0, self.activity)?;
        let touch = self.screen.touch.borrow();
        let instance = touch
            .as_ref()
            .ok_or(Error::InvalidClassName)?
            .local(self.j.0)?;
        self.j.void(
            p,
            VIEW,
            c"setOnTouchListener",
            c"(Landroid/view/View$OnTouchListener;)V",
            &[obj(instance.0.ptr)],
        )
    }
    fn build(&self, n: &Node) -> Result<OwnedRef<'a, 't>> {
        let name = match n.kind {
            Kind::Row | Kind::Column => LINEAR,
            Kind::Scroll => SCROLL,
            Kind::ScrollX => SCROLL_X,
            Kind::List { .. } => c"android/widget/ListView",
            Kind::Button => BUTTON,
            Kind::Edit => EDIT,
            Kind::Space | Kind::Canvas(_) => VIEW,
            Kind::Switch(_)=>c"android/widget/Switch",
            Kind::Image(_) | Kind::AppIcon(_) => c"android/widget/ImageView",
            Kind::Text => TEXT,
        };
        let v = self
            .j
            .construct(name, c"(Landroid/content/Context;)V", &[obj(self.context)])?;
        let p = v.ptr;
        let action = self.row && n.row_action > 0;
        let clickable = action || (clickable(n) && !(self.row && matches!(n.kind, Kind::Canvas(_))));
        if action {
            // Leave View.NO_ID intact: recycled children must not shadow a page ID
            // in findViewById. Only the action, never a row position, is retained.
            let tag = self.j.construct(c"java/lang/Integer", c"(I)V", &[int(n.row_action)])?;
            self.j.void(p, VIEW, c"setTag", c"(Ljava/lang/Object;)V", &[obj(tag.ptr)])?;
        } else if n.id > 0 {
            self.j.void(p, VIEW, c"setId", c"(I)V", &[int(n.id)])?;
        }
        match n.kind {
            Kind::Column | Kind::Row => {
                self.j.void(
                    p,
                    LINEAR,
                    c"setOrientation",
                    c"(I)V",
                    &[int(i32::from(matches!(n.kind, Kind::Column)))],
                )?;
                self.j
                    .void(p, LINEAR, c"setBaselineAligned", c"(Z)V", &[flag(false)])?;
                if matches!(n.kind, Kind::Row) {
                    self.j.void(p, LINEAR, c"setGravity", c"(I)V", &[int(19)])?;
                }
            }
            Kind::Scroll | Kind::ScrollX => {
                self.j
                    .void(p, name, c"setFillViewport", c"(Z)V", &[flag(true)])?
            }
            Kind::List {
                count,
                row_dp,
                first,
                fast,
            } => {
                if fast {
                    // Android shows the thumb while scrolling and only when
                    // the content is several screens long.
                    self.j
                        .void(p, name, c"setFastScrollEnabled", c"(Z)V", &[flag(true)])?;
                }
                self.screen.lists.install(
                    &self.j,
                    self.activity,
                    &v,
                    n.id,
                    count,
                    self.px(row_dp).max(1),
                    self.density,
                    first,
                )?;
            }
            Kind::Edit | Kind::Text | Kind::Button => self.j.text_style(p, n)?,
            Kind::Image(ref picture) => self.j.image(p, picture)?,
            Kind::AppIcon(ref package) => self.frame().bind_icon(p, package)?,
            Kind::Canvas(ref drawing)=>self.screen.drawings.bind(&self.frame(),p,drawing,self.density,true)?,
            Kind::Space | Kind::Switch(_) => {}
        }
        if n.background.is_some() || n.radius > 0. || clickable || n.shadow > 0. {
            self.surface(p, n, clickable)?;
        }
        if n.hide_ime {
            self.visibility(p, n)?;
        }
        if n.list_divider.is_some() && matches!(n.kind, Kind::List { .. }) {
            self.divider(p, n)?;
        }
        self.j
            .void(p, VIEW, c"setPadding", c"(IIII)V", &self.sides(n.padding))?;
        let toggle = match n.kind {
            Kind::Switch(_) => Some(self.screen.toggle_listeners(&self.j, self.activity)?),
            _ => None,
        };
        if let Some((_, changed)) = &toggle {
            // Every user toggle (tap, thumb drag, accessibility) goes through
            // setChecked, so this one listener sees all of them.
            self.j.void(
                p,
                c"android/widget/CompoundButton",
                c"setOnCheckedChangeListener",
                c"(Landroid/widget/CompoundButton$OnCheckedChangeListener;)V",
                &[obj(changed.0.ptr)],
            )?;
        }
        if clickable {
            self.j.void(
                p,
                VIEW,
                c"setOnClickListener",
                c"(Landroid/view/View$OnClickListener;)V",
                &[obj(toggle.as_ref().map_or(self.listener, |(tap, _)| tap.0.ptr))],
            )?;
        }
        if clickable
            || matches!(
                n.kind,
                Kind::Edit | Kind::Scroll | Kind::ScrollX | Kind::List { .. }
            )
        {
            self.j.void(
                p,
                VIEW,
                c"setOnKeyListener",
                c"(Landroid/view/View$OnKeyListener;)V",
                &[obj(self.keys)],
            )?;
        }
        if n.search_action > 0 || (matches!(n.kind, Kind::Edit) && n.input_type == InputType::Uri) {
            self.frame().bind_search(p, n.search_action > 0, n.input_type == InputType::Uri)?;
        }
        self.extras(p,None,n)?;
        if !self.row && n.enabled && (n.pointer || (clickable && n.draggable)) {
            self.drag(p, true)?;
        }
        if !n.enabled {
            self.j
                .void(p, VIEW, c"setEnabled", c"(Z)V", &[flag(false)])?;
        }
        for child in &n.children {
            self.add(p, matches!(n.kind, Kind::Scroll | Kind::ScrollX), child, -1)?;
        }
        Ok(v)
    }
}

impl Screen {
    /// The two listeners every Switch gets: a click listener that does
    /// nothing (the click is delivered from the checked change), and the
    /// checked-change listener `toggle_changed`.
    fn toggle_listeners<'a, 't>(
        &self,
        j: &Jni<'a, 't>,
        activity: Obj,
    ) -> Result<(LocalInstance<'a, 't>, LocalInstance<'a, 't>)> {
        if self.layout.toggle.get().is_none() {
            let vm = VM.get().ok_or(Error::NullVm)?;
            let tap = j.listener(
                activity,
                c"dev.lutinrs.ui.Toggle",
                "Landroid/view/View$OnClickListener;",
                crate::Method { name: "onClick", params: &["Landroid/view/View;"], ret: "V" },
                NativeMethod::new(
                    c"onClick",
                    c"(Landroid/view/View;)V",
                    NonNull::new(toggle_tap as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            )?;
            let changed = j.listener(
                activity,
                c"dev.lutinrs.ui.ToggleChange",
                "Landroid/widget/CompoundButton$OnCheckedChangeListener;",
                crate::Method {
                    name: "onCheckedChanged",
                    params: &["Landroid/widget/CompoundButton;", "Z"],
                    ret: "V",
                },
                NativeMethod::new(
                    c"onCheckedChanged",
                    c"(Landroid/widget/CompoundButton;Z)V",
                    NonNull::new(toggle_changed as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            )?;
            // SAFETY: generated stateless native listeners with no constructor.
            let (tap, changed) = unsafe { (tap.alloc_instance()?, changed.alloc_instance()?) };
            let _ = self.layout.toggle.set((vm.keep_instance(&tap)?, vm.keep_instance(&changed)?));
        }
        let (tap, changed) = self.layout.toggle.get().ok_or(Error::InvalidClassName)?;
        Ok((tap.local(j.0)?, changed.local(j.0)?))
    }
}

thread_local! {
    /// Depth of setChecked calls made by the bridge itself on this thread.
    static OWN_TOGGLE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Marks a setChecked made by the bridge (a render or a revert) for as long
/// as it lives, so `toggle_changed` does not treat it as a user toggle.
struct OwnToggle;
impl OwnToggle {
    fn begin() -> Self {
        OWN_TOGGLE.with(|depth| depth.set(depth.get() + 1));
        OwnToggle
    }
    fn active() -> bool {
        OWN_TOGGLE.with(|depth| depth.get() > 0)
    }
}
impl Drop for OwnToggle {
    fn drop(&mut self) {
        OWN_TOGGLE.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// A Switch's click listener. `CompoundButton.performClick` has already
/// toggled the view, and `toggle_changed` has already reverted it and
/// delivered the click, so there is nothing left to do here. It exists so
/// the view keeps the click sound and its accessibility click action.
extern "system" fn toggle_tap(_: *mut c_void, _: *mut c_void, _: *mut c_void) {}

/// Every user toggle of a Switch reaches `setChecked` (a tap through
/// `performClick`, a thumb drag through `Switch.stopDrag`, an accessibility
/// click), and so this listener, but only a tap ever reached a click
/// listener. Flip the view back first, then deliver the ordinary click: the
/// declaration alone decides `checked`, and the render the click causes (or a
/// list row rebuilt later) calls `setChecked` when the App changed it. The
/// App sees the same `App::click(id)` for a tap and for a drag. Changes the
/// bridge makes itself (`OwnToggle`) are ignored.
extern "system" fn toggle_changed(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    checked: u8,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if OwnToggle::active() {
            return;
        }
        // SAFETY: these arguments come only from the registered JNI native.
        let (Ok(env), Some(receiver), Some(view)) =
            (unsafe { Env::from_raw(raw) }, NonNull::new(receiver), NonNull::new(view))
        else {
            return;
        };
        {
            let _own = OwnToggle::begin();
            let back = [flag(checked == 0)];
            if let Err(e) = Jni(&env).void(view, c"android/widget/CompoundButton", c"setChecked", c"(Z)V", &back) {
                report(&env, &e);
            }
        }
        // Only a clickable Switch (it got the tap listener) reports to the App;
        // any other Switch just keeps its declared state.
        match Jni(&env).focus_method(view, c"hasOnClickListeners") {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => return report(&env, &e),
        }
        let screens = SCREENS.with(|s| s.borrow().iter().filter_map(Weak::upgrade).collect::<Vec<_>>());
        for screen in screens {
            let click = (|| -> Result<_> {
                let Some((_, own)) = screen.layout.toggle.get() else { return Ok(None) };
                // SAFETY: both are live references on this thread.
                if !unsafe { env.is_same_object(own.local(&env)?.0.ptr, receiver) }? {
                    return Ok(None);
                }
                screen.click.local(&env).map(Some)
            })();
            match click {
                Ok(None) => continue,
                // The shared click path checks the Activity state and the view's ID.
                Ok(Some(click)) => super::click(raw, click.0.ptr.as_ptr(), view.as_ptr()),
                Err(e) => report(&env, &e),
            }
            return;
        }
    }));
}

impl<'a, 't> Frame<'a, 't> {
    pub(super) fn build_row(&self, node: &Node, density: f32) -> Result<OwnedRef<'a, 't>> {
        let listener = self.screen.click.local(self.j.0)?;
        let keys = self.screen.keys.local(self.j.0)?;
        let themed = self.screen.layout.themed.borrow();
        let (dark, context) = themed.as_ref().ok_or(Error::InvalidClassName)?;
        let context = context.local(self.j.0)?;
        Layout {
            screen: self.screen,
            activity: self.activity,
            context: context.0.ptr,
            dark: *dark,
            j: Jni(self.j.0),
            listener: listener.0.ptr,
            keys: keys.0.ptr,
            density,
            config: false,
            row:true,
        }
        .build(node)
    }
    /// Text cursors, selection handles, scroll bars and thumbs take their
    /// colors from the view's theme, which must follow the page, not the
    /// one theme named in the manifest.
    fn themed(&self, dark: bool) -> Result<LocalInstance<'a, 't>> {
        let mut themed = self.screen.layout.themed.borrow_mut();
        if themed.as_ref().is_none_or(|(d, _)| *d != dark) {
            // ThemeOverlay.Material.Dark / ThemeOverlay.Material.Light
            let style = if dark { 16974411 } else { 16974410 };
            let context = self.j.construct(
                c"android/view/ContextThemeWrapper",
                c"(Landroid/content/Context;I)V",
                &[obj(self.activity), int(style)],
            )?;
            let vm = VM.get().ok_or(Error::NullVm)?;
            *themed = Some((dark, vm.keep_instance(&LocalInstance(context))?));
        }
        let (_, context) = themed.as_ref().ok_or(Error::NullVm)?;
        context.local(self.j.0)
    }
    pub(super) fn replace_image(&self, id: i32, picture: Picture) -> Result<()> {
        let Ok(mut mounted) = self.screen.layout.mounted.try_borrow_mut() else { return Ok(()) };
        let Some((outer, tree, ..)) = mounted.as_mut() else { return Ok(()) };
        diff::update_image(tree, id, picture, |path, picture| {
            // As in reconciliation, the root is child zero of the mounted frame.
            let mut methods = GroupPatchMethods::new();
            let mut view = outer.local(self.j.0)?.0;
            for index in std::iter::once(0).chain(path.iter().copied()) {
                view = self.j.patch_child(&mut methods, view.ptr, index)?;
            }
            let class = self.j.0.find_class(c"android/widget/ImageView")?;
            // SAFETY: view owns the live local returned by getChildAt.
            if !unsafe { class.is_instance(view.ptr) }? {
                return Err(Error::UnexpectedJavaType("ImageView"));
            }
            // The renderer can still be using the old bitmap. Never rewrite or recycle it.
            self.j.image(view.ptr, picture)
        })
    }
    pub(super) fn bind_icon(&self, p: Obj, package: &str) -> Result<()> {
        let mut cache = self.screen.layout.icons.borrow_mut();
        let picture = if let Some(i) = cache.iter().position(|(pkg, _)| pkg == package) {
            cache.remove(i).and_then(|(_, picture)| picture)
        } else {
            self.app_icon(package)
        };
        if cache.len() >= 48 {
            cache.pop_front();
        }
        cache.push_back((package.to_string(), picture.clone()));
        if let Some(pic) = picture {
            self.j.image(p, &pic)
        } else {
            self.j.void(
                p,
                c"android/widget/ImageView",
                c"setImageBitmap",
                c"(Landroid/graphics/Bitmap;)V",
                &[null()],
            )
        }
    }
    pub(super) fn render(&self, node: Node) -> Result<()> {
        self.reconcile(node, false)
    }
    pub(super) fn render_config(&self, node: Node) -> Result<()> {
        self.reconcile(node, true)
    }
    fn reconcile(&self, mut node: Node, config: bool) -> Result<()> {
        let env = self.j.0;
        node.width = -1;
        node.height = -1;
        let metrics = unsafe { env.app_resource_metrics(self.activity) }?;
        let bars = system_bars(&node);
        let dark = !bars.dark_icons;
        let mounted = &self.screen.layout.mounted;
        // Read the current font before taking the mount; a failed native
        // configuration query must not retire the last displayed tree.
        let old_font = mounted.borrow().as_ref().map(|m| m.3);
        let scale = if config || old_font.is_none() {
            unsafe { env.app_configuration(self.activity) }?.font_scale
        } else {
            old_font.unwrap_or(1.)
        };
        #[cfg(debug_assertions)]
        bars::check_ids(env, &node);
        self.screen.layout.text_writes.borrow_mut().clear();
        let mut old = mounted.take();
        let plan = old.as_ref().and_then(|(_, previous, density, font, _)| {
            reconcile_plan(previous, &node, *density == metrics.density && *font == scale, config)
        });
        if old.as_ref().zip(plan.as_deref()).is_some_and(|((_, previous, ..), ops)| {
            unchanged_mount(previous, &node, ops, config)
        }) {
            // No native setters, bar updates or configuration refreshes.
            // Preserve the mounted view and advance only its Rust description.
            drop(plan);
            let (outer, _, density, font, _) = old.take().expect("checked mount");
            mounted.replace(Some((outer, node, density, font, PointerMemo::default())));
            return Ok(());
        }
        // Prepare JNI refs only when a patch or a fresh mount needs them.
        // None of this changes the displayed tree; restore it if preparation
        // fails instead of forgetting the previously mounted controls.
        let prepared = (|| -> Result<_> {
            let listener = self.screen.click.local(env)?;
            let keys = self.screen.keys.local(env)?;
            let context = self.themed(dark)?;
            Ok((listener, keys, context))
        })();
        let (listener, keys, context) = match prepared {
            Ok(refs) => refs,
            Err(error) => {
                drop(plan);
                mounted.replace(old);
                return Err(error);
            }
        };
        let layout = Layout {
            screen: self.screen,
            j: Jni(env),
            activity: self.activity,
            context: context.0.ptr,
            dark,
            listener: listener.0.ptr,
            keys: keys.0.ptr,
            density: metrics.density,
            config,
            row:false,
        };
        let mut page = None;
        if let Some((outer, previous, ..)) = old.as_ref() {
            // Views keep the theme they were created with.
            let retheme = system_bars(previous).dark_icons == dark;
            if config {
                self.screen.layout.icons.borrow_mut().clear();
            }
            if let Some(ops) = plan {
                let result = (|| -> Result<()> {
                    let container = outer.local(env)?;
                    if !ops.is_empty() {
                        let mut methods = GroupPatchMethods::new();
                        let root = self.j.patch_child(&mut methods, container.0.ptr, 0)?;
                        layout.apply(root.ptr, true, &node, &ops, &mut methods)?;
                    }
                    if previous.background != node.background
                        || previous.bars != node.bars
                        || config
                    {
                        self.paint_bars(container.0.ptr, bars)?;
                    }
                    if config {
                        self.screen.lists.refresh(&self.j)?;
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        let (outer, _, density, font, _) = old.take().expect("checked mount");
                        mounted.replace(Some((outer, node, density, font, PointerMemo::default())));
                        return Ok(());
                    }
                    Err(e) => report(env, &e), // Repair a partially applied patch with a clean mount.
                }
            }
            let same = (config || retheme) && previous.key == node.key;
            page = self.transition(previous, &node, same);
            if !same {
                self.hide_keyboard();
            }
        }
        drop(old);
        self.screen.gesture.set(None);
        self.screen.lists.reset();
        self.screen.actions.reset();
        self.screen.drawings.reset();
        let outer = self.j.construct(
            FRAME,
            c"(Landroid/content/Context;)V",
            &[obj(self.activity)],
        )?;
        self.install_insets(outer.ptr)?;
        self.j.void(
            outer.ptr,
            VIEW,
            c"setFocusableInTouchMode",
            c"(Z)V",
            &[flag(true)],
        )?;
        self.j.void(
            outer.ptr,
            VIEW,
            c"setOnKeyListener",
            c"(Landroid/view/View$OnKeyListener;)V",
            &[obj(keys.0.ptr)],
        )?;
        layout.add(outer.ptr, true, &node, -1)?;
        self.j.void(
            self.activity,
            ACTIVITY,
            c"setContentView",
            c"(Landroid/view/View;)V",
            &[obj(outer.ptr)],
        )?;
        // After a screen replacement no child necessarily has focus. Give
        // legacy BACK events a destination without opening the soft keyboard.
        self.j.focus_method(outer.ptr, c"requestFocus")?;
        let global = VM
            .get()
            .ok_or(Error::InvalidClassName)?
            .keep_instance(&LocalInstance(outer))?;
        if let Some((page, config)) = page {
            if let Err(e) = self.restore_page(page, &node, config) {
                report(env, &e);
            }
        }
        mounted.replace(Some((global, node, metrics.density, scale, PointerMemo::default())));
        self.paint_bars(mounted.borrow().as_ref().unwrap().0.local(env)?.0.ptr, bars)
    }
}


#[cfg(test)]
#[test]
fn quiet_mount_requires_identical_visuals_metrics_and_no_config_refresh() {
    let a = Node::column(vec![Node::text("old").id(2)]).key("page");
    let unchanged = a.clone();
    let ops = reconcile_plan(&a, &unchanged, true, false).unwrap();
    assert!(unchanged_mount(&a, &unchanged, &ops, false));
    assert!(reconcile_plan(&a,&unchanged,false,false).is_none());
    assert!(!unchanged_mount(&a,&unchanged,&ops,true));
    let mut changed=a.clone(); changed.children[0].text="new".into();
    let ops=reconcile_plan(&a,&changed,true,false).unwrap();
    assert!(!unchanged_mount(&a,&changed,&ops,false));
    let mut inserted=a.clone(); inserted.children.push(Node::text("new").id(3));
    assert!(reconcile_plan(&a,&inserted,true,false).is_some());
    assert!(reconcile_plan(&a,&inserted,true,true).is_none());
    let mut bar=a.clone(); bar.bars=Some(SystemBars::new(0xffeeeeee));
    let ops=reconcile_plan(&a,&bar,true,false).unwrap();
    assert!(!unchanged_mount(&a,&bar,&ops,false));
    let dark=a.clone().background(0xff000000);
    assert!(reconcile_plan(&a,&dark,true,false).is_none());
    let duplicate=Node::column(vec![Node::text("a").id(2),Node::text("b").id(2)]).key("page");
    let ops=reconcile_plan(&duplicate,&duplicate,true,false).unwrap();
    assert!(!unchanged_mount(&duplicate,&duplicate,&ops,false));
}


#[cfg(test)]
#[test]
fn reconcile_plan_preserves_the_previous_mount_decision_matrix() {
    fn structural(ops: &[Op<'_>]) -> bool {
        ops.iter().any(|op| match op {
            Op::Child(_, nested) => structural(nested),
            Op::Insert(..) | Op::Remove(..) => true,
            _ => false,
        })
    }
    let a=Node::column(vec![Node::text("a").id(2),Node::text("b").id(3)]).key("page");
    let mut text=a.clone(); text.children[0].text="change".into();
    let mut reordered=a.clone(); reordered.children.swap(0,1);
    let mut inserted=a.clone(); inserted.children.push(Node::text("c").id(4));
    let mut bars=a.clone(); bars.bars=Some(SystemBars::new(0xeeeeeeee));
    let pages=[a.clone(),text,reordered,inserted,bars,a.clone().background(0xff000000),a.clone().key("next")];
    for previous in &pages {
        for next in &pages {
            for same_metrics in [false,true] {
                for config in [false,true] {
                    let retheme = system_bars(previous).dark_icons == !system_bars(next).dark_icons;
                    let old=diff::plan(previous,next).filter(|ops| {
                        same_metrics && !retheme && !(config && structural(ops))
                    });
                    let new=reconcile_plan(previous,next,same_metrics,config);
                    assert_eq!(old.as_ref().map(Vec::len),new.as_ref().map(Vec::len));
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn switch_keeps_owned_drawables_until_their_visual_spec_changes() {
    let colors=[0xff888888,0xff2968bb,0xff112233,0x00112233];
    let backgrounds=[None,Some(colors[0]),Some(colors[1]),Some(colors[3])];
    for checked in [false,true] {
        for color in colors {
            for background in backgrounds {
                let mut old=Node::switch(1,checked);
                old.color=color;
                old.background=background;
                let effective=if checked {color} else {background.unwrap_or(0xff888888)};
                assert_eq!(switch_drawable_updates(None,effective),(true,true));
                assert_eq!(switch_drawable_updates(Some(&Node::space()),effective),(true,true));
                assert_eq!(switch_drawable_updates(Some(&old),effective),(false,false));
                for new_checked in [false,true] {
                    for new_color in colors {
                        for new_background in backgrounds {
                            let new_effective=if new_checked {new_color} else {new_background.unwrap_or(0xff888888)};
                            assert_eq!(switch_drawable_updates(Some(&old),new_effective),
                                (new_effective!=effective,false));
                        }
                    }
                }
            }
        }
    }
}


#[cfg(test)]
#[test]
fn group_patch_method_cache_keeps_exact_descriptors_and_retries_failures() {
    use std::{cell::Cell, rc::Rc};
    struct Class(Rc<Cell<usize>>);
    impl Drop for Class { fn drop(&mut self) { self.0.set(self.0.get()+1); } }
    let finds = Cell::new(0);
    let ids = Cell::new(0);
    let drops = Rc::new(Cell::new(0));
    let find = || { finds.set(finds.get()+1); Ok::<_, ()>(Class(drops.clone())) };
    let lookup = |_: &Class, name: &CStr, sig: &CStr, operation: &'static str| {
        ids.set(ids.get()+1);
        Ok::<_, ()>(match (name.to_bytes(), sig.to_bytes(), operation) {
            (b"getChildAt", b"(I)Landroid/view/View;", "getChildAt") => 1,
            (b"removeViewAt", b"(I)V", "UI method") => 2,
            (b"addView", b"(Landroid/view/View;I)V", "UI method") => 3,
            _ => panic!("unexpected ViewGroup patch descriptor"),
        })
    };
    let mut methods = GroupPatchMethods::new();
    assert_eq!(methods.resolve(GroupPatchMethod::Child, || Err::<Class,_>(()), lookup), Err(()));
    assert_eq!(methods.resolve(GroupPatchMethod::Child, find, |_,_,_,_|Err::<i32,_>(())), Err(()));
    for _ in 0..1000 {
        for (op, expected) in [(GroupPatchMethod::Child,1),(GroupPatchMethod::Remove,2),(GroupPatchMethod::Add,3)] {
            assert_eq!(methods.resolve(op, find, lookup), Ok(expected));
        }
    }
    assert_eq!((finds.get(), ids.get(), drops.get()), (1,3,0));
    drop(methods);
    assert_eq!(drops.get(), 1);
    let mut second = GroupPatchMethods::new();
    assert_eq!(second.resolve(GroupPatchMethod::Add, find, lookup), Ok(3));
    assert_eq!((finds.get(), ids.get()), (2,4));
}
