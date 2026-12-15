use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};

const TARGET_RATE: u32 = 16_000;
const LEVEL_INTERVAL: Duration = Duration::from_millis(40);
const BAR_COUNT: usize = 24;

pub struct AudioRecorder {
    stop_tx: mpsc::Sender<()>,
    native: Arc<Mutex<Vec<f32>>>,
    src_rate: u32,
    started_at: Instant,
    worker: Option<JoinHandle<()>>,
}

impl AudioRecorder {
    pub fn start<F>(on_level: F) -> Result<Self, String>
    where
        F: Fn(f32, Vec<f32>) + Send + 'static,
    {
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let native = Arc::new(Mutex::new(Vec::new()));
        let native_thread = Arc::clone(&native);

        let worker = thread::Builder::new()
            .name("whisper-flow-audio".into())
            .spawn(move || match open_input_stream(on_level, native_thread) {
                Ok((_stream, rate)) => {
                    let _ = ready_tx.send(Ok(rate));
                    let _ = stop_rx.recv();
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            })
            .map_err(|e| format!("audio thread: {e}"))?;

        let src_rate = match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(rate)) => rate,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                let _ = stop_tx.send(());
                let _ = worker.join();
                return Err("timed out opening microphone".into());
            }
        };

        Ok(Self {
            stop_tx,
            native,
            src_rate,
            started_at: Instant::now(),
            worker: Some(worker),
        })
    }

    pub fn stop_and_encode_wav(mut self) -> Result<(Vec<u8>, u64), String> {
        self.shutdown_worker();
        let native = self
            .native
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let resampled = resample_to_16k(&native, self.src_rate);
        let pcm: Vec<i16> = resampled.iter().copied().map(f32_to_i16).collect();
        let elapsed_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        let sample_ms = (pcm.len() as u64).saturating_mul(1000) / u64::from(TARGET_RATE);
        Ok((encode_wav_16k_mono(&pcm), elapsed_ms.max(sample_ms)))
    }

    fn shutdown_worker(&mut self) {
        let _ = self.stop_tx.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        self.shutdown_worker();
    }
}

fn open_input_stream<F>(
    on_level: F,
    native: Arc<Mutex<Vec<f32>>>,
) -> Result<(cpal::Stream, u32), String>
where
    F: Fn(f32, Vec<f32>) + Send + 'static,
{
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "no default input device".to_string())?;
    let supported = device
        .default_input_config()
        .map_err(|e| format!("input config: {e}"))?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let src_rate = config.sample_rate.0;
    let channels = config.channels.max(1);
    let err_fn = |err| eprintln!("whisper-flow audio stream error: {err}");

    let stream = match sample_format {
        SampleFormat::F32 => {
            build_stream::<f32, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        SampleFormat::I16 => {
            build_stream::<i16, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        SampleFormat::U16 => {
            build_stream::<u16, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        other => return Err(format!("unsupported sample format: {other}")),
    };
    stream.play().map_err(|e| format!("start stream: {e}"))?;
    Ok((stream, src_rate))
}

fn build_stream<T, F>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: u16,
    src_rate: u32,
    native: Arc<Mutex<Vec<f32>>>,
    on_level: F,
    err_fn: impl Fn(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: Sample + SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
    F: Fn(f32, Vec<f32>) + Send + 'static,
{
    let window = ((src_rate as f32) * 0.04).max(1.0) as usize;
    let mut pending: Vec<f32> = Vec::with_capacity(window);
    let mut smoothed = 0.0_f32;
    let mut bars_hist: std::collections::VecDeque<f32> = std::collections::VecDeque::with_capacity(BAR_COUNT);
    let mut last_emit = Instant::now();
    let ch = usize::from(channels.max(1));

    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let frames = mix_to_mono(data, ch);
                native
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend_from_slice(&frames);
                pending.extend_from_slice(&frames);
                let due = last_emit.elapsed() >= LEVEL_INTERVAL || pending.len() >= window;
                if !due || pending.is_empty() {
                    return;
                }
                let rms = rms_level(&pending);
                pending.clear();
                smoothed = smoothed * 0.65 + rms * 0.35;
                if bars_hist.len() == BAR_COUNT {
                    bars_hist.pop_front();
                }
                bars_hist.push_back(smoothed);
                let bars = pad_bars(&bars_hist, BAR_COUNT);
                on_level(smoothed.clamp(0.0, 1.0), bars);
                last_emit = Instant::now();
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build input stream: {e}"))
}

fn mix_to_mono<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: Sample,
    f32: cpal::FromSample<T>,
{
    if channels == 0 {
        return Vec::new();
    }
    data.chunks(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().copied().map(f32::from_sample).sum();
            sum / channels as f32
        })
        .collect()
}

fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt().clamp(0.0, 1.0)
}

fn pad_bars(hist: &std::collections::VecDeque<f32>, n: usize) -> Vec<f32> {
    let mut bars = vec![0.0; n];
    let take = hist.len().min(n);
    if take == 0 {
        return bars;
    }
    for (i, value) in hist.iter().rev().take(take).enumerate() {
        bars[n - 1 - i] = *value;
    }
    bars
}

pub fn f32_to_i16(sample: f32) -> i16 {
    let scaled = (sample.clamp(-1.0, 1.0) * 32767.0).round();
    scaled as i16
}

pub fn resample_to_16k(samples: &[f32], src_rate: u32) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == TARGET_RATE {
        return samples.to_vec();
    }
    let ratio = f64::from(src_rate) / f64::from(TARGET_RATE);
    if !ratio.is_finite() || ratio <= 0.0 {
        return Vec::new();
    }
    let out_len = ((samples.len() as f64) / ratio).round() as usize;
    if out_len == 0 {
        return Vec::new();
    }
    let last = samples.len() - 1;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let a = samples[idx.min(last)];
        let b = samples[(idx + 1).min(last)];
        out.push(a + (b - a) * frac);
    }
    out
}

