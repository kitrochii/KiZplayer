use crate::catalog::Res;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::{fs::File, path::Path, time::Duration};

#[derive(Default)]
pub struct Deck {
    stream: Option<OutputStream>,
    pub sink: Option<Sink>,
    pub duration: f64,
    pub spectrum: crate::spectrum::Spectrum,
}
impl Deck {
    pub fn open(&mut self, path: &Path, volume: f32) -> Res<()> {
        let file = File::open(path).map_err(|_| "Файл не найден")?;
        let decoder = Decoder::try_from(file).map_err(|_| "Формат записи не поддерживается")?;
        if self.stream.is_none() {
            let mut stream = OutputStreamBuilder::open_default_stream()
                .map_err(|_| "Нет устройства воспроизведения")?;
            stream.log_on_drop(false);
            self.stream = Some(stream)
        }
        let sink = Sink::connect_new(self.stream.as_ref().unwrap().mixer());
        if let Some(time) = decoder.total_duration() {
            self.duration = time.as_secs_f64()
        }
        sink.set_volume(volume);
        sink.append(self.spectrum.tap(decoder));
        self.sink = Some(sink);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.spectrum.reset();
        if let Some(s) = self.sink.take() {
            s.stop()
        }
    }
    pub fn seek(&self, time: f64) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| s.try_seek(Duration::from_secs_f64(time)).is_ok())
    }
}
