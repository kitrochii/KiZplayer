use super::{App, Dialog};
use crate::{
    catalog::{audio_origin, uses_resolver, Repeat, Res},
    lang::{msg, tr},
};
use eframe::egui;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

impl App {
    pub(super) fn audio_result(&mut self, result: Res<PathBuf>) {
        self.busy = false;
        let opened = result.and_then(|path| {
            self.deck.open(&path, self.library.volume, self.resume)?;
            Ok(path)
        });
        let path = match opened {
            Ok(path) => path,
            Err(error) => return self.audio_failed(error),
        };
        self.library.remember_audio(&self.current, &path);
        self.skipped = 0;
        self.presence.invalidate();
        self.resume = 0.;
        let origin = audio_origin(&path);
        if matches!(self.current.source.as_str(), "yt" | "sc" | "bc")
            && origin != self.current.origin()
        {
            self.notify(format!("{}: {origin}", tr(msg::FALLBACK_SOURCE)));
        }
        self.update_duration();
        self.library.last = self.current.clone();
        let original = self.original().clone();
        self.library
            .recent
            .retain(|x| !x.same(&original) && !x.same(&self.current));
        self.library.recent.insert(0, original);
        self.library.recent.truncate(30);
        self.home.take();
        self.dirty()
    }

    fn update_duration(&mut self) {
        let duration = self.deck.duration.round() as u64;
        let previous = std::mem::replace(&mut self.current.duration, duration);
        let source = self.current.source.as_str();
        let local = source == "file";
        if (uses_resolver(source) || local || source == "au")
            && (previous == 0 || previous.abs_diff(duration) > 3)
            && (duration > 0 || local)
            && !self.finder.pending
            && self.library.auto_lyrics
        {
            self.refresh_lyrics(false);
        }
        if local {
            for file in &mut self.library.files {
                if file.same(&self.current) {
                    file.duration = duration;
                }
            }
        }
    }

    fn audio_failed(&mut self, error: String) {
        if self.library.browser_fallback
            && error != msg::NO_OUTPUT
            && self.current.cached().is_none()
            && self.browser_play()
        {
            return;
        }
        let replaceable = uses_resolver(&self.current.source) && error != msg::NO_OUTPUT;
        if replaceable && self.automatic && self.can_skip() && !shared_failure(&error) {
            self.skip_failed();
            return;
        }
        self.error = error.clone();
        if replaceable && self.dialog.is_none() {
            self.dialog = Some(Dialog::Unavailable(self.current.clone(), error));
        } else {
            self.notify(error);
        }
    }

    fn can_skip(&self) -> bool {
        self.library.repeat != Repeat::One
            && self.skipped < 2
            && self.queue.len() > self.skipped + 1
            && self.cursor.is_some_and(|i| {
                i < self.queue.len()
                    && (self.library.repeat == Repeat::All
                        || if self.library.shuffle {
                            !self.history.forward.is_empty()
                                || self.shuffled.len() + 1 < self.queue.len()
                        } else {
                            i + 1 < self.queue.len()
                        })
            })
    }
    pub fn skip_seconds(&self) -> Option<u64> {
        self.idle_since
            .map(|since| 30u64.saturating_sub(since.elapsed().as_secs()))
    }
    pub(super) fn check_idle(&mut self) {
        let waiting = match &self.dialog {
            Some(Dialog::Unavailable(t, _)) => t.same(&self.current),
            None => self.busy && self.deck.tab.is_none(),
            _ => false,
        };
        if !waiting || !self.can_skip() || self.deck.sink.is_some() {
            self.idle_since = None;
            return;
        }
        let active = self.ctx.input(|i| {
            i.pointer.any_down()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerButton { .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::Key { .. }
                            | egui::Event::Text(_)
                    )
                })
        });
        if active || self.idle_since.is_none() {
            self.idle_since = Some(Instant::now());
        }
        if self.skip_seconds() == Some(0) {
            self.dialog = None;
            self.skip_failed();
        } else {
            self.ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    fn skip_failed(&mut self) {
        self.notify(format!("{}: {}", tr(msg::SKIPPED), self.current.title));
        self.skipped += 1;
        self.advance_from(1, true, false);
    }
}

fn shared_failure(message: &str) -> bool {
    matches!(
        message,
        msg::CACHE_ACCESS_ERROR
            | msg::PROXY_ERROR
            | msg::AUDIO_PROCESSING_ERROR
            | msg::DNS_ERROR
            | msg::TLS_ERROR
            | msg::TLS_DISCONNECTED
            | msg::TLS_PROTOCOL
            | msg::TLS_EXPIRED
            | msg::TLS_HOST
            | msg::TLS_INVALID
    )
}

#[test]
fn shared_errors_stay_visible_during_automatic_playback() {
    for reason in [
        msg::TLS_HOST,
        msg::PROXY_ERROR,
        msg::CACHE_ACCESS_ERROR,
        msg::AUDIO_PROCESSING_ERROR,
    ] {
        assert!(shared_failure(reason));
    }
    assert!(!shared_failure(msg::TRACK_UNAVAILABLE));
}
