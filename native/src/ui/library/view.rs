use super::*;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct LibraryView {
    liked: OnceCell<HashMap<String, HashSet<String>>>,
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
            let mut keys = HashMap::<String, HashSet<String>>::new();
            let mut add = |t: &Track| {
                if let Some(ids) = keys.get_mut(&t.source) {
                    ids.insert(t.id.clone());
                } else {
                    keys.insert(t.source.clone(), HashSet::from([t.id.clone()]));
                }
            };
            for original in &library.liked {
                add(original);
                let selected = library.selected(original);
                if !selected.same(original) {
                    add(selected);
                }
            }
            keys
        });
        keys.get(&track.source)
            .is_some_and(|ids| ids.contains(&track.id))
    }

    pub(super) fn filtering(&self) -> bool {
        self.filter.is_some()
    }

    pub(super) fn open_filter(&mut self) {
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
                    let mut text = format!("{} {}", t.display_artist(), t.title);
                    if !t.same(original) {
                        text.push(' ');
                        text.push_str(original.display_artist());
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

impl App {
    pub(in crate::ui) fn library_shortcuts(&mut self, ctx: &Context) {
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

    pub(super) fn filter_field(&mut self, ui: &mut Ui, r: Rect) -> bool {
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
                    RichText::new(tr(msg::FILTER_HINT))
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

    pub(super) fn filtered_rows(&self) -> Option<&[usize]> {
        self.library_view
            .filter
            .as_ref()?
            .rows(&self.library, self.tracks())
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
    fn favorites_keep_matching_ids_in_different_catalogs_separate() {
        let first = track("123", "A", "B");
        let second = Track {
            source: "sc".into(),
            ..first.clone()
        };
        let library = Library {
            liked: vec![first.clone()],
            ..Library::default()
        };
        let view = LibraryView::default();
        assert!(view.liked(&library, &first));
        assert!(!view.liked(&library, &second));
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
