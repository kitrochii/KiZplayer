use super::*;

enum RowAction {
    Play,
    Restore,
    Replace,
    AddToList,
    Enqueue,
    ToggleLike,
    Remove,
}

impl App {
    pub(super) fn track_rows(&mut self, ui: &mut Ui, r: Rect, reset_scroll: bool) {
        let tracks = self.tracks();
        let indices = self.filtered_rows();
        let count = indices.map_or(tracks.len(), <[usize]>::len);
        let mut list = child(ui, r, "results");
        list.spacing_mut().item_spacing.y = 0.;
        if count == 0 {
            let msg = match self.page {
                Page::Search if self.searching => msg::SEARCH_PROGRESS,
                Page::Search | Page::Home => msg::NO_RESULTS,
                _ if indices.is_some() => msg::NO_RESULTS,
                _ => msg::EMPTY_LIST,
            };
            center(&list, list.max_rect().center(), msg, 14., muted(ui));
            return;
        }
        let mut action = None;
        let mut covers = Vec::new();
        let search = (self.page == Page::Search).then_some(self.search_id);
        let mut scroll =
            ScrollArea::vertical().id_salt(("results", self.page, search, indices.is_some()));
        if reset_scroll && indices.is_some() {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(&mut list, 51., count, |ui, range| {
            for row in range {
                let i = indices.map_or(row, |map| map[row]);
                let original = &tracks[i];
                let t = self.library.selected(original);
                let (area, _) = ui.allocate_exact_size(vec2(r.width() - 5., 51.), Sense::hover());
                if let Some(command) = self.track_row(ui, area, i, original, t) {
                    action = Some((i, command));
                }
                let thumb = rect(area.left() + 6., area.center().y - 17., 34., 34.);
                if self.thumb(ui, t, thumb) {
                    covers.push(t.clone());
                }
            }
        });
        for t in covers {
            self.request_cover(&t);
        }
        if let Some((i, command)) = action {
            self.apply_row_action(i, command);
        }
    }

    fn track_row(
        &self,
        ui: &mut Ui,
        row: Rect,
        i: usize,
        original: &Track,
        t: &Track,
    ) -> Option<RowAction> {
        let on = self.current.same(t);
        let x = row.left();
        let cy = row.center().y;
        let removable = matches!(self.page, Page::List(_) | Page::Queue | Page::Files);
        let main = rect(
            row.left(),
            cy - 23.,
            row.width() - if removable { 65. } else { 34. },
            46.,
        );
        let button = ui
            .interact(main, ui.id().with(("play", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if on || button.hovered() {
            fill(ui, main, 10, if on { self.tint() } else { soft(ui) })
        }
        label(
            ui,
            pos2(x + 50., cy - 9.),
            main.width() - 105.,
            &t.title,
            13.4,
            true,
            fg(ui),
        );
        label(
            ui,
            pos2(x + 50., cy + 9.),
            main.width() - 104.,
            &format!("{} · {}", t.artist, tr(t.origin())),
            11.7,
            false,
            muted(ui),
        );
        if t.duration > 0 {
            center(
                ui,
                pos2(main.right() - 26., cy),
                &clock(t.duration as f64),
                11.4,
                muted(ui),
            )
        }
        let mut action = button.clicked().then_some(RowAction::Play);
        button.context_menu(|ui| {
            if let Some(choice) = self.row_menu(ui, original, t) {
                action = Some(choice);
                ui.close_menu();
            }
        });
        let p = pos2(row.right() - 14., cy);
        let heart = if removable { p - vec2(31., 0.) } else { p };
        if self.heart(ui, heart, original) {
            action = Some(RowAction::ToggleLike);
        }
        if removable && tool(ui, p, CLOSE, msg::REMOVE_FROM_LIST, muted(ui)) {
            action = Some(RowAction::Remove);
        }
        action
    }

    fn row_menu(&self, ui: &mut Ui, original: &Track, t: &Track) -> Option<RowAction> {
        if !t.same(original) && ui.button(tr(msg::RESTORE_ORIGINAL)).clicked() {
            return Some(RowAction::Restore);
        }
        if matches!(self.page, Page::List(_) | Page::Queue | Page::Liked)
            && ui.button(tr(msg::REPLACE_TRACK_MENU)).clicked()
        {
            return Some(RowAction::Replace);
        }
        if ui.button(tr(msg::ADD_TO_PLAYLIST_MENU)).clicked() {
            return Some(RowAction::AddToList);
        }
        if ui.button(tr(msg::ENQUEUE)).clicked() {
            return Some(RowAction::Enqueue);
        }
        let label = if self.liked(original) {
            msg::UNLIKE
        } else {
            msg::LIKE
        };
        ui.button(tr(label))
            .clicked()
            .then_some(RowAction::ToggleLike)
    }

    fn apply_row_action(&mut self, i: usize, action: RowAction) {
        let original = &self.tracks()[i];
        match action {
            RowAction::Play => {
                let selected = self.library.selected(original).clone();
                self.select_row(i);
                if self.current.same(&selected) && self.deck.active() {
                    self.toggle();
                } else {
                    self.start_exact(selected);
                }
            }
            RowAction::Restore => {
                let key = original.key();
                let restart = self.original().same(original).then(|| original.clone());
                self.library.replacements.remove(&key);
                self.library.local_choices.remove(&key);
                if let Some(track) = restart {
                    self.start_exact(track);
                }
                self.save_choice();
            }
            RowAction::Replace => {
                let source = if self.original().same(original) {
                    self.replacement_query()
                } else {
                    original
                };
                self.dialog = Some(replace::Picker::track(self.page, i, source, &self.ctx));
            }
            RowAction::AddToList => self.dialog = Some(Dialog::Add(original.clone())),
            RowAction::Enqueue => self.enqueue(original.clone()),
            RowAction::ToggleLike => self.like(original.clone()),
            RowAction::Remove => self.remove_row(i),
        }
    }

    fn remove_row(&mut self, i: usize) {
        match self.page {
            Page::List(n) => {
                self.library.lists[n].tracks.remove(i);
            }
            Page::Queue => {
                self.queue.remove(i);
                self.reset_shuffle();
                self.cursor = self.cursor.and_then(|j| {
                    if j == i {
                        None
                    } else if j > i {
                        Some(j - 1)
                    } else {
                        Some(j)
                    }
                });
            }
            Page::Files => {
                self.library.files.remove(i);
            }
            _ => return,
        }
        self.dirty();
    }
}
