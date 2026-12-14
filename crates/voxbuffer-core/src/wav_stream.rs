use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// Accumulates peak amplitudes over fixed time windows (~100 ms) for waveform rendering.
#[derive(Debug, Clone)]
pub struct PeakAccumulator {
    window_samples: usize,
    current_count: usize,
    current_max: f32,
    peaks: Vec<f32>,
}

impl PeakAccumulator {
    pub fn new(sample_rate: u32) -> Self {
        let window_samples = ((sample_rate.max(8_000) as usize) / 10).max(1);
        Self {
            window_samples,
            current_count: 0,
            current_max: 0.0,
            peaks: Vec::new(),
        }
    }

    pub fn push_samples(&mut self, samples: &[i16]) {
        for &s in samples {
            let amp = (s.saturating_abs() as f32) / 32768.0;
            if amp > self.current_max {
                self.current_max = amp;
            }
            self.current_count += 1;
            if self.current_count >= self.window_samples {
                self.peaks.push(self.current_max.clamp(0.0, 1.0));
                self.current_count = 0;
                self.current_max = 0.0;
            }
        }
    }

    pub fn finish(mut self) -> Vec<f32> {
        if self.current_count > 0 {
            self.peaks.push(self.current_max.clamp(0.0, 1.0));
        }
        self.peaks
    }
}

/// Downsamples a peak array to at most `max_bins` buckets using max-pooling.
pub fn downsample_peaks(peaks: &[f32], max_bins: usize) -> Vec<f32> {
    if max_bins == 0 || peaks.is_empty() {
        return Vec::new();
    }
    if peaks.len() <= max_bins {
        return peaks.to_vec();
    }

    let mut result = Vec::with_capacity(max_bins);
    let len = peaks.len();
    for i in 0..max_bins {
        let start = (i * len) / max_bins;
        let end = (((i + 1) * len) / max_bins).max(start + 1).min(len);
        let mut bucket_max = 0.0_f32;
        for &v in &peaks[start..end] {
            if v > bucket_max {
                bucket_max = v;
            }
        }
        result.push(bucket_max);
    }
    result
}

#[derive(Debug, Clone)]
pub struct WavSummary {
    pub total_samples: u64,
    pub sample_rate: u32,
    pub duration_sec: f64,
    pub peaks: Vec<f32>,
}

/// Crash-safe streaming mono 16-bit PCM WAV writer that periodically updates the RIFF header.
pub struct StreamingWavWriter {
    writer: BufWriter<File>,
    sample_rate: u32,
    total_samples: u64,
    samples_since_sync: u64,
    sync_interval_samples: u64,
    peaks: PeakAccumulator,
    byte_scratch: Vec<u8>,
}

impl StreamingWavWriter {
    pub fn create(path: &Path, sample_rate: u32) -> io::Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        let header = build_wav_header(sample_rate, 0);
        writer.write_all(&header)?;
        writer.flush()?;

        let sr = sample_rate.max(8_000);
        Ok(Self {
            writer,
            sample_rate: sr,
            total_samples: 0,
            samples_since_sync: 0,
            sync_interval_samples: (sr as u64) * 2, // sync every ~2s
            peaks: PeakAccumulator::new(sr),
            byte_scratch: Vec::new(),
        })
    }

    pub fn write_samples(&mut self, samples: &[i16]) -> io::Result<()> {
        if samples.is_empty() {
            return Ok(());
        }

        self.peaks.push_samples(samples);

        self.byte_scratch.clear();
        self.byte_scratch.reserve(samples.len() * 2);
        for &s in samples {
            self.byte_scratch.extend_from_slice(&s.to_le_bytes());
        }

        self.writer.write_all(&self.byte_scratch)?;
        self.total_samples = self.total_samples.saturating_add(samples.len() as u64);
        self.samples_since_sync = self
            .samples_since_sync
            .saturating_add(samples.len() as u64);

        if self.samples_since_sync >= self.sync_interval_samples {
            self.sync_header()?;
            self.samples_since_sync = 0;
        }
        Ok(())
    }

    /// Flushes buffered audio and updates RIFF/data size headers in place.
    pub fn sync_header(&mut self) -> io::Result<()> {
        self.writer.flush()?;
        let data_bytes = self.total_samples.saturating_mul(2);
        let data_u32 = u32::try_from(data_bytes).unwrap_or(u32::MAX - 36);
        let riff_u32 = data_u32.saturating_add(36);

        let file = self.writer.get_mut();
        file.seek(SeekFrom::Start(4))?;
        file.write_all(&riff_u32.to_le_bytes())?;
        file.seek(SeekFrom::Start(40))?;
        file.write_all(&data_u32.to_le_bytes())?;
        file.seek(SeekFrom::End(0))?;
        Ok(())
    }

    pub fn total_samples(&self) -> u64 {
        self.total_samples
    }

    pub fn duration_sec(&self) -> f64 {
        (self.total_samples as f64) / (self.sample_rate as f64)
    }

    pub fn finalize(mut self) -> io::Result<WavSummary> {
        self.sync_header()?;
        self.writer.flush()?;
        let raw_peaks = self.peaks.finish();
        let peaks = downsample_peaks(&raw_peaks, 1500);
        Ok(WavSummary {
            total_samples: self.total_samples,
            sample_rate: self.sample_rate,
            duration_sec: (self.total_samples as f64) / (self.sample_rate as f64),
            peaks,
        })
    }
}

fn build_wav_header(sample_rate: u32, data_bytes: u32) -> [u8; 44] {
    let mut hdr = [0_u8; 44];
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let block_align: u16 = channels * (bits_per_sample / 8);
    let byte_rate: u32 = sample_rate * (block_align as u32);
    let riff_size: u32 = data_bytes.saturating_add(36);

    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&riff_size.to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16_u32.to_le_bytes()); // PCM chunk size
    hdr[20..22].copy_from_slice(&1_u16.to_le_bytes()); // PCM format = 1
    hdr[22..24].copy_from_slice(&channels.to_le_bytes());
    hdr[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    hdr[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    hdr[32..34].copy_from_slice(&block_align.to_le_bytes());
    hdr[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    hdr
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn streaming_wav_writer_produces_valid_hound_readable_wav() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("test.wav");
        let mut writer = StreamingWavWriter::create(&path, 16_000).unwrap();

        let chunk_a: Vec<i16> = (0..16_000).map(|i| ((i % 100) as i16) * 200).collect();
        let chunk_b: Vec<i16> = (0..24_000).map(|i| -((i % 80) as i16) * 150).collect();
        writer.write_samples(&chunk_a).unwrap();
        writer.write_samples(&chunk_b).unwrap();

        let summary = writer.finalize().unwrap();
        assert_eq!(summary.total_samples, 40_000);
        assert!((summary.duration_sec - 2.5).abs() < 1e-6);
        assert!(!summary.peaks.is_empty());

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);

        let read_samples: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(read_samples.len(), 40_000);
        assert_eq!(&read_samples[..16_000], chunk_a.as_slice());
        assert_eq!(&read_samples[16_000..], chunk_b.as_slice());
    }

    #[test]
    fn downsample_peaks_respects_max_bins() {
        let peaks: Vec<f32> = (0..3000).map(|i| (i as f32) / 3000.0).collect();
        let down = downsample_peaks(&peaks, 1500);
        assert_eq!(down.len(), 1500);
        assert!(down.last().unwrap() > &0.99);
    }
}
