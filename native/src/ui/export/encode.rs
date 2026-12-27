use super::{render::Renderer, Job, FPS, WIDTH};
use crate::{
    catalog::{encoder, Res},
    lang::msg,
    spectrum::Spectrum,
};
use rodio::{Decoder, Source};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Child, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

impl Job {
    pub(super) fn encode(&self, cancel: &AtomicBool) -> Res<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(msg::EXPORT_CANCELLED.into());
        }
        let dir = self.out.parent().unwrap_or_else(|| Path::new("."));
        let tmp = tempfile::Builder::new()
            .suffix(".mp4")
            .tempfile_in(dir)
            .map_err(|e| e.to_string())?
            .into_temp_path();
        self.render(&tmp, cancel)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(msg::EXPORT_CANCELLED.into());
        }
        tmp.persist(&self.out).map_err(|e| e.to_string())?;
        self.progress.store(1000, Ordering::Relaxed);
        Ok(())
    }

    fn ffmpeg(&self, tmp: &Path) -> Res<Child> {
        encoder()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                &format!("{WIDTH}x{}", self.h),
                "-r",
                &FPS.to_string(),
                "-i",
                "pipe:0",
                "-i",
            ])
            .arg(&self.audio)
            .args([
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                "-shortest",
            ])
            .arg(tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| msg::FFMPEG_START_ERROR.into())
    }

    fn render(&self, tmp: &Path, cancel: &AtomicBool) -> Res<()> {
        let decoder = Decoder::try_from(fs::File::open(&self.audio).map_err(|_| msg::NO_AUDIO)?)
            .map_err(|_| msg::UNSUPPORTED_AUDIO)?;
        let duration = decoder
            .total_duration()
            .ok_or(msg::UNKNOWN_DURATION)?
            .as_secs_f64();
        let frames = (duration * FPS as f64).ceil() as usize;
        if frames == 0 {
            return Err(msg::EMPTY_RECORDING.into());
        }
        let rate = decoder.sample_rate() as usize;
        let channels = decoder.channels() as usize;
        let mut spectrum = Spectrum::default();
        let mut audio = spectrum.tap(decoder);
        let mut renderer = Renderer::new(self, duration)?;
        let mut process = self.ffmpeg(tmp)?;
        let mut stdin = process.stdin.take().unwrap();
        let mut consumed = 0;
        let mut error = None;
        for frame in 0..frames {
            if cancel.load(Ordering::Relaxed) {
                error = Some(msg::EXPORT_CANCELLED);
                break;
            }
            let t = frame as f64 / FPS as f64;
            let target = (frame + 1) * rate / FPS * channels;
            for _ in consumed..target {
                if audio.next().is_none() {
                    break;
                }
            }
            consumed = target;
            let pixels = renderer.frame(t, spectrum.bands(true));
            if stdin.write_all(pixels).is_err() {
                error = Some(msg::MP4_WRITE_ERROR);
                break;
            }
            self.progress
                .store((frame * 1000 / frames) as u32, Ordering::Relaxed)
        }
        drop(stdin);
        if error.is_some() {
            let _ = process.kill();
        }
        let status = process.wait().map_err(|e| e.to_string())?;
        if let Some(msg) = error {
            return Err(msg.into());
        }
        if !status.success() {
            return Err(msg::FFMPEG_EXPORT_ERROR.into());
        }
        Ok(())
    }
}
