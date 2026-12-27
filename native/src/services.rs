use crate::{app::App, catalog::*, lang::tr};
use eframe::egui::*;
use serde::Deserialize;
use serde_json::{json, Value};
mod playlist_file;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::{BufRead, BufReader, BufWriter, Write},
    path::PathBuf,
    process::{Child, Stdio},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

const PLAYLIST_EXTENSIONS: &[&str] = &["csv", "json", "m3u", "m3u8"];

fn is_playlist_drop(paths: &[PathBuf]) -> bool {
    let [path] = paths else {
        return false;
    };
    path.extension().is_some_and(|ext| {
        PLAYLIST_EXTENSIONS
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    })
}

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
fn catalog_tracks(l: &Library) -> impl Iterator<Item = &Track> {
    l.liked
        .iter()
        .chain(l.lists.iter().flat_map(|list| &list.tracks))
        .chain(l.replacements.values())
}

fn snapshot(l: &Library) -> Value {
    fn online(tracks: &[Track]) -> Vec<&Track> {
        tracks
            .iter()
            .filter(|t| !matches!(t.source.as_str(), "file" | "win"))
            .collect()
    }
    let mut doc = json!({"liked": online(&l.liked)});
    doc["lists"] = Value::Array(
        l.lists
            .iter()
            .map(|list| json!({"name": list.name, "tracks": online(&list.tracks)}))
            .collect(),
    );
    if !l.replacements.is_empty() {
        doc["replacements"] = json!(l.replacements);
    }
    if !l.recordings.is_empty() {
        let mut recordings = serde_json::Map::new();
        for t in
            catalog_tracks(l).filter(|t| matches!(t.source.as_str(), "yt" | "sc" | "bc" | "sp"))
        {
            let key = t.key();
            if let Some(id) = l.recordings.get(&key) {
                recordings.insert(key, Value::String(id.clone()));
            }
        }
        if !recordings.is_empty() {
            doc["recordings"] = Value::Object(recordings);
        }
    }
    doc
}

fn restore_files(from: &[Track], to: &mut Vec<Track>) {
    let count = from.iter().filter(|t| t.source == "file").count();
    if count == 0 {
        return;
    }
    let mut online = std::mem::take(to).into_iter();
    to.reserve(online.len() + count);
    for track in from {
        if track.source == "file" {
            to.push(track.clone());
        } else if let Some(next) = online.next() {
            to.push(next);
        }
    }
    to.extend(online);
}

fn restore_lists(from: &[List], to: &mut Vec<List>) {
    // Telegram distinguishes equal names by their occurrence in each library.
    let mut slots: HashMap<_, VecDeque<_>> = HashMap::new();
    for list in to.iter_mut() {
        slots
            .entry(list.name.as_str())
            .or_default()
            .push_back(&mut list.tracks);
    }
    let mut local_only = Vec::new();
    for item in from {
        if let Some(dest) = slots
            .get_mut(item.name.as_str())
            .and_then(VecDeque::pop_front)
        {
            restore_files(&item.tracks, dest);
        } else {
            let mut tracks = Vec::new();
            restore_files(&item.tracks, &mut tracks);
            if !tracks.is_empty() {
                local_only.push(List {
                    name: item.name.clone(),
                    tracks,
                });
            }
        }
    }
    to.extend(local_only);
}

fn apply_if_changed(
    l: &mut Library,
    sent: &Value,
    result: &Value,
    save: impl FnOnce(&Library) -> std::io::Result<()>,
) -> Res<bool> {
    if result == sent {
        return Ok(false);
    }
    #[derive(Deserialize)]
    struct Incoming {
        lists: Vec<List>,
        liked: Vec<Track>,
        #[serde(default)]
        replacements: BTreeMap<String, Track>,
        #[serde(default)]
        recordings: BTreeMap<String, String>,
    }

    let mut incoming = Incoming::deserialize(result).map_err(|_| "Ошибка синхронизации")?;
    restore_files(&l.liked, &mut incoming.liked);
    restore_lists(&l.lists, &mut incoming.lists);
    if !l.recordings.is_empty() {
        let mut recordings = l.recordings.clone();
        for t in catalog_tracks(l) {
            recordings.remove(&t.key());
        }
        recordings.append(&mut incoming.recordings);
        incoming.recordings = recordings;
    }
    let mut swap = |l: &mut Library| {
        std::mem::swap(&mut l.recordings, &mut incoming.recordings);
        std::mem::swap(&mut l.replacements, &mut incoming.replacements);
        std::mem::swap(&mut l.lists, &mut incoming.lists);
        std::mem::swap(&mut l.liked, &mut incoming.liked);
    };
    swap(l);
    if save(l).is_err() {
        swap(l);
        return Err("Не удалось сохранить медиатеку".into());
    }
    Ok(true)
}

