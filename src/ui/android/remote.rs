//! Operate a debuggable app from a computer: read the screen as text and trigger
//! the same App callbacks a finger would. `cargo lutinrs ui` and `cargo lutinrs mcp`
//! are the clients. Reached over adb through a local socket, never the network, and
//! only by adb's shell, root and the app itself. Release builds do not open it.
//!
//! One request per connection: the verb and its arguments on separate lines, then a
//! zero byte. The reply is `ok` or `error: reason` on the first line, then the
//! screen, until the connection closes.
use super::*;
use crate::{
    native::body_review::peer_uid,
    task::UiWatch,
    ui::{outline, Kind, Pointer, PointerPhase},
};
use std::{
    fmt::Write as _,
    io::{Read, Write},
    os::{
        android::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener, UnixStream},
    },
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
        Mutex, Once,
    },
    thread,
    time::Instant,
};

/// Rows of a list shown with the screen; `rows` reads any others.
const ROWS: u32 = 30;
/// How far to look for a row by its text.
const SEARCHED: u32 = 5000;
const PATIENCE: Duration = Duration::from_secs(5);
/// How much longer to wait for a request the UI thread has already taken.
const BUSY: Duration = Duration::from_secs(60);
const AWAY: &str = "The app is not on screen. A system screen may cover it, or start the app first";
/// The request left the queue, so it may have had its effect: repeating it could do it twice.
const UNKNOWN: &str = "Outcome unknown: the app took the request but did not answer, so it may have run or may still be running. \
Do not repeat it; read the screen first to see whether it happened";
const SLOW: &str = "The app is busy and did not answer in time. Ask again shortly";

struct Job {
    id: u64,
    request: String,
    reply: mpsc::Sender<std::result::Result<String, String>>,
}
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static SCREEN: UiWatch = UiWatch::new();
/// Toasts are not part of the page, but they are often the only answer.
static TOAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);

pub(super) fn watch(waker: &crate::task::Waker) {
    SCREEN.watch(waker)
}
pub(super) fn toasted(text: &str) {
    *TOAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), text.into()));
}
pub(super) fn start(env: &Env<'_>, activity: Obj) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: the live Activity being created on its own thread.
        let info = match unsafe { env.app_info(activity) } {
            Ok(info) => info,
            Err(e) => return report(env, &e),
        };
        if !info.debuggable {
            return;
        }
        let listen = || -> std::io::Result<()> {
            let address = SocketAddr::from_abstract_name(format!("{}.lutinrs", info.package_name))?;
            let listener = UnixListener::bind_addr(&address)?;
            thread::Builder::new().name("ui-remote".into()).spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = thread::Builder::new().name("ui-remote".into()).spawn(move || serve(stream));
                }
            })?;
            Ok(())
        };
        if let Err(e) = listen() {
            report(env, &e);
        }
    });
}

