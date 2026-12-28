//! Keep inset handling outside the declarative root: it must not replace the
//! root's own padding, take focus, or force a layout rebuild during IME changes.
use super::*;

#[cfg(debug_assertions)]
pub(super) fn check_ids(env: &Env<'_>, root: &Node) {
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.id > 0 && !seen.insert(n.id) {
            report(
                env,
                &format!(
                    "Duplicate UI id {} {:?}; give each view a unique Id::new(name) or .at(index)",
                    n.id,
                    crate::ui::Id::from_raw(n.id)
                ),
            );
        }
        stack.extend(n.children.iter());
    }
}
impl Layout<'_, '_> {
    pub(super) fn surface(&self, p: Obj, n: &Node, clickable: bool) -> Result<()> {
        let bg = if matches!(n.kind,Kind::Switch(_)){0}else{n.background.unwrap_or(0)};
        let ripple = clickable.then(|| {
            n.ripple.unwrap_or(if if bg >> 24 < 0x80 { !self.dark } else { light(bg) } {
                0x24000000
            } else {
                0x42ffffff
            })
        });
        self.j.background(p, bg, n.radius * self.density, ripple)?;
        self.j.void(
            p,
            VIEW,
            c"setClipToOutline",
            c"(Z)V",
            &[flag(n.radius > 0.)],
        )?;
        let elevation = n.shadow * self.density * if light(bg) { 1. } else { 0.12 };
        self.j
            .void(p, VIEW, c"setElevation", c"(F)V", &[float(elevation)])
    }
    pub(super) fn visibility(&self, p: Obj, n: &Node) -> Result<()> {
        self.j.void(
            p,
            VIEW,
            c"setVisibility",
            c"(I)V",
            &[int(if n.hide_ime && self.screen.layout.keyboard.get() {
                8
            } else {
                0
            })],
        )
    }
    pub(super) fn divider(&self, p: Obj, n: &Node) -> Result<()> {
        let class = c"android/widget/ListView";
        let divider = if let Some((color, left, right)) = n.list_divider {
            let d = self.j.construct(
                c"android/graphics/drawable/ColorDrawable",
                c"(I)V",
                &[int(color as i32)],
            )?;
            Some(self.j.construct(
                c"android/graphics/drawable/InsetDrawable",
                c"(Landroid/graphics/drawable/Drawable;IIII)V",
                &[
                    obj(d.ptr),
                    int(self.px(left)),
                    int(0),
                    int(self.px(right)),
                    int(0),
                ],
            )?)
        } else {
            None
        };
        self.j.void(
            p,
            class,
            c"setDivider",
            c"(Landroid/graphics/drawable/Drawable;)V",
            &[divider.as_ref().map_or_else(null, |d| obj(d.ptr))],
        )?;
        self.j.void(
            p,
            class,
            c"setDividerHeight",
            c"(I)V",
            &[int(divider.is_some() as i32)],
        )
    }
}
impl Frame<'_, '_> {
    pub(super) fn paint_bars(&self, outer: Obj, bars: SystemBars) -> Result<()> {
        let j = &self.j;
        j.background(outer, bars.color, 0., None)?;
        let window = j.object(
            self.activity,
            ACTIVITY,
            c"getWindow",
            c"()Landroid/view/Window;",
        )?;
        let level = j.0.android_api_level()?;
        // Modern windows use the outer frame as a backdrop under transparent bars.
        let color = if level >= 30 { 0 } else { bars.color as i32 };
        if level < 35 {
            for method in [c"setStatusBarColor", c"setNavigationBarColor"] {
                j.void(window.ptr, WINDOW, method, c"(I)V", &[int(color)])?;
            }
        }
        if level >= 29 {
            j.void(
                window.ptr,
                WINDOW,
                c"setNavigationBarContrastEnforced",
                c"(Z)V",
                &[flag(false)],
            )?;
        }
        if level >= 30 {
            if let Some(main) = j.0.android_main_thread()? {
                // SAFETY: window and controller belong to this frame's live Activity.
                unsafe {
                    main.set_app_decor_fits_system_windows(self.activity, false)?;
                    main.set_app_system_bar_icons(
                        self.activity,
                        Some(bars.dark_icons),
                        Some(bars.dark_icons),
                    )?;
                }
            }
        } else {
            let decor = j.object(
                window.ptr,
                WINDOW,
                c"getDecorView",
                c"()Landroid/view/View;",
            )?;
            let old = j.integer(decor.ptr, VIEW, c"getSystemUiVisibility")?;
            let mask = 0x2000 | 0x10;
            j.void(
                decor.ptr,
                VIEW,
                c"setSystemUiVisibility",
                c"(I)V",
                &[int(if bars.dark_icons {
                    old | mask
                } else {
                    old & !mask
                })],
            )?;
        }
        Ok(())
    }
    pub(super) fn install_insets(&self, outer: Obj) -> Result<()> {
        let state = &self.screen.layout;
        if state.insets.get().is_none() {
            let class = self.j.listener(
                self.activity,
                c"dev.lutinrs.ui.Edges",
                "Landroid/view/View$OnApplyWindowInsetsListener;",
                crate::Method {
                    name: "onApplyWindowInsets",
                    params: &["Landroid/view/View;", "Landroid/view/WindowInsets;"],
                    ret: "Landroid/view/WindowInsets;",
                },
                NativeMethod::new(
                    c"onApplyWindowInsets",
                    c"(Landroid/view/View;Landroid/view/WindowInsets;)Landroid/view/WindowInsets;",
                    NonNull::new(insets as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            )?;
            let listener = VM
                .get()
                .ok_or(Error::NullVm)?
                .keep_instance(&unsafe { class.alloc_instance()? })?;
            let _ = state.insets.set(listener);
        }
        let listener = state
            .insets
            .get()
            .ok_or(Error::InvalidClassName)?
            .local(self.j.0)?;
        self.j.void(
            outer,
            VIEW,
            c"setOnApplyWindowInsetsListener",
            c"(Landroid/view/View$OnApplyWindowInsetsListener;)V",
            &[obj(listener.0.ptr)],
        )
    }
}
fn hide(j: &Jni<'_, '_>, view: Obj, n: &Node, keyboard: bool) -> Result<()> {
    if n.hide_ime {
        j.void(
            view,
            VIEW,
            c"setVisibility",
            c"(I)V",
            &[int(if keyboard { 8 } else { 0 })],
        )?;
    }
    for (i, child) in n.children.iter().enumerate() {
        if child.hide_ime || !child.children.is_empty() {
            hide(j, j.child(view, i)?.ptr, child, keyboard)?;
        }
    }
    Ok(())
}
extern "system" fn insets(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    event: *mut c_void,
) -> *mut c_void {
    let _ = std::panic::catch_unwind(|| {
        let (Ok(env), Some(receiver), Some(view), Some(event)) = (
            unsafe { Env::from_raw(raw) },
            NonNull::new(receiver),
            NonNull::new(view),
            NonNull::new(event),
        ) else {
            return;
        };
        let result = SCREENS.with(|s| -> Result<()> {
            let j = Jni(&env);
            for screen in s.borrow().iter().filter_map(Weak::upgrade) {
                let state = &screen.layout;
                let Some(listener) = state.insets.get() else {
                    continue;
                };
                if !unsafe { env.is_same_object(listener.local(&env)?.0.ptr, receiver) }? {
                    continue;
                }
                let Some(main) = env.android_main_thread()? else {
                    return Ok(());
                };
                let (edges, ime) = if let Some(i) =
                    unsafe { main.app_window_insets_from_event(event) }?
                {
                    let (s, c, k) = (i.system_bars, i.display_cutout, i.keyboard);
                    (
                        [
                            s.left.max(c.left).max(k.left),
                            s.top.max(c.top).max(k.top),
                            s.right.max(c.right).max(k.right),
                            s.bottom.max(c.bottom).max(k.bottom),
                        ],
                        i.keyboard_visible,
                    )
                } else {
                    let read = |name: &CStr| j.integer(event, c"android/view/WindowInsets", name);
                    let bottom = read(c"getSystemWindowInsetBottom")?;
                    (
                        [
                            read(c"getSystemWindowInsetLeft")?,
                            read(c"getSystemWindowInsetTop")?,
                            read(c"getSystemWindowInsetRight")?,
                            bottom,
                        ],
                        bottom > read(c"getStableInsetBottom")?,
                    )
                };
                j.void(view, VIEW, c"setPadding", c"(IIII)V", &edges.map(int))?;
                let mounted = state.mounted.borrow();
                if let Some((outer, node, ..)) = mounted.as_ref() {
                    if unsafe { env.is_same_object(outer.local(&env)?.0.ptr, view) }?
                        && state.keyboard.replace(ime) != ime
                    {
                        hide(&j, j.child(view, 0)?.ptr, node, ime)?;
                    }
                }
                break;
            }
            Ok(())
        });
        if let Err(e) = result {
            report(&env, &e);
        }
    });
    event
}