impl Services {
    fn select_export(&mut self, index: usize) {
        let selected = self.choices.swap_remove(index);
        self.choices.clear();
        self.preview = Some(selected.list);
        self.missing = selected.missing;
        self.import_status = if selected.skipped > 0 {
            format!("{}: {}", tr("Пропущено"), selected.skipped)
        } else {
            String::new()
        };
    }

    fn open_export(&mut self, path: PathBuf) {
        self.preview = None;
        self.choices.clear();
        self.missing.clear();
        self.link.clear();
        let (tx, rx) = mpsc::channel();
        self.reading = Some(rx);
        self.import_status = "Загрузка…".into();
        std::thread::spawn(move || {
            let _ = tx.send(playlist_file::read(&path));
        });
    }
    fn skip_missing(&mut self, index: usize) {
        self.missing.remove(index);
        for (position, ..) in &mut self.missing[index..] {
            *position -= 1;
        }
    }
    pub fn fill_missing(&mut self, index: usize, t: Track) {
        if let Some(list) = &mut self.preview {
            let (original, ..) = self.missing.remove(index);
            // Earlier unresolved rows are not in the compact preview yet.
            list.tracks.insert(original - index, t);
        }
    }
    pub fn library_saved(&mut self, l: &Library) {
        if !self.linked || self.reauth {
            return;
        }
        let now = snapshot(l);
        if self.previous.as_deref() != Some(&now) {
            self.previous = Some(Arc::new(now));
            self.next_sync = Some(Instant::now() + Duration::from_secs(4))
        }
    }
    pub fn new() -> Self {
        Self {
            linked: data().join("telegram.bin").exists(),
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
            *status = "Адаптер музыки не ответил. Проверьте папку runtime.".into();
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
    fn cancel(&mut self, ui: &mut Ui) {
        if ui.button(tr("Отменить")).clicked() {
            self.task = None;
            self.import_status.clear();
            self.cloud_status.clear();
            self.prompt.clear();
            self.answer.clear();
            self.linked = data().join("telegram.bin").exists();
        }
    }
}
impl App {
    fn finish_sync(&mut self, sent: &Arc<Value>, result: Value) -> String {
        if self.dialog.is_some() || snapshot(&self.library) != **sent {
            self.services.next_sync = Some(Instant::now() + Duration::from_secs(4));
            return "Библиотека изменилась. Повторите синхронизацию.".into();
        }
        let changed = match apply_if_changed(&mut self.library, sent, &result, Library::save) {
            Ok(changed) => changed,
            Err(error) => return error,
        };
        if changed {
            self.library_view.invalidate();
            if matches!(self.page, crate::app::Page::List(_)) {
                self.library_view.close_filter();
                self.page = crate::app::Page::Liked;
            }
        }
        if crate::storage::json(&data().join("telegram-base.json"), &result).is_err() {
            return "Ошибка синхронизации".into();
        }
        self.services.previous = Some(if changed {
            Arc::new(result)
        } else {
            Arc::clone(sent)
        });
        "Синхронизировано".into()
    }

    pub fn service_events(&mut self) {
        let s = &mut self.services;
        if let Some(rx) = &s.reading {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    self.ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Ok(Ok(groups)) => {
                    s.choices = groups;
                    s.import_status.clear();
                    if s.choices.len() == 1 {
                        s.select_export(0);
                    }
                }
                Ok(Err(message)) => s.import_status = message.into(),
                Err(_) => s.import_status = "Не удалось открыть файл".into(),
            }
            s.reading = None;
        }
        if s.linked && !s.reauth && s.task.is_none() {
            let delay = s
                .next_sync
                .unwrap_or_else(Instant::now)
                .saturating_duration_since(Instant::now());
            if delay.is_zero() && self.dialog.is_none() {
                s.next_sync = Some(Instant::now() + Duration::from_secs(180));
                s.start("sync", snapshot(&self.library));
            } else {
                self.ctx
                    .request_repaint_after(delay.max(Duration::from_secs(1)));
            }
        }
        if s.task.is_none() {
            return;
        }
        self.ctx.request_repaint_after(Duration::from_millis(200));
        let mut value = loop {
            let task = s.task.as_ref().unwrap();
            match task.events.try_recv() {
                Ok(v) if task.action == "replace" && v["position"].is_u64() => {
                    let position = v["position"].as_u64().unwrap() as usize;
                    if let (Ok(index), Ok(t)) = (
                        s.missing.binary_search_by_key(&position, |row| row.0),
                        serde_json::from_value::<Track>(v["track"].clone()),
                    ) {
                        if t.source == "sc" {
                            s.fill_missing(index, t);
                        }
                    }
                }
                Ok(v) if v["progress"].is_array() => {
                    s.import_status = format!(
                        "{}  {} / {}",
                        tr(match v["phase"].as_str() {
                            Some("read") => "Загрузка…",
                            Some("engine") => "Загрузка модуля Spotify (≈130 МБ)",
                            _ => "Сопоставление",
                        }),
                        v["progress"][0],
                        v["progress"][1]
                    )
                }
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
        let result = &value["result"];
        if task.action == "replace" {
            s.import_status = if result == true {
                String::new()
            } else {
                "Ошибка поиска SoundCloud".into()
            };
            if !matches!(self.dialog, Some(crate::app::Dialog::Import)) {
                self.notify("Подбор завершён");
            }
            return;
        }
        if task.action == "import" {
            s.preview = serde_json::from_value(result.clone()).ok();
            s.missing = serde_json::from_value(result["missing"].clone()).unwrap_or_default();
            s.import_status = if s.preview.is_some() {
                String::new()
            } else if value["error"] == "vk" {
                "VK не открыл список треков. Нужна публичная ссылка с ключом доступа.".into()
            } else {
                match value["error"].as_str(){
                    Some("engine")=>"Не удалось загрузить модуль Spotify. Проверьте сеть и место на диске или откройте JSON.",
                    None=>"Адаптер музыки не ответил. Проверьте папку runtime.",
                    Some("launch"|"adapter")=>"Модуль импорта Spotify не запустился. Распакуйте сборку целиком.",
                    Some("incomplete"|"changed")=>"Spotify не отдал весь список. Повторите импорт или откройте CSV / JSON.",
                    Some("spotify")=>"Не удалось открыть список Spotify. Для закрытого плейлиста используйте CSV / JSON.",
                    Some("empty")=>"Список пуст",
                    _=>"Не удалось прочитать плейлист. Проверьте ссылку и открытый доступ.",
                }.into()
            };
            if !matches!(self.dialog, Some(crate::app::Dialog::Import)) {
                let message = if s.import_status.is_empty() {
                    "Импорт завершён"
                } else {
                    "Ошибка импорта"
                };
                self.notify(message)
            }
            return;
        }
        s.prompt.clear();
        s.answer.clear();
        s.linked = data().join("telegram.bin").exists();
        if task.action == "link" && value.get("result").is_some() {
            s.reauth = false;
            s.next_sync = None;
        } else if task.action == "sync" {
            s.next_sync = Some(Instant::now() + Duration::from_secs(180));
        }
        self.ctx.request_repaint();
        let status = if value.get("result").is_none() {
            if value["error"] == "client" {
                "Не настроен Telegram API. См. «Настройка».".into()
            } else if value["error"] == "private" {
                "Синхронизация остановлена: проверьте описание и участников группы.".into()
            } else if value["error"] == "wait" {
                "Telegram просит повторить позже".into()
            } else if value["error"] == "phone" {
                "Проверьте номер и код страны".into()
            } else if value["error"] == "code" {
                "Проверьте код или пароль и войдите снова".into()
            } else if value["error"] == "relogin" {
                s.reauth = true;
                "Войдите в Telegram повторно".into()
            } else if task.action == "link" {
                "Не удалось войти в Telegram".into()
            } else {
                "Ошибка синхронизации".into()
            }
        } else if let Some(sent) = &task.snapshot {
            self.finish_sync(sent, value["result"].take())
        } else if s.linked {
            "Вход выполнен".into()
        } else {
            "Сеанс завершён".into()
        };
        self.services.cloud_status = status;
    }
    pub fn dropped_files(&mut self, mut paths: Vec<PathBuf>) {
        if !is_playlist_drop(&paths) {
            self.files(paths);
            return;
        }
        if self.services.task.is_some() || self.services.reading.is_some() {
            self.notify("Дождитесь завершения операции");
            return;
        }
        if self.dialog.is_none() || matches!(self.dialog, Some(crate::app::Dialog::Import)) {
            self.services.open_export(paths.remove(0));
            self.dialog = Some(crate::app::Dialog::Import);
        }
    }

    pub fn import_panel(&mut self, ui: &mut Ui) -> bool {
        let s = &mut self.services;
        ui.label(tr(
            "Публичный плейлист · Spotify, SoundCloud, Яндекс Музыка, YouTube Music, VK Музыка",
        ));
        ui.small(tr(
            "Spotify: список сохраняется сразу. Звук ищется при запуске или кэшировании.",
        ));
        if s.reading.is_some() {
            if ui.button(tr("Отменить")).clicked() {
                s.reading = None;
                s.import_status.clear();
            }
        } else if s.task.is_none() {
            if ui
                .add(
                    TextEdit::singleline(&mut s.link)
                        .hint_text("https://…")
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                s.preview = None;
                s.choices.clear();
                s.import_status.clear()
            }
            let mut skip = None;
            let mut replace_missing = false;
            if let Some(list) = &mut s.preview {
                ui.text_edit_singleline(&mut list.name);
                ui.label(format!("{}: {}", tr("Будет добавлено"), list.tracks.len()));
                if !s.missing.is_empty() {
                    ui.label(format!("{}: {}", tr("Не найдено"), s.missing.len()));
                    replace_missing = ui
                        .button(tr("Заменить все ненайденные"))
                        .on_hover_text(tr("Искать в SoundCloud"))
                        .clicked();
                    ui.spacing_mut().item_spacing.y = 5.;
                    ScrollArea::vertical().max_height(160.).show_rows(
                        ui,
                        30.,
                        s.missing.len(),
                        |ui, range| {
                            for i in range {
                                let name = &s.missing[i].1;
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(tr("Заменить"))
                                        .on_hover_text(tr("Искать в SoundCloud"))
                                        .clicked()
                                    {
                                        self.dialog = Some(crate::ui::replace::Picker::missing(
                                            i, name, &self.ctx,
                                        ));
                                    }
                                    if ui.button(tr("Пропустить")).clicked() {
                                        skip = Some(i)
                                    }
                                    ui.add(Label::new(name.as_str()).truncate())
                                        .on_hover_text(name.as_str());
                                });
                            }
                        },
                    );
                }
                if ui
                    .add_enabled(
                        !list.tracks.is_empty() && !list.name.trim().is_empty(),
                        Button::new(tr("Создать плейлист")),
                    )
                    .clicked()
                {
                    warm_art(&list.tracks);
                    self.library.lists.push(s.preview.take().unwrap());
                    s.link.clear();
                    self.go(crate::app::Page::List(self.library.lists.len() - 1));
                    return true;
                }
            } else if !s.choices.is_empty() {
                let mut selected = None;
                ScrollArea::vertical().max_height(190.).show(ui, |ui| {
                    for (i, group) in s.choices.iter().enumerate() {
                        let name = &group.list.name;
                        let n = group.list.tracks.len();
                        if ui
                            .add_enabled(n > 0, Button::new(format!("{name} · {n}")))
                            .clicked()
                        {
                            selected = Some(i);
                        }
                    }
                });
                if let Some(index) = selected {
                    s.select_export(index);
                } else if ui.button(tr("Отменить")).clicked() {
                    s.choices.clear();
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!s.link.trim().is_empty(), Button::new(tr("Импортировать")))
                        .clicked()
                    {
                        s.start("import", json!(s.link))
                    }
                    if ui.button("CSV / JSON / M3U / M3U8").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Spotify · CSV / JSON · M3U / M3U8", PLAYLIST_EXTENSIONS)
                            .pick_file()
                        {
                            s.open_export(file);
                        }
                    }
                });
            }
            if let Some(i) = skip {
                s.skip_missing(i)
            }
            if replace_missing && !s.missing.is_empty() {
                s.start("replace", json!(s.missing));
            }
        } else if s
            .task
            .as_ref()
            .is_some_and(|t| matches!(t.action, "import" | "replace"))
        {
            s.cancel(ui)
        } else {
            ui.label(tr("Дождитесь завершения операции"));
        }
        ui.label(tr(&s.import_status));
        false
    }
    pub fn services_panel(&mut self, ui: &mut Ui) {
        ui.heading("Discord RPC");
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.library.discord_id)
                    .hint_text("Application ID")
                    .desired_width(165.)
                    .char_limit(20),
            );
            ui.hyperlink_to(
                tr("Создать приложение"),
                "https://discord.com/developers/applications",
            );
        });
        ui.checkbox(&mut self.library.discord, tr("Показывать трек в Discord"));
        if self.library.discord {
            ui.small(tr(self.presence.status()));
        }
        ui.separator();
        ui.heading("Telegram Cloud");
        ui.small(tr(
            "Плейлисты, лайки и замены треков. Локальные файлы и сеанс остаются на устройстве.",
        ));
        let s = &mut self.services;
        if !s.linked || s.reauth || s.task.as_ref().is_some_and(|t| t.action == "link") {
            ui.small(tr("KiZplayer создаст личную группу в архиве. Код и пароль передаются только Telegram и не сохраняются. Сеанс защищён средствами ОС, но даёт доступ ко всему аккаунту. Отозвать: Telegram → Настройки → Устройства."));
            ui.small(tr(
                "Архив не шифрует данные. Не добавляйте участников в группу.",
            ));
        }
        if let Some(task) = &s.task {
            if !matches!(task.action, "import" | "replace") {
                if !s.prompt.is_empty() {
                    let hint = if s.prompt == "password" {
                        "Пароль двухэтапной проверки"
                    } else {
                        "Код из Telegram"
                    };
                    ui.label(tr(hint));
                    ui.horizontal(|ui| {
                        let field = ui.add(
                            TextEdit::singleline(&mut s.answer)
                                .id_salt(&s.prompt)
                                .password(true)
                                .char_limit(256)
                                .desired_width(135.),
                        );
                        if !s.answer.is_empty()
                            && (ui.button(tr("Продолжить")).clicked()
                                || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        {
                            if let Some(input) =
                                s.task.as_mut().and_then(|t| t.child.stdin.as_mut())
                            {
                                let _ = writeln!(input, "{}", json!(s.answer));
                            }
                            s.answer.clear();
                            s.prompt.clear();
                            s.cloud_status = "Загрузка…".into();
                        }
                    });
                }
                s.cancel(ui)
            } else {
                ui.label(tr("Дождитесь завершения операции"));
            }
        } else if s.linked && !s.reauth {
            ui.small(tr("Автосинхронизация · Архив / KiZplayer Cloud"));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Синхронизировать")).clicked() {
                    s.start("sync", snapshot(&self.library))
                }
                if ui.button(tr("Отключить")).clicked() {
                    s.start("unlink", Value::Null)
                }
            });
        } else {
            let configured = data().join("telegram-api.json").is_file()
                || root().join("native/telegram-api.json").is_file();
            if !configured {
                ui.label(tr("Не настроен Telegram API. См. «Настройка»."));
            }
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled(
                    configured,
                    TextEdit::singleline(&mut s.phone)
                        .hint_text(tr("+ Номер телефона"))
                        .desired_width(148.)
                        .char_limit(24),
                );
                if ui
                    .add_enabled(
                        configured && !s.phone.trim().is_empty(),
                        Button::new(tr("Войти в Telegram")),
                    )
                    .clicked()
                {
                    let phone = std::mem::take(&mut s.phone);
                    s.start("link", json!(phone))
                }
                if s.linked && ui.button(tr("Отключить")).clicked() {
                    s.start("unlink", Value::Null)
                }
                ui.hyperlink_to(
                    tr("Настройка"),
                    "https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md",
                );
            });
        }
        if !s.cloud_status.is_empty() {
            ui.label(tr(&s.cloud_status));
        }
    }
}

