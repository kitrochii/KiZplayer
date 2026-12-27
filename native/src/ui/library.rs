use super::*;
use std::cell::OnceCell;
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct LibraryView {
    liked: OnceCell<HashSet<String>>,
    filter: Option<Filter>,
}

impl LibraryView {
    pub fn invalidate(&mut self) {
        self.liked.take();
        if let Some(filter) = &mut self.filter {
            filter.invalidate();
        }
    }

    pub fn liked(&self, library: &Library, track: &Track) -> bool {
        if library.liked.is_empty() {
            return false;
        }
        let keys = self.liked.get_or_init(|| {
            let mut keys = HashSet::with_capacity(library.liked.len());
            for original in &library.liked {
                keys.insert(original.key());
                let selected = library.selected(original);
                if !selected.same(original) {
                    keys.insert(selected.key());
                }
            }
            keys
        });
        keys.contains(&track.key())
    }

    fn open_filter(&mut self) {
        self.filter.get_or_insert_with(Filter::default).focus = true;
    }

    pub fn close_filter(&mut self) {
        self.filter = None;
    }
}

#[derive(Default)]
struct Filter {
    query: String,
    focus: bool,
    index: OnceCell<Vec<String>>,
    matches: OnceCell<Vec<usize>>,
}

impl Filter {
    fn refresh(&mut self, total: usize, query_changed: bool) {
        if self.index.get().is_some_and(|rows| rows.len() != total) {
            self.invalidate();
        } else if query_changed {
            self.matches.take();
        }
    }

    fn invalidate(&mut self) {
        self.index.take();
        self.matches.take();
    }

