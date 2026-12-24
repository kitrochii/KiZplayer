use crate::{app::App, catalog::*, lang::tr};
use eframe::egui::*;
use serde_json::{json, Value};
mod spotify_json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

struct Task {
    action: &'static str,
    child: Child,
    events: mpsc::Receiver<Value>,
    snapshot: Value,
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
    choices: Vec<spotify_json::Preview>,
    reading: Option<mpsc::Receiver<Result<Vec<spotify_json::Preview>, &'static str>>>,
    import_status: String,
    cloud_status: String,
    preview: Option<List>,
    missing: Vec<(usize, String, u64)>,
    linked: bool,
    next_sync: Option<Instant>,
    previous: Option<Value>,
    reauth: bool,
    phone: String,
    prompt: String,
    answer: String,
}
fn snapshot(l: &Library) -> Value {
    let online = |ts: &Vec<Track>| {
        ts.iter()
            .filter(|t| !matches!(t.source.as_str(), "file" | "win"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let lists = l
        .lists
        .iter()
        .map(|item| List {
            name: item.name.clone(),
            tracks: online(&item.tracks),
        })
        .collect::<Vec<_>>();
    let mut doc = json!({"liked":online(&l.liked),"lists":lists});
    if !l.replacements.is_empty() {
        doc["replacements"] = json!(l.replacements);
    }
    let mut recordings = serde_json::Map::new();
    for t in l
        .liked
        .iter()
        .chain(l.lists.iter().flat_map(|list| &list.tracks))
        .chain(l.replacements.values())
    {
        if matches!(t.source.as_str(), "yt" | "sc" | "bc" | "sp") {
            if let Some(id) = l.recordings.get(&t.key()) {
                recordings.insert(t.key(), json!(id));
            }
        }
    }
    if !recordings.is_empty() {
        doc["recordings"] = Value::Object(recordings);
    }
    doc
}
fn restore_files(from: &[Track], to: &mut Vec<Track>) {
    for (i, t) in from.iter().enumerate().filter(|(_, t)| t.source == "file") {
        to.insert(i.min(to.len()), t.clone());
    }
}
fn apply(l: &mut Library, value: &Value) -> Res<()> {
    let mut lists: Vec<List> =
        serde_json::from_value(value["lists"].clone()).map_err(|_| "Ошибка синхронизации")?;
    let mut liked: Vec<Track> =
        serde_json::from_value(value["liked"].clone()).map_err(|_| "Ошибка синхронизации")?;
    restore_files(&l.liked, &mut liked);
    let mut used = std::collections::HashSet::new();
    for item in &l.lists {
        if let Some((i, dest)) = lists
            .iter_mut()
            .enumerate()
            .find(|(i, x)| x.name == item.name && !used.contains(i))
        {
            used.insert(i);
            restore_files(&item.tracks, &mut dest.tracks);
        } else {
            let mut tracks = vec![];
            restore_files(&item.tracks, &mut tracks);
            if !tracks.is_empty() {
                used.insert(lists.len());
                lists.push(List {
                    name: item.name.clone(),
                    tracks,
                })
            }
        }
    }
    let replacements = serde_json::from_value(
        value
            .get("replacements")
            .cloned()
            .unwrap_or_else(|| json!({})),
    )
    .map_err(|_| "Ошибка синхронизации")?;
    let mut recordings = l.recordings.clone();
    for t in l
        .liked
        .iter()
        .chain(l.lists.iter().flat_map(|list| &list.tracks))
        .chain(l.replacements.values())
    {
        recordings.remove(&t.key());
    }
    if let Some(map) = value["recordings"].as_object() {
        for (key, id) in map {
            recordings.insert(
                key.clone(),
                id.as_str().ok_or("Ошибка синхронизации")?.into(),
            );
        }
    }
    let old_recordings = std::mem::replace(&mut l.recordings, recordings);
    let old_replacements = std::mem::replace(&mut l.replacements, replacements);
    let old_lists = std::mem::replace(&mut l.lists, lists);
    let old_liked = std::mem::replace(&mut l.liked, liked);
    if l.save().is_err() {
        l.lists = old_lists;
        l.liked = old_liked;
        l.replacements = old_replacements;
        l.recordings = old_recordings;
        return Err("Не удалось сохранить медиатеку".into());
    }
    fs::write(data().join("telegram-base.json"), value.to_string())
        .map_err(|_| "Ошибка синхронизации".into())
}
impl Services {
    fn select_export(&mut self, index: usize) {
        let selected = self.choices.swap_remove(index);
        self.choices.clear();
        self.preview = Some(selected.list);
        self.missing = selected.missing;
        self.import_status.clear();
    }

    fn open_export(&mut self, path: std::path::PathBuf) {
        self.import_status.clear();
        self.link.clear();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            let (tx, rx) = mpsc::channel();
            self.reading = Some(rx);
            self.import_status = "Загрузка…".into();
            std::thread::spawn(move || {
                let _ = tx.send(spotify_json::read(&path));
            });
        } else if let Some(text) = path
            .metadata()
            .ok()
            .filter(|m| m.len() <= 32 * 1024 * 1024)
            .and_then(|_| fs::read_to_string(path).ok())
        {
            self.start("import", json!({"text":text}));
        } else {
            self.import_status = "Не удалось прочитать CSV / JSON Spotify".into();
        }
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
        if self.previous.as_ref() != Some(&now) {
            self.previous = Some(now);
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
        if action == "link" {
            if writeln!(stdin, "{input}").is_err() {
                let _ = child.kill();
                let _ = child.wait();
                *status = "Не удалось войти в Telegram".into();
                return;
            }
            child.stdin = Some(stdin);
        } else {
            let bytes = input.to_string();
            std::thread::spawn(move || {
                let _ = writeln!(stdin, "{bytes}");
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
            snapshot: if action == "sync" { input } else { Value::Null },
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
                let current = snapshot(&self.library);
                s.previous = Some(current.clone());
                s.next_sync = Some(Instant::now() + Duration::from_secs(180));
                s.start("sync", current);
            } else {
                self.ctx
                    .request_repaint_after(delay.max(Duration::from_secs(1)));
            }
        }
        if s.task.is_none() {
            return;
        }
        self.ctx.request_repaint_after(Duration::from_millis(200));
        let value = loop {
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
                    Some("file")=>"Не удалось прочитать CSV / JSON Spotify",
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
        s.cloud_status = if value.get("result").is_none() {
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
        } else if task.action == "sync" {
            if snapshot(&self.library) != task.snapshot || self.dialog.is_some() {
                s.next_sync = Some(Instant::now() + Duration::from_secs(4));
                "Библиотека изменилась. Повторите синхронизацию.".into()
            } else {
                let changed = result != &task.snapshot;
                match apply(&mut self.library, result) {
                    Ok(()) => {
                        s.previous = Some(result.clone());
                        if changed && matches!(self.page, crate::app::Page::List(_)) {
                            self.page = crate::app::Page::Liked
                        }
                        "Синхронизировано".into()
                    }
                    Err(e) => e,
                }
            }
        } else if s.linked {
            "Вход выполнен".into()
        } else {
            "Сеанс завершён".into()
        };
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
                    if ui.button("Spotify · CSV / JSON").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Spotify", &["csv", "json"])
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
