use super::*;
use std::sync::mpsc::{self, TryRecvError};

pub(super) enum Reply {
    Partial(Vec<Track>),
    Finished(Res<Vec<Track>>),
}

impl Picker {
    pub(super) fn search(&mut self, ctx: &Context) {
        let query = self.query.trim();
        if query.is_empty() {
            return;
        }
        let query = query.to_owned();
        let source = *self.source.get_or_insert(ALL);
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        self.results = Results::default();
        self.status = msg::SEARCHING.into();
        std::thread::spawn(move || {
            let result = interactive_search(&query, source, false, |rows| {
                let _ = tx.send(Reply::Partial(rows));
                ctx.request_repaint();
            });
            let _ = tx.send(Reply::Finished(result));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self) {
        while let Some(request) = &self.request {
            let tracks = match request.try_recv() {
                Ok(Reply::Partial(tracks)) => tracks,
                Ok(Reply::Finished(result)) => {
                    self.request = None;
                    match result {
                        Ok(tracks) => tracks,
                        Err(message) => {
                            self.status = message;
                            return;
                        }
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.request = None;
                    self.status = msg::ADAPTER_TIMEOUT.into();
                    return;
                }
            };
            self.set_results(Results::new(tracks), msg::NO_RESULTS);
        }
    }

    fn set_results(&mut self, results: Results, empty: &str) {
        self.status.clear();
        if results.len() == 0 {
            self.status.push_str(empty);
        }
        self.results = results;
    }

    fn source_buttons(&mut self, ui: &mut Ui, app: &mut App) {
        let accent = app.accent();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        let step = (row.width() / 7.).min(55.);
        for (index, i) in [ALL, 0, 2, 5, 1, 3, 4].into_iter().enumerate() {
            let p = row.center() + vec2((index as f32 - 3.) * step, 0.);
            let r = at(p, step - 7., 39.);
            let b = ui
                .interact(r, ui.id().with(("source", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr(SOURCES[i]));
            let selected = self.source == Some(i);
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
                self.source = Some(i);
                self.search(ui.ctx());
            }
        }
    }

    pub(super) fn controls(&mut self, ui: &mut Ui, app: &mut App) {
        self.source_buttons(ui, app);
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .text_color(fg(ui))
                    .font(face(14., true))
                    .margin(vec2(12., 7.))
                    .desired_width(ui.available_width() - 108.),
            );
            if ui.button(tr(msg::FIND)).clicked()
                || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                app.deck.end_preview();
                self.search(ui.ctx())
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(msg::FROM_CACHE)).clicked() {
                app.deck.end_preview();
                self.request = None;
                self.source = None;
                self.set_results(Results::cached(&app.library, &app.queue), msg::CACHE_EMPTY);
            }
            if !self.is_import() && ui.button(tr(msg::FILES)).clicked() {
                app.deck.end_preview();
                self.request = None;
                self.source = None;
                self.set_results(Results::files(&app.library.files), msg::ADD_FILES_HINT);
            }
            ui.small(tr(msg::PREVIEW_HINT));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> (Picker, mpsc::Sender<Reply>) {
        let (tx, rx) = mpsc::channel();
        (
            Picker {
                target: Target::Missing(0),
                query: String::new(),
                source: Some(ALL),
                request: Some(rx),
                results: Results::default(),
                status: msg::SEARCHING.into(),
            },
            tx,
        )
    }

    #[test]
    fn early_results_are_replaced_on_completion() {
        let (mut picker, tx) = pending();
        tx.send(Reply::Partial(vec![Track::demo()])).unwrap();
        picker.poll();
        assert_eq!(picker.results.len(), 1);
        assert!(picker.status.is_empty());
        assert!(picker.request.is_some());
        tx.send(Reply::Finished(Ok(vec![]))).unwrap();
        picker.poll();
        assert_eq!(picker.results.len(), 0);
        assert_eq!(picker.status, msg::NO_RESULTS);
        assert!(picker.request.is_none());
    }

    #[test]
    fn interrupted_search_leaves_partial_results_available() {
        let (mut picker, tx) = pending();
        tx.send(Reply::Partial(vec![Track::demo()])).unwrap();
        drop(tx);
        picker.poll();
        assert_eq!(picker.results.len(), 1);
        assert_eq!(picker.status, msg::ADAPTER_TIMEOUT);
        assert!(picker.request.is_none());
    }
}
