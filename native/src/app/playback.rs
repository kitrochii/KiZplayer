use super::{App, Event};
use crate::{
    catalog::{self, Track},
    lang::msg,
};

impl App {
    fn queue_track(&self) -> Option<&Track> {
        self.cursor.and_then(|i| self.queue.get(i))
    }
    pub(super) fn selected_queue_track(&self) -> Option<&Track> {
        self.queue_track().map(|t| self.library.selected(t))
    }
    pub fn original(&self) -> &Track {
        self.queue_track()
            .filter(|t| self.library.selected(t).same(&self.current))
            .unwrap_or(&self.current)
    }
    pub fn replacement_query(&self) -> &Track {
        self.replacement_seed
            .as_ref()
            .unwrap_or_else(|| self.original())
    }
    pub fn start_replacement(&mut self, track: Track, source: Track) {
        let seed = self.replacement_seed.take().unwrap_or(source);
        self.start_exact(track);
        self.replacement_seed = Some(seed);
    }
    fn begin_loading(&mut self) {
        self.deck.stop();
        self.audio_id += 1;
        self.busy = true;
        self.error.clear();
    }
    pub fn start_exact(&mut self, t: Track) {
        if !self.current.same(&t) {
            self.replacement_seed = None;
        }
        self.idle_since = None;
        self.automatic = false;
        self.skipped = 0;
        self.resume = 0.;
        self.begin_loading();
        let id = self.audio_id;
        self.current = t.clone();
        self.deck.duration = t.duration as f64;
        self.request_current_cover();
        self.load_lyrics();
        let quality = self.library.quality;
        let recording = self.library.recording(&t);
        let prepared = self.take_preload(&t, &recording);
        self.job(move || {
            let result = prepared
                .and_then(|job| job.join().ok()?.ok())
                .filter(|path| path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
                .map(Ok)
                .unwrap_or_else(|| catalog::download(&t, quality, &recording));
            Event::Audio(id, result)
        })
    }
    pub fn playing(&self) -> bool {
        if let Some(tab) = &self.deck.tab {
            return tab.playing;
        }
        self.deck
            .sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty())
    }
    pub fn pos(&self) -> f64 {
        if let Some(tab) = &self.deck.tab {
            return tab.pos;
        }
        self.deck
            .sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f64())
            .unwrap_or(self.resume)
    }
    pub fn toggle(&mut self) {
        if self.deck.preview_key().is_some() {
            self.deck.end_preview();
            return;
        }
        if self.busy {
            self.deck.tab = None;
            self.audio_id += 1;
            self.busy = false;
            return;
        }
        if let Some(tab) = &mut self.deck.tab {
            tab.toggle();
        } else if let Some(s) = &self.deck.sink {
            if s.is_paused() {
                s.play()
            } else {
                s.pause()
            }
        } else {
            let selected = self.selected_queue_track().unwrap_or(&self.current).clone();
            let resume = if selected.same(&self.current) {
                self.resume
            } else {
                0.
            };
            self.start_exact(selected);
            self.resume = resume;
        }
    }
    pub fn seek(&mut self, pos: f64) {
        let time = pos.clamp(0., self.deck.duration);
        if let Some(tab) = &mut self.deck.tab {
            tab.seek(time);
        } else if self.deck.sink.is_none() && self.deck.duration > 0. {
            self.resume = time;
        } else if !self.deck.seek(time) {
            self.notify(msg::PLAY_FIRST)
        } else {
            self.presence.invalidate();
        }
    }
    pub fn volume(&mut self, v: f32) {
        if v <= 0. && self.library.volume > 0. {
            self.stored_volume = self.library.volume;
        }
        self.library.volume = (v.clamp(0., 1.) * 100.).round() / 100.;
        self.deck.set_volume(self.library.volume);
        self.dirty()
    }
    pub fn browser_play(&mut self) -> bool {
        let Some(url) = crate::browser::target(&self.current) else {
            return false;
        };
        let pos = self.pos();
        let Ok(tab) = crate::browser::Tab::open(self.ctx.clone(), url, pos, self.library.volume)
        else {
            self.notify(msg::TAB_START_ERROR);
            return false;
        };
        self.begin_loading();
        self.deck.tab = Some(tab);
        true
    }
    pub(super) fn poll_tab(&mut self) {
        use crate::browser::Status;
        let Some(tab) = &mut self.deck.tab else {
            return;
        };
        match tab.poll(&mut self.deck.duration) {
            Status::Active => {
                if self.busy && tab.connected {
                    self.busy = false;
                    self.resume = 0.;
                    self.presence.invalidate();
                    if !tab.playing {
                        self.notify(msg::TAB_PLAY_HINT);
                    }
                }
            }
            Status::Ended => {
                self.busy = false;
                self.deck.stop();
                self.advance(1, true);
            }
            Status::Lost => {
                let connected = tab.connected;
                let attached = tab.attached;
                self.resume = tab.pos;
                self.busy = false;
                self.deck.stop();
                if !attached {
                    self.library.browser_fallback = false;
                    self.dirty();
                }
                self.notify(if connected {
                    msg::TAB_LOST
                } else if attached {
                    msg::TAB_PLAY_ERROR
                } else {
                    msg::TAB_NO_EXTENSION
                });
            }
        }
    }
}
