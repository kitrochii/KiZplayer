mod rows;
mod view;

use super::*;
pub(crate) use view::LibraryView;

impl App {
    pub(super) fn browser(&mut self, ui: &mut Ui, r: Rect) {
        let tab = usize::from(!matches!(self.page, Page::Home | Page::Search));
        if let Some(i) = tabs(
            ui,
            rect(r.left(), r.top(), r.width(), 36.),
            &[msg::SEARCH, msg::PLAYLISTS],
            tab,
            self.tint(),
        ) {
            self.go(match i {
                0 if self.query.is_empty() => Page::Home,
                0 => Page::Search,
                _ => Page::Liked,
            });
        }
        let y = r.top() + 65.;
        let (top, reset_scroll) = if matches!(self.page, Page::Home | Page::Search) {
            self.search_bar(ui, r, y);
            (y + 53., false)
        } else {
            self.playlist_picker(ui, r, y);
            self.shuffle_button(ui, rect(r.left(), y - 17., 68., 34.));
            (
                y + 65.,
                self.library_actions(ui, rect(r.left(), y + 25., r.width(), 32.)),
            )
        };
        let rows = rect(r.left(), top, r.width(), r.bottom() - top);
        self.track_rows(ui, rows, reset_scroll);
    }

    fn search_bar(&mut self, ui: &mut Ui, r: Rect, y: f32) {
        let x = r.left();
        let w = r.width();
        let a = self.accent();
        let source = self.library.source.min(SOURCES.len() - 1);
        let mut picker = child(ui, rect(x, y - 17., 116., 36.), "sources");
        picker.style_mut().visuals.widgets.inactive.corner_radius = 16.into();
        picker.style_mut().spacing.interact_size.y = 34.;
        picker.style_mut().spacing.button_padding.x = 8.;
        ComboBox::from_id_salt("provider")
            .width(114.)
            .selected_text(RichText::new(tr(SOURCES[source])).size(12.))
            .show_ui(&mut picker, |ui| {
                for i in [ALL, 0, 2, 5, 1, 3, 4] {
                    ui.selectable_value(&mut self.library.source, i, tr(SOURCES[i]));
                }
            });
        if self.library.source != source {
            self.dirty();
            if !self.query.is_empty() {
                self.search()
            } else {
                self.page = Page::Home
            }
        }
        let query = rect(x + 119., y - 17., w - 161., 34.);
        fill(ui, query, 17, soft(ui));
        let input = ui.put(
            query.shrink2(vec2(11., 5.)),
            TextEdit::singleline(&mut self.query)
                .font(face(14., true))
                .text_color(fg(ui))
                .hint_text(
                    RichText::new(tr(msg::SEARCH_HINT))
                        .color(muted(ui))
                        .size(13.),
                )
                .margin(vec2(0., 3.))
                .frame(false),
        );
        if self.focus_search {
            input.request_focus();
            self.focus_search = false
        }
        let p = pos2(r.right() - 17., y);
        let b = hit(ui, at(p, 34., 34.));
        ui.painter()
            .circle_filled(p, 17., if b.hovered() { fg(ui) } else { a });
        icon(ui, p, SEARCH, 15., bg(ui));
        if b.clicked() || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.search();
            if self.query.trim().is_empty() {
                self.go(Page::Home)
            }
        }
        let count;
        label(
            ui,
            pos2(x + 3., y + 36.),
            w - 40.,
            if self.searching {
                tr(msg::SEARCHING)
            } else if self.page == Page::Search && !self.results.is_empty() {
                count = format!("{}: {}", tr(msg::FOUND), self.results.len());
                &count
            } else {
                tr(msg::LIKE_HINT)
            },
            11.7,
            false,
            muted(ui),
        );
        if tool(
            ui,
            pos2(r.right() - 16., y + 36.),
            "\u{e838}",
            msg::OPEN_FILES_HINT,
            muted(ui),
        ) {
            self.file_dialog()
        }
    }

    fn playlist_picker(&mut self, ui: &mut Ui, r: Rect, y: f32) {
        let x = r.left();
        let w = r.width();
        let a = self.accent();
        let picker_w = w
            - 76.
            - if matches!(self.page, Page::List(_)) {
                108.
            } else {
                74.
            };
        let mut area = child(ui, rect(x + 76., y - 17., picker_w, 35.), "choose_list");
        area.spacing_mut().interact_size.y = 34.;
        area.spacing_mut().item_spacing.y = 4.;
        area.visuals_mut().selection.bg_fill = self.tint();
        let current = match self.page {
            Page::List(i) => self.library.lists[i].name.clone(),
            Page::Queue => tr(msg::QUEUE).into(),
            Page::Files => tr(msg::MY_FILES).into(),
            _ => format!("♥  {}  ·  {}", tr(msg::FAVORITES), self.library.liked.len()),
        };
        let mut selected = self.page;
        ComboBox::from_id_salt("library")
            .width(picker_w)
            .truncate()
            .height(258.)
            .selected_text(current)
            .show_ui(&mut area, |ui| {
                ui.set_width(picker_w - 16.);
                ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                for (page, name) in [
                    (Page::Liked, msg::FAVORITES),
                    (Page::Queue, msg::QUEUE),
                    (Page::Files, msg::MY_FILES),
                ] {
                    ui.selectable_value(
                        &mut selected,
                        page,
                        format!(
                            "{}  ·  {}",
                            tr(name),
                            match page {
                                Page::Liked => self.library.liked.len(),
                                Page::Queue => self.queue.len(),
                                _ => self.library.files.len(),
                            }
                        ),
                    );
                }
                if !self.library.lists.is_empty() {
                    ui.separator();
                }
                for (i, l) in self.library.lists.iter().enumerate() {
                    ui.selectable_value(
                        &mut selected,
                        Page::List(i),
                        format!("{}  ·  {}", l.name, l.tracks.len()),
                    );
                }
            });
        if selected != self.page {
            self.go(selected);
        }
        if let Page::List(i) = self.page {
            if tool(
                ui,
                pos2(r.right() - 84., y),
                "\u{e70f}",
                msg::RENAME,
                muted(ui),
            ) {
                self.name = self.library.lists[i].name.clone();
                self.dialog = Some(Dialog::Rename(i))
            }
            if tool(
                ui,
                pos2(r.right() - 50., y),
                "\u{e74d}",
                msg::DELETE_PLAYLIST,
                muted(ui),
            ) {
                self.dialog = Some(Dialog::Delete(i))
            }
        } else if tool(
            ui,
            pos2(r.right() - 50., y),
            "\u{e8b7}",
            msg::OPEN_FILES,
            muted(ui),
        ) {
            self.file_dialog()
        }
        if tool(ui, pos2(r.right() - 16., y), PLUS, msg::NEW_PLAYLIST, a) {
            self.name.clear();
            self.dialog = Some(Dialog::Create(None))
        }
    }

    fn shuffle_button(&mut self, ui: &mut Ui, button: Rect) {
        let a = self.accent();
        let play = hit(ui, button).on_hover_text(tr(msg::SHUFFLE_PLAY));
        fill(ui, button, 17, if play.hovered() { fg(ui) } else { a });
        let p = button.center() - vec2(13., 0.);
        ui.painter().add(Shape::convex_polygon(
            vec![p + vec2(-4., -7.), p + vec2(7., 0.), p + vec2(-4., 7.)],
            bg(ui),
            Stroke::NONE,
        ));
        // Draw the crossed arrows explicitly: the Linux icon fallback is ⇆.
        let c = button.center() + vec2(11., 0.);
        let stroke = Stroke::new(1.9_f32, bg(ui));
        for sign in [-1_f32, 1.] {
            let point = |dx, dy: f32| c + vec2(dx, sign * dy);
            ui.painter().add(Shape::line(
                vec![
                    point(-10., -6.),
                    point(-6., -6.),
                    point(4., 6.),
                    point(10., 6.),
                ],
                stroke,
            ));
            ui.painter().add(Shape::line(
                vec![point(7., 3.), point(10., 6.), point(7., 9.)],
                stroke,
            ));
        }
        if play.clicked() {
            self.shuffle_play()
        }
    }

    fn library_actions(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let a = self.accent();
        let end = r.right_center() - vec2(16., 0.);
        if self.library_view.filtering() {
            if tool(ui, end, CLOSE, msg::CLOSE_FILTER, muted(ui)) {
                self.library_view.close_filter();
                return false;
            }
            let field = rect(r.left(), r.top(), r.width() - 38., r.height());
            return self.filter_field(ui, field);
        }
        if tool(ui, end, SEARCH, msg::FILTER_LIST, a) {
            self.library_view.open_filter();
            ui.ctx().request_repaint();
        }
        let half = (r.width() - 46.) / 2.;
        if pill(ui, rect(r.left(), r.top(), half, 32.), tr(msg::IMPORT), a) {
            self.dialog = Some(Dialog::Import)
        }
        let cache_rect = rect(r.left() + half + 8., r.top(), half, 32.);
        if let Some(job) = &mut self.cache {
            let finished = job.finished;
            let text = if finished {
                tr(msg::CACHE_ERRORS).to_owned()
            } else if job.cancel {
                tr(msg::STOPPING).to_owned()
            } else {
                format!("{} / {}  ×", job.total - job.pending.len(), job.total)
            };
            if pill(ui, cache_rect, &text, a) {
                if finished {
                    self.dialog = Some(Dialog::CacheReport)
                } else {
                    job.cancel = true
                }
            }
        } else if pill(ui, cache_rect, tr(msg::CACHE_ALL), a) {
            self.cache_tracks();
        }
        false
    }
}
