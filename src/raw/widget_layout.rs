use super::*;
const SCROLL: &CStr = c"android/widget/ScrollView";
const EDIT: &CStr = c"android/widget/EditText";
const GROUP: &CStr = c"android/view/ViewGroup";
const BUTTON: &CStr = c"android/widget/Button";
const PARAMS: &CStr = c"android/widget/LinearLayout$LayoutParams";
const FRAME_PARAMS: &CStr = c"android/widget/FrameLayout$LayoutParams";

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
        if n.bold {
            self.void(
                p,
                TEXT,
                c"setTypeface",
                c"(Landroid/graphics/Typeface;I)V",
                &[null(), int(1)],
            )?;
        }
        if n.lines > 0 {
            self.void(p, TEXT, c"setMaxLines", c"(I)V", &[int(n.lines)])?;
            if !matches!(n.kind, Kind::Edit) {
                self.ellipsize(p)?;
            }
        }
        self.string(p, c"setText", &n.text)
    }
}

struct Layout<'a, 't> {
    screen: &'a Screen,
    j: Jni<'a, 't>,
    activity: Obj,
    listener: Obj,
    keys: Obj,
    density: f32,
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
    fn add(&self, parent: Obj, frame: bool, child: &Node) -> Result<()> {
        let view = self.build(child)?;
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
        self.j.void(
            parent,
            GROUP,
            c"addView",
            c"(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
            &[obj(view.ptr), obj(params.ptr)],
        )
    }
    fn build(&self, n: &Node) -> Result<OwnedRef<'a, 't>> {
        let name = match n.kind {
            Kind::Row | Kind::Column => LINEAR,
            Kind::Scroll => SCROLL,
            Kind::Button => BUTTON,
            Kind::Edit => EDIT,
            Kind::Space => VIEW,
            Kind::Image(_) => c"android/widget/ImageView",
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
            Kind::Scroll => self
                .j
                .void(p, SCROLL, c"setFillViewport", c"(Z)V", &[flag(true)])?,
            Kind::Edit | Kind::Text | Kind::Button => self.j.text_style(p, n)?,
            Kind::Image(ref picture) => self.j.image(p, picture)?,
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
        if clickable || matches!(n.kind, Kind::Edit | Kind::Scroll) {
            self.j.void(
                p,
                VIEW,
                c"setOnKeyListener",
                c"(Landroid/view/View$OnKeyListener;)V",
                &[obj(self.keys)],
            )?;
        }
        if clickable && n.enabled && n.draggable {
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
            )?;
        }
        if !n.enabled {
            self.j
                .void(p, VIEW, c"setEnabled", c"(Z)V", &[flag(false)])?;
        }
        for child in &n.children {
            self.add(p, matches!(n.kind, Kind::Scroll), child)?;
        }
        Ok(v)
    }
}

impl Frame<'_, '_> {
    pub(super) fn render(&self, mut node: Node) -> Result<()> {
        let env = self.j.0;
        // Rebuild replaces the focused editor. Do not leave its keyboard
        // covering the next screen (e.g. file actions after a search).
        if self.screen.resumed.get() {
            if let Some(main) = env.android_main_thread()? {
                // SAFETY: render is scoped to this live Activity on its UI thread.
                if let Err(error) = unsafe { main.request_ime_visibility(self.activity, false) } {
                    report(env, &error);
                }
            }
        }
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
        };
        let outer = self.j.construct(
            FRAME,
            c"(Landroid/content/Context;)V",
            &[obj(self.activity)],
        )?;
        let bg = node.background.unwrap_or(0xffffffff);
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
        node.width = -1;
        node.height = -1;
        layout.add(outer.ptr, true, &node)?;
        self.j.void(
            self.activity,
            ACTIVITY,
            c"setContentView",
            c"(Landroid/view/View;)V",
            &[obj(outer.ptr)],
        )?;
        // After a screen replacement no child necessarily has focus. Give
        // legacy BACK events a destination without opening the soft keyboard.
        let view = env.find_class(VIEW)?;
        let focus = method_id(env, &view, c"requestFocus", c"()Z", "View.requestFocus")?;
        let table = env.ready_table()?;
        // SAFETY: live root View, zero arguments, boolean return.
        unsafe {
            let call = addr_of!((*table).call_boolean_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            call(
                env.ptr.as_ptr(),
                outer.ptr.as_ptr(),
                focus.as_ptr(),
                ptr::null(),
            );
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if let Some(main) = env.android_main_thread()? {
            unsafe {
                main.set_app_system_bar_icons(self.activity, Some(light(bg)), Some(light(bg)))?;
            }
        }
        Ok(())
    }
}
