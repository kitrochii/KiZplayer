use crate::catalog::Res;
use crate::lang::msg;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    time::Duration,
};

struct Preview {
    key: String,
    sink: Sink,
    resume_main: bool,
}

#[derive(Default)]
pub struct Deck {
    pub tab: Option<crate::browser::Tab>,
    stream: Option<OutputStream>,
    pub sink: Option<Sink>,
    opened: Option<PathBuf>,
    preview: Option<Preview>,
    pub duration: f64,
    pub spectrum: crate::spectrum::Spectrum,
}
impl Deck {
    fn prepare(&mut self, path: &Path, volume: f32) -> Res<(Decoder<BufReader<File>>, Sink)> {
        let file = File::open(path).map_err(|_| msg::FILE_MISSING)?;
        let decoder = Decoder::try_from(file).map_err(|_| msg::UNSUPPORTED_RECORDING)?;
        let stream = match &self.stream {
            Some(stream) => stream,
            None => {
                let mut stream =
                    OutputStreamBuilder::open_default_stream().map_err(|_| msg::NO_OUTPUT)?;
                stream.log_on_drop(false);
                self.stream.insert(stream)
            }
        };
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(volume);
        Ok((decoder, sink))
    }
    pub fn preview_key(&self) -> Option<&str> {
        self.preview.as_ref().map(|p| p.key.as_str())
    }
    pub fn opened_path(&self) -> Option<&Path> {
        self.opened.as_deref()
    }
    pub fn preview(&mut self, key: String, path: &Path, volume: f32) -> Res<()> {
        let (decoder, sink) = self.prepare(path, volume)?;
        self.begin_preview(key, sink)
            .append(decoder.take_duration(Duration::from_secs(15)));
        Ok(())
    }
    fn begin_preview(&mut self, key: String, sink: Sink) -> &Sink {
        let resume_main = match self.preview.take() {
            Some(previous) => previous.resume_main,
            None => match &self.sink {
                Some(main) if !main.is_paused() && !main.empty() => {
                    main.pause();
                    true
                }
                _ => false,
            },
        };
        &self
            .preview
            .insert(Preview {
                key,
                sink,
                resume_main,
            })
            .sink
    }
    pub fn set_volume(&mut self, volume: f32) {
        if let Some(tab) = &mut self.tab {
            tab.volume(volume);
        }
        if let Some(sink) = &self.sink {
            sink.set_volume(volume);
        }
        if let Some(preview) = &self.preview {
            preview.sink.set_volume(volume);
        }
    }
    pub fn poll_preview(&mut self) {
        if self.preview.as_ref().is_some_and(|p| p.sink.empty()) {
            self.end_preview();
        }
    }
    pub fn end_preview(&mut self) {
        if self.preview.take().is_some_and(|p| p.resume_main) {
            if let Some(main) = &self.sink {
                main.play();
            }
        }
    }
    pub fn open(&mut self, path: &Path, volume: f32, resume: f64) -> Res<()> {
        let (decoder, sink) = self.prepare(path, volume)?;
        self.preview = None;
        if let Some(time) = decoder.total_duration() {
            self.duration = time.as_secs_f64()
        }
        let seek = Duration::try_from_secs_f64(resume)
            .ok()
            .filter(|_| resume > 0. && resume < self.duration);
        if seek.is_some() {
            sink.pause();
        }
        sink.append(self.spectrum.tap(decoder));
        if let Some(time) = seek {
            let _ = sink.try_seek(time);
            sink.play();
        }
        self.sink = Some(sink);
        self.opened = Some(path.to_owned());
        Ok(())
    }
    pub fn stop(&mut self) {
        self.preview = None;
        self.tab = None;
        self.spectrum.reset();
        self.sink = None;
        self.opened = None;
    }
    pub fn active(&self) -> bool {
        self.sink.is_some() || self.tab.as_ref().is_some_and(|t| t.connected)
    }
    pub fn seek(&self, time: f64) -> bool {
        let Ok(pos) = Duration::try_from_secs_f64(time) else {
            return false;
        };
        self.sink.as_ref().is_some_and(|s| s.try_seek(pos).is_ok())
    }
}

#[test]
fn preview_only_resumes_previously_playing_sink() {
    for resume in [true, false] {
        let (main, _queue) = Sink::new();
        main.append(rodio::source::SineWave::new(440.));
        if !resume {
            main.pause();
        }
        let mut deck = Deck {
            sink: Some(main),
            opened: Some("main.wav".into()),
            ..Default::default()
        };
        for key in ["first", "second"] {
            let (sample, _sample_queue) = Sink::new();
            deck.begin_preview(key.into(), sample);
            assert_eq!(deck.preview_key(), Some(key));
            assert!(deck.sink.as_ref().unwrap().is_paused());
        }
        for volume in [0., 0.75] {
            deck.set_volume(volume);
            assert_eq!(deck.sink.as_ref().unwrap().volume(), volume);
            assert_eq!(deck.preview.as_ref().unwrap().sink.volume(), volume);
        }
        deck.poll_preview();
        assert!(deck.preview_key().is_none());
        assert_eq!(deck.opened_path(), Some(Path::new("main.wav")));
        assert_eq!(deck.sink.as_ref().unwrap().is_paused(), !resume);
        deck.stop();
        assert!(deck.opened_path().is_none());
    }
}

#[test]
fn invalid_seek_is_rejected() {
    let (main, _queue) = Sink::new();
    let deck = Deck {
        sink: Some(main),
        ..Default::default()
    };
    for invalid in [f64::NAN, -1., f64::INFINITY, f64::MAX] {
        assert!(!deck.seek(invalid));
    }
}
