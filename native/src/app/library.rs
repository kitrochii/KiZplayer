use super::{App, Event, Page};
use crate::{
    catalog::{self, suggestions, Track, ALL, AUDIO_EXTENSIONS},
    lang::{msg, tr},
};
use std::{collections::HashMap, path::PathBuf};

impl App {
    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.library_view.close_filter();
        }
        self.narrow_cover = false;
        self.solo = false;
        self.page = page;
        self.studio = false;
        self.focus_search = page == Page::Search
    }
    pub fn tracks(&self) -> &[Track] {
        match self.page {
            Page::Home => self.home.get_or_init(|| {
                let mut tracks = self.library.recent.clone();
                for t in suggestions() {
                    if !tracks.iter().any(|x| x.same(&t)) {
                        tracks.push(t)
                    }
                }
                tracks
            }),
            Page::Search => &self.results,
            Page::Liked => &self.library.liked,
            Page::Files => &self.library.files,
            Page::Queue => &self.queue,
            Page::List(i) => self
                .library
                .lists
                .get(i)
                .map(|p| p.tracks.as_slice())
                .unwrap_or_default(),
        }
    }
    pub fn search(&mut self) {
        let q = self.query.trim().to_string();
        self.go(Page::Search);
        self.focus_search = false;
        self.search_id += 1;
        let id = self.search_id;
        self.results.clear();
        self.searching = !q.is_empty();
        if q.is_empty() {
            return;
        }
        let source = self.library.source;
        let fallback = self.library.fallback;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.job(move || {
            let early = |rows| {
                let _ = tx.send(Event::EarlyResults(id, rows));
                ctx.request_repaint();
            };
            let text = !q.contains("://") && !q.starts_with("spotify:");
            if source == ALL && text {
                return Event::Results(id, catalog::combined(&q, "", early));
            }
            let result = catalog::search(&q, source);
            if fallback
                && matches!(source, 0 | 2 | 5)
                && result.as_ref().map_or(true, |v| v.is_empty())
                && text
            {
                let exclude = match source {
                    0 => "yt",
                    2 => "sc",
                    _ => "bc",
                };
                let other = catalog::combined(&q, exclude, early);
                if other.as_ref().is_ok_and(|v| !v.is_empty()) || result.is_ok() {
                    return Event::Results(id, other);
                }
            }
            Event::Results(id, result)
        });
    }
    pub fn liked(&self, t: &Track) -> bool {
        self.library_view.liked(&self.library, t)
    }
    pub fn like(&mut self, t: Track) {
        if self.liked(&t) {
            let mut liked = std::mem::take(&mut self.library.liked);
            liked.retain(|x| !x.same(&t) && !self.library.selected(x).same(&t));
            self.library.liked = liked;
        } else {
            self.library.liked.insert(0, t)
        }
        self.library_view.invalidate();
        self.dirty()
    }
    pub fn files(&mut self, paths: Vec<PathBuf>) {
        if let Some(index) = append_files(&mut self.library.files, &paths) {
            self.go(Page::Files);
            self.start_list(index);
            self.dirty()
        }
    }
    pub fn file_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(tr(msg::MUSIC), AUDIO_EXTENSIONS)
            .pick_files()
        {
            self.files(paths)
        }
    }
}

fn append_files(files: &mut Vec<Track>, paths: &[PathBuf]) -> Option<usize> {
    use std::borrow::Cow;
    let mut known: HashMap<_, _> = files
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, t)| t.source == "file")
        .map(|(index, t)| (Cow::Borrowed(t.id.as_str()), index))
        .collect();
    let mut added = Vec::new();
    let mut first = None;
    for path in paths {
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        if !AUDIO_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            continue;
        }
        let index = *known.entry(path.to_string_lossy()).or_insert_with(|| {
            let index = files.len() + added.len();
            added.push(Track::local(path.clone()));
            index
        });
        first.get_or_insert(index);
    }
    if let Some(index) = first.filter(|&i| i < files.len()) {
        files[index].image = Track::local_image(files[index].id.as_ref());
    }
    files.extend(added);
    first
}

#[test]
fn append_files_keeps_order_and_can_replay_an_existing_file() {
    let first = PathBuf::from("one.Mp3");
    let second = PathBuf::from("two.flac");
    let mut files = vec![Track::local(first.clone())];
    let input = [PathBuf::from("notes.txt"), first, second.clone(), second];
    assert_eq!(append_files(&mut files, &input), Some(0));
    assert_eq!(files.len(), 2);
    assert_eq!(files[1].id, "two.flac");
    assert!(append_files(&mut files, &input[..1]).is_none());
    assert_eq!(append_files(&mut files, &input[2..]), Some(1));
    assert_eq!(append_files(&mut files, &["three.ogg".into()]), Some(2));
    assert_eq!(files.len(), 3);
}

#[test]
fn replay_finds_a_new_cover_without_overwriting_local_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("one.mp3")];
    let mut files = vec![];
    assert_eq!(append_files(&mut files, &paths), Some(0));
    files[0].title = "Title".into();
    let cover = paths[0].with_extension("jpg");
    std::fs::write(&cover, b"cover").unwrap();
    assert_eq!(append_files(&mut files, &paths), Some(0));
    assert_eq!(files[0].image, cover.to_string_lossy());
    assert_eq!(files[0].title, "Title");
}