#[test]
fn single_playlist_drop_opens_import_only_for_supported_extensions() {
    for name in ["tracks.JSON", "export.CsV", "местный.m3u", "local.M3U8"] {
        assert!(is_playlist_drop(&[name.into()]));
    }
    assert!(!is_playlist_drop(&["song.MP3".into()]));
    assert!(!is_playlist_drop(&["list.m3u".into(), "song.wav".into()]));
    assert!(!is_playlist_drop(&[]));
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    use std::fs;

    fn track(source: &str, id: &str) -> Track {
        Track {
            source: source.into(),
            id: id.into(),
            ..Default::default()
        }
    }

    fn list(name: &str, tracks: Vec<Track>) -> List {
        List {
            name: name.into(),
            tracks,
        }
    }

    #[test]
    fn snapshot_preserves_order_duplicates_and_online_metadata_only() {
        let mut library = Library::default();
        assert_eq!(snapshot(&library), json!({"liked": [], "lists": []}));
        let a = track("yt", "a");
        let b = track("sc", "b");
        let file = track("file", "private.mp3");
        let system = track("win", "private");
        library.liked = vec![file.clone(), b.clone(), system.clone(), a.clone()];
        library.lists = vec![
            list("Mix", vec![file.clone(), a.clone(), a.clone(), b.clone()]),
            list("Mix", vec![file.clone(), system]),
        ];
        library.remember(&a, file);
        library.recordings.insert(a.key(), "sc:1".into());
        library
            .recordings
            .insert("sp:unlisted".into(), "yt:other".into());
        assert_eq!(
            snapshot(&library),
            json!({
                "liked": [b, a],
                "lists": [{"name": "Mix", "tracks": [a, a, b]}, {"name": "Mix", "tracks": []}],
                "recordings": {"yt:a": "sc:1"},
            })
        );
    }

    #[test]
    fn local_positions_match_insertion_for_longer_and_shorter_remote_lists() {
        for mask in 0..128 {
            let local: Vec<_> = (0..7)
                .map(|i| {
                    let source = if mask & (1 << i) == 0 { "yt" } else { "file" };
                    track(source, &i.to_string())
                })
                .collect();
            for len in 0..=8 {
                let mut remote: Vec<_> = (0..len).map(|i| track("sc", &i.to_string())).collect();
                let mut expected = remote.clone();
                for (i, t) in local.iter().enumerate().filter(|(_, t)| t.source == "file") {
                    expected.insert(i.min(expected.len()), t.clone());
                }
                restore_files(&local, &mut remote);
                assert!(remote
                    .iter()
                    .map(Track::key)
                    .eq(expected.iter().map(Track::key)));
            }
        }
    }

    #[test]
    fn duplicate_names_match_by_occurrence_and_keep_unmatched_files() {
        let local = [
            list("Mix", vec![track("yt", "a")]),
            list("B", vec![track("file", "b1")]),
            list("Mix", vec![track("yt", "a"), track("file", "m2")]),
            list("Mix", vec![track("file", "m3"), track("yt", "b")]),
            list("Gone", vec![track("yt", "c")]),
            list("B", vec![track("file", "b2")]),
        ];
        let mut remote = vec![
            list("Mix", vec![track("sc", "1")]),
            list("Mix", vec![track("sc", "2")]),
            list("B", vec![track("sc", "3")]),
        ];
        restore_lists(&local, &mut remote);
        let rows: Vec<_> = remote
            .iter()
            .map(|l| {
                (
                    l.name.as_str(),
                    l.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Mix", vec!["1"]),
                ("Mix", vec!["2", "m2"]),
                ("B", vec!["b1", "3"]),
                ("Mix", vec!["m3"]),
                ("B", vec!["b2"]),
            ]
        );
    }

    #[test]
    fn unchanged_reply_skips_library_write_and_advances_merge_base() {
        let mut library = Library::default();
        let path = std::env::temp_dir().join(format!("kiz-sync-{}.json", std::process::id()));
        crate::storage::json(&path, &snapshot(&library)).unwrap();
        library.liked = vec![track("file", "private"), track("yt", "added")];
        let sent = snapshot(&library);
        let result = sent.clone();
        assert!(!apply_if_changed(&mut library, &sent, &result, |_| panic!()).unwrap());
        crate::storage::json(&path, &result).unwrap();
        let actual: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(actual, sent);
        assert_eq!(library.liked.len(), 2);
    }

    #[test]
    fn sync_rollback_restores_all_fields_and_preserves_private_recordings() {
        let mut library = Library {
            liked: vec![track("file", "private"), track("yt", "a")],
            lists: vec![list("Mix", vec![track("file", "song")])],
            ..Default::default()
        };
        library.remember(&track("yt", "a"), track("sc", "1"));
        library.recordings.insert("yt:a".into(), "sc:1".into());
        library
            .recordings
            .insert("yt:unlisted".into(), "sc:2".into());
        let before = serde_json::to_value(&library).unwrap();
        let sent = snapshot(&library);
        let result = json!({"liked":[track("sc", "b")], "lists": [], "recordings":{"sc:b":"yt:c"}});
        assert!(apply_if_changed(&mut library, &sent, &result, |_| Err(
            std::io::ErrorKind::PermissionDenied.into()
        ))
        .is_err());
        assert_eq!(serde_json::to_value(&library).unwrap(), before);
        assert!(apply_if_changed(&mut library, &sent, &result, |_| Ok(())).unwrap());
        assert_eq!(library.liked[0].id, "private");
        assert_eq!(library.liked[1].id, "b");
        assert_eq!(library.lists[0].tracks[0].id, "song");
        assert!(library.replacements.is_empty());
        assert!(!library.recordings.contains_key("yt:a"));
        assert_eq!(library.recordings["yt:unlisted"], "sc:2");
        assert_eq!(library.recordings["sc:b"], "yt:c");
    }
}

#[test]
fn replacements_survive_restart_and_sync_without_session_data() {
    let mut l = Library::default();
    let original = Track {
        source: "sp".into(),
        id: "first".into(),
        ..Default::default()
    };
    let chosen = Track {
        source: "sc".into(),
        id: "123".into(),
        ..Default::default()
    };
    l.liked.push(original.clone());
    l.remember(&original, chosen.clone());
    l.recordings.insert(chosen.key(), "yt:abc".into());
    l.recordings.insert("yt:private".into(), "sc:321".into());
    l.recent.push(Track::local("private.wav".into()));
    let mut restored: Library = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
    assert!(restored.selected(&original).same(&chosen));
    let doc = snapshot(&restored);
    assert_eq!(doc["replacements"]["sp:first"]["id"], "123");
    assert_eq!(doc["recordings"], json!({"sc:123":"yt:abc"}));
    assert!(!doc.to_string().contains("private"));
    let local = Track::local("private.wav".into());
    restored.remember(&original, local.clone());
    assert!(restored.selected(&original).same(&local));
    assert_eq!(snapshot(&restored), doc);
    let next = Track {
        id: "456".into(),
        ..chosen.clone()
    };
    restored.remember(&original, next.clone());
    restored.recordings.insert(next.key(), "yt:stale".into());
    let restored_json = serde_json::to_vec(&restored).unwrap();
    let mut restored: Library = serde_json::from_slice(&restored_json).unwrap();
    assert!(restored.selected(&restored.liked[0]).same(&next));
    assert_eq!(restored.recording(&next), next.key());
    assert_eq!(restored.replacements.len(), 1);
    assert_eq!(snapshot(&restored)["replacements"]["sp:first"]["id"], "456");
    restored.remember(&original, original.clone());
    assert!(snapshot(&restored).get("replacements").is_none());
}

#[test]
fn import_replacements_keep_original_positions() {
    let track = |id: &str| Track {
        id: id.into(),
        ..Default::default()
    };
    let mut s = Services {
        preview: Some(List {
            name: "mix".into(),
            tracks: vec![track("b"), track("d")],
        }),
        missing: vec![(0, "a".into(), 0), (2, "c".into(), 0), (4, "e".into(), 0)],
        ..Default::default()
    };
    let mut skipped = Services {
        preview: s.preview.clone(),
        missing: s.missing.clone(),
        ..Default::default()
    };
    skipped.skip_missing(0);
    skipped.fill_missing(1, track("e"));
    skipped.fill_missing(0, track("c"));
    assert!(skipped.missing.is_empty());
    assert_eq!(
        skipped
            .preview
            .unwrap()
            .tracks
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>(),
        ["b", "c", "d", "e"]
    );
    s.fill_missing(2, track("e"));
    s.fill_missing(0, track("a"));
    s.fill_missing(0, track("c"));
    assert_eq!(
        s.preview
            .unwrap()
            .tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c", "d", "e"]
    );
}
