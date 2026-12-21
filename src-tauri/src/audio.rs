use std::collections::VecDeque;
use std::f32::consts::{FRAC_1_SQRT_2, PI};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};

const TARGET_RATE: u32 = 16_000;
const LEVEL_INTERVAL: Duration = Duration::from_millis(40);
const BAR_COUNT: usize = 24;
pub const MAX_RECORD_SECS: u64 = 120;
pub const MIN_SPEECH_MS: u64 = 300;
pub const SILENCE_RMS: f32 = 0.008;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecorderError {
    TooShort,
    Silence,
}

impl RecorderError {
    pub fn to_user_message(&self, locale: &str) -> String {
        let english = is_english(locale);
        match self {
            Self::TooShort => {
                if english {
                    "Recording too short, hold a bit longer".into()
                } else {
                    "录音太短，请按住多说一会儿".into()
                }
            }
            Self::Silence => {
                if english {
                    "No speech detected, try again closer to the mic".into()
                } else {
                    "未检测到有效语音，请靠近麦克风后重试".into()
                }
            }
        }
    }
}

pub struct AudioRecorder {
    stop_tx: std::sync::mpsc::Sender<()>,
    native: Arc<Mutex<Vec<f32>>>,
    src_rate: u32,
    started_at: Instant,
    worker: Option<JoinHandle<()>>,
}

