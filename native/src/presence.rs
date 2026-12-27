mod activity;
mod ipc;

use crate::lang::msg;
use crate::{app::App, catalog::Track};
use activity::Playback;
use ipc::Worker;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Presence {
    worker: Option<Worker>,
    sent: Option<Playback>,
    paused: Option<(String, Instant)>,
    artwork: Option<(String, mpsc::Receiver<Option<String>>)>,
    image: Option<String>,
}

impl Presence {
    pub fn cover_ready(&mut self) {
        self.artwork = None;
    }

    fn pause_remaining(&mut self, key: &str, playing: bool, now: Instant) -> Option<Duration> {
        if key.is_empty() || playing {
            self.paused = None;
            return None;
        }
        if self.paused.as_ref().is_none_or(|(k, _)| k != key) {
            self.paused = Some((key.into(), now));
        }
        Some(
            Duration::from_secs(300)
                .saturating_sub(now.duration_since(self.paused.as_ref().unwrap().1)),
        )
    }

    fn resolve_image(
        &mut self,
        track: &Track,
        key: &str,
        ctx: &eframe::egui::Context,
        loading: impl FnOnce() -> bool,
    ) {
        if self.artwork.as_ref().is_none_or(|(k, _)| k != key) {
            self.image = None;
            self.artwork = None;
            if !matches!(track.source.as_str(), "sc" | "sp") || loading() {
                return;
            }
            let t = track.clone();
            let rx = crate::background::run(ctx, move || crate::catalog::public_artwork(&t));
            self.artwork = Some((key.into(), rx));
        }
        if let Some(Ok(Some(url))) = self.artwork.as_ref().map(|(_, rx)| rx.try_recv()) {
            if url != track.image {
                self.image = Some(url);
                self.invalidate();
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.sent = None;
    }

    pub fn status(&self) -> &'static str {
        self.worker
            .as_ref()
            .map_or(msg::ENTER_APP_ID, Worker::status)
    }
}

impl App {
    pub fn update_presence(&mut self) {
        let id = self.library.discord_id.trim();
        if !self.library.discord
            || !(17..=20).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_digit())
        {
            self.presence = Presence::default();
            return;
        }
        if self.presence.worker.as_ref().is_none_or(|w| w.id != id) {
            self.presence.worker = Some(Worker::new(id.to_string()));
            self.presence.sent = None;
        }
        let active = self.deck.active();
        let mut key = if active {
            self.current.key()
        } else {
            String::new()
        };
        let playing = self.playing();
        if let Some(left) = self.presence.pause_remaining(&key, playing, Instant::now()) {
            if left.is_zero() {
                key.clear();
            } else {
                self.ctx.request_repaint_after(left);
            }
        }
        let visible = !key.is_empty();
        if visible {
            self.presence
                .resolve_image(&self.current, &key, &self.ctx, || {
                    self.artwork_cache.loading(&key)
                });
        }
        if self.studio {
            self.ctx.request_repaint_after(Duration::from_secs(1));
        }
        let playback = Playback::new(
            key,
            playing,
            self.library.english,
            if visible { self.pos() } else { 0. },
            if visible { self.deck.duration } else { 0. },
        );
        if self
            .presence
            .sent
            .as_ref()
            .is_some_and(|sent| sent.matches(&playback))
        {
            return;
        }
        let data = playback.payload(&self.current, self.presence.image.as_deref());
        self.presence.worker.as_ref().unwrap().publish(data);
        self.presence.sent = Some(playback);
    }
}

#[test]
fn continuous_pause_expires_even_after_a_seek() {
    let mut p = Presence::default();
    let now = Instant::now();
    let at = |s| now + Duration::from_secs(s);
    assert_eq!(
        p.pause_remaining("a", false, now),
        Some(Duration::from_secs(300))
    );
    p.invalidate();
    assert_eq!(
        p.pause_remaining("a", false, at(299)),
        Some(Duration::from_secs(1))
    );
    assert_eq!(p.pause_remaining("a", false, at(300)), Some(Duration::ZERO));
    assert_eq!(p.pause_remaining("a", true, at(301)), None);
    assert_eq!(
        p.pause_remaining("a", false, at(310)),
        Some(Duration::from_secs(300))
    );
    assert_eq!(
        p.pause_remaining("b", false, at(320)),
        Some(Duration::from_secs(300))
    );
}

#[test]
fn public_cover_waits_for_the_local_worker_and_discards_the_old_url() {
    let ctx = eframe::egui::Context::default();
    let track = Track {
        source: "sc".into(),
        ..Default::default()
    };
    let mut p = Presence {
        image: Some("https://example.org/old".into()),
        artwork: Some(("sp:old".into(), mpsc::channel().1)),
        ..Default::default()
    };
    p.resolve_image(&track, "sc:", &ctx, || true);
    assert!(p.image.is_none() && p.artwork.is_none());
    p.resolve_image(&track, "sc:", &ctx, || false);
    assert_eq!(p.artwork.as_ref().unwrap().0, "sc:");
    p.resolve_image(&track, "sc:", &ctx, || panic!());
    p.cover_ready();
    assert!(p.artwork.is_none());
}
