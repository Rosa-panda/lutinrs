//! User-initiated access to primary shared storage. No automatic permission
//! changes. Viewers receive one read-only content URI, never a file:// path.
use super::super::share_provider::parse_share_uri;
use super::*;
use crate::ui::UiError;
use std::{
    fs::File,
    io::Read,
    os::fd::AsRawFd,
    sync::{Arc, Mutex},
    time::Instant,
};

const ENVIRONMENT: &CStr = c"android/os/Environment";
const INTENT: &CStr = c"android/content/Intent";
const PROVIDER_MIME: &str = "application/octet-stream";

impl<'a, 't> Jni<'a, 't> {
    pub(super) fn static_object(
        &self,
        ty: &CStr,
        name: &CStr,
        signature: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        let class = self.0.find_class(ty)?;
        let table = self.0.ready_table()?;
        // SAFETY: only fixed Android methods and matching arguments below.
        unsafe {
            let get = addr_of!((*table).get_static_method_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
            let call = addr_of!((*table).call_static_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let class = class.0.ptr.as_ptr();
            let env = self.0.ptr.as_ptr();
            let id = self.0.checked_pointer(
                get(env, class, name.as_ptr(), signature.as_ptr()),
                "storage static method",
            )?;
            self.0.owned_ref(
                call(env, class, id.as_ptr(), args.as_ptr()),
                delete,
                "storage static result",
            )
        }
    }
    fn storage_allowed(&self) -> Result<bool> {
        let class = self.0.find_class(ENVIRONMENT)?;
        let table = self.0.ready_table()?;
        // SAFETY: public API30 boolean getter, no arguments.
        let allowed = unsafe {
            let get = addr_of!((*table).get_static_method_id)
                .read()
                .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
            let call = addr_of!((*table).call_static_boolean_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallStaticBooleanMethodA"))?;
            let class = class.0.ptr.as_ptr();
            let env = self.0.ptr.as_ptr();
            let id = self.0.checked_pointer(
                get(
                    env,
                    class,
                    c"isExternalStorageManager".as_ptr(),
                    c"()Z".as_ptr(),
                ),
                "isExternalStorageManager",
            )?;
            call(env, class, id.as_ptr(), ptr::null())
        };
        if self.0.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(allowed != 0)
    }
    fn intent_arg(&self, intent: Obj, name: &CStr, sig: &CStr, args: &[JValue]) -> Result<()> {
        let class = self.0.find_class(INTENT)?;
        let id = method_id(self.0, &class, name, sig, "Intent argument")?;
        let table = self.0.ready_table()?;
        // SAFETY: both methods return this live Intent as a local reference.
        unsafe {
            let call = addr_of!((*table).call_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let local = call(
                self.0.ptr.as_ptr(),
                intent.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            );
            self.0.owned_ref(local, delete, "Intent result")?;
        }
        Ok(())
    }
}
impl Frame<'_, '_> {
    pub(super) fn storage_root(&self) -> Result<Option<PathBuf>> {
        if !self.j.storage_allowed()? {
            return Ok(None);
        }
        let root = self.j.static_object(
            ENVIRONMENT,
            c"getExternalStorageDirectory",
            c"()Ljava/io/File;",
            &[],
        )?;
        let path = self.j.object(
            root.ptr,
            c"java/io/File",
            c"getAbsolutePath",
            c"()Ljava/lang/String;",
        )?;
        let path = PathBuf::from(copy_string(path)?);
        Ok((path.is_absolute() && path.parent().is_some()).then_some(path))
    }
    fn launch(&self, action: &str, uri: &str, mime: Option<&str>) -> Result<()> {
        if !self.screen.resumed.get() {
            return Err(Error::InvalidDocumentRequest);
        }
        let action = new_key(self.j.0, action)?;
        let data = parse_share_uri(self.j.0, uri)?;
        let intent = self.j.construct(
            INTENT,
            c"(Ljava/lang/String;Landroid/net/Uri;)V",
            &[obj(action.ptr), obj(data.ptr)],
        )?;
        if let Some(mime) = mime {
            let mime = new_key(self.j.0, mime)?;
            self.j.intent_arg(
                intent.ptr,
                c"setDataAndType",
                c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
                &[obj(data.ptr), obj(mime.ptr)],
            )?;
            self.j.intent_arg(
                intent.ptr,
                c"addFlags",
                c"(I)Landroid/content/Intent;",
                &[int(1)],
            )?; // GRANT_READ_URI_PERMISSION only
        }
        self.j.void(
            self.activity,
            ACTIVITY,
            c"startActivity",
            c"(Landroid/content/Intent;)V",
            &[obj(intent.ptr)],
        )
    }
    pub(super) fn storage_settings(&self) -> Result<()> {
        let package = unsafe { self.j.0.app_package_name(self.activity) }?;
        self.launch(
            "android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION",
            &format!("package:{package}"),
            None,
        )
    }
    pub(super) fn open_file(&self, path: &Path) -> std::result::Result<(), UiError> {
        const VIEW: &str = "android.intent.action.VIEW";
        let env = self.j.0;
        let root = self
            .storage_root()
            .map_err(|e| UiError::from_android(env, e))?
            .ok_or(UiError::PermissionRequired { name: "android.permission.MANAGE_EXTERNAL_STORAGE" })?;
        let relative = path.strip_prefix(&root).map_err(|_| UiError::FileNotViewable)?;
        let mut parts = relative.iter();
        if parts
            .next()
            .is_some_and(|c| c.eq_ignore_ascii_case("Android"))
            && parts
                .next()
                .is_some_and(|c| c.eq_ignore_ascii_case("data") || c.eq_ignore_ascii_case("obb"))
        {
            return Err(UiError::FileNotViewable);
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(UiError::FileNotViewable)?
            .to_owned();
        let file = crate::native::open_regular_beneath(&root, path)
            .map_err(|e| UiError::DocumentSource { kind: e.kind() })?;
        let package = unsafe { env.app_package_name(self.activity) }.map_err(|e| UiError::from_android(env, e))?;
        let mut key = [0u8; 16];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut key))
            .map_err(|_| UiError::Jni(Error::InvalidDocumentDescriptor))?;
        let uri = format!(
            "content://{package}.viewer/{:032x}",
            u128::from_le_bytes(key)
        );
        let mime = mime_for(path);
        {
            let mut list = GRANTS.lock().unwrap_or_else(|e| e.into_inner());
            list.retain(|g| g.created.elapsed() < LIFETIME);
            if list.len() >= 16 {
                list.remove(0);
            }
            list.push(Grant {
                created: Instant::now(),
                uri: uri.clone(),
                file: Arc::new(file),
                mime,
                name,
            });
        }
        let result = self.launch(VIEW, &uri, Some(mime));
        if result.is_err() {
            GRANTS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|g| g.uri != uri);
        }
        result.map_err(|e| UiError::starting(env, e, VIEW))
    }
}
fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" | "csv" | "json" => "text/plain",
        "zip" => "application/zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => PROVIDER_MIME,
    }
}

