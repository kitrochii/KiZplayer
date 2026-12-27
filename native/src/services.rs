mod import;
mod panels;
mod playlist_file;
mod sync;

use crate::lang::msg;
use crate::{
    app::{App, Dialog},
    catalog::{music_command, python, root, List},
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, BufWriter, Write},
    process::{Child, Stdio},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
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
    fn spawn(action: Action, input: Value) -> Result<Self, &'static str> {
        let mut cmd = if action.is_import() {
            music_command()
        } else {
            python()
        };
        let child = cmd
            .args(["-B", "-X", "utf8"])
            .arg(root().join("native/services.py"))
            .arg(action.argument())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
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
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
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
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

type ExportRead = mpsc::Receiver<Result<Vec<playlist_file::Preview>, &'static str>>;

#[derive(Default)]
pub struct Services {
    task: Option<Task>,
    link: String,
    choices: Vec<playlist_file::Preview>,
    reading: Option<ExportRead>,
    import_status: import::ImportStatus,
    cloud_status: String,
    preview: Option<List>,
    missing: Vec<(usize, String, u64)>,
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

    fn start(&mut self, action: Action, input: Value) {
        if self.task.is_some() {
            return;
        }
        let status = match Task::spawn(action, input) {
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
        self.task = None;
        self.import_status = Default::default();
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

    fn poll_task(&mut self) -> Option<(Task, Value)> {
        loop {
            let task = self.task.as_ref()?;
            let value = match task.events.try_recv() {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => Value::Null,
            };
            if task.action == Action::Replace {
                if let Some(position) = value["position"].as_u64() {
                    self.accept_replacement(position as usize, &value["track"]);
                    continue;
                }
            }
            if value["progress"].is_array() {
                self.import_progress(&value);
                continue;
            }
            if task.action == Action::Link {
                if let Some(prompt) = value["prompt"].as_str() {
                    self.prompt = prompt.into();
                    self.cloud_status.clear();
                    return None;
                }
            }
            return Some((self.task.take()?, value));
        }
    }
}

impl App {
    pub fn service_events(&mut self) {
        self.services.poll_export();
        if self.services.reading.is_some() {
            self.ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        self.sync_if_due();
        let s = &mut self.services;
        if s.task.is_none() {
            return;
        }
        self.ctx.request_repaint_after(Duration::from_millis(200));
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
