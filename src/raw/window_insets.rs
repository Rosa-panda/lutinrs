//! App-owned window inset queries and explicit keyboard visibility requests.
use super::super::{Error, JValue, LocalClass, OwnedRef};
use super::{
    app_info::{field_id, int_field},
    calls::{method_id, object_no_args},
    MainThread,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// Edge distances in physical pixels, as reported by Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Insets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppWindowInsets {
    pub system_bars: Insets,
    pub display_cutout: Insets,
    pub keyboard: Insets,
    pub keyboard_visible: bool,
}
/// Gestural and tappable edge distances from the exact app callback snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppWindowGestureInsets {
    /// Edges where system gestures take priority over app gestures.
    pub system_gestures: Insets,
    /// The subset that an app cannot override with gesture exclusion.
    pub mandatory_system_gestures: Insets,
    /// Bounds to account for when placing app elements that need a tap.
    pub tappable_elements: Insets,
}

/// Which Android window-metrics snapshot to request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppWindowBoundsKind {
    /// Framework bounds for this Activity's current window area, including insets.
    Current,
    /// The framework's largest bounds for this window in the current
    /// system configuration. Not its current size or physical screen mode.
    Maximum,
}

/// WindowMetrics bounds in Android coordinate-space pixels.
/// An inner content area must account for the relevant insets separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppWindowBounds {
    edges: [i32; 4],
}

impl AppWindowBounds {
    fn checked(edges: [i32; 4]) -> Result<Self, Error> {
        let [left, top, right, bottom] = edges;
        if right < left || bottom < top { return Err(Error::InvalidWindowBounds); }
        Ok(Self { edges })
    }

    /// Left, top, right and bottom, preserving the framework origin.
    pub const fn edges(self) -> [i32; 4] { self.edges }

    pub const fn width_pixels(self) -> u32 {
        (self.edges[2] as i64 - self.edges[0] as i64) as u32
    }

    pub const fn height_pixels(self) -> u32 {
        (self.edges[3] as i64 - self.edges[1] as i64) as u32
    }
}

/// One current WindowMetrics snapshot for this app's own window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppWindowLayout {
    pub bounds: AppWindowBounds,
    /// Combined system bars and cutout insets ignoring visibility. The
    /// keyboard is not a stable inset and is not included.
    pub stable_system_insets: Insets,
}

/// Dark icons suitable for a light system bar background. Android decides
/// the rendered contrast and can enforce edge-to-edge policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppSystemBarIcons {
    pub dark_status_icons: bool,
    pub dark_navigation_icons: bool,
}
const LIGHT_STATUS: i32 = 8;
const LIGHT_NAVIGATION: i32 = 16;

// All values from this WindowInsets query are the same final SDK
// Insets class. Resolve each public int field lazily on the first
// object so lookup/read/error order is unchanged, and reuse only its
// successful IDs while the caller retains the local class reference.
struct InsetFieldIds<T>([Option<T>; 4]);

impl<T: Copy> InsetFieldIds<T> {
    fn new() -> Self { Self([None; 4]) }

    fn read<E>(
        &mut self,
        mut resolve: impl FnMut(&CStr) -> Result<T, E>,
        mut get: impl FnMut(T) -> Result<i32, E>,
    ) -> Result<Insets, E> {
        let mut values = [0; 4];
        for ((slot, target), name) in self.0.iter_mut().zip(&mut values)
            .zip([c"left", c"top", c"right", c"bottom"]) {
            let id = match *slot {
                Some(id) => id,
                None => {
                    let id = resolve(name)?;
                    *slot = Some(id);
                    id
                }
            };
            *target = get(id)?;
        }
        let [left, top, right, bottom] = values;
        Ok(Insets { left, top, right, bottom })
    }
}

impl MainThread<'_, '_> {
    /// Snapshot one Android WindowMetrics bounds for this Activity.
    /// Returns None before API 30; no legacy Display-size substitution.
    /// It does not subtract system bars, cutouts or the keyboard.
    ///
    /// # Safety
    /// Activity is a live app-owned Activity in this main-thread JNI frame.
    pub unsafe fn app_window_bounds(
        &self, activity: NonNull<c_void>, kind: AppWindowBoundsKind,
    ) -> Result<Option<AppWindowBounds>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 { return Ok(None); }

