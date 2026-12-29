//! Opt-in single-line search; no editor contents or action IDs live in Java.
use super::*;

const SEARCH: i32 = 3; // EditorInfo.IME_ACTION_SEARCH
const KEY: &CStr = c"android/view/KeyEvent";
const IMM: &CStr = c"android/view/inputmethod/InputMethodManager";

impl<'a, 't> Frame<'a, 't> {
    fn search_listener(&self) -> Result<LocalInstance<'a, 't>> {
        let slot = &self.screen.search;
        if slot.get().is_none() {
            let class = self.j.listener(
                self.activity,
                c"dev.lutinrs.ui.Search",
                "Landroid/widget/TextView$OnEditorActionListener;",
                crate::Method {
                    name: "onEditorAction",
                    params: &["Landroid/widget/TextView;", "I", "Landroid/view/KeyEvent;"],
                    ret: "Z",
                },
                NativeMethod::new(
                    c"onEditorAction",
                    c"(Landroid/widget/TextView;ILandroid/view/KeyEvent;)Z",
                    NonNull::new(editor_action as *mut c_void).unwrap(),
                )
                .ok_or(Error::InvalidClassName)?,
            )?;
            // SAFETY: our generated stateless listener has no constructor state.
            let listener = unsafe { class.alloc_instance() }?;
            let _ = slot.set(VM.get().ok_or(Error::NullVm)?.keep_instance(&listener)?);
        }
        slot.get().ok_or(Error::InvalidClassName)?.local(self.j.0)
    }

    pub(super) fn bind_search(&self, view: Obj, enabled: bool, uri: bool) -> Result<()> {
        let listener = enabled.then(|| self.search_listener()).transpose()?;
        // EditorInfo.IME_FLAG_FORCE_ASCII asks for a keyboard capable of
        // entering URL punctuation. It does not filter pasted text or IDNs.
        let options = if enabled { SEARCH } else { 0 } | if uri { i32::MIN } else { 0 };
        self.j.void(
            view,
            TEXT,
            c"setImeOptions",
            c"(I)V",
            &[int(options)],
        )?;
        self.j.void(
            view,
            TEXT,
            c"setOnEditorActionListener",
            c"(Landroid/widget/TextView$OnEditorActionListener;)V",
            &[listener.as_ref().map_or_else(null, |l| obj(l.0.ptr))],
        )
    }

    fn input_manager(&self) -> Result<OwnedRef<'a, 't>> {
        let class = self.j.0.find_class(IMM)?;
        self.j.activity_object(
            self.activity,
            c"getSystemService",
            c"(Ljava/lang/Class;)Ljava/lang/Object;",
            obj(class.0.ptr),
        )
    }

    pub(super) fn restart_input(&self, view: Obj) -> Result<()> {
        self.j.void(
            self.input_manager()?.ptr,
            IMM,
            c"restartInput",
            c"(Landroid/view/View;)V",
            &[obj(view)],
        )
    }

    pub(super) fn dismiss_ime(&self) -> Result<()> {
        let env = self.j.0;
        if !self.screen.resumed.get() {
            return Ok(());
        }
        let Some(main) = env.android_main_thread()? else {
            return Ok(());
        };
        // SAFETY: this frame belongs to the resumed Activity on the UI thread.
        if unsafe { main.request_ime_visibility(self.activity, false) }? {
            return Ok(());
        }
        // Before API 30 there is no WindowInsetsController. Use the window
        // token, not getCurrentFocus(): a submit button may have taken focus.
        let window = self.j.object(
            self.activity,
            ACTIVITY,
            c"getWindow",
            c"()Landroid/view/Window;",
        )?;
        let decor = self.j.object(
            window.ptr,
            WINDOW,
            c"getDecorView",
            c"()Landroid/view/View;",
        )?;
        let token = self.j.object(
            decor.ptr,
            VIEW,
            c"getWindowToken",
            c"()Landroid/os/IBinder;",
        )?;
        let manager = self.input_manager()?;
        let class = env.find_class(IMM)?;
        let method = method_id(
            env,
            &class,
            c"hideSoftInputFromWindow",
            c"(Landroid/os/IBinder;I)Z",
            "hideSoftInputFromWindow",
        )?;
        let table = env.ready_table()?;
        let args = [obj(token.ptr), int(0)];
        // SAFETY: typed service lookup above, current window's IBinder and int flags.
        unsafe {
            let call = addr_of!((*table).call_boolean_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            call(
                env.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            );
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(())
    }
}

extern "system" fn editor_action(
    raw: *mut c_void,
    receiver: *mut c_void,
    view: *mut c_void,
    action: i32,
    event: *mut c_void,
) -> u8 {
    std::panic::catch_unwind(|| {
        // SAFETY: only registered as TextView.OnEditorActionListener, with
        // callback-local TextView and nullable KeyEvent references.
        let (Ok(env), Some(receiver), Some(view)) = (
            unsafe { Env::from_raw(raw) },
            NonNull::new(receiver),
            NonNull::new(view),
        ) else {
            return 0;
        };
        let handle = || -> Result<bool> {
            if let Some(event) = NonNull::new(event) {
                // Enter can carry IME_NULL or (Android 14+) the editor action.
                // Consume DOWN including auto-repeat so TextView delivers UP;
                // only the uncanceled UP submits. Do not also handle it in onKey.
                let j = Jni(&env);
                if !matches!(j.integer(event, KEY, c"getKeyCode")?, 66 | 160) {
                    return Ok(false);
                }
                if j.integer(event, KEY, c"getAction")? != 1
                    || j.integer(event, KEY, c"getFlags")? & 0x20 != 0
                {
                    return Ok(true);
                }
            } else if action != SEARCH {
                return Ok(false);
            }
            deliver(&env, receiver, Event::Search(view))?;
            Ok(true)
        };
        handle().unwrap_or_else(|e| {
            report(&env, &e);
            true
        }) as u8
    })
    .unwrap_or(0)
}
