mod import;
mod panels;
mod playlist_file;
mod sync;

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

const ADAPTER_ERROR: &str = "Адаптер музыки не ответил. Проверьте папку runtime.";

struct Task {
    action: &'static str,
    child: Child,
    events: mpsc::Receiver<Value>,
    snapshot: Option<Arc<Value>>,
}
impl Drop for Task {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[derive(Default)]
pub struct Services {
    task: Option<Task>,
    link: String,
    choices: Vec<playlist_file::Preview>,
    reading: Option<mpsc::Receiver<Result<Vec<playlist_file::Preview>, &'static str>>>,
    import_status: String,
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
    fn start(&mut self, action: &'static str, input: Value) {
        if self.task.is_some() {
            return;
        }
        let importing = matches!(action, "import" | "replace");
        let mut cmd = if importing { music_command() } else { python() };
        cmd.args(["-B", "-X", "utf8"])
            .arg(root().join("native/services.py"))
            .arg(action)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let status = if importing {
            &mut self.import_status
        } else {
            &mut self.cloud_status
        };
        let Ok(mut child) = cmd.spawn() else {
            *status = ADAPTER_ERROR.into();
            return;
        };
        let mut stdin = child.stdin.take().unwrap();
        let input = Arc::new(input);
        let snapshot = (action == "sync").then(|| Arc::clone(&input));
        if let Some(sent) = &snapshot {
            self.previous = Some(Arc::clone(sent));
        }
        if action == "link" {
            if writeln!(stdin, "{input}").is_err() {
                let _ = child.kill();
                let _ = child.wait();
                *status = "Не удалось войти в Telegram".into();
                return;
            }
            child.stdin = Some(stdin);
        } else {
            std::thread::spawn(move || {
                let mut output = BufWriter::new(stdin);
                let _ = writeln!(output, "{input}");
            });
        }
        let stdout = child.stdout.take().unwrap();
        let (tx, events) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
        });
        *status = "Загрузка…".into();
        self.task = Some(Task {
            action,
            events,
            child,
            snapshot,
        });
    }

    fn cancel(&mut self) {
        self.task = None;
        self.import_status.clear();
        self.cloud_status.clear();
        self.prompt.clear();
        self.answer.clear();
        self.linked = sync::linked();
    }

    fn send_answer(&mut self) {
        if let Some(input) = self.task.as_mut().and_then(|t| t.child.stdin.as_mut()) {
            let _ = writeln!(input, "{}", json!(self.answer));
        }
        self.answer.clear();
        self.prompt.clear();
        self.cloud_status = "Загрузка…".into();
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
        let value = loop {
            let task = s.task.as_ref().unwrap();
            match task.events.try_recv() {
                Ok(v) if task.action == "replace" && v["position"].is_u64() => {
                    let position = v["position"].as_u64().unwrap() as usize;
                    s.accept_replacement(position, &v["track"]);
                }
                Ok(v) if v["progress"].is_array() => s.import_progress(&v),
                Ok(v) if v["prompt"].is_string() && task.action == "link" => {
                    s.prompt = v["prompt"].as_str().unwrap().into();
                    s.cloud_status.clear();
                    return;
                }
                Ok(v) => break v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => break Value::Null,
            }
        };
        let task = s.task.take().unwrap();
        let message = match task.action {
            "import" => s.finish_import(&value),
            "replace" => s.finish_replacements(value["result"] == true),
            _ => {
                self.finish_cloud(&task, value);
                return;
            }
        };
        if !matches!(self.dialog, Some(Dialog::Import)) {
            self.notify(message);
        }
    }
}
