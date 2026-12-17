use std::collections::VecDeque;
use std::f32::consts::{PI, SQRT_2};

use nnnoiseless::{DenoiseState, FRAME_SIZE as RNNOISE_FRAME_SIZE};
use serde::{Deserialize, Serialize};

const RNNOISE_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct DspConfig {
    pub gain_db: f32,
    pub soft_limiter: bool,
    pub high_pass_enabled: bool,
    #[serde(default)]
    pub voice_enhance: bool,
    pub sample_rate: u32,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            gain_db: 6.0,
            soft_limiter: false,
            high_pass_enabled: false,
            voice_enhance: false,
            sample_rate: 48_000,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct MeterReadings {
    pub rms_db: f32,
    pub peak_db: f32,
    pub peak_linear: f32,
    pub clipped: bool,
    pub limiter_active: bool,
}

#[derive(Debug, Clone, Copy)]
struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadFilter {
    fn high_pass(cutoff_hz: f32, sample_rate: u32) -> Self {
        let mut f = Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        };
        f.configure_high_pass(cutoff_hz, sample_rate);
        f
    }

    fn peaking_eq(center_hz: f32, q: f32, gain_db: f32, sample_rate: u32) -> Self {
        let fs = sample_rate.max(8_000) as f32;
        let fc = center_hz.min(fs * 0.42);
        let a = 10.0_f32.powf(gain_db / 40.0);
        let omega = 2.0 * PI * fc / fs;
        let cos_w = omega.cos();
        let sin_w = omega.sin();
        let alpha = sin_w / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;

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

    fn configure_high_pass(&mut self, cutoff_hz: f32, sample_rate: u32) {
        let fs = sample_rate.max(8_000) as f32;
        let fc = cutoff_hz.min(fs * 0.40);
        let omega = 2.0 * PI * fc / fs;
        let cos_w = omega.cos();
        let sin_w = omega.sin();
        let q = SQRT_2 * 0.5;
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;

        self.b0 = ((1.0 + cos_w) * 0.5) / a0;
        self.b1 = (-(1.0 + cos_w)) / a0;
        self.b2 = ((1.0 + cos_w) * 0.5) / a0;
        self.a1 = (-2.0 * cos_w) / a0;
        self.a2 = (1.0 - alpha) / a0;
        self.reset();
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Lightweight studio voice enhancer:
/// 80 Hz rumble cut -> RNNoise neural denoiser (48 kHz, 10 ms frames) ->
/// +2.5 dB vocal presence EQ (3 kHz) -> VAD-gated AGC leveler -> soft safety limiter.
struct VoiceEnhancer {
    rnnoise: Box<DenoiseState<'static>>,
    hpf_48k: BiquadFilter,
    presence_eq_48k: BiquadFilter,
    in_48k: VecDeque<f32>,
    out_48k: VecDeque<f32>,
    agc_gain: f32,
}

impl VoiceEnhancer {
    fn new() -> Self {
        Self {
            rnnoise: DenoiseState::new(),
            hpf_48k: BiquadFilter::high_pass(80.0, RNNOISE_SAMPLE_RATE),
            presence_eq_48k: BiquadFilter::peaking_eq(3000.0, 1.0, 2.5, RNNOISE_SAMPLE_RATE),
            in_48k: VecDeque::with_capacity(RNNOISE_FRAME_SIZE * 4),
            out_48k: VecDeque::with_capacity(RNNOISE_FRAME_SIZE * 4),
            agc_gain: 1.0,
        }
    }

    fn process_in_place(&mut self, samples: &mut [f32], sample_rate: u32) {
        if samples.is_empty() {
            return;
        }
        let sr = sample_rate.max(8_000);
        let needed_48k = if sr == RNNOISE_SAMPLE_RATE {
            for &s in samples.iter() {
                self.in_48k.push_back(s);
            }
            samples.len()
        } else {
            let target_len =
                ((samples.len() as f64) * (RNNOISE_SAMPLE_RATE as f64) / (sr as f64)).round()
                    as usize;
            let target_len = target_len.max(1);
            resample_linear_push(samples, target_len, &mut self.in_48k);
            target_len
        };

        let mut in_frame = [0.0_f32; RNNOISE_FRAME_SIZE];
        let mut out_frame = [0.0_f32; RNNOISE_FRAME_SIZE];

        while self.in_48k.len() >= RNNOISE_FRAME_SIZE {
            for slot in &mut in_frame {
                let raw = self.in_48k.pop_front().unwrap_or(0.0);
                let hp = self.hpf_48k.process(raw);
                *slot = (hp.clamp(-1.0, 1.0)) * 32767.0;
            }

            let vad_prob = self.rnnoise.process_frame(&mut out_frame, &in_frame);

            let mut sum_sq = 0.0_f32;
            for sample in &mut out_frame {
                let norm = (*sample / 32767.0).clamp(-1.5, 1.5);
                let eq = self.presence_eq_48k.process(norm);
                *sample = eq;
                sum_sq += eq * eq;
            }

            let frame_rms = (sum_sq / (RNNOISE_FRAME_SIZE as f32)).sqrt();
            // VAD-gated leveler: bring distant voices closer to -17 dBFS without boosting silence.
            if vad_prob >= 0.35 && frame_rms > 0.008 {
                let target_rms = 0.14_f32;
                let desired = (target_rms / frame_rms).clamp(0.5, 3.5);
                let coeff = if desired < self.agc_gain { 0.28 } else { 0.03 };
                self.agc_gain += (desired - self.agc_gain) * coeff;
            } else if self.agc_gain > 1.0 {
                // Gently relax toward unity during pauses
                self.agc_gain += (1.0 - self.agc_gain) * 0.005;
            }

            for &eq in &out_frame {
                let leveled = eq * self.agc_gain;
                let safe = apply_soft_knee(leveled, 0.78);
                self.out_48k.push_back(safe);
            }
        }

        if sr == RNNOISE_SAMPLE_RATE {
            let missing = needed_48k.saturating_sub(self.out_48k.len());
            for (i, slot) in samples.iter_mut().enumerate() {
                if i < missing {
                    *slot = 0.0;
                } else {
                    *slot = self.out_48k.pop_front().unwrap_or(0.0);
                }
            }
        } else {
            let mut tmp_48k = Vec::with_capacity(needed_48k);
            let missing = needed_48k.saturating_sub(self.out_48k.len());
            tmp_48k.resize(missing, 0.0);
            for _ in missing..needed_48k {
                tmp_48k.push(self.out_48k.pop_front().unwrap_or(0.0));
            }
            resample_linear_into(&tmp_48k, samples);
        }
    }
}

fn resample_linear_push(src: &[f32], target_len: usize, dst: &mut VecDeque<f32>) {
    if src.is_empty() || target_len == 0 {
        return;
    }
    if src.len() == 1 {
        for _ in 0..target_len {
            dst.push_back(src[0]);
        }
        return;
    }
    let scale = (src.len() - 1) as f64 / (target_len.saturating_sub(1).max(1)) as f64;
    for i in 0..target_len {
        let pos = (i as f64) * scale;
        let idx = (pos.floor() as usize).min(src.len() - 1);
        let next = (idx + 1).min(src.len() - 1);
        let frac = (pos - (idx as f64)) as f32;
        dst.push_back(src[idx] * (1.0 - frac) + src[next] * frac);
    }
}

fn resample_linear_into(src: &[f32], dst: &mut [f32]) {
    if dst.is_empty() {
        return;
    }
    if src.is_empty() {
        dst.fill(0.0);
        return;
    }
    if src.len() == 1 {
        dst.fill(src[0]);
        return;
    }
    let scale = (src.len() - 1) as f64 / (dst.len().saturating_sub(1).max(1)) as f64;
    for (i, slot) in dst.iter_mut().enumerate() {
        let pos = (i as f64) * scale;
        let idx = (pos.floor() as usize).min(src.len() - 1);
        let next = (idx + 1).min(src.len() - 1);
        let frac = (pos - (idx as f64)) as f32;
        *slot = src[idx] * (1.0 - frac) + src[next] * frac;
    }
}

#[inline]
fn apply_soft_knee(x: f32, threshold: f32) -> f32 {
    let abs_a = x.abs();
    if abs_a > threshold {
        let headroom = 1.0 - threshold;
        let excess = (abs_a - threshold) / headroom;
        let shaped = (threshold + headroom * excess.tanh()).min(0.985);
        x.signum() * shaped
    } else {
        x
    }
}

/// Real-time audio processor: mono downmix, optional 80 Hz high-pass filter,
/// optional AI voice enhancement (RNNoise + EQ + VAD-gated leveler), digital gain,
/// soft-knee limiter, i16 quantization, and RMS/Peak/Clip metering.
pub struct AudioProcessor {
    config: DspConfig,
    gain_linear: f32,
    hpf: BiquadFilter,
    enhancer: Option<VoiceEnhancer>,
    scratch_mono: Vec<f32>,
}

impl AudioProcessor {
    pub fn new(mut config: DspConfig) -> Self {
        config.gain_db = config.gain_db.clamp(-12.0, 30.0);
        config.sample_rate = config.sample_rate.max(8_000);
        let gain_linear = db_to_linear(config.gain_db);
        let hpf = BiquadFilter::high_pass(80.0, config.sample_rate);
        let enhancer = if config.voice_enhance {
            Some(VoiceEnhancer::new())
        } else {
            None
        };
        Self {
            config,
            gain_linear,
            hpf,
            enhancer,
            scratch_mono: Vec::new(),
        }
    }

    pub fn config(&self) -> DspConfig {
        self.config
    }

    pub fn update_config(&mut self, mut new_config: DspConfig) {
        new_config.gain_db = new_config.gain_db.clamp(-12.0, 30.0);
        new_config.sample_rate = new_config.sample_rate.max(8_000);

        if new_config.sample_rate != self.config.sample_rate {
            self.hpf.configure_high_pass(80.0, new_config.sample_rate);
            if new_config.voice_enhance {
                self.enhancer = Some(VoiceEnhancer::new());
            }
        } else if new_config.high_pass_enabled && !self.config.high_pass_enabled {
            self.hpf.reset();
        }

        if new_config.voice_enhance && self.enhancer.is_none() {
            self.enhancer = Some(VoiceEnhancer::new());
        } else if !new_config.voice_enhance && self.enhancer.is_some() {
            self.enhancer = None;
        }

        self.gain_linear = db_to_linear(new_config.gain_db);
        self.config = new_config;
    }

    pub fn process_interleaved_f32(
        &mut self,
        input: &[f32],
        channels: usize,
        out_i16: &mut Vec<i16>,
    ) -> MeterReadings {
        let ch = channels.max(1);
        out_i16.clear();
        if input.is_empty() {
            return MeterReadings {
                rms_db: -60.0,
                peak_db: -60.0,
                ..Default::default()
            };
        }

        let frames = input.len() / ch;
        self.scratch_mono.clear();
        self.scratch_mono.reserve(frames);
        let inv_ch = 1.0 / (ch as f32);
        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += if s.is_finite() { s } else { 0.0 };
            }
            self.scratch_mono.push(mono * inv_ch);
        }

        self.process_mono_scratch(out_i16)
    }

    pub fn process_interleaved_i16(
        &mut self,
        input: &[i16],
        channels: usize,
        out_i16: &mut Vec<i16>,
    ) -> MeterReadings {
        let ch = channels.max(1);
        out_i16.clear();
        if input.is_empty() {
            return MeterReadings {
                rms_db: -60.0,
                peak_db: -60.0,
                ..Default::default()
            };
        }

        let frames = input.len() / ch;
        self.scratch_mono.clear();
        self.scratch_mono.reserve(frames);
        let inv_ch = 1.0 / (ch as f32);
        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += (s as f32) / 32768.0;
            }
            self.scratch_mono.push(mono * inv_ch);
        }

        self.process_mono_scratch(out_i16)
    }

    pub fn process_interleaved_u16(
        &mut self,
        input: &[u16],
        channels: usize,
        out_i16: &mut Vec<i16>,
    ) -> MeterReadings {
        let ch = channels.max(1);
        out_i16.clear();
        if input.is_empty() {
            return MeterReadings {
                rms_db: -60.0,
                peak_db: -60.0,
                ..Default::default()
            };
        }

        let frames = input.len() / ch;
        self.scratch_mono.clear();
        self.scratch_mono.reserve(frames);
        let inv_ch = 1.0 / (ch as f32);
        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += ((s as f32) - 32768.0) / 32768.0;
            }
            self.scratch_mono.push(mono * inv_ch);
        }

        self.process_mono_scratch(out_i16)
    }

    fn process_mono_scratch(&mut self, out_i16: &mut Vec<i16>) -> MeterReadings {
        let frames = self.scratch_mono.len();
        out_i16.reserve(frames);

        if self.config.voice_enhance {
            if let Some(ref mut enhancer) = self.enhancer {
                enhancer.process_in_place(&mut self.scratch_mono, self.config.sample_rate);
            }
        }

        let mut sum_sq = 0.0_f64;
        let mut peak = 0.0_f32;
        let mut clipped = false;
        let mut limiter_active = false;
        let apply_hpf = self.config.high_pass_enabled && !self.config.voice_enhance;
        let apply_limiter = self.config.soft_limiter || self.config.voice_enhance;
        let gain = self.gain_linear;

        for &mono in &self.scratch_mono {
            let filtered = if apply_hpf {
                self.hpf.process(mono)
            } else {
                mono
            };
            let amplified = filtered * gain;

            let processed = if apply_limiter {
                const THRESHOLD: f32 = 0.707; // -3 dBFS
                if amplified.abs() > THRESHOLD {
                    limiter_active = true;
                    apply_soft_knee(amplified, THRESHOLD)
                } else {
                    amplified
                }
            } else {
                if amplified.abs() >= 0.999 {
                    clipped = true;
                }
                amplified.clamp(-1.0, 1.0)
            };

            let abs_p = processed.abs();
            if abs_p > peak {
                peak = abs_p;
            }
            sum_sq += (processed as f64) * (processed as f64);

            let q = (processed.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out_i16.push(q);
        }

        finalize_meter(sum_sq, frames, peak, clipped, limiter_active)
    }
}

