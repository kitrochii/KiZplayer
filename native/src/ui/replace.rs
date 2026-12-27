use super::*;
use std::sync::mpsc::{self, Receiver};

enum Target {
    Missing(usize),
    Row(Page, usize),
    Playback(String),
}

pub struct Picker {
    target: Target,
    query: String,
    source: usize,
    request: Option<Receiver<(bool, Res<Vec<Track>>)>>,
    results: Vec<Track>,
    previews: std::collections::HashMap<String, Option<std::path::PathBuf>>,
    status: String,
}
impl Picker {
    fn dialog(target: Target, query: String, source: usize, ctx: &Context) -> Dialog {
        let mut picker = Self {
            target,
            query,
            source,
            request: None,
            results: vec![],
            previews: Default::default(),
            status: String::new(),
        };
        picker.search(ctx);
        Dialog::Replace(Box::new(picker))
    }
    pub fn missing(index: usize, name: &str, ctx: &Context) -> Dialog {
        Self::dialog(Target::Missing(index), name.replace(" — ", " "), 2, ctx)
    }
    pub fn track(page: Page, index: usize, t: &Track, ctx: &Context) -> Dialog {
        Self::dialog(
            Target::Row(page, index),
            format!("{} {}", t.artist, t.title),
            ALL,
            ctx,
        )
    }
    pub fn alternate(t: &Track, original: &Track, ctx: &Context) -> Dialog {
        Self::dialog(
            Target::Playback(t.key()),
            format!("{} {}", original.artist, original.title),
            if t.source == "sc" { ALL } else { 2 },
            ctx,
        )
    }
    pub fn is_import(&self) -> bool {
        matches!(self.target, Target::Missing(_))
    }
    fn search(&mut self, ctx: &Context) {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return;
        }
        if self.source == usize::MAX {
            self.source = ALL;
        }
        let source = self.source;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        self.results.clear();
        self.previews.clear();
        self.status = "Ищем музыку…".into();
        std::thread::spawn(move || {
            let result =
                if source == ALL && !query.contains("://") && !query.starts_with("spotify:") {
                    combined(&query, "", |rows| {
                        let _ = tx.send((false, Ok(rows)));
                        ctx.request_repaint();
                    })
                } else {
                    search(&query, source)
                };
            let _ = tx.send((true, result));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut Ui, app: &mut App) -> Option<Track> {
        let accent = app.accent();
        while let Some((finished, result)) = self.request.as_ref().and_then(|r| r.try_recv().ok()) {
            if finished {
                self.request = None;
            }
            match result {
                Ok(items) => {
                    self.status = if items.is_empty() {
                        "Ничего не найдено".into()
                    } else {
                        String::new()
                    };
                    self.results = items;
                }
                Err(msg) => self.status = msg,
            }
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        let step = (row.width() / 7.).min(55.);
        for (index, i) in [ALL, 0, 2, 5, 1, 3, 4].into_iter().enumerate() {
            let p = row.center() + vec2((index as f32 - 3.) * step, 0.);
            let r = at(p, step - 7., 39.);
            let b = ui
                .interact(r, ui.id().with(("source", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr(SOURCES[i]));
            let selected = self.source == i;
            fill(ui, r, 12, if selected { accent } else { soft(ui) });
            symbols::service(
                ui,
                p,
                24.,
                i,
                if selected {
                    bg(ui)
                } else if b.hovered() || b.has_focus() {
                    accent
                } else {
                    fg(ui)
                },
            );
            if b.clicked() && !selected {
                app.deck.end_preview();
                self.source = i;
                self.search(ui.ctx());
            }
        }
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .text_color(fg(ui))
                    .font(face(14., true))
                    .margin(vec2(12., 7.))
                    .desired_width(ui.available_width() - 108.),
            );
            if ui.button(tr("Найти")).clicked()
                || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                app.deck.end_preview();
                self.search(ui.ctx())
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Из кэша")).clicked() {
                app.deck.end_preview();
                self.request = None;
                self.source = usize::MAX;
                self.previews.clear();
                let mut seen = std::collections::HashSet::new();
                self.results = app
                    .library
                    .recent
                    .iter()
                    .chain(&app.library.liked)
                    .chain(&app.queue)
                    .filter(|t| {
                        matches!(t.source.as_str(), "yt" | "sc" | "bc" | "au" | "it" | "dz")
                            && seen.insert(t.key())
                    })
                    .take(250)
                    .filter(|t| t.preview_file().is_some())
                    .cloned()
                    .collect();
                self.status = if self.results.is_empty() {
                    "Нет записей в кэше".into()
                } else {
                    String::new()
                };
            }
            if !self.is_import() && ui.button(tr("Файлы")).clicked() {
                app.deck.end_preview();
                self.request = None;
                self.source = usize::MAX;
                self.previews.clear();
                self.results = app
                    .library
                    .files
                    .iter()
                    .filter(|t| t.source == "file")
                    .cloned()
                    .collect();
                self.status = if self.results.is_empty() {
                    "Добавьте файлы в библиотеку".into()
                } else {
                    String::new()
                };
            }
            ui.small(tr("15 с · Строка выбирает замену"));
        });
        if !self.status.is_empty() {
            ui.vertical_centered(|ui| ui.label(tr(&self.status)));
        }
        let mut picked = None;
        ScrollArea::vertical()
            .min_scrolled_height(240.)
            .max_height(260.)
            .id_salt("replacement")
            .show_rows(ui, 43., self.results.len(), |ui, range| {
                for t in &self.results[range] {
                    let (r, _) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 5., 43.), Sense::hover());
                    let mut row = r;
                    row.max.x -= 43.;
                    let b = hit(ui, row);
                    fill(ui, r, 12, if b.hovered() { hover(ui) } else { soft(ui) });
                    let index = SOURCES
                        .iter()
                        .position(|name| t.origin().starts_with(name))
                        .unwrap_or(ALL);
                    if t.source == "file" {
                        icon(ui, r.left_center() + vec2(20., 0.), MUSIC, 18., accent);
                    } else {
                        symbols::service(ui, r.left_center() + vec2(20., 0.), 18., index, accent);
                    }
                    label(
                        ui,
                        r.left_center() + vec2(39., -9.),
                        row.width() - 109.,
                        &t.title,
                        13.,
                        true,
                        fg(ui),
                    );
                    label(
                        ui,
                        r.left_center() + vec2(39., 9.),
                        row.width() - 109.,
                        &t.artist,
                        12.,
                        false,
                        muted(ui),
                    );
                    center(
                        ui,
                        row.right_center() - vec2(36., 0.),
                        &clock(t.duration as f64),
                        12.,
                        muted(ui),
                    );
                    let key = t.key();
                    let local = self
                        .previews
                        .entry(key.clone())
                        .or_insert_with(|| t.preview_file());
                    let p = r.right_center() - vec2(22., 0.);
                    let button = hit(ui, at(p, 38., 38.));
                    let active = app.deck.preview_key() == Some(key.as_str());
                    let color = if active || button.hovered() {
                        accent
                    } else {
                        muted(ui)
                    };
                    if let Some(path) = local {
                        if active {
                            fill(ui, at(p, 12., 12.), 2, color);
                        } else {
                            ui.painter().add(Shape::convex_polygon(
                                vec![p + vec2(-5., -7.), p + vec2(7., 0.), p + vec2(-5., 7.)],
                                color,
                                Stroke::NONE,
                            ));
                        }
                        if button
                            .on_hover_text(tr(if active {
                                "Остановить"
                            } else {
                                "Прослушать 15 секунд"
                            }))
                            .clicked()
                        {
                            if active {
                                app.deck.end_preview();
                            } else if app.busy
                                || app.deck.tab.as_ref().is_some_and(|tab| tab.playing)
                            {
                                self.status = "Дождитесь загрузки или приостановите браузер".into();
                            } else if let Err(msg) = app.deck.preview(key, path, app.library.volume)
                            {
                                self.status = msg;
                            } else {
                                self.status.clear();
                            }
                        }
                    } else if let Some(url) = t.link() {
                        icon(ui, p, "\u{e740}", 16., color);
                        if button.on_hover_text(tr("Открыть трек")).clicked() {
                            app.deck.end_preview();
                            ui.ctx().open_url(OpenUrl::new_tab(url));
                        }
                    }
                    if b.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(tr(t.origin()))
                        .clicked()
                    {
                        picked = Some(t.clone())
                    }
                }
            });
        picked
    }
    pub fn apply(&self, app: &mut App, t: Track) {
        match self.target {
            Target::Missing(i) => app.services.fill_missing(i, t),
            Target::Playback(ref original) => {
                if app.current.key() != *original {
                    return;
                }
                let source = app.original().clone();
                app.library.remember(&source, t.clone());
                if matches!(source.source.as_str(), "file" | "win" | "demo") {
                    if let Some(slot) = app
                        .cursor
                        .and_then(|i| app.queue.get_mut(i))
                        .filter(|q| q.same(&source))
                    {
                        *slot = t.clone();
                    }
                }
                app.start_replacement(t, source);
                app.save_choice();
            }
            Target::Row(page, index) => {
                let rows = match page {
                    Page::List(n) => {
                        let Some(list) = app.library.lists.get_mut(n) else {
                            return;
                        };
                        &mut list.tracks
                    }
                    Page::Liked => &mut app.library.liked,
                    Page::Queue => &mut app.queue,
                    _ => return,
                };
                let Some(slot) = rows.get_mut(index) else {
                    return;
                };
                let old = slot.clone();
                let local = matches!(old.source.as_str(), "file" | "win" | "demo");
                if local {
                    *slot = t.clone();
                }
                let active = if local {
                    if let Some(q) = app.queue.get_mut(index).filter(|q| q.same(&old)) {
                        *q = t.clone();
                    }
                    app.cursor == Some(index) && app.current.same(&old)
                } else {
                    let active = app.original().same(&old);
                    app.library.remember(&old, t.clone());
                    active
                };
                if active {
                    app.start_replacement(t, old)
                }
                app.save_choice();
            }
        }
    }
}