// The private provider never resolves caller paths. A temporary, exact URI
// refers to an already verified read-only inode, even after a rename.
#[derive(Clone)]
struct Grant {
    created: Instant,
    uri: String,
    file: Arc<File>,
    mime: &'static str,
    name: String,
}
const LIFETIME: Duration = Duration::from_secs(300);
static GRANTS: Mutex<Vec<Grant>> = Mutex::new(Vec::new());
type Raw = *mut c_void;
fn with_grant(raw: Raw, uri: Raw, body: impl FnOnce(&Env<'_>, Grant) -> Result<Raw>) -> Raw {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Raw> {
        // SAFETY: generated provider descriptor supplies this thread's live Env and Uri.
        let env = unsafe { Env::from_raw(raw) }?;
        let p = NonNull::new(uri).ok_or(Error::InvalidDocumentRequest)?;
        let uri = copy_string(Jni(&env).object(
            p,
            c"android/net/Uri",
            c"toString",
            c"()Ljava/lang/String;",
        )?)?;
        let grant = {
            let mut grants = GRANTS.lock().unwrap_or_else(|e| e.into_inner());
            grants.retain(|g| g.created.elapsed() < LIFETIME);
            grants.iter().find(|g| g.uri == uri).cloned()
        };
        let Some(grant) = grant else {
            return Ok(ptr::null_mut());
        };
        if !Jni(&env).storage_allowed()? {
            return Ok(ptr::null_mut());
        }
        body(&env, grant)
    }))
    .ok()
    .and_then(|r| r.ok())
    .unwrap_or(ptr::null_mut())
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_onCreate(_: Raw, _: Raw) -> u8 {
    1
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_getType(env: Raw, _: Raw, uri: Raw) -> Raw {
    with_grant(env, uri, |env, g| {
        Ok(LocalInstance(new_key(env, g.mime)?).into_raw())
    })
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_openFile(
    env: Raw,
    _: Raw,
    uri: Raw,
    mode: Raw,
) -> Raw {
    with_grant(env, uri, |env, g| {
        let j = Jni(env);
        let mode = NonNull::new(mode).ok_or(Error::InvalidDocumentRequest)?;
        if copy_string(j.object(
            mode,
            c"java/lang/String",
            c"toString",
            c"()Ljava/lang/String;",
        )?)? != "r"
        {
            return Ok(ptr::null_mut());
        }
        let f = File::open(format!("/proc/self/fd/{}", g.file.as_raw_fd()))
            .map_err(|_| Error::InvalidDocumentDescriptor)?;
        let fd = j.static_object(
            c"android/os/ParcelFileDescriptor",
            c"fromFd",
            c"(I)Landroid/os/ParcelFileDescriptor;",
            &[int(f.as_raw_fd())],
        )?;
        Ok(LocalInstance(fd).into_raw())
    })
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_query(
    env: Raw,
    _: Raw,
    uri: Raw,
    projection: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
) -> Raw {
    with_grant(env, uri, |env, g| {
        let j = Jni(env);
        let table = env.ready_table()?;
        let column = env.find_class(c"java/lang/String")?;
        let display = new_key(env, "_display_name")?;
        let size = new_key(env, "_size")?;
        // SAFETY: String[] projection is a borrowed argument. Default to the
        // standard OpenableColumns when Android does not specify a projection.
        let columns = unsafe {
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            if projection.is_null() {
                let new = addr_of!((*table).new_object_array)
                    .read()
                    .ok_or(Error::MissingFunction("NewObjectArray"))?;
                let set = addr_of!((*table).set_object_array_element)
                    .read()
                    .ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
                let a = env.owned_ref(
                    new(
                        env.ptr.as_ptr(),
                        2,
                        column.0.ptr.as_ptr(),
                        display.ptr.as_ptr(),
                    ),
                    delete,
                    "columns",
                )?;
                set(env.ptr.as_ptr(), a.ptr.as_ptr(), 1, size.ptr.as_ptr());
                if env.exception_pending()? {
                    return Err(Error::PendingException);
                }
                a
            } else {
                let new = addr_of!((*table).new_local_ref)
                    .read()
                    .ok_or(Error::MissingFunction("NewLocalRef"))?;
                env.owned_ref(new(env.ptr.as_ptr(), projection), delete, "columns")?
            }
        };
        let ty = c"android/database/MatrixCursor";
        let cursor = j.construct(ty, c"([Ljava/lang/String;I)V", &[obj(columns.ptr), int(1)])?;
        let row = j.object(
            cursor.ptr,
            ty,
            c"newRow",
            c"()Landroid/database/MatrixCursor$RowBuilder;",
        )?;
        let name = new_key(env, &g.name)?;
        let length = g
            .file
            .metadata()
            .map_err(|_| Error::InvalidDocumentDescriptor)?
            .len();
        let number = j.static_object(
            c"java/lang/Long",
            c"valueOf",
            c"(J)Ljava/lang/Long;",
            &[JValue {
                long: length as i64,
            }],
        )?;
        let builder = env.find_class(c"android/database/MatrixCursor$RowBuilder")?;
        let add = method_id(
            env,
            &builder,
            c"add",
            c"(Ljava/lang/String;Ljava/lang/Object;)Landroid/database/MatrixCursor$RowBuilder;",
            "RowBuilder.add",
        )?;
        // SAFETY: local row, live String and boxed Long; only declared columns are set.
        unsafe {
            let call = addr_of!((*table).call_object_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            for (key, value) in [(display.ptr, name.ptr), (size.ptr, number.ptr)] {
                let args = [obj(key), obj(value)];
                env.owned_ref(
                    call(
                        env.ptr.as_ptr(),
                        row.ptr.as_ptr(),
                        add.as_ptr(),
                        args.as_ptr(),
                    ),
                    delete,
                    "add column",
                )?;
            }
        }
        Ok(LocalInstance(cursor).into_raw())
    })
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_insert(
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
) -> Raw {
    ptr::null_mut()
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_update(
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
) -> i32 {
    0
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ViewerProvider_delete(
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
    _: Raw,
) -> i32 {
    0
}
