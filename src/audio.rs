//! Audio sources for speech recognition: the Mac's microphone, or a WAV file
//! played at real-time pace (how the Linux tests stand in for a microphone).

use anyhow::{Context, Result};
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;

pub const TARGET_RATE: u32 = 16_000;

/// Converts interleaved samples at any rate to mono at `TARGET_RATE` by
/// linear interpolation. Keeps its position between calls, so audio can
/// arrive in arbitrary chunks.
pub struct Resampler {
    channels: usize,
    step: f64,
    /// Position of the next output sample, in input frames, relative to the
    /// start of the next chunk. Negative means "between the last frame of
    /// the previous chunk and the first of the next".
    position: f64,
    last: f32,
}

impl Resampler {
    pub fn new(source_rate: u32, channels: usize) -> Self {
        Self { channels: channels.max(1), step: source_rate as f64 / TARGET_RATE as f64, position: 0.0, last: 0.0 }
    }

    pub fn process(&mut self, interleaved: &[f32]) -> Vec<i16> {
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return Vec::new();
        }
        let mono = |i: usize| -> f32 {
            let frame = &interleaved[i * self.channels..(i + 1) * self.channels];
            frame.iter().sum::<f32>() / self.channels as f32
        };
        let mut out = Vec::with_capacity((frames as f64 / self.step) as usize + 2);
        while self.position < (frames - 1) as f64 + 1e-9 {
            let sample = if self.position < 0.0 {
                let t = (self.position + 1.0) as f32;
                self.last + (mono(0) - self.last) * t
            } else {
                let i = self.position.floor() as usize;
                let t = (self.position - i as f64) as f32;
                let a = mono(i);
                let b = if i + 1 < frames { mono(i + 1) } else { a };
                a + (b - a) * t
            };
            out.push((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
            self.position += self.step;
        }
        self.last = mono(frames - 1);
        self.position -= frames as f64;
        out
    }
}

/// Reads a WAV file as mono 16 kHz PCM.
pub fn read_wav(path: &Path) -> Result<Vec<i16>> {
    let mut reader = hound::WavReader::open(path).with_context(|| format!("opening {}", path.display()))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<std::result::Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<std::result::Result<_, _>>()?
        }
    };
    Ok(Resampler::new(spec.sample_rate, spec.channels as usize).process(&samples))
}

/// Plays a WAV file into a channel at real-time pace, followed by enough
/// silence for the recognizer to decide the speaker has finished.
pub fn wav_source(path: &Path, realtime: bool) -> Result<mpsc::Receiver<Vec<i16>>> {
    let mut samples = read_wav(path)?;
    samples.extend(std::iter::repeat(0i16).take(TARGET_RATE as usize * 2));
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let chunk = TARGET_RATE as usize / 10;
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for piece in samples.chunks(chunk) {
            if realtime {
                tick.tick().await;
            }
            if tx.send(piece.to_vec()).await.is_err() {
                break;
            }
        }
    });
    Ok(rx)
}

/// Captures the default microphone as mono 16 kHz PCM. The capture runs on
/// its own thread until the receiver is dropped.
#[cfg(target_os = "macos")]
pub fn microphone() -> Result<mpsc::Receiver<Vec<i16>>> {
    use anyhow::anyhow;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let (tx, rx) = mpsc::channel::<Vec<i16>>(256);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<String>>();
    std::thread::spawn(move || {
        let start = || -> Result<(cpal::Stream, String)> {
            let host = cpal::default_host();
            let device = host.default_input_device().ok_or_else(|| anyhow!("no microphone found"))?;
            let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "microphone".into());
            let supported = device.default_input_config().context("reading the microphone's format")?;
            let channels = supported.channels() as usize;
            let rate = supported.sample_rate();
            let format = supported.sample_format();
            let config: cpal::StreamConfig = supported.into();
            let on_error = |e| eprintln!("microphone error: {e}");
            let mut resampler = Resampler::new(rate, channels);
            let sender = tx.clone();
            let mut push = move |samples: &[f32]| {
                let pcm = resampler.process(samples);
                if !pcm.is_empty() {
                    // Dropping audio beats blocking the audio thread.
                    let _ = sender.try_send(pcm);
                }
            };
            let stream = match format {
                cpal::SampleFormat::F32 => {
                    device.build_input_stream(config, move |data: &[f32], _: &cpal::InputCallbackInfo| push(data), on_error, None)
                }
                cpal::SampleFormat::I16 => device.build_input_stream(
                    config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        let floats: Vec<f32> = data.iter().map(|s| *s as f32 / i16::MAX as f32).collect();
                        push(&floats)
                    },
                    on_error,
                    None,
                ),
                other => return Err(anyhow!("unsupported microphone sample format {other:?}")),
            }
            .map_err(|e| anyhow!("could not open the microphone ({e}). Grant this terminal Microphone permission in System Settings › Privacy & Security › Microphone."))?;
            stream.play().context("starting the microphone")?;
            Ok((stream, name))
        };
        match start() {
            Ok((stream, name)) => {
                let _ = ready_tx.send(Ok(name));
                // Keep the stream alive until nobody is listening.
                while !tx.is_closed() {
                    std::thread::sleep(Duration::from_millis(200));
                }
                drop(stream);
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        }
    });
    let name = ready_rx.recv().context("microphone thread ended early")??;
    eprintln!("Listening on: {name}");
    Ok(rx)
}

#[cfg(not(target_os = "macos"))]
pub fn microphone() -> Result<mpsc::Receiver<Vec<i16>>> {
    anyhow::bail!("live microphone capture is built for macOS; on this platform pass --wav FILE to stream a recording instead")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsamples_48k_stereo_to_16k_mono() {
        let mut resampler = Resampler::new(48_000, 2);
        // One second of a constant level on both channels.
        let input = vec![0.5f32; 48_000 * 2];
        let out = resampler.process(&input);
        assert!((out.len() as i64 - 16_000).abs() <= 1, "{}", out.len());
        assert!(out.iter().all(|s| (*s - 16383).abs() <= 1));
    }

    #[test]
    fn chunking_does_not_change_the_sample_count() {
        let input: Vec<f32> = (0..44_100).map(|i| (i as f32 * 0.01).sin()).collect();
        let whole = Resampler::new(44_100, 1).process(&input);
        let mut chunked = Vec::new();
        let mut resampler = Resampler::new(44_100, 1);
        for piece in input.chunks(441) {
            chunked.extend(resampler.process(piece));
        }
        assert!((whole.len() as i64 - 16_000).abs() <= 1, "{}", whole.len());
        assert!((whole.len() as i64 - chunked.len() as i64).abs() <= 1);
        // The two agree sample for sample away from the seams' rounding.
        let worst = whole.iter().zip(&chunked).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        assert!(worst < 400, "worst difference {worst}");
    }

    #[test]
    fn passes_16k_mono_through() {
        let input: Vec<f32> = (0..1600).map(|i| i as f32 / 3200.0).collect();
        let out = Resampler::new(16_000, 1).process(&input);
        assert_eq!(out.len(), 1600);
    }
}
