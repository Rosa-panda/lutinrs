//! Text handed to another app's screen and back, as a normal Activity result.
//! `ACTION_PROCESS_TEXT` is the platform's own contract for this: no shared UID,
//! file, provider or permission is involved, and Android names the caller.
use super::*;
use crate::ui::{IncomingText, MAX_HANDOFF_TEXT};

const INTENT: &CStr = c"android/content/Intent";
const ACTION: &str = "android.intent.action.PROCESS_TEXT";
const TEXT_EXTRA: &str = "android.intent.extra.PROCESS_TEXT";
const LOCKED: &str = "android.intent.extra.PROCESS_TEXT_READONLY";
const LABEL: &str = "android.intent.extra.SUBJECT";

impl<'a, 't> Jni<'a, 't> {
    fn with_text(&self, intent: Obj, name: &str, text: &str) -> Result<()> {
        let (name, text) = (new_key(self.0, name)?, new_key(self.0, text)?);
        // CharSequence, as TextView sends it; String is one.
        self.call(
            intent,
            INTENT,
            c"putExtra",
            c"(Ljava/lang/String;Ljava/lang/CharSequence;)Landroid/content/Intent;",
            &[obj(name.ptr), obj(text.ptr)],
        )
        .map(|_| ())
    }
    fn text_extra(&self, intent: Obj, name: &str) -> Result<Option<String>> {
        let name = new_key(self.0, name)?;
        let value = self.call(
            intent,
            INTENT,
            c"getCharSequenceExtra",
            c"(Ljava/lang/String;)Ljava/lang/CharSequence;",
            &[obj(name.ptr)],
        );
        let value = match value {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let text = self.object(value.ptr, c"java/lang/Object", c"toString", c"()Ljava/lang/String;")?;
        copy_string(text).map(Some)
    }
}

impl Frame<'_, '_> {
    /// Start the other screen. `code` comes from `start_request`.
    pub(super) fn send_text(&self, code: u16, package: &str, label: &str, text: &str) -> Result<()> {
        let action = new_key(self.j.0, ACTION)?;
        let intent = self.j.construct(INTENT, c"(Ljava/lang/String;)V", &[obj(action.ptr)])?;
        let mime = new_key(self.j.0, "text/plain")?;
        let chain = c"(Ljava/lang/String;)Landroid/content/Intent;";
        self.j.call(intent.ptr, INTENT, c"setType", chain, &[obj(mime.ptr)])?;
        if !package.is_empty() {
            let package = new_key(self.j.0, package)?;
            self.j.call(intent.ptr, INTENT, c"setPackage", chain, &[obj(package.ptr)])?;
        }
        self.j.with_text(intent.ptr, TEXT_EXTRA, text)?;
        if !label.is_empty() {
            self.j.with_text(intent.ptr, LABEL, label)?;
        }
        self.j.void(
            self.activity,
            ACTIVITY,
            c"startActivityForResult",
            c"(Landroid/content/Intent;I)V",
            &[obj(intent.ptr), int(code.into())],
        )
    }
    pub(super) fn received_text(&self) -> Result<Option<IncomingText>> {
        let intent = match self.j.object(self.activity, ACTIVITY, c"getIntent", c"()Landroid/content/Intent;") {
            Ok(intent) => intent,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let action = match self.j.object(intent.ptr, INTENT, c"getAction", c"()Ljava/lang/String;") {
            Ok(action) => copy_string(action)?,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        if action != ACTION {
            return Ok(None);
        }
        let locked = new_key(self.j.0, LOCKED)?;
        let read_only = self.j.number(
            intent.ptr,
            INTENT,
            c"getBooleanExtra",
            c"(Ljava/lang/String;Z)Z",
            &[obj(locked.ptr), flag(false)],
        )? != 0;
        let caller = match self.j.object(self.activity, ACTIVITY, c"getCallingPackage", c"()Ljava/lang/String;") {
            Ok(name) => Some(copy_string(name)?),
            Err(Error::NullResult(_)) => None,
            Err(e) => return Err(e),
        };
        Ok(Some(IncomingText {
            text: self.j.text_extra(intent.ptr, TEXT_EXTRA)?.unwrap_or_default(),
            label: self.j.text_extra(intent.ptr, LABEL)?.unwrap_or_default(),
            // Without a caller waiting there is nobody to return anything to.
            read_only: read_only || caller.is_none(),
            caller,
        }))
    }
    pub(super) fn answer_text(&self, text: &str) -> Result<()> {
        let intent = self.j.construct(INTENT, c"()V", &[])?;
        self.j.with_text(intent.ptr, TEXT_EXTRA, text)?;
        self.j.void(
            self.activity,
            ACTIVITY,
            c"setResult",
            c"(ILandroid/content/Intent;)V",
            &[int(-1), obj(intent.ptr)],
        )
    }
    pub(super) fn settings_screen(&self, action: &str) -> Result<()> {
        let action = new_key(self.j.0, action)?;
        let intent = self.j.construct(INTENT, c"(Ljava/lang/String;)V", &[obj(action.ptr)])?;
        self.j.void(
            self.activity,
            ACTIVITY,
            c"startActivity",
            c"(Landroid/content/Intent;)V",
            &[obj(intent.ptr)],
        )
    }
}
/// The text of a finished request, `None` if the user backed out.
pub(super) fn returned_text(env: &Env<'_>, status: i32, intent: Option<Obj>) -> Result<Option<String>> {
    match intent.filter(|_| status == -1) {
        Some(intent) => Jni(env).text_extra(intent, TEXT_EXTRA),
        None => Ok(None),
    }
}
/// Binder transactions are limited to about 1 MB, two bytes per unit.
pub(super) fn fits(text: &str) -> bool {
    text.encode_utf16().count() <= MAX_HANDOFF_TEXT
}