fn serve(mut stream: UnixStream) {
    extern "C" {
        fn getuid() -> u32;
    }
    const ROOT: u32 = 0;
    const SHELL: u32 = 2000;
    // SAFETY: getuid has no preconditions.
    let own = unsafe { getuid() };
    if !peer_uid(&stream).is_ok_and(|uid| [ROOT, SHELL, own].contains(&uid)) {
        return;
    }
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let mut request = Vec::new();
    let mut buf = [0; 4096];
    while !request.ends_with(&[0]) {
        match stream.read(&mut buf) {
            Ok(n) if n > 0 && request.len() < 4 << 20 => request.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    request.pop();
    let request = String::from_utf8_lossy(&request);
    let answer = match answer(&request) {
        Ok(screen) => format!("ok\n{screen}"),
        Err(e) => format!("error: {e}\n"),
    };
    let _ = stream.write_all(answer.as_bytes());
}
fn ask(request: &str) -> std::result::Result<String, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (reply, answer) = mpsc::channel();
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push(Job { id, request: request.into(), reply });
    SCREEN.wake();
    // Reading twice does no harm; anything else might act twice.
    let reads = matches!(request.lines().next(), Some("screen" | "rows" | "read"));
    let unknown = || Err(if reads { SLOW } else { UNKNOWN }.into());
    match answer.recv_timeout(PATIENCE) {
        Ok(result) => return result,
        // Taken and dropped without an answer, for example by a panic in the app.
        Err(RecvTimeoutError::Disconnected) => return unknown(),
        Err(RecvTimeoutError::Timeout) => {}
    }
    {
        // Still queued: take back this request only, so it never runs late.
        // Other connections' requests stay; they wait for their own answers.
        let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = jobs.iter().position(|job| job.id == id) {
            jobs.remove(at);
            return Err(if reads { AWAY.into() } else { format!("{AWAY}. Nothing was done") });
        }
    }
    // The UI thread has it: it runs now, or has just answered.
    answer.recv_timeout(BUSY).unwrap_or_else(|_| unknown())
}
fn answer(request: &str) -> std::result::Result<String, String> {
    let verb = request.lines().next().unwrap_or("");
    match verb {
        "screen" | "rows" | "read" => ask(request),
        "wait" => {
            let mut parts = request.splitn(3, '\n').skip(1);
            let seconds = parts.next().and_then(|s| s.parse::<u64>().ok()).ok_or("wait needs seconds and a text")?;
            let wanted = parts.next().unwrap_or("");
            let until = Instant::now() + Duration::from_secs(seconds.min(600));
            loop {
                let screen = ask("screen");
                match &screen {
                    Ok(text) if text.contains(wanted) => return screen,
                    _ if Instant::now() < until => thread::sleep(Duration::from_millis(150)),
                    Ok(text) => return Err(format!("{wanted:?} did not appear within {seconds} s\n{text}")),
                    Err(_) => return screen,
                }
            }
        }
        _ => {
            ask(request)?;
            // Give background work of the page a moment to show up.
            thread::sleep(Duration::from_millis(250));
            Ok(ask("screen").unwrap_or_else(|e| format!("Done. {e}\n")))
        }
    }
}

/// Run what the clients asked for. Called on the UI thread with the app borrowed.
///
/// Never fails: the jobs have left the queue, so each must get its answer, and
/// the caller must go on to deliver the app's own wake in the same event.
pub(super) fn deliver(frame: &Frame<'_, '_>, app: &mut dyn App) -> Result<()> {
    let jobs = std::mem::take(&mut *JOBS.lock().unwrap_or_else(|e| e.into_inner()));
    for job in jobs {
        let result = run(frame, app, &job.request);
        let answer = match result {
            Ok((update, text)) => match update {
                Update::None => Ok(text),
                Update::Finish => {
                    frame.finish();
                    Ok(text)
                }
                Update::Rebuild => match frame.render(app.view()) {
                    Ok(()) => Ok(text),
                    Err(e) => {
                        // Logged like any other redraw failure; it also clears a pending exception.
                        report(frame.j.0, &e);
                        Err(format!("It was done, but the page could not be redrawn: {e:?}"))
                    }
                },
            },
            Err(e) => Err(e),
        };
        let _ = job.reply.send(answer);
    }
    Ok(())
}
/// A row number or count. Clients may send `3.0`; f64 holds every u32 exactly.
fn whole_number(text: &str) -> Option<u32> {
    text.parse().ok().or_else(|| {
        let n: f64 = text.parse().ok()?;
        (n.fract() == 0.0 && (0.0..=u32::MAX as f64).contains(&n)).then_some(n as u32)
    })
}
fn count(n: &Node) -> u32 {
    if let Kind::List { count, .. } = n.kind { count } else { 0 }
}
fn run(frame: &Frame<'_, '_>, app: &mut dyn App, request: &str) -> std::result::Result<(Update, String), String> {
    let ui = Ui(frame);
    let (verb, rest) = request.split_once('\n').unwrap_or((request, ""));
    let mut lines = rest.split('\n');
    // Rows change without a rebuild, so take the mounted count over the declared one.
    let mut page = app.view();
    frame.screen.layout.refresh_counts(&mut page);
    let is_list = |n: &Node| matches!(n.kind, Kind::List { .. });
    let is_edit = |n: &Node| matches!(n.kind, Kind::Edit);
    let number = |text: Option<&str>, what: &str| -> std::result::Result<f32, String> {
        text.and_then(|t| t.trim().parse().ok()).ok_or(format!("{verb} needs {what}"))
    };
    // Rows go past 2^24, where f32 skips whole numbers.
    let whole = |text: Option<&str>, what: &str| -> std::result::Result<u32, String> {
        text.and_then(|t| whole_number(t.trim())).ok_or(format!("{verb} needs {what}"))
    };
    let control = |wanted: &str, accept: &dyn Fn(&Node) -> bool| {
        if wanted.is_empty() {
            return Err(format!("{verb} needs the name of a control, or the text it shows"));
        }
        let found = outline::find(&page, wanted, accept)?.ok_or(format!("Nothing on this page is called {wanted:?} or says so"))?;
        if found.enabled { Ok(found) } else { Err(format!("{wanted:?} is disabled")) }
    };
    let list = |wanted: &str| -> std::result::Result<(i32, u32), String> {
        // The only list needs no name.
        let all: Vec<&Node> = outline::controls(&page).into_iter().filter(|n| is_list(n)).collect();
        match all[..] {
            [one] if wanted.is_empty() => Ok((one.id, count(one))),
            _ => control(wanted, &is_list).map(|n| (n.id, count(n))),
        }
    };
    let quiet = |update| Ok((update, String::new()));
    match verb {
        "screen" => {
            let mut out = String::new();
            if let Some((at, text)) = &*TOAST.lock().unwrap_or_else(|e| e.into_inner()) {
                if at.elapsed() < Duration::from_secs(4) {
                    let _ = writeln!(out, "toast {text:?}");
                }
            }
            out += &outline::screen(&page, &|id| ui.read(id), &|n, out| {
                let first = ui.list_first(n.id);
                let end = count(n).min(first.saturating_add(ROWS));
                for i in first..end {
                    let _ = writeln!(out, "  row {i} {}", outline::row(&app.row(n.id, i)));
                }
                if end < count(n) {
                    let _ = writeln!(out, "  … {} more rows", count(n) - end);
                }
            });
            Ok((Update::None, out))
        }
        "read" => {
            let edit = control(rest, &is_edit)?;
            Ok((Update::None, ui.read(edit.id).unwrap_or_default()))
        }
        // list, first row, how many, only those containing this text
        "rows" => {
            let (id, count) = list(lines.next().unwrap_or(""))?;
            let from = whole(lines.next(), "a first row")?;
            let most = whole(lines.next(), "a count")? as usize;
            let wanted = lines.next().unwrap_or("");
            let mut out = format!("list {} with {count} rows\n", outline::name(id));
            let rows = (from..count).map(|i| (i, outline::row(&app.row(id, i))));
            for (i, row) in rows.filter(|(_, row)| row.contains(wanted)).take(most) {
                let _ = writeln!(out, "  row {i} {row}");
            }
            Ok((Update::None, out))
        }
        "tap" | "hold" => {
            let hold = verb == "hold";
            let accept = |n: &Node| outline::clickable(n) && (!hold || n.long_click);
            if rest.is_empty() {
                return Err(format!("{verb} needs the name of a control, or the text it shows"));
            }
            if let Some(found) = outline::find(&page, rest, &accept)? {
                if !found.enabled {
                    return Err(format!("{rest:?} is disabled"));
                }
                return quiet(if hold { app.long_click(found.id, &ui) } else { app.dispatch_click(found.id, &ui) });
            }
            // Not a control: a list row that says so.
            let rows = outline::controls(&page).into_iter().filter(|n| is_list(n));
            let hit = rows.flat_map(|n| (0..count(n).min(SEARCHED)).map(|i| (n.id, i)))
                .find(|(id, i)| outline::row(&app.row(*id, *i)).contains(rest));
            let Some((id, i)) = hit else {
                return Err(format!("Nothing on this page is called {rest:?} or says so"));
            };
            quiet(if hold { app.row_long_click(id, i, &ui) } else { app.row_click(id, i, &ui) })
        }
        // list, row, then nothing, "hold" or the name of one of its actions
        "row" => {
            let (id, count) = list(lines.next().unwrap_or(""))?;
            let index = whole(lines.next(), "a row number")?;
            if index >= count {
                return Err(format!("There are only {count} rows"));
            }
            match lines.next().unwrap_or("") {
                "" => quiet(app.row_click(id, index, &ui)),
                "hold" => quiet(app.row_long_click(id, index, &ui)),
                wanted => {
                    let row = app.row(id, index);
                    let action = outline::controls(&row).into_iter().map(|n| n.row_action)
                        .find(|a| *a > 0 && outline::name(*a) == wanted)
                        .ok_or(format!("Row {index} has no action {wanted:?}"))?;
                    quiet(app.row_click(action, index, &ui))
                }
            }
        }
        // field, then the text, which may have several lines
        "type" => {
            let (field, text) = rest.split_once('\n').unwrap_or((rest, ""));
            let edit = control(field, &is_edit)?;
            // Like a keyboard: the described text stays as it was, see `Node::edit`.
            frame.j.text_view(frame.activity, edit.id)
                .and_then(|view| frame.j.string(view.ptr, c"setText", text))
                .map_err(|e| format!("Could not type: {e:?}"))?;
            quiet(if edit.on_edit { app.edited(edit.id, text, &ui) } else { Update::None })
        }
        "submit" => {
            let edit = control(rest, &is_edit)?;
            if edit.search_action == 0 {
                return Err(format!("{rest:?} does not submit anything, tap a button instead"));
            }
            quiet(app.dispatch_click(edit.search_action, &ui))
        }
        "scroll" => {
            let (id, _) = list(lines.next().unwrap_or(""))?;
            ui.list_scroll_to(id, whole(lines.next(), "a row number")?);
            quiet(Update::None)
        }
        "drag" => {
            let found = control(lines.next().unwrap_or(""), &|n| n.draggable)?;
            let (x, y) = (number(lines.next(), "two fractions")?, number(lines.next(), "two fractions")?);
            quiet(app.drag(found.id, x, y, &ui))
        }
        // control, then points in fractions of its size: down, moves, up
        "touch" => {
            let found = control(lines.next().unwrap_or(""), &|n| n.pointer)?;
            let (width, height) = frame.size_dp(found.id).map_err(|e| format!("{e:?}"))?;
            let mut points = Vec::new();
            for line in lines {
                let (x, y) = line.split_once(' ').ok_or("Write each point as `x y`, from 0 to 1")?;
                points.push((number(Some(x), "points")? * width, number(Some(y), "points")? * height));
            }
            let last = *points.last().ok_or("touch needs at least one point")?;
            let mut result = Update::None;
            let phases = std::iter::once(PointerPhase::Down).chain(std::iter::repeat(PointerPhase::Move));
            for ((x, y), phase) in points.into_iter().zip(phases).chain([(last, PointerPhase::Up)]) {
                match app.pointer(found.id, Pointer { phase, x, y, width, height }, &ui) {
                    Update::None => {}
                    Update::Finish => return quiet(Update::Finish),
                    Update::Rebuild => result = Update::Rebuild,
                }
            }
            quiet(result)
        }
        "back" => quiet(app.back(&ui)),
        _ => Err(format!("Unknown request {verb:?}. Use screen, read, rows, tap, hold, row, type, submit, scroll, drag, touch, back or wait")),
    }
}
impl Frame<'_, '_> {
    fn size_dp(&self, id: i32) -> Result<(f32, f32)> {
        let view = self.j.lookup(self.activity, id)?;
        let density = self.screen.layout.density().unwrap_or(1.);
        let side = |name| Ok::<_, Error>(self.j.integer(view.ptr, VIEW, name)? as f32 / density);
        Ok((side(c"getWidth")?, side(c"getHeight")?))
    }
}
