use super::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const CACHE_LIMIT: usize = 250;

enum Entries {
    Tracks(Vec<Track>),
    Files(Vec<usize>),
}

pub(super) struct Results {
    entries: Entries,
    details: HashMap<usize, Details>,
}

impl Default for Results {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Results {
    pub(super) fn new(tracks: Vec<Track>) -> Self {
        Self {
            entries: Entries::Tracks(tracks),
            details: HashMap::new(),
        }
    }

    pub(super) fn files(files: &[Track]) -> Self {
        let indices = files
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.source == "file").then_some(i))
            .collect();
        Self {
            entries: Entries::Files(indices),
            details: HashMap::new(),
        }
    }

    pub(super) fn cached(library: &Library, queue: &[Track]) -> Self {
        let mut seen = HashSet::new();
        let candidates = library
            .recent
            .iter()
            .chain(&library.liked)
            .chain(queue)
            .filter(|&t| {
                matches!(t.source.as_str(), "yt" | "sc" | "bc" | "au" | "it" | "dz")
                    && seen.insert((&t.source, &t.id))
            })
            .take(CACHE_LIMIT);
        let mut tracks = Vec::new();
        let mut details = HashMap::new();
        for t in candidates {
            if let Some(path) = t.preview_file() {
                details.insert(tracks.len(), Details::new(t, Some(path)));
                tracks.push(t.clone());
            }
        }
        Self {
            entries: Entries::Tracks(tracks),
            details,
        }
    }

    pub(super) fn len(&self) -> usize {
        match &self.entries {
            Entries::Tracks(tracks) => tracks.len(),
            Entries::Files(indices) => indices.len(),
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut App,
        status: &mut String,
    ) -> Option<Track> {
        let accent = app.accent();
        let mut picked = None;
        ScrollArea::vertical()
            .min_scrolled_height(240.)
            .max_height(260.)
            .id_salt("replacement")
            .show_rows(ui, 43., self.len(), |ui, range| {
                for i in range {
                    let t = match &self.entries {
                        Entries::Tracks(tracks) => &tracks[i],
                        Entries::Files(indices) => {
                            let Some(file) = app.library.files.get(indices[i]) else {
                                continue;
                            };
                            file
                        }
                    };
                    let details = self
                        .details
                        .entry(i)
                        .or_insert_with(|| Details::new(t, t.preview_file()));
                    let (r, _) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 5., 43.), Sense::hover());
                    if details.draw_track(ui, r, t, accent) {
                        picked = Some(t.clone());
                    }
                    details.preview.button(
                        ui,
                        r.right_center() - vec2(22., 0.),
                        app,
                        accent,
                        status,
                    );
                }
            });
        picked
    }
}

struct Details {
    source: usize,
    duration: String,
    preview: Preview,
}

impl Details {
    fn new(t: &Track, path: Option<PathBuf>) -> Self {
        let source = SOURCES
            .iter()
            .position(|name| t.origin().starts_with(name))
            .unwrap_or(ALL);
        let preview = if let Some(path) = path {
            Preview::Local { key: t.key(), path }
        } else if let Some(url) = t.link() {
            Preview::Link(url)
        } else {
            Preview::Unavailable
        };
        Self {
            source,
            duration: clock(t.duration as f64),
            preview,
        }
    }

    fn draw_track(&self, ui: &mut Ui, r: Rect, t: &Track, accent: C) -> bool {
        let mut row = r;
        row.max.x -= 43.;
        let b = hit(ui, row);
        fill(ui, r, 12, if b.hovered() { hover(ui) } else { soft(ui) });
        if t.source == "file" {
            icon(ui, r.left_center() + vec2(20., 0.), MUSIC, 18., accent);
        } else {
            symbols::service(
                ui,
                r.left_center() + vec2(20., 0.),
                18.,
                self.source,
                accent,
            );
        }
        label(
            ui,
            r.left_center() + vec2(39., -9.),
            row.width() - 109.,
            &t.title,
            13.,
            true,
            fg(ui),
        );
        label(
            ui,
            r.left_center() + vec2(39., 9.),
            row.width() - 109.,
            t.display_artist(),
            12.,
            false,
            muted(ui),
        );
        center(
            ui,
            row.right_center() - vec2(36., 0.),
            &self.duration,
            12.,
            muted(ui),
        );

        b.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tr(t.origin()))
            .clicked()
    }
}

enum Preview {
    Local { key: String, path: PathBuf },
    Link(String),
    Unavailable,
}

impl Preview {
    fn button(&self, ui: &mut Ui, p: Pos2, app: &mut App, accent: C, status: &mut String) {
        let button = hit(ui, at(p, 38., 38.));
        let active =
            matches!(self, Self::Local { key, .. } if app.deck.preview_key() == Some(key.as_str()));
        let color = if active || button.hovered() {
            accent
        } else {
            muted(ui)
        };
        match self {
            Self::Local { key, path } => {
                if active {
                    fill(ui, at(p, 12., 12.), 2, color);
                } else {
                    ui.painter().add(Shape::convex_polygon(
                        vec![p + vec2(-5., -7.), p + vec2(7., 0.), p + vec2(-5., 7.)],
                        color,
                        Stroke::NONE,
                    ));
                }
                let hint = if active { msg::STOP } else { msg::PREVIEW_15S };
                if !button.on_hover_text(tr(hint)).clicked() {
                    return;
                }
                if active {
                    app.deck.end_preview();
                } else if app.busy || app.deck.tab.as_ref().is_some_and(|tab| tab.playing) {
                    *status = msg::WAIT_FOR_DOWNLOAD.into();
                } else if let Err(message) = app.deck.preview(key.clone(), path, app.library.volume)
                {
                    *status = message;
                } else {
                    status.clear();
                }
            }
            Self::Link(url) => {
                icon(ui, p, "\u{e740}", 16., color);
                if button.on_hover_text(tr(msg::OPEN_TRACK)).clicked() {
                    app.deck.end_preview();
                    ui.ctx().open_url(OpenUrl::new_tab(url.clone()));
                }
            }
            Self::Unavailable => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_results_keep_only_original_file_indices() {
        let files = [
            Track::demo(),
            Track::local("a.mp3".into()),
            Track::demo(),
            Track::local("b.mp3".into()),
        ];
        let rows = Results::files(&files);
        assert_eq!(rows.len(), 2);
        assert!(matches!(rows.entries, Entries::Files(indices) if indices == [1, 3]));
        assert!(rows.details.is_empty());
    }

    #[test]
    fn available_audio_takes_precedence_over_the_web_link() {
        let track = Track {
            source: "yt".into(),
            id: "example".into(),
            ..Default::default()
        };
        let row = Details::new(&track, Some("local.m4a".into()));
        assert!(matches!(row.preview, Preview::Local { key, .. } if key == track.key()));
        assert!(
            matches!(Details::new(&track, None).preview, Preview::Link(url) if Some(&url) == track.link().as_ref())
        );
        assert!(matches!(
            Details::new(&Track::demo(), None).preview,
            Preview::Unavailable
        ));
    }
}
