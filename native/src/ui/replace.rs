use super::*;
use std::sync::mpsc::{self, Receiver};

enum Target {
    Missing(usize),
    Preview(usize),
    Row(Page, usize),
    Playback,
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
    pub fn preview(index: usize, name: &str, missing: bool, ctx: &Context) -> Dialog {
        Self::new(
            if missing {
                Target::Missing(index)
            } else {
                Target::Preview(index)
            },
            name.replace(" — ", " "),
            2,
            ctx,
        )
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
            Target::Playback,
            format!("{} {}", t.artist, t.title),
            if t.source == "sc" { ALL } else { 2 },
            ctx,
        )
    }
    pub fn from_import(&self) -> bool {
        matches!(self.target, Target::Missing(_) | Target::Preview(_))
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
    pub fn show(&mut self, ui: &mut Ui) -> Option<Track> {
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
        ui.horizontal_wrapped(|ui| {
            for i in [ALL, 0, 2, 5, 1, 3, 4] {
                if ui
                    .selectable_value(&mut self.source, i, tr(SOURCES[i]))
                    .changed()
                {
                    self.search(ui.ctx())
                }
            }
        });
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .text_color(C::WHITE)
                    .font(face(14., true))
                    .margin(vec2(12., 7.))
                    .desired_width(337.),
            );
            if ui.button(tr("Найти")).clicked()
                || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                self.search(ui.ctx())
            }
        });
        if !self.status.is_empty() {
            ui.label(tr(&self.status));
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
                    label(
                        ui,
                        r.left_center() + vec2(12., -9.),
                        r.width() - 82.,
                        &t.title,
                        13.,
                        true,
                        WHITE,
                    );
                    label(
                        ui,
                        r.left_center() + vec2(12., 9.),
                        r.width() - 82.,
                        &format!("{} · {}", t.artist, tr(t.origin())),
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
                    if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        picked = Some(t.clone())
                    }
                }
            });
        picked
    }
    pub fn apply(&self, app: &mut App, t: Track) {
        match self.target {
            Target::Missing(i) => app.services.fill_missing(i, t),
            Target::Preview(i) => app.services.replace_preview(i, t),
            Target::Playback => {
                if let Some(slot) = app.cursor.and_then(|i| app.queue.get_mut(i)) {
                    *slot = t.clone()
                }
                app.start(t);
            }
            Target::Row(page, index) => {
                let rows = match page {
                    Page::List(n) => &mut app.library.lists[n].tracks,
                    Page::Liked => &mut app.library.liked,
                    Page::Queue => &mut app.queue,
                    _ => return,
                };
                let Some(slot) = rows.get_mut(index) else {
                    return;
                };
                let old = std::mem::replace(slot, t.clone());
                if let Some(queued) = app.queue.get_mut(index).filter(|q| q.same(&old)) {
                    *queued = t.clone()
                }
                if app.current.same(&old) && app.cursor == Some(index) {
                    app.start(t)
                }
            }
        }
    }
}
