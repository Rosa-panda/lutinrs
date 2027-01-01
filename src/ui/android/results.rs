//! Match a single foreground request by Activity identity, kind and request code.
//! Result JNI calls may arrive before onResume, or even inside requestPermissions.
use super::super::{
    CreatedDocument, DocumentCreation, DocumentSelection, PermissionState, SelectedDocument,
};
use super::*;
use crate::ui::{DocumentEvent, MediaPickerEvent, PickedMedia, UiError, VisualMediaType};
use std::{
    fs::File,
    io,
    sync::Arc,
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(super) enum Request {
    Open,
    PickImages(VisualMediaType),
    PickMultiple(VisualMediaType, u32),
    /// The source, and whether it may be the same file the user picks as
    /// the target (anything outside `files_dir()`).
    Export(File, bool),
    /// Names in request order and where to deliver the result.
    Permission(Vec<String>, PermissionTarget),
    #[cfg(feature = "vpn")]
    Vpn,
    /// For another app's screen; `mime` and `name` carry its package and a label.
    Text(String),
}
#[derive(Clone, Copy)]
pub(super) enum PermissionTarget {
    App,
    #[cfg(feature = "vpn")]
    Vpn,
}
impl PermissionTarget {
    fn response(self, granted: Vec<(String, bool)>) -> Response {
        match self {
            Self::App => Response::Permission(granted),
            #[cfg(feature = "vpn")]
            Self::Vpn if granted.iter().all(|(_, holds)| *holds) => Response::PrepareVpn,
            #[cfg(feature = "vpn")]
            Self::Vpn => Response::Vpn(false),
        }
    }
}
pub(super) enum Response {
    Text(Option<String>),
    #[cfg(feature = "vpn")]
    PrepareVpn,
    #[cfg(feature = "vpn")]
    Vpn(bool),
    Document(DocumentEvent),
    Media(MediaPickerEvent),
    /// Each requested name and whether Android granted it.
    Permission(Vec<(String, bool)>),
}
pub(super) enum Pending {
    Waiting(u16, Request),
    Working(Receiver<DocumentEvent>),
    Ready(Response),
}
impl Pending {
    pub(super) fn awaiting_delivery(&self) -> bool {
        !matches!(self, Self::Waiting(..))
    }
}
/// The first request code, as `Screen::next_code` starts in widgets.rs.
const FIRST_CODE: u16 = 1024;
fn failed(message: &str) -> Response {
    Response::Document(DocumentEvent::Failed(message.into()))
}

impl Frame<'_, '_> {
    pub(super) fn try_start_request(
        &self,
        request: Request,
        mime: &str,
        name: &str,
    ) -> std::result::Result<(), UiError> {
        let screen = self.screen;
        if !screen.supports_results { return Err(UiError::MissingResultActivity); }
        if !screen.resumed.get() { return Err(UiError::NotResumed); }
        if screen.pending.borrow().is_some() { return Err(UiError::RequestPending); }
        let env = self.j.0;
        let limit = match request {
            Request::PickMultiple(_, max_items) => Some(max_items),
            _ => None,
        };
        // What a missing handler means for this request: the system picker
        // is absent, or the named app has no such screen.
        let missing = match &request {
            Request::PickImages(_) | Request::PickMultiple(..) => Some(UiError::DeviceUnsupported {
                requires: "a system Photo Picker that handles ACTION_PICK_IMAGES",
            }),
            Request::Export(..) => Some(UiError::DeviceUnsupported {
                requires: "a document picker that handles ACTION_CREATE_DOCUMENT",
            }),
            Request::Open => Some(UiError::DeviceUnsupported {
                requires: "a document picker that handles ACTION_OPEN_DOCUMENT",
            }),
            Request::Text(_) => Some(UiError::ActivityNotFound { action: handoff::ACTION.into() }),
            #[cfg(feature = "vpn")]
            Request::Vpn => None,
            Request::Permission(..) => None,
        };
        // Consume only this dispatch's exception and name it.
        let fail = |err| match (UiError::from_android(env, err), &missing) {
            (UiError::Platform { exception }, Some(missing))
                if exception == "android.content.ActivityNotFoundException" => missing.clone(),
            (other, _) => other,
        };
        let main = env.android_main_thread().map_err(fail)?.ok_or(UiError::WrongThread)?;
        let code = screen.next_code.get();
        // Start again after the last code instead of refusing every later request.
        // Only one request is pending at a time, and a result must also match the
        // Activity and the request type, so reusing an old code is safe.
        screen.next_code.set(code.checked_add(1).unwrap_or(FIRST_CODE));
        // Install state before dispatch: permission callbacks can be synchronous.
        // SAFETY: this is a live foreground Activity. The short pending borrow
        // is released before any Android call, even on the synchronous path.
        let result = unsafe {
            match request {
                Request::PickMultiple(media, max_items) => {
                    screen.pending.replace(Some(Pending::Waiting(code, request)));
                    main.request_pick_multiple_images(self.activity, media, max_items, code)
                }
                Request::PickImages(media) => {
                    screen.pending.replace(Some(Pending::Waiting(code, request)));
                    main.request_pick_images(self.activity, media, code)
                }
                Request::Open => {
                    screen
                        .pending
                        .replace(Some(Pending::Waiting(code, request)));
                    main.request_open_document(self.activity, mime, code)
                }
                Request::Export(..) => {
                    screen
                        .pending
                        .replace(Some(Pending::Waiting(code, request)));
                    main.request_create_document(self.activity, mime, name, code)
                }
                #[cfg(feature = "vpn")]
                Request::Vpn => {
                    screen
                        .pending
                        .replace(Some(Pending::Waiting(code, request)));
                    self.prepare_vpn(code)
                }
                Request::Text(ref text) => {
                    let text = text.clone();
                    screen
                        .pending
                        .replace(Some(Pending::Waiting(code, request)));
                    self.send_text(code, mime, name, &text)
                }
                Request::Permission(ref names, target) => {
                    let names = names.clone();
                    if names.iter().all(|name| self.granted(name)) {
                        let event = target.response(names.into_iter().map(|name| (name, true)).collect());
                        screen.pending.replace(Some(Pending::Ready(event)));
                        return Ok(());
                    }
                    screen
                        .pending
                        .replace(Some(Pending::Waiting(code, request)));
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    main.request_permissions(self.activity, &names, i32::from(code))
                }
            }
        };
        if let Err(e) = result {
            screen.pending.borrow_mut().take();
            if let (Some(requested), Error::InvalidDocumentRequest) = (limit, e) {
                let maximum = main.pick_images_max_limit().map_err(fail)?;
                return Err(UiError::InvalidMediaLimit { requested, maximum });
            }
            return Err(fail(e));
        }
        Ok(())
    }
    pub(super) fn granted(&self, name: &str) -> bool {
        match unsafe { self.j.0.self_permission(self.activity, name) } {
            Ok(PermissionState::Granted) => true,
            Err(e) => {
                report(self.j.0, &e);
                false
            }
            _ => false,
        }
    }
}

// A slow provider must not keep a destroyed screen and its views alive.
fn keep_application(env: &Env<'_>, activity: &LocalInstance<'_, '_>) -> Result<Global> {
    let vm = VM.get().ok_or(Error::NullVm)?;
    let app = Jni(env).object(
        activity.0.ptr,
        ACTIVITY,
        c"getApplicationContext",
        c"()Landroid/content/Context;",
    )?;
    vm.keep_instance(&LocalInstance(app))
}

fn open_selection(env: &Env<'_>, context: Obj, selection: &SelectedDocument) -> Result<(File, String)> {
    // SAFETY: both paths supply a local application Context from this VM and
    // a token obtained only from the matching foreground picker result.
    unsafe {
        let name = env.selected_document_metadata(context, selection, 512)
            .unwrap_or_else(|_| {
                let _ = env.discard_pending_exception();
                None
            })
            .and_then(|m| m.display_name)
            .unwrap_or_else(|| "文件".into());
        let fd = env.open_selected_document_read(context, selection)?
            .ok_or(Error::InvalidDocumentDescriptor)?;
        Ok((File::from(fd), name))
    }
}

impl PickedMedia {
    pub(crate) fn open_android(self) -> io::Result<(File, String)> {
        with_ui_env(|env| {
            if env.exception_pending().map_err(io::Error::other)? {
                return Err(io::Error::other(Error::PendingException));
            }
            let opened = (|| {
                if env.android_main_thread().map_err(io::Error::other)?.is_some() {
                    return Err(io::Error::new(io::ErrorKind::WouldBlock,
                        "Move PickedMedia to a worker before calling open"));
                }
                let app = self.owner.local(env).map_err(io::Error::other)?;
                open_selection(env, app.0.ptr, &self.selection).map_err(io::Error::other)
            })();
            if opened.is_err() { let _ = env.discard_pending_exception(); }
            opened
        }).map_err(io::Error::other)?
    }
}

enum Job {
    Open(SelectedDocument),
    Export(File, bool, CreatedDocument),
}
impl Job {
    fn run(self, env: &Env<'_>, activity: Obj) -> Result<DocumentEvent> {
        // SAFETY: the tokens originate only from the matching user picker and
        // the worker holds a strong local reference from the same VM.
        unsafe {
            match self {
                Self::Open(selection) => {
                    let (file, name) = open_selection(env, activity, &selection)?;
                    Ok(DocumentEvent::Opened { file, name })
                }
                Self::Export(input, shared, target) => {
                    // Independent Activity instances can choose the same target.
                    // Do not allow another truncate/write while the previous
                    // provider is still committing. Never block the main thread.
                    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
                    let Ok(_writer) = WRITER.try_lock() else {
                        return Ok(DocumentEvent::Failed(
                            "上一份文件仍在导出，请稍后重试".into(),
                        ));
                    };
                    // The picker can return the source itself (DocumentsUI
                    // offers to overwrite an existing file), and opening the
                    // target with "wt" would empty it before it is read. A
                    // source outside files_dir() is first copied to an
                    // unlinked file in the app's cache, before the target is
                    // opened, so a failed copy leaves the target untouched.
                    let input = if shared {
                        let cache = env.app_cache_dir(activity)?;
                        match crate::native::private_snapshot(&input, &cache) {
                            Ok(copy) => copy,
                            Err(_) => return Ok(DocumentEvent::Failed(
                                "无法先复制一份源文件（空间不足或源文件在复制时变短），目标文件没有改动".into(),
                            )),
                        }
                    } else {
                        input
                    };
                    let length = input
                        .metadata()
                        .map_err(|_| Error::InvalidDocumentDescriptor)?
                        .len();
                    let source = super::super::DocumentFileExportRange {
                        file: &input,
                        offset: 0,
                        length,
                    };
                    let bytes = env
                        .write_created_document_file_range(
                            activity,
                            target,
                            source,
                            length,
                            &mut [0; 32768],
                        )
                        .map_err(|_| Error::InvalidDocumentDescriptor)?
                        .ok_or(Error::InvalidDocumentDescriptor)?;
                    Ok(DocumentEvent::Exported { bytes })
                }
            }
        }
    }
    fn spawn(self, env: &Env<'_>, activity: &LocalInstance<'_, '_>) -> Result<Pending> {
        let vm = VM.get().ok_or(Error::NullVm)?;
        let owner = keep_application(env, activity)?;
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("document-io".into())
            .spawn(move || {
                let result = vm.with_attached_env(|env| {
                    let local = owner.local(env)?;
                    let result = self.run(env, local.0.ptr);
                    if result.is_err() {
                        env.discard_pending_exception()?;
                    }
                    result
                });
                let event = match result {
                    Ok(Ok(event)) => event,
                    _ => DocumentEvent::Failed("无法读写所选文件，请检查权限和可用空间".into()),
                };
                let _ = tx.send(event);
            })
            .map_err(|_| Error::InvalidDocumentDescriptor)?;
        Ok(Pending::Working(rx))
    }
}

impl Screen {
    pub(super) fn take_response(&self) -> Option<Response> {
        let mut slot = self.pending.borrow_mut();
        match slot.take()? {
            Pending::Ready(event) => Some(event),
            Pending::Working(rx) => match rx.try_recv() {
                Ok(e) => Some(Response::Document(e)),
                Err(TryRecvError::Empty) => {
                    *slot = Some(Pending::Working(rx));
                    None
                }
                Err(TryRecvError::Disconnected) => Some(failed("文件操作被中断")),
            },
            waiting => {
                *slot = Some(waiting);
                None
            }
        }
    }
}

enum Reply {
    Picker(i32, Option<Obj>),
    Permission(Option<Obj>, Option<Obj>),
}
fn handle(
    env: &Env<'_>,
    activity: &LocalInstance<'_, '_>,
    code: u16,
    request: Request,
    reply: Reply,
) -> Result<Pending> {
    // SAFETY: live platform Intent or permission arrays in this JNI frame.
    unsafe {
        match (request, reply) {
            #[cfg(feature = "vpn")]
            (Request::Vpn, Reply::Picker(status, _)) => {
                Ok(Pending::Ready(Response::Vpn(status == -1)))
            }
            (Request::Text(_), Reply::Picker(status, data)) => {
                Ok(Pending::Ready(Response::Text(handoff::returned_text(env, status, data)?)))
            }
            (Request::Permission(requested, target), Reply::Permission(names, results)) => {
                // Empty arrays mean the dialog was dismissed: nothing granted.
                let decisions = match (names, results) {
                    (Some(names), Some(results)) => {
                        env.borrow_permission_results(i32::from(code), names, results, requested.len())?.decisions
                    }
                    _ => Vec::new(),
                };
                let mut granted = Vec::with_capacity(requested.len());
                for name in requested {
                    let decided = decisions
                        .iter()
                        .any(|d| d.permission == name && d.state == PermissionState::Granted);
                    let holds = decided && env.self_permission(activity.0.ptr, &name)? == PermissionState::Granted;
                    granted.push((name, holds));
                }
                Ok(Pending::Ready(target.response(granted)))
            }
            (Request::PickMultiple(_, limit), Reply::Picker(status, data)) => {
                let result = env.borrow_activity_result(i32::from(code), status, data)?;
                let event = match result.picked_media(code, limit)? {
                    None => MediaPickerEvent::Canceled,
                    Some(items) => {
                        let owner = Arc::new(keep_application(env, activity)?);
                        let picked = items.into_iter().map(|selection| PickedMedia {
                            selection,
                            owner: owner.clone(),
                        }).collect();
                        MediaPickerEvent::Selected(picked)
                    }
                };
                Ok(Pending::Ready(Response::Media(event)))
            }
            (request, Reply::Picker(status, data)) => {
                let result = env.borrow_activity_result(i32::from(code), status, data)?;
                if !result.is_ok() {
                    return Ok(Pending::Ready(Response::Document(DocumentEvent::Canceled)));
                }
                let job = match request {
                    Request::Open | Request::PickImages(_) => match result.document_selection(code)? {
                        DocumentSelection::SelectedContentUri(selected) => Job::Open(selected),
                        _ => return Err(Error::InvalidDocumentRequest),
                    },
                    Request::Export(file, shared) => match result.document_creation(code)? {
                        DocumentCreation::Created(target) => Job::Export(file, shared, target),
                        _ => return Err(Error::InvalidDocumentRequest),
                    },
                    _ => return Err(Error::InvalidDocumentRequest),
                };
                job.spawn(env, activity)
            }
            _ => Err(Error::InvalidPermissionResult),
        }
    }
}
fn receive(raw: *mut c_void, owner: *mut c_void, code: i32, reply: Reply) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (Ok(env), Some(owner), Ok(code)) = (
            unsafe { Env::from_raw(raw) },
            NonNull::new(owner),
            u16::try_from(code),
        ) else {
            return;
        };
        let screens = SCREENS.with(|s| {
            s.borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        });
        for screen in screens {
            let Ok(activity) = screen.activity.local(&env) else {
                continue;
            };
            if !unsafe { env.is_same_object(activity.0.ptr, owner) }.unwrap_or(false) {
                continue;
            }
            let permission = matches!(reply, Reply::Permission(..));
            let request = {
                let mut slot = screen.pending.borrow_mut();
                if !matches!(slot.as_ref(),Some(Pending::Waiting(expected,kind)) if *expected==code && matches!(kind,Request::Permission(..))==permission)
                {
                    return;
                }
                let Some(Pending::Waiting(_, request)) = slot.take() else {
                    return;
                };
                request
            };
            let multi = matches!(request, Request::PickMultiple(..));
            let denial = match &request {
                #[cfg(feature = "vpn")]
                Request::Vpn => Some(Response::Vpn(false)),
                Request::Permission(names, target) => {
                    Some(target.response(names.iter().map(|name| (name.clone(), false)).collect()))
                }
                Request::Text(_) => Some(Response::Text(None)),
                _ => None,
            };
            let pending = handle(&env, &activity, code, request, reply).unwrap_or_else(|e| {
                report(&env, &e);
                if multi {
                    let error = if e == Error::InvalidDocumentRequest {
                        UiError::InvalidMediaSelection
                    } else {
                        UiError::Jni(e)
                    };
                    Pending::Ready(Response::Media(MediaPickerEvent::Failed(error)))
                } else {
                    Pending::Ready(denial.unwrap_or_else(|| failed("无法处理系统选择结果")))
                }
            });
            screen.pending.replace(Some(pending));
            if screen.resumed.get() {
                if let Err(e) = screen.schedule(&env) {
                    report(&env, &e)
                }
            }
            break;
        }
    }));
}

// SAFETY: the generated DEX overrides have these exact descriptors. The
// library is loaded by the Activity class initializer before first delivery.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ResultActivity_onActivityResult(
    env: *mut c_void,
    this: *mut c_void,
    code: i32,
    status: i32,
    intent: *mut c_void,
) {
    receive(env, this, code, Reply::Picker(status, NonNull::new(intent)))
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_ResultActivity_onRequestPermissionsResult(
    env: *mut c_void,
    this: *mut c_void,
    code: i32,
    names: *mut c_void,
    grants: *mut c_void,
) {
    receive(
        env,
        this,
        code,
        Reply::Permission(NonNull::new(names), NonNull::new(grants)),
    )
}
