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
    request: Option<Receiver<Res<Vec<Track>>>>,
    results: Vec<Track>,
    status: String,
}
impl Picker {
    fn new(target: Target, query: String, source: usize, ctx: &Context) -> Dialog {
        let mut picker = Self {
            target,
            query,
            source,
            request: None,
            results: vec![],
            status: String::new(),
        };
        picker.search(ctx);
        Dialog::Replace(Box::new(picker))
    }
    pub fn missing(index: usize, name: &str, ctx: &Context) -> Dialog {
        Self::new(Target::Missing(index), name.replace(" — ", " "), 2, ctx)
    }
    pub fn track(page: Page, index: usize, t: &Track, ctx: &Context) -> Dialog {
        Self::new(
            Target::Row(page, index),
            format!("{} {}", t.artist, t.title),
            ALL,
            ctx,
        )
    }
    pub fn alternate(t: &Track, ctx: &Context) -> Dialog {
        Self::new(
            Target::Playback(t.key()),
            format!("{} {}", t.artist, t.title),
            if t.source == "sc" { ALL } else { 2 },
            ctx,
        )
    }
    pub fn from_import(&self) -> bool {
        matches!(self.target, Target::Missing(_))
    }
    fn search(&mut self, ctx: &Context) {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return;
        }
        let source = self.source;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        self.results.clear();
        self.status = "Ищем музыку…".into();
        std::thread::spawn(move || {
            let _ = tx.send(search(&query, source));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut Ui, accent: C) -> Option<Track> {
        if let Some(result) = self.request.as_ref().and_then(|r| r.try_recv().ok()) {
            self.request = None;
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
            fill(ui, r, 12, if selected { accent } else { SOFT });
            symbols::service(
                ui,
                p,
                24.,
                i,
                if selected {
                    BG
                } else if b.hovered() || b.has_focus() {
                    accent
                } else {
                    WHITE
                },
            );
            if b.clicked() && !selected {
                self.source = i;
                self.search(ui.ctx());
            }
        }
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .text_color(C::WHITE)
                    .font(face(14., true))
                    .margin(vec2(12., 7.))
                    .desired_width(ui.available_width() - 108.),
            );
            if ui.button(tr("Найти")).clicked()
                || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                self.search(ui.ctx())
            }
        });
        if !self.status.is_empty() {
            ui.vertical_centered(|ui| ui.label(tr(&self.status)));
        }
        let mut picked = None;
        ScrollArea::vertical()
            .min_scrolled_height(240.)
            .max_height(260.)
            .id_salt("replacement")
            .show(ui, |ui| {
                for t in &self.results {
                    let (r, b) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 5., 43.), Sense::click());
                    fill(
                        ui,
                        r,
                        12,
                        if b.hovered() {
                            C::from_rgb(54, 52, 75)
                        } else {
                            SOFT
                        },
                    );
                    let index = SOURCES
                        .iter()
                        .position(|name| t.origin().starts_with(name))
                        .unwrap_or(ALL);
                    symbols::service(ui, r.left_center() + vec2(20., 0.), 18., index, accent);
                    label(
                        ui,
                        r.left_center() + vec2(39., -9.),
                        r.width() - 109.,
                        &t.title,
                        13.,
                        true,
                        WHITE,
                    );
                    label(
                        ui,
                        r.left_center() + vec2(39., 9.),
                        r.width() - 109.,
                        &t.artist,
                        12.,
                        false,
                        GRAY,
                    );
                    center(
                        ui,
                        r.right_center() - vec2(36., 0.),
                        &clock(t.duration as f64),
                        12.,
                        GRAY,
                    );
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
                let source = app
                    .cursor
                    .and_then(|i| app.queue.get(i))
                    .filter(|track| app.library.selected(track).same(&app.current))
                    .unwrap_or(&app.current)
                    .clone();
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
                app.dirty();
                app.start_exact(t);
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
                if page == Page::Queue && !matches!(old.source.as_str(), "file" | "win" | "demo") {
                    app.library.remember(&old, t.clone());
                } else {
                    *slot = t.clone();
                }
                app.dirty();
                let active =
                    app.current.same(&old) || app.library.selected(&old).same(&app.current);
                if let Some(queued) = app.queue.get_mut(index).filter(|q| q.same(&old)) {
                    if page != Page::Queue {
                        *queued = t.clone()
                    }
                }
                if (active || page == Page::Queue) && app.cursor == Some(index) {
                    app.start_exact(t)
                }
            }
        }
    }
}
