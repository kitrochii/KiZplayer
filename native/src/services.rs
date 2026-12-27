mod import;
mod panels;
mod playlist_file;
mod sync;

use crate::lang::msg;
use crate::{
    app::{App, Dialog},
    catalog::{media_command, node},
};
use eframe::egui::Context;
use serde_json::{json, Value};
use std::{
    io::{BufReader, BufWriter, Write},
    process::{Child, Stdio},
    sync::{mpsc, Arc},
    time::Instant,
};

const ADAPTER_ERROR: &str = msg::ADAPTER_TIMEOUT;
const LINK_ERROR: &str = msg::TELEGRAM_LOGIN_ERROR;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Import,
    Replace,
    Link,
    Unlink,
    Sync,
}

impl Action {
    fn argument(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Replace => "replace",
            Self::Link => "link",
            Self::Unlink => "unlink",
            Self::Sync => "sync",
        }
    }

    fn is_import(self) -> bool {
        matches!(self, Self::Import | Self::Replace)
    }
}

struct Task {
    action: Action,
    child: Child,
    events: mpsc::Receiver<Value>,
    snapshot: Option<Arc<Value>>,
}

impl Task {
    fn spawn(ctx: &Context, action: Action, input: Value) -> Result<Self, &'static str> {
        let mut cmd = if action.is_import() {
            media_command()
        } else {
            node()
        };
        let child = crate::child::spawn_piped(
            cmd.args(["native/services.mjs", action.argument()]),
            Stdio::null(),
        )
        .map_err(|_| ADAPTER_ERROR)?;
        let (tx, events) = mpsc::channel();
        let input = Arc::new(input);
        let mut task = Self {
            child,
            action,
            events,
            snapshot: (action == Action::Sync).then(|| Arc::clone(&input)),
        };

        if action == Action::Link {
            task.send(&input).map_err(|_| LINK_ERROR)?;
        } else {
            let stdin = task.child.stdin.take().ok_or(ADAPTER_ERROR)?;
            std::thread::spawn(move || {
                let mut output = BufWriter::new(stdin);
                let _ = writeln!(output, "{input}");
            });
        }
        let stdout = task.child.stdout.take().ok_or(ADAPTER_ERROR)?;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for value in crate::child::json_lines(BufReader::new(stdout)) {
                if tx.send(value).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop(tx);
            ctx.request_repaint();
        });
        Ok(task)
    }

    fn send(&mut self, value: &Value) -> std::io::Result<()> {
        let input = self
            .child
            .stdin
            .as_mut()
            .ok_or(std::io::ErrorKind::BrokenPipe)?;
        writeln!(input, "{value}")
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        crate::child::terminate(&mut self.child);
    }
}

type ExportRead = crate::background::Pending<Result<Vec<playlist_file::Preview>, &'static str>>;

#[derive(Default)]
pub struct Services {
    task: Option<Task>,
    link: String,
    previews: Vec<playlist_file::Preview>,
    reading: Option<ExportRead>,
    import_status: import::ImportStatus,
    cloud_status: String,
    linked: bool,
    next_sync: Option<Instant>,
    previous: Option<Arc<Value>>,
    reauth: bool,
    phone: String,
    prompt: String,
    answer: String,
}

impl Services {
    pub fn new() -> Self {
        Self {
            linked: sync::linked(),
            ..Default::default()
        }
    }

    fn importing(&self) -> bool {
        self.reading.is_some() || self.task.as_ref().is_some_and(|t| t.action.is_import())
    }

    fn busy(&self) -> bool {
        self.task.is_some() || self.reading.is_some()
    }

    fn start(&mut self, ctx: &Context, action: Action, input: Value) {
        if self.busy() {
            return;
        }
        let status = match Task::spawn(ctx, action, input) {
            Ok(task) => {
                if let Some(sent) = &task.snapshot {
                    self.previous = Some(Arc::clone(sent));
                }
                self.task = Some(task);
                msg::LOADING
            }
            Err(error) => error,
        };
        if action.is_import() {
            self.import_status = import::ImportStatus::Message(status);
        } else {
            self.cloud_status = status.into();
        }
    }

    fn cancel(&mut self) {
        let importing = self.importing();
        self.task = None;
        self.reading = None;
        if importing {
            self.import_status = Default::default();
            return;
        }
        self.cloud_status.clear();
        self.prompt.clear();
        self.answer.clear();
        self.linked = sync::linked();
    }

    fn send_answer(&mut self) {
        if let Some(task) = &mut self.task {
            let _ = task.send(&json!(self.answer));
        }
        self.answer.clear();
        self.prompt.clear();
        self.cloud_status = msg::LOADING.into();
    }

    fn handle_event(&mut self, action: Action, value: Value) -> Option<Value> {
        if value.get("result").is_some() || value.get("error").is_some() {
            return Some(value);
        }
        if action == Action::Replace {
            if let Some(position) = value["position"].as_u64().and_then(|i| i.try_into().ok()) {
                self.accept_replacement(position, &value["track"]);
            }
        }
        if action.is_import() && value["progress"].is_array() {
            self.import_progress(&value);
        } else if action == Action::Link {
            if let Some(prompt) = value["prompt"].as_str() {
                self.prompt = prompt.into();
                self.cloud_status.clear();
            }
        }
        None
    }

    fn poll_task(&mut self) -> Option<(Task, Value)> {
        let reply = loop {
            let task = self.task.as_ref()?;
            let value = match task.events.try_recv() {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => break Value::Null,
            };
            if let Some(reply) = self.handle_event(task.action, value) {
                break reply;
            }
        };
        Some((self.task.take()?, reply))
    }
}

impl App {
    pub fn service_events(&mut self) {
        self.services.poll_export();
        if self.services.reading.is_some() {
            return;
        }
        self.sync_if_due();
        let s = &mut self.services;
        let Some((task, value)) = s.poll_task() else {
            return;
        };
        let message = match task.action {
            Action::Import => s.finish_import(&value),
            Action::Replace => s.finish_replacements(value["result"] == true),
            Action::Link | Action::Unlink | Action::Sync => {
                self.finish_cloud(&task, value);
                return;
            }
        };
        if !matches!(self.dialog, Some(Dialog::Import)) {
            self.notify(message);
        }
    }
}
