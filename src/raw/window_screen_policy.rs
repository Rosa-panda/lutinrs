//! Scoped Android window screen-retention flag; not a global wake lock.
use super::super::{Error, JValue, LocalClass, OwnedRef};
use super::{app_info::int_field, calls::{method_id, object_no_args}, MainThread};
use core::{ffi::c_void, ptr::{addr_of, NonNull}};

const KEEP_SCREEN_ON: i32 = 0x80;

impl MainThread<'_, '_> {
    /// Read whether this app's Activity window currently requests
    /// foreground screen retention. This does not report panel power.
    ///
    /// # Safety
    /// `activity` is a live strong reference to this app's own Activity in
    /// the current main-thread JNI frame.
    pub unsafe fn app_window_keep_screen_on(
        &self, activity: NonNull<c_void>,
    ) -> Result<bool, Error> {
        let env = self.env();
        let class = env.find_class(c"android/view/Window")?;
        let window = unsafe { self.screen_policy_window(activity) }?;
        unsafe { self.window_keep_screen_on_value(window.ptr, &class) }
    }

    /// Set or clear only FLAG_KEEP_SCREEN_ON and return the app window's
    /// readback. If already set to the requested value, make no setter call.
    /// This neither acquires a wake lock nor changes system display settings.
    /// Clearing the flag does not request that the panel turn off.
    ///
    /// # Safety
    /// `activity` is a live strong reference to this app's own Activity in
    /// the current main-thread JNI frame. The caller owns its window policy.
    pub unsafe fn set_app_window_keep_screen_on(
        &self, activity: NonNull<c_void>, enabled: bool,
    ) -> Result<bool, Error> {
        let env = self.env();
        let class = env.find_class(c"android/view/Window")?;
        let window = unsafe { self.screen_policy_window(activity) }?;
        let before = unsafe { self.window_keep_screen_on_value(window.ptr, &class) }?;
        if before == enabled {
            return Ok(before);
        }
        let set = method_id(env, &class, c"setFlags", c"(II)V", "Window.setFlags")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { int: if enabled { KEEP_SCREEN_ON } else { 0 } },
                    JValue { int: KEEP_SCREEN_ON }];
        // SAFETY: the live app window and the exact void(int, int) method.
        // The mask limits mutation to this window's one requested bit.
        unsafe { call(env.ptr.as_ptr(), window.ptr.as_ptr(), set.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        unsafe { self.window_keep_screen_on_value(window.ptr, &class) }
    }

    unsafe fn screen_policy_window(
        &self, activity: NonNull<c_void>,
    ) -> Result<OwnedRef<'_, '_>, Error> {
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        if !unsafe { class.is_instance(activity) }? {
            return Err(Error::UnexpectedJavaType("Activity"));
        }
        unsafe {
            object_no_args(env, activity, &class, c"getWindow", c"()Landroid/view/Window;", "Activity.getWindow")
        }
    }

    unsafe fn window_keep_screen_on_value(
        &self, window: NonNull<c_void>, class: &LocalClass<'_, '_>,
    ) -> Result<bool, Error> {
        let env = self.env();
        let attributes = unsafe {
            object_no_args(env, window, class, c"getAttributes",
                c"()Landroid/view/WindowManager$LayoutParams;", "Window.getAttributes")
        }?;
        let params = env.find_class(c"android/view/WindowManager$LayoutParams")?;
        let flags = unsafe { int_field(env, attributes.ptr, &params, c"flags") }?;
        Ok(flags & KEEP_SCREEN_ON != 0)
    }
}
