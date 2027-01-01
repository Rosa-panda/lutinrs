//! One screen and one background task that can be canceled. Build on this.
// The Android entry point does not exist on the host, so nothing uses the UI there.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
use lutin_android_bridge::{
    task::Task,
    ui::{Align, App, Id, Node, Ui, Update},
};

// Give each control a distinct ID on this screen.
const STATUS: Id = Id::new("status");
const START: Id = Id::new("start");
const CANCEL: Id = Id::new("cancel");

const LIMIT: u32 = 10_000_000;

#[derive(Default)]
struct Starter {
    /// The result is `None` when canceled; progress is a percentage.
    task: Option<Task<Option<u32>, u32>>,
    status: String,
}

impl App for Starter {
    /// Describe the current state. No file access or heavy work here.
    fn view(&self) -> Node {
        let status = if self.status.is_empty() { "Count primes in the background" } else { &self.status };
        let action = match &self.task {
            None => Node::button(START, "Start"),
            Some(task) => Node::button(CANCEL, "Cancel").enabled(!task.cancel_requested()),
        };
        Node::column(vec![
            Node::text("Starter").size(28.).bold(),
            Node::text(status).id(STATUS).size(18.).align(Align::Center).margin(0, 32),
            action.height(56),
        ])
        .padding(24, 24)
        .background(0xfff4f7fb)
    }

    fn clicked(&mut self, id: Id, ui: &Ui<'_>) -> Update {
        match (id, &self.task) {
            (START, None) => {
                let spawned = Task::spawn(ui.waker(), |ctx| {
                    count_primes(LIMIT, || ctx.canceled(), |percent| ctx.progress(percent))
                });
                match spawned {
                    Ok(task) => {
                        self.task = Some(task);
                        self.status = "0% done".into();
                    }
                    Err(error) => self.status = format!("Could not start: {error}"),
                }
                Update::Rebuild
            }
            (CANCEL, Some(task)) if !task.cancel_requested() => {
                // Keep the handle until the worker reports whether it stopped or finished.
                task.cancel();
                self.status = "Canceling...".into();
                Update::Rebuild
            }
            _ => Update::None,
        }
    }

    /// Called on the UI thread when the task has new progress or has finished.
    fn wake(&mut self, ui: &Ui<'_>) -> Update {
        if let Some(result) = Task::take(&mut self.task) {
            self.status = match result {
                Ok(Some(count)) => format!("{count} primes up to {LIMIT}"),
                Ok(None) => "Canceled".into(),
                Err(lost) => format!("The task failed: {lost}"),
            };
            return Update::Rebuild;
        }
        // Progress queued before Cancel must not overwrite the pending status.
        let running = self.task.as_ref().filter(|task| !task.cancel_requested());
        if let Some(percent) = running.and_then(Task::progress) {
            self.status = format!("{percent}% done");
            ui.set_text(STATUS, &self.status);
        }
        Update::None
    }
}

/// A plain function with closures for cancellation and progress also runs in host tests.
fn count_primes(limit: u32, canceled: impl Fn() -> bool, progress: impl Fn(u32)) -> Option<u32> {
    let mut count = 0;
    let step = (limit / 100).max(1);
    for n in 2..=limit {
        // Check cancellation more often than we publish progress.
        if canceled() { return None; }
        if (2..).take_while(|d| d * d <= n).all(|d| n % d != 0) { count += 1; }
        if n % step == 0 { progress(n / step); }
    }
    Some(count)
}

lutin_android_bridge::ui_app!(Starter);
