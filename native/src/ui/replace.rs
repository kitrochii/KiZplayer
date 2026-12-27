mod rows;
mod search;

use super::*;
use crate::app::search as online;
use rows::Results;

enum Target {
    Missing(usize),
    Row(Page, usize),
    Playback(String),
}

pub struct Picker {
    target: Target,
    query: String,
    source: Option<usize>,
    request: Option<online::Request>,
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
        let (old, queue_index, active) = match self.target {
            Target::Missing(i) => return app.services.fill_missing(i, t),
            Target::Playback(ref original) => {
                if app.current.key() != *original {
                    return;
                }
                let old = app.original().clone();
                app.library.remember(&old, t.clone());
                (old, app.cursor, true)
            }
            Target::Row(page, index) => {
                let rows = match page {
                    Page::List(n) => app.library.lists.get_mut(n).map(|list| &mut list.tracks),
                    Page::Liked => Some(&mut app.library.liked),
                    Page::Queue => Some(&mut app.queue),
                    _ => None,
                };
                let Some(slot) = rows.and_then(|rows| rows.get_mut(index)) else {
                    return;
                };
                if slot.is_local() {
                    let old = std::mem::replace(slot, t.clone());
                    let active = app.cursor == Some(index) && app.current.same(&old);
                    (old, Some(index), active)
                } else {
                    let old = slot.clone();
                    let active = app.original().same(&old);
                    app.library.remember(&old, t.clone());
                    (old, None, active)
                }
            }
        };
        if let Some(slot) = queue_index
            .and_then(|i| app.queue.get_mut(i))
            .filter(|q| old.is_local() && q.same(&old))
        {
            *slot = t.clone();
        }
        if active {
            app.start_replacement(t, old);
        }
        app.save_choice();
    }
}
