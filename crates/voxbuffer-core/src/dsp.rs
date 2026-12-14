use std::f32::consts::{PI, SQRT_2};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct DspConfig {
    pub gain_db: f32,
    pub soft_limiter: bool,
    pub high_pass_enabled: bool,
    pub sample_rate: u32,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            gain_db: 6.0,
            soft_limiter: true,
            high_pass_enabled: true,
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
struct BiquadHighPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadHighPass {
    fn new(cutoff_hz: f32, sample_rate: u32) -> Self {
        let mut hpf = Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        };
        hpf.configure(cutoff_hz, sample_rate);
        hpf
    }

    fn configure(&mut self, cutoff_hz: f32, sample_rate: u32) {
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

/// Real-time audio processor: mono downmix, 80 Hz high-pass filter, digital gain,
/// soft-knee limiter, i16 quantization, and RMS/Peak/Clip metering.
pub struct AudioProcessor {
    config: DspConfig,
    gain_linear: f32,
    hpf: BiquadHighPass,
}

impl AudioProcessor {
    pub fn new(mut config: DspConfig) -> Self {
        config.gain_db = config.gain_db.clamp(-12.0, 30.0);
        config.sample_rate = config.sample_rate.max(8_000);
        let gain_linear = db_to_linear(config.gain_db);
        let hpf = BiquadHighPass::new(80.0, config.sample_rate);
        Self {
            config,
            gain_linear,
            hpf,
        }
    }

    pub fn config(&self) -> DspConfig {
        self.config
    }

    pub fn update_config(&mut self, mut new_config: DspConfig) {
        new_config.gain_db = new_config.gain_db.clamp(-12.0, 30.0);
        new_config.sample_rate = new_config.sample_rate.max(8_000);

        if new_config.sample_rate != self.config.sample_rate {
            self.hpf.configure(80.0, new_config.sample_rate);
        } else if new_config.high_pass_enabled && !self.config.high_pass_enabled {
            self.hpf.reset();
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
        out_i16.reserve(frames);

        let inv_ch = 1.0 / (ch as f32);
        let mut sum_sq = 0.0_f64;
        let mut peak = 0.0_f32;
        let mut clipped = false;
        let mut limiter_active = false;

        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += if s.is_finite() { s } else { 0.0 };
            }
            mono *= inv_ch;

            let processed = self.process_sample(mono, &mut clipped, &mut limiter_active);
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
        out_i16.reserve(frames);

        let inv_ch = 1.0 / (ch as f32);
        let mut sum_sq = 0.0_f64;
        let mut peak = 0.0_f32;
        let mut clipped = false;
        let mut limiter_active = false;

        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += (s as f32) / 32768.0;
            }
            mono *= inv_ch;

            let processed = self.process_sample(mono, &mut clipped, &mut limiter_active);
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
        out_i16.reserve(frames);

        let inv_ch = 1.0 / (ch as f32);
        let mut sum_sq = 0.0_f64;
        let mut peak = 0.0_f32;
        let mut clipped = false;
        let mut limiter_active = false;

        for frame in input.chunks_exact(ch) {
            let mut mono = 0.0_f32;
            for &s in frame {
                mono += ((s as f32) - 32768.0) / 32768.0;
            }
            mono *= inv_ch;

            let processed = self.process_sample(mono, &mut clipped, &mut limiter_active);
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

    #[inline]
    fn process_sample(
        &mut self,
        mono: f32,
        clipped: &mut bool,
        limiter_active: &mut bool,
    ) -> f32 {
        let filtered = if self.config.high_pass_enabled {
            self.hpf.process(mono)
        } else {
            mono
        };

        let amplified = filtered * self.gain_linear;

        if self.config.soft_limiter {
            const THRESHOLD: f32 = 0.707; // -3 dBFS
            let abs_a = amplified.abs();
            if abs_a > THRESHOLD {
                *limiter_active = true;
                let headroom = 1.0 - THRESHOLD;
                let excess = (abs_a - THRESHOLD) / headroom;
                let shaped = (THRESHOLD + headroom * excess.tanh()).min(0.985);
                amplified.signum() * shaped
            } else {
                amplified
            }
        } else {
            if amplified.abs() >= 0.999 {
                *clipped = true;
            }
            amplified.clamp(-1.0, 1.0)
        }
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
            sample_rate: 48_000,
        });
        let input = vec![0.6_f32, 0.2_f32, -0.4_f32, 0.0_f32];
        let mut out = Vec::new();
        dsp.process_interleaved_f32(&input, 2, &mut out);
        assert_eq!(out.len(), 2);
        assert!((out[0] - (0.4 * 32767.0) as i16).abs() <= 2);
        assert!((out[1] - (-0.2 * 32767.0) as i16).abs() <= 2);
    }
}
