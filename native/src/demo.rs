//! Original offline example for portable builds: a short arpeggio and a pixel sunset.
use crate::catalog::{music_dir, Lyrics, Res};
use std::{f32::consts::TAU, fs, path::PathBuf};

pub fn audio() -> Res<PathBuf> {
    let dir = music_dir();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("first-light.wav");
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let rate = 44100;
    let mut wav = hound::WavWriter::create(
        &tmp,
        hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .map_err(|e| e.to_string())?;
    let roots = [146.83, 110., 130.81, 98.];
    for i in 0..rate * 24 {
        let t = i as f32 / rate as f32;
        let f = roots[(t / 3.) as usize % 4] * TAU;
        let mut sum = 0.;
        for delay in 0..4 {
            let time = t - delay as f32 * 0.375;
            if time < 0. {
                continue;
            }
            let step = (time / 0.25) as usize;
            let u = time % 0.25;
            let note = roots[step / 12 % 4] * TAU * [2., 3., 4., 5., 3., 4.][step % 6];
            let env = (u * 75.).min(1.) * (-11. * u).exp() * ((0.25 - u) * 100.).min(1.);
            sum += env * ((u * note).sin() + 0.16 * (u * note * 2.).sin()) * 0.36f32.powi(delay);
        }
        let bass =
            (f * (t % 3.) * 0.5).sin() * (t % 3. * 6.).min(1.) * ((3. - t % 3.) * 3.).min(1.);
        let amp = ((24. - t) * 0.65).min(1.);
        wav.write_sample(((sum * 0.19 + bass * 0.14) * amp * 32767.) as i16)
            .map_err(|e| e.to_string())?;
    }
    wav.finalize().map_err(|e| e.to_string())?;
    fs::rename(tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn art() -> image::RgbaImage {
    image::RgbaImage::from_fn(400, 400, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let c = if y > 258. {
            if ((x - 200.).abs() < (22. + (y - 258.) * 0.6) * (1. + (y * 0.53).sin()))
                && (y % 16.) < 5.
            {
                [251, 143, 153]
            } else {
                [39, 32, 74]
            }
        } else if y > 203. + (x * 0.036).sin() * 20. + (x * 0.08).sin() * 10.
            - (x - 200.).abs() * 0.33
        {
            [43, 31, 79]
        } else if (x - 200.).powi(2) + (y - 157.).powi(2) < 83. * 83. && (y < 160. || y % 16. < 11.)
        {
            [255, 223, 163]
        } else {
            [
                (36. + y * 0.94) as u8,
                (25. + y * 0.36) as u8,
                (96. + y * 0.32) as u8,
            ]
        };
        image::Rgba([c[0], c[1], c[2], 255])
    })
}
pub fn words() -> Lyrics {
    Lyrics::parse("[00:00.00]KiZPlayer NEO\n[00:02.00]First Light\n[00:04.50]По проводам бежит рассвет\n[00:08.00]На чёрном фоне тает ночь\n[00:12.00]И город зажигает свет\n[00:16.00]Из сотен крошечных точек\n[00:20.00]♪",crate::APP_NAME)
}