#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[inline]
pub fn linear_to_db(linear: f32) -> f32 {
    if linear <= 0.001 {
        -60.0
    } else {
        (20.0 * linear.log10()).clamp(-60.0, 0.0)
    }
}

fn finalize_meter(
    sum_sq: f64,
    frames: usize,
    peak: f32,
    clipped: bool,
    limiter_active: bool,
) -> MeterReadings {
    let rms = if frames > 0 {
        (sum_sq / (frames as f64)).sqrt() as f32
    } else {
        0.0
    };
    MeterReadings {
        rms_db: linear_to_db(rms),
        peak_db: linear_to_db(peak),
        peak_linear: peak.clamp(0.0, 1.0),
        clipped,
        limiter_active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digital_gain_amplifies_signal() {
        let mut dsp = AudioProcessor::new(DspConfig {
            gain_db: 12.0,
            soft_limiter: false,
            high_pass_enabled: false,
            voice_enhance: false,
            sample_rate: 48_000,
        });
        let input = vec![0.1_f32; 64];
        let mut out = Vec::new();
        dsp.process_interleaved_f32(&input, 1, &mut out);
        // +12 dB ~= 3.981x -> 0.1 * 3.981 * 32767 ~= 13045
        assert!(out[0] > 12_500 && out[0] < 13_500, "got {}", out[0]);
    }

    #[test]
    fn soft_limiter_prevents_hard_clipping() {
        let mut dsp = AudioProcessor::new(DspConfig {
            gain_db: 24.0,
            soft_limiter: true,
            high_pass_enabled: false,
            voice_enhance: false,
            sample_rate: 48_000,
        });
        let input = vec![0.5_f32; 64];
        let mut out = Vec::new();
        let meter = dsp.process_interleaved_f32(&input, 1, &mut out);
        assert!(meter.limiter_active);
        assert!(!meter.clipped);
        assert!(out.iter().all(|&s| s.abs() < 32_700));
    }

    #[test]
    fn high_pass_filter_removes_dc_offset() {
        let mut dsp = AudioProcessor::new(DspConfig {
            gain_db: 0.0,
            soft_limiter: false,
            high_pass_enabled: true,
            voice_enhance: false,
            sample_rate: 48_000,
        });
        let input = vec![0.4_f32; 48_000]; // 1s constant DC offset
        let mut out = Vec::new();
        dsp.process_interleaved_f32(&input, 1, &mut out);
        let tail_avg: f32 = out[40_000..]
            .iter()
            .map(|&s| (s as f32).abs())
            .sum::<f32>()
            / 8_000.0;
        assert!(tail_avg < 50.0, "DC tail not attenuated: {}", tail_avg);
    }

    #[test]
    fn stereo_downmix_averages_channels() {
        let mut dsp = AudioProcessor::new(DspConfig {
            gain_db: 0.0,
            soft_limiter: false,
            high_pass_enabled: false,
            voice_enhance: false,
            sample_rate: 48_000,
        });
        let input = vec![0.6_f32, 0.2_f32, -0.4_f32, 0.0_f32];
        let mut out = Vec::new();
        dsp.process_interleaved_f32(&input, 2, &mut out);
        assert_eq!(out.len(), 2);
        assert!((out[0] - (0.4 * 32767.0) as i16).abs() <= 2);
        assert!((out[1] - (-0.2 * 32767.0) as i16).abs() <= 2);
    }

    #[test]
    fn voice_enhance_attenuates_steady_background_hum_and_preserves_length() {
        let mut dsp = AudioProcessor::new(DspConfig {
            gain_db: 0.0,
            soft_limiter: false,
            high_pass_enabled: false,
            voice_enhance: true,
            sample_rate: 48_000,
        });
        // 0.5s of low-frequency 60 Hz hum + faint hiss
        let mut input = Vec::with_capacity(24_000);
        for i in 0..24_000 {
            let t = (i as f32) / 48_000.0;
            let hum = 0.08 * (2.0 * PI * 60.0 * t).sin();
            let hiss = (((i as u32).wrapping_mul(1103515245).wrapping_add(12345) & 0xFFFF) as f32
                / 65535.0
                - 0.5)
                * 0.04;
            input.push(hum + hiss);
        }
        let mut out = Vec::new();
        dsp.process_interleaved_f32(&input, 1, &mut out);
        assert_eq!(out.len(), input.len());

        // Tail after RNNoise converges should be noticeably quieter than input
        let in_rms = (input[12_000..].iter().map(|s| s * s).sum::<f32>() / 12_000.0).sqrt();
        let out_rms = (out[12_000..]
            .iter()
            .map(|&s| {
                let f = (s as f32) / 32768.0;
                f * f
            })
            .sum::<f32>()
            / 12_000.0)
            .sqrt();
        assert!(
            out_rms < in_rms * 0.5,
            "expected RNNoise to attenuate steady noise: in_rms={}, out_rms={}",
            in_rms,
            out_rms
        );
    }
}
