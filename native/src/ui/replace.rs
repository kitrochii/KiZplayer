mod rows;
mod search;

use super::*;
use rows::Results;
use search::Reply;
use std::sync::mpsc::Receiver;

enum Target {
    Missing(usize),
    Row(Page, usize),
    Playback(String),
}

pub struct Picker {
    target: Target,
    query: String,
    source: Option<usize>,
    request: Option<Receiver<Reply>>,
    results: Results,
    status: String,
}

impl Picker {
    fn dialog(target: Target, query: String, source: usize, ctx: &Context) -> Dialog {
        let mut picker = Self {
            target,
            query,
            source: Some(source),
            request: None,
            results: Results::default(),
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

    pub fn show(&mut self, ui: &mut Ui, app: &mut App) -> Option<Track> {
        self.poll();
        self.controls(ui, app);
        if !self.status.is_empty() {
            ui.vertical_centered(|ui| ui.label(tr(&self.status)));
        }
        self.results.show(ui, app, &mut self.status)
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
