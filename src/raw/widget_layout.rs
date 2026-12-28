use super::*;
use crate::ui::{
    diff::{self, Op},
    Picture,
};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct State {
    mounted: RefCell<Option<(Global, Node, f32, f32)>>,
    icons: RefCell<VecDeque<(String, Option<Picture>)>>,
}
const SCROLL: &CStr = c"android/widget/ScrollView";
const SCROLL_X: &CStr = c"android/widget/HorizontalScrollView";
const EDIT: &CStr = c"android/widget/EditText";
const GROUP: &CStr = c"android/view/ViewGroup";
const BUTTON: &CStr = c"android/widget/Button";
const PARAMS: &CStr = c"android/widget/LinearLayout$LayoutParams";
const FRAME_PARAMS: &CStr = c"android/widget/FrameLayout$LayoutParams";

fn find(node: &Node, id: i32) -> Option<&Node> {
    if node.id == id {
        Some(node)
    } else {
        node.children.iter().find_map(|child| find(child, id))
    }
}
impl State {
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
    pub(super) fn text_written(&self, id: i32, text: &str) {
        if let Ok(mut mounted) = self.mounted.try_borrow_mut() {
            if let Some((_, tree, ..)) = mounted.as_mut() {
                diff::text_written(tree, id, text);
            }
        }
    }
}
fn light(bg: u32) -> bool {
    ((bg >> 16) & 255) * 299 + ((bg >> 8) & 255) * 587 + (bg & 255) * 114 > 150_000
}
impl<'a, 't> Jni<'a, 't> {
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
                for (y, row) in picture
                    .pixels
                    .chunks_exact(picture.width as usize * 4)
                    .enumerate()
                {
                    let dst = rows.row_mut(y as u32).ok_or(Error::ArrayAllocationFailed)?;
                    if dst.len() != row.len() {
                        return Err(Error::ArrayAllocationFailed);
                    }
                    dst.copy_from_slice(row);
                }
                Ok(())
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
    fn ripple(&self, content: Obj, light_surface: bool) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let ty = env.find_class(c"android/content/res/ColorStateList")?;
        let table = env.ready_table()?;
        // SAFETY: ColorStateList.valueOf(int) produces a new local reference.
        let colors = unsafe {
            let get = addr_of!((*table).get_static_method_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
            let call = addr_of!((*table).call_static_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let id = get(
                env.ptr.as_ptr(),
                ty.0.ptr.as_ptr(),
                c"valueOf".as_ptr(),
                c"(I)Landroid/content/res/ColorStateList;".as_ptr(),
            );
            let id = env.checked_pointer(id, "ColorStateList.valueOf")?;
            let args = [int(if light_surface {
                0x24000000
            } else {
                0x42ffffff
            })];
            let p = call(
                env.ptr.as_ptr(),
                ty.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            );
            env.owned_ref(p, delete, "ColorStateList.valueOf")?
        };
        self.construct(c"android/graphics/drawable/RippleDrawable",c"(Landroid/content/res/ColorStateList;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;)V",&[obj(colors.ptr),obj(content),null()])
    }
    fn background(&self, view: Obj, bg: u32, radius: f32, clickable: bool) -> Result<()> {
        if radius == 0. && !clickable {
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
        let drawable = if clickable {
            self.ripple(shape.ptr, light(bg))?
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
            self.void(p, TEXT, c"setSingleLine", c"(Z)V", &[flag(!n.multiline)])?;
            self.void(
                p,
                TEXT,
                c"setInputType",
                c"(I)V",
                &[int(if n.multiline { 0x20001 } else { 1 })],
            )?;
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
        self.typeface(p, n)?;
        if n.lines > 0 {
            self.void(p, TEXT, c"setMaxLines", c"(I)V", &[int(n.lines)])?;
            if !matches!(n.kind, Kind::Edit) {
                self.ellipsize(p)?;
            }
        }
        self.string(p, c"setText", &n.text)
    }
    fn typeface(&self, p: Obj, n: &Node) -> Result<()> {
        if n.mono {
            let env = self.0;
            let ty = env.find_class(c"android/graphics/Typeface")?;
            let table = env.ready_table()?;
            // SAFETY: public static Typeface.MONOSPACE is a Typeface.
            let face = unsafe {
                let field = addr_of!((*table).get_static_field_id)
                    .read()
                    .ok_or(Error::MissingFunction("GetStaticFieldID"))?;
                let read = addr_of!((*table).get_static_object_field)
                    .read()
                    .ok_or(Error::MissingFunction("GetStaticObjectField"))?;
                let delete = addr_of!((*table).delete_local_ref)
                    .read()
                    .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
                let class = ty.0.ptr.as_ptr();
                let id = env.checked_pointer(
                    field(
                        env.ptr.as_ptr(),
                        class,
                        c"MONOSPACE".as_ptr(),
                        c"Landroid/graphics/Typeface;".as_ptr(),
                    ),
                    "MONOSPACE",
                )?;
                env.owned_ref(
                    read(env.ptr.as_ptr(), class, id.as_ptr()),
                    delete,
                    "MONOSPACE",
                )?
            };
            self.void(
                p,
                TEXT,
                c"setTypeface",
                c"(Landroid/graphics/Typeface;I)V",
                &[obj(face.ptr), int(n.bold.into())],
            )?;
        } else {
            self.void(
                p,
                TEXT,
                c"setTypeface",
                c"(Landroid/graphics/Typeface;I)V",
                &[null(), int(n.bold.into())],
            )?;
        }
        Ok(())
    }
    fn child(&self, p: Obj, index: usize) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let ty = env.find_class(GROUP)?;
        let method = method_id(
            env,
            &ty,
            c"getChildAt",
            c"(I)Landroid/view/View;",
            "getChildAt",
        )?;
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
    fn focus_method(&self, p: Obj, method: &CStr) -> Result<bool> {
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
    listener: Obj,
    keys: Obj,
    density: f32,
    config: bool,
}
impl<'a, 't> Layout<'a, 't> {
    fn px(&self, dp: i32) -> i32 {
        (dp as f32 * self.density).round() as i32
    }
    fn dimension(&self, dp: i32) -> JValue {
        int(if dp < 0 { dp.max(-2) } else { self.px(dp) })
    }
    fn sides(&self, (x, y): (i32, i32)) -> [JValue; 4] {
        [
            int(self.px(x)),
            int(self.px(y)),
            int(self.px(x)),
            int(self.px(y)),
        ]
    }
    fn params(&self, frame: bool, child: &Node) -> Result<OwnedRef<'a, 't>> {
        let w = self.dimension(child.width);
        // Plain View measures WRAP_CONTENT as the entire available span.
        // A horizontal spacer must not stretch the row vertically.
        let h = if matches!(child.kind, Kind::Space) && child.height == -2 {
            int(0)
        } else {
            self.dimension(child.height)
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
        if a.width != b.width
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
        let clickable = matches!(b.kind, Kind::Button | Kind::Column | Kind::Row) && b.id > 0;
        if a.background != b.background || a.radius != b.radius {
            match b.background {
                Some(bg) => j.background(p, bg, b.radius * self.density, clickable)?,
                None => j.void(
                    p,
                    VIEW,
                    c"setBackground",
                    c"(Landroid/graphics/drawable/Drawable;)V",
                    &[null()],
                )?,
            }
        }
        if a.padding != b.padding || a.background != b.background || a.radius != b.radius {
            j.void(p, VIEW, c"setPadding", c"(IIII)V", &self.sides(b.padding))?;
        }
        if a.enabled != b.enabled {
            j.void(p, VIEW, c"setEnabled", c"(Z)V", &[flag(b.enabled)])?;
        }
        if clickable && (a.draggable && a.enabled) != (b.draggable && b.enabled) {
            self.drag(p, b.draggable && b.enabled)?;
        }
        match &b.kind {
            Kind::Edit | Kind::Button | Kind::Text => {
                if matches!(b.kind, Kind::Edit) {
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
                    if (a.search_action > 0) != (b.search_action > 0) {
                        self.frame().bind_search(p, b.search_action > 0)?;
                        if j.focus_method(p, c"hasFocus")? {
                            self.frame().restart_input(p)?;
                        }
                    }
                    if a.multiline != b.multiline {
                        j.void(p, TEXT, c"setSingleLine", c"(Z)V", &[flag(!b.multiline)])?;
                        j.void(
                            p,
                            TEXT,
                            c"setInputType",
                            c"(I)V",
                            &[int(if b.multiline { 0x20001 } else { 1 })],
                        )?;
                    }
                }
                if a.color != b.color {
                    j.void(p, TEXT, c"setTextColor", c"(I)V", &[int(b.color as i32)])?;
                }
                if a.size != b.size {
                    j.void(p, TEXT, c"setTextSize", c"(F)V", &[float(b.size)])?;
                }
                if a.bold != b.bold || a.mono != b.mono {
                    j.typeface(p, b)?;
                }
                if a.align != b.align || a.multiline != b.multiline {
                    let gravity = match b.align {
                        Align::Left => 3,
                        Align::Center => 1,
                        Align::Right => 5,
                    } | if b.multiline { 48 } else { 16 };
                    j.void(p, TEXT, c"setGravity", c"(I)V", &[int(gravity)])?;
                }
                if a.lines != b.lines {
                    let lines = if b.lines > 0 {
                        b.lines
                    } else if matches!(b.kind, Kind::Edit) && !b.multiline {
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
                if a.text != b.text && !(self.config && matches!(b.kind, Kind::Edit)) {
                    j.string(p, c"setText", &b.text)?;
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
            Kind::List { count, .. } => {
                if !matches!(a.kind,Kind::List{count:n,..} if n==*count) {
                    self.frame().change_list(b.id, *count);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn apply(&self, p: Obj, frame: bool, n: &Node, ops: &[Op<'_>]) -> Result<()> {
        let j = &self.j;
        let scroll = matches!(n.kind, Kind::Scroll | Kind::ScrollX);
        for op in ops {
            match op {
                Op::Duplicate => report(j.0, &"Duplicate sibling key/ID; using position"),
                Op::Set(a, b) => self.set(p, frame, a, b)?,
                Op::Child(i, nested) => {
                    self.apply(j.child(p, *i)?.ptr, scroll, &n.children[*i], nested)?
                }
                Op::Insert(i, child) => self.add(p, scroll, child, *i as i32)?,
                Op::Remove(i, old) => {
                    let v = j.child(p, *i)?;
                    if j.focus_method(v.ptr, c"hasFocus")? {
                        self.frame().hide_keyboard();
                    }
                    self.screen.lists.remove(old);
                    j.void(p, GROUP, c"removeViewAt", c"(I)V", &[int(*i as i32)])?;
                }
                Op::Move(from, to) => {
                    let v = j.child(p, *from)?;
                    let focus = if j.focus_method(v.ptr, c"hasFocus")? {
                        Some(j.object(v.ptr, VIEW, c"findFocus", c"()Landroid/view/View;")?)
                    } else {
                        None
                    };
                    j.void(p, GROUP, c"removeViewAt", c"(I)V", &[int(*from as i32)])?;
                    j.void(
                        p,
                        GROUP,
                        c"addView",
                        c"(Landroid/view/View;I)V",
                        &[obj(v.ptr), int(*to as i32)],
                    )?;
                    if let Some(focus) = focus {
                        j.focus_method(focus.ptr, c"requestFocus")?;
                    }
                }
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
            Kind::Space => VIEW,
            Kind::Image(_) | Kind::AppIcon(_) => c"android/widget/ImageView",
            Kind::Text => TEXT,
        };
        let v = self
            .j
            .construct(name, c"(Landroid/content/Context;)V", &[obj(self.activity)])?;
        let p = v.ptr;
        let clickable = matches!(n.kind, Kind::Button | Kind::Column | Kind::Row) && n.id > 0;
        if n.id > 0 {
            self.j.void(p, VIEW, c"setId", c"(I)V", &[int(n.id)])?;
        }
        if let Some(bg) = n.background {
            self.j
                .background(p, bg, n.radius * self.density, clickable)?;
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
                    self.j
                        .void(p, name, c"setFastScrollEnabled", c"(Z)V", &[flag(true)])?;
                    self.j.void(
                        p,
                        name,
                        c"setFastScrollAlwaysVisible",
                        c"(Z)V",
                        &[flag(true)],
                    )?;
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
            Kind::Space => {}
        }
        self.j
            .void(p, VIEW, c"setPadding", c"(IIII)V", &self.sides(n.padding))?;
        if clickable {
            self.j.void(
                p,
                VIEW,
                c"setOnClickListener",
                c"(Landroid/view/View$OnClickListener;)V",
                &[obj(self.listener)],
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
        if n.search_action > 0 {
            self.frame().bind_search(p, true)?;
        }
        if clickable && n.enabled && n.draggable {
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

impl<'a, 't> Frame<'a, 't> {
    pub(super) fn build_row(&self, node: &Node, density: f32) -> Result<OwnedRef<'a, 't>> {
        let listener = self.screen.click.local(self.j.0)?;
        let keys = self.screen.keys.local(self.j.0)?;
        Layout {
            screen: self.screen,
            activity: self.activity,
            j: Jni(self.j.0),
            listener: listener.0.ptr,
            keys: keys.0.ptr,
            density,
            config: false,
        }
        .build(node)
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
    fn restore_inputs(&self, node: &mut Node, old: &Node) {
        if node.id > 0 && matches!(node.kind, Kind::Edit | Kind::List { .. }) {
            if let Some(prev) = find(old, node.id).filter(|prev| prev.key == node.key) {
                match (&prev.kind, &mut node.kind) {
                    (Kind::Edit, Kind::Edit) => {
                        if let Some(text) = self.read(node.id) {
                            node.text = text;
                        }
                    }
                    (Kind::List { .. }, Kind::List { first, .. }) => {
                        *first = self.list_first(node.id)
                    }
                    _ => {}
                }
            }
        }
        for child in &mut node.children {
            self.restore_inputs(child, old);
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
        let listener = self.screen.click.local(env)?;
        let keys = self.screen.keys.local(env)?;
        self.screen.gesture.set(None);
        let layout = Layout {
            screen: self.screen,
            j: Jni(env),
            activity: self.activity,
            listener: listener.0.ptr,
            keys: keys.0.ptr,
            density: metrics.density,
            config,
        };
        let mounted = &self.screen.layout.mounted;
        let old = mounted.take();
        let scale = if config || old.is_none() {
            unsafe { env.app_configuration(self.activity) }?.font_scale
        } else {
            old.as_ref().map_or(1., |m| m.3)
        };
        let bg = node.background.unwrap_or(0xffffffff);
        let mut restored = None;
        if let Some((outer, previous, density, font)) = old {
            let plan = diff::plan(&previous, &node);
            fn structural(ops: &[Op<'_>]) -> bool {
                ops.iter().any(|op| match op {
                    Op::Child(_, nested) => structural(nested),
                    Op::Insert(..) | Op::Remove(..) => true,
                    _ => false,
                })
            }
            if config {
                self.screen.layout.icons.borrow_mut().clear();
            }
            if let Some(ops) = plan.filter(|ops| {
                density == metrics.density && font == scale && !(config && structural(ops))
            }) {
                let result = (|| -> Result<()> {
                    let container = outer.local(env)?;
                    if !ops.is_empty() {
                        let root = self.j.child(container.0.ptr, 0)?;
                        layout.apply(root.ptr, true, &node, &ops)?;
                    }
                    if previous.background != node.background || config {
                        self.j.background(container.0.ptr, bg, 0., false)?;
                        if let Some(main) = env.android_main_thread()? {
                            unsafe {
                                main.set_app_system_bar_icons(
                                    self.activity,
                                    Some(light(bg)),
                                    Some(light(bg)),
                                )?;
                            }
                        }
                    }
                    if config {
                        self.screen.lists.refresh(&self.j)?;
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        mounted.replace(Some((outer, node, density, font)));
                        return Ok(());
                    }
                    Err(e) => report(env, &e), // Repair a partially applied patch with a clean mount.
                }
            }
            if config && previous.key == node.key {
                let mut saved = node.clone();
                self.restore_inputs(&mut saved, &previous);
                restored = Some(saved);
            } else {
                self.hide_keyboard();
            }
        }
        self.screen.lists.reset();
        let outer = self.j.construct(
            FRAME,
            c"(Landroid/content/Context;)V",
            &[obj(self.activity)],
        )?;
        self.j.background(outer.ptr, bg, 0., false)?;
        self.j.void(
            outer.ptr,
            VIEW,
            c"setFitsSystemWindows",
            c"(Z)V",
            &[flag(true)],
        )?;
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
        layout.add(outer.ptr, true, restored.as_ref().unwrap_or(&node), -1)?;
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
        mounted.replace(Some((global, node, metrics.density, scale)));
        if let Some(main) = env.android_main_thread()? {
            unsafe {
                main.set_app_system_bar_icons(self.activity, Some(light(bg)), Some(light(bg)))?;
            }
        }
        Ok(())
    }
}