pub fn encode_wav_16k_mono(pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + pcm.len() * 2);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&TARGET_RATE.to_le_bytes());
    buf.extend_from_slice(&32_000u32.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for sample in pcm {
        buf.extend_from_slice(&sample.to_le_bytes());
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_le(buf: &[u8], off: usize) -> u16 {
        u16::from_le_bytes(buf[off..off + 2].try_into().unwrap())
    }

    fn u32_le(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    #[test]
    fn resample_identity_at_16k() {
        let src = vec![0.0, 0.5, -0.25, 1.0];
        assert_eq!(resample_to_16k(&src, 16_000), src);
    }

    #[test]
    fn resample_doubles_length_from_8k() {
        let src = vec![0.0, 1.0];
        let out = resample_to_16k(&src, 8_000);
        assert_eq!(out.len(), 4);
        assert!((out[0] - 0.0).abs() < 1e-5);
        assert!((out[1] - 0.5).abs() < 1e-5);
        assert!((out[2] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn resample_empty_or_zero_rate_does_not_panic() {
        assert!(resample_to_16k(&[], 16_000).is_empty());
        assert!(resample_to_16k(&[0.1, 0.2], 0).is_empty());
        assert_eq!(resample_to_16k(&[0.42], 16_000), vec![0.42]);
    }

    #[test]
    fn encode_wav_empty_is_44_byte_header() {
        let wav = encode_wav_16k_mono(&[]);
        assert_eq!(wav.len(), 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32_le(&wav, 24), 16_000);
        assert_eq!(u16_le(&wav, 22), 1);
        assert_eq!(u16_le(&wav, 34), 16);
        assert_eq!(u32_le(&wav, 40), 0);
        assert_eq!(u32_le(&wav, 4), 36);
    }

    #[test]
    fn encode_wav_matches_pcm_byte_length() {
        let pcm = vec![0_i16, 1, -1, 32767, -32768];
        let wav = encode_wav_16k_mono(&pcm);
        assert_eq!(wav.len(), 44 + pcm.len() * 2);
        assert_eq!(u32_le(&wav, 24), 16_000);
        assert_eq!(u32_le(&wav, 28), 32_000);
        assert_eq!(u32_le(&wav, 40), (pcm.len() * 2) as u32);
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn encode_wav_short_audio_does_not_panic() {
        let wav = encode_wav_16k_mono(&[42]);
        assert_eq!(wav.len(), 46);
        assert_eq!(i16::from_le_bytes(wav[44..46].try_into().unwrap()), 42);
    }

    #[test]
    fn f32_to_i16_clamps() {
        assert_eq!(f32_to_i16(0.0), 0);
        assert_eq!(f32_to_i16(2.0), 32767);
        assert_eq!(f32_to_i16(-2.0), -32767);
    }
}
