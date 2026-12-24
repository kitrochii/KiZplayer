use crate::catalog::Res;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::{fs::File, path::Path, time::Duration};

#[test]
fn preview_only_resumes_previously_playing_sink() {
    for resume in [true, false] {
        let (main, _main_queue) = Sink::new();
        main.pause();
        let (sample, _sample_queue) = Sink::new();
        let mut deck = Deck::default();
        deck.sink = Some(main);
        deck.preview = Some(("sample".into(), sample, resume));
        deck.poll_preview(0.);
        assert!(deck.preview_key().is_none());
        assert_eq!(deck.sink.as_ref().unwrap().is_paused(), !resume);
    }
}

#[derive(Default)]
pub struct Deck {
    pub tab: Option<crate::browser::Tab>,
    stream: Option<OutputStream>,
    pub sink: Option<Sink>,
    preview: Option<(String, Sink, bool)>,
    pub duration: f64,
    pub spectrum: crate::spectrum::Spectrum,
}
impl Deck {
    fn new_sink(&mut self) -> Res<Sink> {
        if self.stream.is_none() {
            let mut stream = OutputStreamBuilder::open_default_stream()
                .map_err(|_| "Нет устройства воспроизведения")?;
            stream.log_on_drop(false);
            self.stream = Some(stream)
        }
        Ok(Sink::connect_new(self.stream.as_ref().unwrap().mixer()))
    }
    pub fn preview_key(&self) -> Option<&str> {
        self.preview.as_ref().map(|p| p.0.as_str())
    }
    pub fn preview(&mut self, key: String, path: &Path, volume: f32) -> Res<()> {
        self.end_preview();
        let file = File::open(path).map_err(|_| "Файл не найден")?;
        let decoder = Decoder::try_from(file).map_err(|_| "Формат записи не поддерживается")?;
        let sink = self.new_sink()?;
        sink.set_volume(volume);
        let resume = self
            .sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty());
        if resume {
            self.sink.as_ref().unwrap().pause();
        }
        sink.append(decoder.take_duration(Duration::from_secs(15)));
        self.preview = Some((key, sink, resume));
        Ok(())
    }
    pub fn poll_preview(&mut self, volume: f32) {
        if let Some((_, sink, _)) = &self.preview {
            sink.set_volume(volume);
            if sink.empty() {
                self.end_preview();
            }
        }
    }
    pub fn end_preview(&mut self) {
        if let Some((_, sink, resume)) = self.preview.take() {
            sink.stop();
            if let Some(main) = self.sink.as_ref().filter(|_| resume) {
                main.play();
            }
        }
    }
    pub fn open(&mut self, path: &Path, volume: f32, resume: f64) -> Res<()> {
        self.preview = None;
        let file = File::open(path).map_err(|_| "Файл не найден")?;
        let decoder = Decoder::try_from(file).map_err(|_| "Формат записи не поддерживается")?;
        let sink = self.new_sink()?;
        if let Some(time) = decoder.total_duration() {
            self.duration = time.as_secs_f64()
        }
        sink.set_volume(volume);
        let seek = resume > 0. && resume < self.duration;
        if seek {
            sink.pause();
        }
        sink.append(self.spectrum.tap(decoder));
        if seek {
            let _ = sink.try_seek(Duration::from_secs_f64(resume));
            sink.play();
        }
        self.sink = Some(sink);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.preview = None;
        self.tab = None;
        self.spectrum.reset();
        if let Some(s) = self.sink.take() {
            s.stop()
        }
    }
    pub fn active(&self) -> bool {
        self.sink.is_some() || self.tab.as_ref().is_some_and(|t| t.connected)
    }
    pub fn seek(&self, time: f64) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| s.try_seek(Duration::from_secs_f64(time)).is_ok())
    }
}