impl AudioRecorder {
    pub fn start<L, E>(on_level: L, on_error: E) -> Result<Self, String>
    where
        L: Fn(f32, Vec<f32>) + Send + 'static,
        E: Fn(String) + Send + 'static,
    {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let native = Arc::new(Mutex::new(Vec::new()));
        let native_thread = Arc::clone(&native);

        let worker = thread::Builder::new()
            .name("whisper-flow-audio".into())
            .spawn(move || match open_input_stream(on_level, on_error, native_thread) {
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

        {
            let mut buf = native.lock().unwrap_or_else(PoisonError::into_inner);
            buf.reserve(max_samples_for_rate(src_rate));
        }

        Ok(Self {
            stop_tx,
            native,
            src_rate,
            started_at: Instant::now(),
            worker: Some(worker),
        })
    }

    pub fn stop_and_encode_wav(mut self) -> Result<(Vec<u8>, u64), RecorderError> {
        self.shutdown_worker();
        let native = self
            .native
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let resampled = resample_to_16k(&native, self.src_rate);
        let pcm: Vec<i16> = resampled.iter().copied().map(f32_to_i16).collect();
        let elapsed_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        let sample_ms = (pcm.len() as u64).saturating_mul(1000) / u64::from(TARGET_RATE);
        let duration_ms = elapsed_ms.max(sample_ms);
        if let Some(reason) = reject_unusable_audio(&pcm, duration_ms) {
            return Err(reason);
        }
        Ok((encode_wav_16k_mono(&pcm), duration_ms))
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

fn is_english(locale: &str) -> bool {
    locale.to_ascii_lowercase().starts_with("en")
}

pub fn format_audio_user_error(error: &str, locale: &str) -> String {
    let english = is_english(locale);
    let lower = error.to_ascii_lowercase();
    if lower.contains("no default input") {
        return if english {
            "No microphone found".into()
        } else {
            "未检测到麦克风，请检查输入设备".into()
        };
    }
    if lower.contains("timed out opening") {
        return if english {
            "Timed out opening the microphone".into()
        } else {
            "打开麦克风超时，请重试".into()
        };
    }
    if lower.contains("not available")
        || lower.contains("disconnected")
        || lower.contains("unplugged")
        || lower.contains("device")
        || lower.contains("stream")
    {
        return if english {
            "Microphone disconnected".into()
        } else {
            "麦克风已断开，请重新连接后重试".into()
        };
    }
    if lower.contains("audio thread") {
        return if english {
            "Could not start recording".into()
        } else {
            "无法启动录音，请重试".into()
        };
    }
    if english {
        "Microphone error".into()
    } else {
        "麦克风出错，请重试".into()
    }
}

pub fn format_max_duration_notice(locale: &str) -> String {
    if is_english(locale) {
        "Reached the 2-minute limit, transcribing…".into()
    } else {
        "已达 2 分钟上限，正在转写…".into()
    }
}

pub fn max_samples_for_rate(src_rate: u32) -> usize {
    (src_rate as usize).saturating_mul(MAX_RECORD_SECS as usize)
}

pub fn append_capped(dst: &mut Vec<f32>, src: &[f32], max_samples: usize) {
    let room = max_samples.saturating_sub(dst.len());
    if room == 0 {
        return;
    }
    let n = src.len().min(room);
    dst.extend_from_slice(&src[..n]);
}

pub fn pcm_rms(pcm: &[i16]) -> f32 {
    if pcm.is_empty() {
        return 0.0;
    }
    let sum: f32 = pcm
        .iter()
        .map(|sample| {
            let x = f32::from(*sample) / 32768.0;
            x * x
        })
        .sum();
    (sum / pcm.len() as f32).sqrt()
}

pub fn reject_unusable_audio(pcm: &[i16], duration_ms: u64) -> Option<RecorderError> {
    if pcm.is_empty() || duration_ms < MIN_SPEECH_MS {
        return Some(RecorderError::TooShort);
    }
    if pcm_rms(pcm) < SILENCE_RMS {
        return Some(RecorderError::Silence);
    }
    None
}

fn open_input_stream<L, E>(
    on_level: L,
    on_error: E,
    native: Arc<Mutex<Vec<f32>>>,
) -> Result<(cpal::Stream, u32), String>
where
    L: Fn(f32, Vec<f32>) + Send + 'static,
    E: Fn(String) + Send + 'static,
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
    let err_fn = move |err: cpal::StreamError| {
        on_error(format!("{err}"));
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            build_stream::<f32, _, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        SampleFormat::I16 => {
            build_stream::<i16, _, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        SampleFormat::U16 => {
            build_stream::<u16, _, _>(&device, &config, channels, src_rate, native, on_level, err_fn)?
        }
        other => return Err(format!("unsupported sample format: {other}")),
    };
    stream.play().map_err(|e| format!("start stream: {e}"))?;
    Ok((stream, src_rate))
}

fn build_stream<T, L, ErrFn>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: u16,
    src_rate: u32,
    native: Arc<Mutex<Vec<f32>>>,
    on_level: L,
    err_fn: ErrFn,
) -> Result<cpal::Stream, String>
where
    T: Sample + SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
    L: Fn(f32, Vec<f32>) + Send + 'static,
    ErrFn: FnMut(cpal::StreamError) + Send + 'static,
{
    let window = ((src_rate as f32) * 0.04).max(1.0) as usize;
    let mut pending: Vec<f32> = Vec::with_capacity(window);
    let mut mono_scratch = Vec::new();
    let mut smoothed = 0.0_f32;
    let mut bars_hist: VecDeque<f32> = VecDeque::with_capacity(BAR_COUNT);
    let mut last_emit = Instant::now();
    let ch = usize::from(channels.max(1));
    let max_samples = max_samples_for_rate(src_rate);

    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                mix_to_mono_into(data, ch, &mut mono_scratch);
                {
                    let mut buf = native.lock().unwrap_or_else(PoisonError::into_inner);
                    append_capped(&mut buf, &mono_scratch, max_samples);
                }
                pending.extend_from_slice(&mono_scratch);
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

fn mix_to_mono_into<T>(data: &[T], channels: usize, out: &mut Vec<f32>)
where
    T: Sample,
    f32: cpal::FromSample<T>,
{
    out.clear();
    if channels == 0 {
        return;
    }
    let frames = data.len() / channels;
    out.reserve(frames);
    for frame in data.chunks(channels).take(frames) {
        let sum: f32 = frame.iter().copied().map(f32::from_sample).sum();
        out.push(sum / channels as f32);
    }
}

fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt().clamp(0.0, 1.0)
}

fn pad_bars(hist: &VecDeque<f32>, n: usize) -> Vec<f32> {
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

struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn butterworth_lowpass(sample_rate: f32, cutoff: f32) -> Self {
        let clamped = cutoff.clamp(10.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * clamped / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
        let b0 = (1.0 - cos_w0) / 2.0;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) / 2.0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn anti_alias_lowpass(samples: &[f32], src_rate: u32) -> Vec<f32> {
    if samples.is_empty() || src_rate <= TARGET_RATE {
        return samples.to_vec();
    }
    let sr = src_rate as f32;
    let cutoff = (TARGET_RATE as f32 * 0.45).min(sr * 0.45);
    let mut stage1 = Biquad::butterworth_lowpass(sr, cutoff);
    let mut stage2 = Biquad::butterworth_lowpass(sr, cutoff);
    samples
        .iter()
        .map(|&x| stage2.process(stage1.process(x)))
        .collect()
}

pub fn resample_to_16k(samples: &[f32], src_rate: u32) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == TARGET_RATE {
        return samples.to_vec();
    }
    let filtered = anti_alias_lowpass(samples, src_rate);
    let ratio = f64::from(src_rate) / f64::from(TARGET_RATE);
    if !ratio.is_finite() || ratio <= 0.0 {
        return Vec::new();
    }
    let out_len = ((filtered.len() as f64) / ratio).round() as usize;
    if out_len == 0 {
        return Vec::new();
    }
    let last = filtered.len() - 1;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let a = filtered[idx.min(last)];
        let b = filtered[(idx + 1).min(last)];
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

    fn sine(rate: u32, hz: f32, secs: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .map(|i| (2.0 * PI * hz * (i as f32) / rate as f32).sin())
            .collect()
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
    fn downsample_attenuates_ultrasonic_content() {
        let src = sine(48_000, 12_000.0, 0.05);
        let out = resample_to_16k(&src, 48_000);
        let rms = rms_level(&out);
        assert!(rms < 0.20, "12 kHz should be filtered, rms={rms}");
    }

    #[test]
    fn downsample_keeps_speech_band() {
        let src = sine(48_000, 1_000.0, 0.05);
        let out = resample_to_16k(&src, 48_000);
        let rms = rms_level(&out);
        assert!(rms > 0.40, "1 kHz should pass, rms={rms}");
    }

    #[test]
    fn rejects_short_audio() {
        let pcm = vec![8_000_i16; 160];
        assert_eq!(
            reject_unusable_audio(&pcm, 10),
            Some(RecorderError::TooShort)
        );
        assert_eq!(reject_unusable_audio(&[], 1_000), Some(RecorderError::TooShort));
    }

    #[test]
    fn rejects_silence() {
        let pcm = vec![0_i16; 16_000];
        assert_eq!(
            reject_unusable_audio(&pcm, 1_000),
            Some(RecorderError::Silence)
        );
    }

    #[test]
    fn accepts_speech_like_audio() {
        let pcm = vec![8_000_i16; 16_000];
        assert_eq!(reject_unusable_audio(&pcm, 1_000), None);
    }

    #[test]
    fn append_capped_does_not_grow_past_max() {
        let mut buf = vec![0.0; 8];
        append_capped(&mut buf, &[1.0; 100], 10);
        assert_eq!(buf.len(), 10);
        append_capped(&mut buf, &[1.0; 100], 10);
        assert_eq!(buf.len(), 10);
        assert_eq!(max_samples_for_rate(16_000), 16_000 * MAX_RECORD_SECS as usize);
        assert_eq!(MAX_RECORD_SECS, 120);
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

    #[test]
    fn audio_errors_are_localized() {
        assert_eq!(
            format_audio_user_error("no default input device", "zh-CN"),
            "未检测到麦克风，请检查输入设备"
        );
        assert_eq!(
            format_audio_user_error("Device is no longer available", "en"),
            "Microphone disconnected"
        );
        assert_eq!(
            RecorderError::TooShort.to_user_message("en"),
            "Recording too short, hold a bit longer"
        );
        assert!(format_max_duration_notice("zh-CN").contains("2 分钟"));
    }
}
