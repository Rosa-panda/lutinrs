//! One screen and one background task that can be canceled. Build on this.
// The Android entry point does not exist on the host, so nothing uses the UI there.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
use lutin_android_bridge::{
    task::Task,
    ui::{Align, App, Node, Ui, Update},
};

// Widget IDs: positive and unique on a screen.
const STATUS: i32 = 1;
const START: i32 = 2;
const CANCEL: i32 = 3;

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
        let running = self.task.is_some();
        let status = if self.status.is_empty() { "Count primes in the background" } else { &self.status };
        Node::column(vec![
            Node::text("Starter").size(28.).bold(),
            Node::text(status).id(STATUS).size(18.).align(Align::Center).margin(0, 32),
            if running {
                Node::button(CANCEL, "Cancel").height(56)
            } else {
                Node::button(START, "Start").height(56)
            },
        ])
        .padding(24, 24)
        .background(0xfff4f7fb)
    }

    fn click(&mut self, id: i32, ui: &Ui<'_>) -> Update {
        match id {
            START => {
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
            CANCEL => {
                if let Some(task) = &self.task { task.cancel(); }
                Update::None
            }
            _ => Update::None,
        }
    }

    /// Called on the UI thread when the task has new progress or has finished.
    fn wake(&mut self, ui: &Ui<'_>) -> Update {
        if let Some(percent) = self.task.as_ref().and_then(|task| task.progress()) {
            self.status = format!("{percent}% done");
            ui.set_text(STATUS, &self.status);
        }
        let Some(result) = Task::take(&mut self.task) else { return Update::None };
        self.status = match result {
            Ok(Some(count)) => format!("{count} primes up to {LIMIT}"),
            Ok(None) => "Canceled".into(),
            Err(lost) => format!("The task failed: {lost}"),
        };
        Update::Rebuild
    }
}

/// A plain function with closures for cancellation and progress also runs in host tests.
fn count_primes(limit: u32, canceled: impl Fn() -> bool, progress: impl Fn(u32)) -> Option<u32> {
    let mut count = 0;
    let step = (limit / 100).max(1);
    for n in 2..=limit {
        if n % step == 0 {
            if canceled() { return None }
            progress(n / step);
        }
        if (2..).take_while(|d| d * d <= n).all(|d| n % d != 0) { count += 1; }
    }
    Some(count)
}

lutin_android_bridge::ui_app!(Starter);