        let metrics = unsafe { self.own_window_metrics(activity, kind) }?;
        unsafe { self.window_bounds_from_metrics(metrics.ptr) }.map(Some)
    }

    /// Read the bounds and stable system-bar/cutout insets from the
    /// same current metrics object. API 30 or newer. Does not alter
    /// system-bar, cutout or IME visibility and does not read other windows.
    ///
    /// # Safety
    /// Activity is a live app-owned Activity in this main-thread JNI frame.
    pub unsafe fn app_current_window_layout(
        &self, activity: NonNull<c_void>,
    ) -> Result<Option<AppWindowLayout>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 { return Ok(None); }

        let metrics = unsafe { self.own_window_metrics(activity, AppWindowBoundsKind::Current) }?;
        let bounds = unsafe { self.window_bounds_from_metrics(metrics.ptr) }?;
        let metrics_class = env.find_class(c"android/view/WindowMetrics")?;
        let window_insets = unsafe { object_no_args(env, metrics.ptr, &metrics_class,
            c"getWindowInsets", c"()Landroid/view/WindowInsets;", "WindowMetrics.getWindowInsets") }?;
        let insets_class = env.find_class(c"android/view/WindowInsets")?;
        let bits = self.inset_type(c"systemBars")? | self.inset_type(c"displayCutout")?;
        let read = method_id(env, &insets_class, c"getInsetsIgnoringVisibility",
            c"(I)Landroid/graphics/Insets;", "WindowInsets.getInsetsIgnoringVisibility")?;
        let table = env.ready_table()?;
        // SAFETY: obtain the exact public JNI call and deletion functions.
        let (call, delete) = unsafe { (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue { int: bits }];
        // SAFETY: the object is the exact metrics' own WindowInsets. The
        // type mask excludes IME by construction.
        let raw = unsafe { call(env.ptr.as_ptr(), window_insets.ptr.as_ptr(), read.as_ptr(), args.as_ptr()) };
        let value = env.owned_ref(raw, delete, "WindowInsets stable system insets")?;
        let value_class = env.find_class(c"android/graphics/Insets")?;
        let stable_system_insets = unsafe { Insets {
            left: int_field(env, value.ptr, &value_class, c"left")?,
            top: int_field(env, value.ptr, &value_class, c"top")?,
            right: int_field(env, value.ptr, &value_class, c"right")?,
            bottom: int_field(env, value.ptr, &value_class, c"bottom")?,
        } };
        Ok(Some(AppWindowLayout { bounds, stable_system_insets }))
    }

    unsafe fn own_window_metrics(
        &self, activity: NonNull<c_void>, kind: AppWindowBoundsKind,
    ) -> Result<OwnedRef<'_, '_>, Error> {
        let env = self.env();
        let activity_class = env.find_class(c"android/app/Activity")?;
        // SAFETY: live app Activity and exact public SDK getters.
        let manager = unsafe { object_no_args(env, activity, &activity_class,
            c"getWindowManager", c"()Landroid/view/WindowManager;", "Activity.getWindowManager") }?;
        let window_manager = env.find_class(c"android/view/WindowManager")?;
        let method = match kind {
            AppWindowBoundsKind::Current => c"getCurrentWindowMetrics",
            AppWindowBoundsKind::Maximum => c"getMaximumWindowMetrics",
        };
        unsafe { object_no_args(env, manager.ptr, &window_manager, method,
            c"()Landroid/view/WindowMetrics;", "WindowManager.windowMetrics") }
    }

    unsafe fn window_bounds_from_metrics(
        &self, metrics: NonNull<c_void>,
    ) -> Result<AppWindowBounds, Error> {
        let env = self.env();
        let metrics_class = env.find_class(c"android/view/WindowMetrics")?;
        let rect = unsafe { object_no_args(env, metrics, &metrics_class,
            c"getBounds", c"()Landroid/graphics/Rect;", "WindowMetrics.getBounds") }?;
        let rect_class = env.find_class(c"android/graphics/Rect")?;
        // SAFETY: this is the Rect returned by the exact SDK getter.
        let edges = unsafe { [
            int_field(env, rect.ptr, &rect_class, c"left")?,
            int_field(env, rect.ptr, &rect_class, c"top")?,
            int_field(env, rect.ptr, &rect_class, c"right")?,
            int_field(env, rect.ptr, &rect_class, c"bottom")?,
        ] };
        AppWindowBounds::checked(edges)
    }

    fn inset_type(&self, name: &CStr) -> Result<i32, Error> {
        let env = self.env();
        let class = env.find_class(c"android/view/WindowInsets$Type")?;
        let table = env.ready_table()?;
        // SAFETY: exact GetStaticMethodID and CallStaticIntMethodA slots.
        let (get, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_int_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
        // SAFETY: only documented zero-arg int Type getters call this helper.
        let id = unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                name.as_ptr(),
                c"()I".as_ptr(),
            )
        };
        let id = env.checked_pointer(id, "WindowInsets.Type")?;
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value)
        }
    }

    /// Root insets for this app's own attached Activity window. None if
    /// unavailable (not attached, or framework API below 30).
    /// # Safety
    /// activity must be a live app-owned Activity in the current frame.
    pub unsafe fn app_window_insets(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<AppWindowInsets>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(None);
        }
        let activity_class = env.find_class(c"android/app/Activity")?;
        // SAFETY: caller owns live Activity; exact framework getters.
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &activity_class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let window_class = env.find_class(c"android/view/Window")?;
        let decor = unsafe {
            object_no_args(
                env,
                window.ptr,
                &window_class,
                c"getDecorView",
                c"()Landroid/view/View;",
                "Window.getDecorView",
            )
        }?;
        let view_class = env.find_class(c"android/view/View")?;
        let root = match unsafe {
            object_no_args(
                env,
                decor.ptr,
                &view_class,
                c"getRootWindowInsets",
                c"()Landroid/view/WindowInsets;",
                "View.getRootWindowInsets",
            )
        } {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let class = env.find_class(c"android/view/WindowInsets")?;
        // SAFETY: the exact framework getter returned this WindowInsets.
        unsafe { self.decode_window_insets(root.ptr, &class) }.map(Some)
    }

    /// Decode the exact WindowInsets delivered to this app's view callback.
    /// Unlike the root getter, this retains the effect of any ancestor that
    /// already applied or consumed insets. The returned values are owned.
    /// Returns None below API 30. This does not install or change a listener,
    /// consume insets, or query visibility-independent IME size.
    ///
    /// # Safety
    /// `event` is a live strong Java reference in this thread's JNI frame
    /// from an app-owned view dispatch. It is borrowed only for this call.
    pub unsafe fn app_window_insets_from_event(
        &self,
        event: NonNull<c_void>,
    ) -> Result<Option<AppWindowInsets>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(None);
        }
        let class = unsafe { self.checked_window_insets_event(event) }?;
        unsafe { self.decode_window_insets(event, &class) }.map(Some)
    }

    /// Read the three distinct Android gesture/tap areas from the supplied
    /// callback event (API 30+). No consumption, exclusion or layout changes.
    ///
    /// # Safety
    /// `event` is a live strong reference in the current app-owned
    /// main-thread view callback frame.
    pub unsafe fn app_window_gesture_insets_from_event(
        &self, event: NonNull<c_void>,
    ) -> Result<Option<AppWindowGestureInsets>, Error> {
        if self.env().android_api_level()? < 30 {
            return Ok(None);
        }
        let class = unsafe { self.checked_window_insets_event(event) }?;
        let masks = [
            self.inset_type(c"systemGestures")?,
            self.inset_type(c"mandatorySystemGestures")?,
            self.inset_type(c"tappableElement")?,
        ];
        let [system_gestures, mandatory_system_gestures, tappable_elements] =
            unsafe { self.read_inset_geometries(event, &class, masks) }?;
        Ok(Some(AppWindowGestureInsets {
            system_gestures, mandatory_system_gestures, tappable_elements,
        }))
    }

    unsafe fn checked_window_insets_event(
        &self, event: NonNull<c_void>,
    ) -> Result<LocalClass<'_, '_>, Error> {
        let class = self.env().find_class(c"android/view/WindowInsets")?;
        // SAFETY: the app supplies a live reference. Reject a different class
        // before executing any Android WindowInsets method.
        if !unsafe { class.is_instance(event) }? {
            return Err(Error::UnexpectedJavaType("WindowInsets"));
        }
        Ok(class)
    }

    unsafe fn read_inset_geometries<const N: usize>(
        &self, event: NonNull<c_void>, class: &LocalClass<'_, '_>, masks: [i32; N],
    ) -> Result<[Insets; N], Error> {
        let env = self.env();
        let value_class = env.find_class(c"android/graphics/Insets")?;
        let get = method_id(env, class, c"getInsets", c"(I)Landroid/graphics/Insets;", "WindowInsets.getInsets")?;
        let table = env.ready_table()?;
        // SAFETY: access the exact JNI call and deletion slots.
        let (call, delete) = unsafe { (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let mut result = [Insets { left: 0, top: 0, right: 0, bottom: 0 }; N];
        let mut fields = InsetFieldIds::new();
        for (target, mask) in result.iter_mut().zip(masks) {
            let args = [JValue { int: mask }];
            // SAFETY: checked live WindowInsets and the exact SDK signature.
            let raw = unsafe { call(env.ptr.as_ptr(), event.as_ptr(), get.as_ptr(), args.as_ptr()) };
            let value = env.owned_ref(raw, delete, "WindowInsets.getInsets")?;
            *target = fields.read(
                |name| field_id(env, &value_class, name, c"I"),
                |id| {
                    let table = env.ready_table()?;
                    // SAFETY: the same retained Insets class supplies each
                    // public int field ID and getInsets returns an Insets.
                    let get = unsafe { addr_of!((*table).get_int_field).read() }
                        .ok_or(Error::MissingFunction("GetIntField"))?;
                    let value = unsafe { get(env.ptr.as_ptr(), value.ptr.as_ptr(), id.as_ptr()) };
                    if env.exception_pending()? {
                        Err(Error::PendingException)
                    } else {
                        Ok(value)
                    }
                },
            )?;
        }
        Ok(result)
    }

    unsafe fn decode_window_insets(
        &self, event: NonNull<c_void>, class: &LocalClass<'_, '_>,
    ) -> Result<AppWindowInsets, Error> {
        let env = self.env();
        let ime = self.inset_type(c"ime")?;
        let [system_bars, display_cutout, keyboard] = unsafe {
            self.read_inset_geometries(event, class, [
                self.inset_type(c"systemBars")?, self.inset_type(c"displayCutout")?, ime,
            ])
        }?;
        let visible = method_id(env, class, c"isVisible", c"(I)Z", "WindowInsets.isVisible")?;
        let table = env.ready_table()?;
        let boolean = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue { int: ime }];
        // SAFETY: exact visibility query and a checked live WindowInsets.
        let keyboard_visible = unsafe {
            boolean(env.ptr.as_ptr(), event.as_ptr(), visible.as_ptr(), args.as_ptr())
        } != 0;
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(AppWindowInsets { system_bars, display_cutout, keyboard, keyboard_visible })
    }

    /// Request normal IME show/hide for this Activity's own window, e.g.
    /// after the user focuses an editor. Returns false when no controller
    /// exists or API < 30; true means the request was submitted, not that
    /// the IME is already visible. No input contents or events are read.
    /// # Safety
    /// activity must be a live app-owned Activity in the current frame;
    /// caller is responsible for app focus and lifecycle.
    pub unsafe fn request_ime_visibility(
        &self,
        activity: NonNull<c_void>,
        show: bool,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(false);
        }
        let activity_class = env.find_class(c"android/app/Activity")?;
        // SAFETY: live caller-owned Activity.
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &activity_class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let window_class = env.find_class(c"android/view/Window")?;
        let controller = match unsafe {
            object_no_args(
                env,
                window.ptr,
                &window_class,
                c"getInsetsController",
                c"()Landroid/view/WindowInsetsController;",
                "Window.getInsetsController",
            )
        } {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(false),
            Err(e) => return Err(e),
        };
        let class = env.find_class(c"android/view/WindowInsetsController")?;
        let id = method_id(
            env,
            &class,
            if show { c"show" } else { c"hide" },
            c"(I)V",
            "WindowInsetsController IME request",
        )?;
        let args = [JValue {
            int: self.inset_type(c"ime")?,
        }];
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot and fixed IME-only mask.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        unsafe {
            call(
                env.ptr.as_ptr(),
                controller.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(true)
        }
    }

    /// Read only the app window's ordinary status/navigation icon appearance.
    /// None on older framework APIs or when the window has no controller.
    /// # Safety
    /// activity is a live app-owned Activity in the current JNI frame.
    pub unsafe fn app_system_bar_icons(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<AppSystemBarIcons>, Error> {
        let env = self.env();
        // SAFETY: caller owns the Activity.
        let Some(controller) = (unsafe { self.own_insets_controller(activity) })? else {
            return Ok(None);
        };
        let class = env.find_class(c"android/view/WindowInsetsController")?;
        let id = method_id(
            env,
            &class,
            c"getSystemBarsAppearance",
            c"()I",
            "WindowInsetsController.getSystemBarsAppearance",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: live controller and exact no-argument int getter.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                controller.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(Some(AppSystemBarIcons {
            dark_status_icons: value & LIGHT_STATUS != 0,
            dark_navigation_icons: value & LIGHT_NAVIGATION != 0,
        }))
    }

    /// Update selected icon colors on the app's own window without hiding
    /// bars or modifying unrelated appearance flags. None leaves that bar
    /// unchanged. Android may enforce contrast or other OS policy.
    /// # Safety
    /// activity is a live app-owned Activity on its current main thread.
    pub unsafe fn set_app_system_bar_icons(
        &self,
        activity: NonNull<c_void>,
        dark_status: Option<bool>,
        dark_navigation: Option<bool>,
    ) -> Result<bool, Error> {
        let env = self.env();
        let Some(controller) = (unsafe { self.own_insets_controller(activity) })? else {
            return Ok(false);
        };
        let (mut appearance, mut mask) = (0, 0);
        for (requested, bit) in [
            (dark_status, LIGHT_STATUS),
            (dark_navigation, LIGHT_NAVIGATION),
        ] {
            if let Some(dark) = requested {
                mask |= bit;
                if dark {
                    appearance |= bit;
                }
            }
        }
        if mask == 0 {
            return Ok(true);
        }
        let class = env.find_class(c"android/view/WindowInsetsController")?;
        let id = method_id(
            env,
            &class,
            c"setSystemBarsAppearance",
            c"(II)V",
            "WindowInsetsController.setSystemBarsAppearance",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { int: appearance }, JValue { int: mask }];
        // SAFETY: exact two-int method, mask is limited to ordinary icon color bits.
        unsafe {
            call(
                env.ptr.as_ptr(),
                controller.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(true)
        }
    }

    /// Request that the app handle its own decor insets. Existing Android
    /// edge-to-edge enforcement may override the request; caller must still
    /// correctly consume root insets. This never hides system bars.
    /// # Safety
    /// activity is a live app-owned Activity on its current main thread.
    pub unsafe fn set_app_decor_fits_system_windows(
        &self,
        activity: NonNull<c_void>,
        fits: bool,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(false);
        }
        let activity_class = env.find_class(c"android/app/Activity")?;
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &activity_class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let class = env.find_class(c"android/view/Window")?;
        let id = method_id(
            env,
            &class,
            c"setDecorFitsSystemWindows",
            c"(Z)V",
            "Window.setDecorFitsSystemWindows",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            boolean: u8::from(fits),
        }];
        // SAFETY: exact bool argument and own window.
        unsafe {
            call(
                env.ptr.as_ptr(),
                window.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(true)
        }
    }

    unsafe fn own_insets_controller(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<super::super::OwnedRef<'_, '_>>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(None);
        }
        let activity_class = env.find_class(c"android/app/Activity")?;
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &activity_class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let class = env.find_class(c"android/view/Window")?;
        match unsafe {
            object_no_args(
                env,
                window.ptr,
                &class,
                c"getInsetsController",
                c"()Landroid/view/WindowInsetsController;",
                "Window.getInsetsController",
            )
        } {
            Ok(controller) => Ok(Some(controller)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
#[test]
fn window_bounds_preserve_origins_while_rejecting_inverted_edges() {
    let bounds = AppWindowBounds::checked([-20, 10, 120, 10]).unwrap();
    assert_eq!(bounds.edges(), [-20, 10, 120, 10]);
    assert_eq!(bounds.width_pixels(), 140);
    assert_eq!(bounds.height_pixels(), 0);
    let full = AppWindowBounds::checked([i32::MIN, i32::MIN, i32::MAX, i32::MAX]).unwrap();
    assert_eq!(full.width_pixels(), u32::MAX);
    assert_eq!(full.height_pixels(), u32::MAX);
    assert_eq!(AppWindowBounds::checked([1, 0, 0, 1]), Err(Error::InvalidWindowBounds));
    assert_eq!(AppWindowBounds::checked([0, 1, 1, 0]), Err(Error::InvalidWindowBounds));
}

#[cfg(test)]
#[test]
fn insets_field_ids_resolve_once_and_preserve_read_order_and_errors() {
    use std::cell::RefCell;
    let events = RefCell::new(Vec::new());
    let names = [c"left", c"top", c"right", c"bottom"];
    let mut fields = InsetFieldIds::new();
    for base in [-10, 0, 100] {
        let actual = fields.read(
            |name| {
                let index = names.iter().position(|&n| n == name).unwrap();
                events.borrow_mut().push(("resolve", index));
                Ok::<_, ()>(index)
            },
            |index| {
                events.borrow_mut().push(("get", index));
                Ok(base + index as i32)
            },
        ).unwrap();
        assert_eq!(actual, Insets { left: base, top: base + 1, right: base + 2, bottom: base + 3 });
    }
    let expected: Vec<_> = (0..4).flat_map(|i| [("resolve", i), ("get", i)])
        .chain((0..2).flat_map(|_| (0..4).map(|i| ("get", i)))).collect();
    assert_eq!(*events.borrow(), expected);

    // A failed lookup or read stops immediately: no later field is read.
    for failed in 0..4 {
        for fail_resolve in [false, true] {
            let mut fields = InsetFieldIds::new();
            let events = RefCell::new(Vec::new());
            let result = fields.read(
                |name| {
                    let i = names.iter().position(|&n| n == name).unwrap();
                    events.borrow_mut().push(("resolve", i));
                    if fail_resolve && i == failed { Err("lookup") } else { Ok(i) }
                },
                |i| {
                    events.borrow_mut().push(("get", i));
                    if !fail_resolve && i == failed { Err("read") } else { Ok(i as i32) }
                },
            );
            assert_eq!(result, Err(if fail_resolve { "lookup" } else { "read" }));
            let mut expected: Vec<_> = (0..failed).flat_map(|i| [("resolve", i), ("get", i)]).collect();
            expected.push(("resolve", failed));
            if !fail_resolve { expected.push(("get", failed)); }
            assert_eq!(events.into_inner(), expected);
        }
    }
    let mut seen = Vec::new();
    let result = fields.read(
        |_| panic!("successful field IDs must be reused"),
        |i| {
            seen.push(i);
            if i == 2 { Err("later read") } else { Ok(i as i32) }
        },
    );
    assert_eq!(result, Err("later read"));
    assert_eq!(seen, [0, 1, 2]);
}