    fn rows(&self, library: &Library, tracks: &[Track]) -> Option<&[usize]> {
        let query = self.query.trim();
        if query.is_empty() {
            return None;
        }
        let index = self.index.get_or_init(|| {
            tracks
                .iter()
                .map(|original| {
                    let t = library.selected(original);
                    let mut text = format!("{} {}", t.artist, t.title);
                    if !t.same(original) {
                        text.push(' ');
                        text.push_str(&original.artist);
                        text.push(' ');
                        text.push_str(&original.title);
                    }
                    text.to_lowercase()
                })
                .collect()
        });
        Some(self.matches.get_or_init(|| {
            let query = query.to_lowercase();
            let terms: Vec<_> = query.split_whitespace().collect();
            index
                .iter()
                .enumerate()
                .filter_map(|(i, text)| terms.iter().all(|word| text.contains(word)).then_some(i))
                .collect()
        }))
    }
}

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
    pub(super) fn library_shortcuts(&mut self, ctx: &Context) {
        if matches!(self.page, Page::Home | Page::Search) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::F)) {
            self.library_view.open_filter();
        }
        if self.library_view.filter.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.library_view.close_filter();
        }
    }

    pub(super) fn browser(&mut self, ui: &mut Ui, r: Rect) {
        let tab = usize::from(!matches!(self.page, Page::Home | Page::Search));
        if let Some(i) = tabs(
            ui,
            rect(r.left(), r.top(), r.width(), 36.),
            &["Поиск", "Плейлисты"],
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
                    RichText::new(tr("Трек или ссылка…"))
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
                tr("Ищем музыку…")
            } else if self.page == Page::Search && !self.results.is_empty() {
                count = format!("{}: {}", tr("Найдено"), self.results.len());
                &count
            } else {
                tr("Лайк → Плейлисты → Избранное")
            },
            11.7,
            false,
            muted(ui),
        );
        if tool(
            ui,
            pos2(r.right() - 16., y + 36.),
            "\u{e838}",
            "Открыть аудиофайлы · Ctrl+O",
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
            Page::Queue => tr("Очередь").into(),
            Page::Files => tr("Мои файлы").into(),
            _ => format!("♥  {}  ·  {}", tr("Избранное"), self.library.liked.len()),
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
                    (Page::Liked, "Избранное"),
                    (Page::Queue, "Очередь"),
                    (Page::Files, "Мои файлы"),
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
                "Переименовать",
                muted(ui),
            ) {
                self.name = self.library.lists[i].name.clone();
                self.dialog = Some(Dialog::Rename(i))
            }
            if tool(
                ui,
                pos2(r.right() - 50., y),
                "\u{e74d}",
                "Удалить плейлист",
                muted(ui),
            ) {
                self.dialog = Some(Dialog::Delete(i))
            }
        } else if tool(
            ui,
            pos2(r.right() - 50., y),
            "\u{e8b7}",
            "Открыть файлы",
            muted(ui),
        ) {
            self.file_dialog()
        }
        if tool(ui, pos2(r.right() - 16., y), PLUS, "Новый плейлист", a) {
            self.name.clear();
            self.dialog = Some(Dialog::Create(None))
        }
    }

    fn shuffle_button(&mut self, ui: &mut Ui, button: Rect) {
        let a = self.accent();
        let play = hit(ui, button).on_hover_text(tr("Слушать вперемешку"));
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
        if self.library_view.filter.is_some() {
            if tool(ui, end, CLOSE, "Закрыть фильтр · Esc", muted(ui)) {
                self.library_view.close_filter();
                return false;
            }
            let field = rect(r.left(), r.top(), r.width() - 38., r.height());
            return self.filter_field(ui, field);
        }
        if tool(ui, end, SEARCH, "Фильтр по списку · Ctrl+Shift+F", a) {
            self.library_view.open_filter();
            ui.ctx().request_repaint();
        }
        let half = (r.width() - 46.) / 2.;
        if pill(
            ui,
            rect(r.left(), r.top(), half, 32.),
            tr("Импорт по ссылке"),
            a,
        ) {
            self.dialog = Some(Dialog::Import)
        }
        let cache_rect = rect(r.left() + half + 8., r.top(), half, 32.);
        if let Some(job) = &mut self.cache {
            let finished = job.finished;
            let text = if finished {
                tr("Ошибки загрузки").to_owned()
            } else if job.cancel {
                tr("Остановка…").to_owned()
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
        } else if pill(ui, cache_rect, tr("Кэшировать всё"), a) {
            self.cache_tracks(self.tracks().to_vec());
        }
        false
    }

    fn filter_field(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let total = self.tracks().len();
        let filter = self.library_view.filter.as_mut().unwrap();
        fill(ui, r, 16, soft(ui));
        icon(ui, r.left_center() + vec2(17., 0.), SEARCH, 13., muted(ui));
        let input = ui.put(
            rect(r.left() + 33., r.top() + 4., r.width() - 138., 24.),
            TextEdit::singleline(&mut filter.query)
                .id_salt("library-filter")
                .font(face(13., false))
                .text_color(fg(ui))
                .hint_text(
                    RichText::new(tr("Трек или исполнитель…"))
                        .color(muted(ui))
                        .size(12.),
                )
                .margin(vec2(0., 3.))
                .frame(false),
        );
        if filter.focus {
            input.request_focus();
            filter.focus = false;
        }
        filter.refresh(total, input.changed());
        let visible = self.filtered_rows().map_or(total, <[usize]>::len);
        ui.painter().text(
            r.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            format!("{visible} / {total}"),
            face(11.5, false),
            muted(ui),
        );
        input.changed()
    }

    fn filtered_rows(&self) -> Option<&[usize]> {
        self.library_view
            .filter
            .as_ref()?
            .rows(&self.library, self.tracks())
    }

    fn track_rows(&mut self, ui: &mut Ui, r: Rect, reset_scroll: bool) {
        let tracks = self.tracks();
        let indices = self.filtered_rows();
        let count = indices.map_or(tracks.len(), <[usize]>::len);
        let mut list = child(ui, r, "results");
        list.spacing_mut().item_spacing.y = 0.;
        if count == 0 {
            let msg = match self.page {
                Page::Search if self.searching => "Поиск…",
                Page::Search | Page::Home => "Ничего не найдено",
                _ if indices.is_some() => "Ничего не найдено",
                _ => "Список пуст",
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
        if removable && tool(ui, p, CLOSE, "Убрать из списка", muted(ui)) {
            action = Some(RowAction::Remove);
        }
        action
    }

    fn row_menu(&self, ui: &mut Ui, original: &Track, t: &Track) -> Option<RowAction> {
        if !t.same(original) && ui.button(tr("Вернуть оригинал")).clicked() {
            return Some(RowAction::Restore);
        }
        if matches!(self.page, Page::List(_) | Page::Queue | Page::Liked)
            && ui.button(tr("Заменить трек…")).clicked()
        {
            return Some(RowAction::Replace);
        }
        if ui.button(tr("В плейлист…")).clicked() {
            return Some(RowAction::AddToList);
        }
        if ui.button(tr("В очередь")).clicked() {
            return Some(RowAction::Enqueue);
        }
        let label = if self.liked(original) {
            "Убрать из избранного"
        } else {
            "В избранное"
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
            RowAction::Enqueue => self.queue.push(original.clone()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, artist: &str, title: &str) -> Track {
        Track {
            source: "sp".into(),
            id: id.into(),
            artist: artist.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn filter_preserves_indices_and_duplicates() {
        let library = Library::default();
        let other = track("other", "Зима", "Туман");
        let song = track("song", "Группа Снег", "Синий туман");
        let tracks = [other.clone(), song.clone(), other, song];
        let mut filter = Filter::default();
        assert_eq!(filter.rows(&library, &tracks), None);
        filter.query = "  тУМАН    снег  ".into();
        let rows = filter.rows(&library, &tracks).unwrap();
        assert_eq!(rows, [1, 3]);
        assert!(std::ptr::eq(rows, filter.rows(&library, &tracks).unwrap()));
        filter.query = "несуществующий".into();
        filter.refresh(tracks.len(), true);
        assert_eq!(filter.rows(&library, &tracks), Some([].as_slice()));
        filter.query = "   ".into();
        assert_eq!(filter.rows(&library, &tracks), None);
    }

    #[test]
    fn filter_tracks_appends_removals_and_reset() {
        let library = Library::default();
        let song = track("1", "World", "Morning");
        let mut queue = vec![track("2", "Test", "Winter"), song.clone()];
        let mut view = LibraryView::default();
        view.open_filter();
        let filter = view.filter.as_mut().unwrap();
        filter.query = "morning".into();
        assert_eq!(filter.rows(&library, &queue), Some([1].as_slice()));
        queue.push(song);
        filter.refresh(queue.len(), false);
        assert_eq!(filter.rows(&library, &queue), Some([1, 2].as_slice()));
        queue.remove(0);
        filter.refresh(queue.len(), false);
        assert_eq!(filter.rows(&library, &queue), Some([0, 1].as_slice()));
        view.close_filter();
        view.open_filter();
        assert_eq!(view.filter.as_ref().unwrap().rows(&library, &queue), None);
    }

    #[test]
    fn filter_and_favorites_follow_replacements_and_sync() {
        let original = track("a", "Amélie", "Весна");
        let first = track("b", "Солнечная", "Live");
        let next = Track {
            source: "file".into(),
            ..track("c", "Утро", "Acoustic")
        };
        let mut library = Library::default();
        library.liked.push(original.clone());
        library.remember(&original, first.clone());
        let mut view = LibraryView::default();
        view.open_filter();
        view.filter.as_mut().unwrap().query = "amÉlie live".into();
        assert!(view.liked(&library, &first));
        assert!(view.liked(&library, &original));
        assert!(!view.liked(&library, &next));
        assert_eq!(
            view.filter.as_ref().unwrap().rows(&library, &library.liked),
            Some([0].as_slice())
        );
        library.remember(&original, next.clone());
        view.invalidate();
        assert!(view.liked(&library, &next));
        assert!(!view.liked(&library, &first));
        assert_eq!(
            view.filter.as_ref().unwrap().rows(&library, &library.liked),
            Some([].as_slice())
        );
        library.liked = vec![first.clone()];
        view.invalidate();
        assert!(view.liked(&library, &first));
        assert!(!view.liked(&library, &next));
        assert!(!view.liked(&library, &original));
        view.close_filter();
        assert!(view.filter.is_none());
    }
}
