use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::mem::MaybeUninit;
use std::path::Path;

use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, MonoPcm, Quality};

const CHUNK_SAMPLES: usize = 32_768;

/// Encodes mono 16-bit PCM samples to a 64 kbps mono MP3 file (~0.48 MB/min).
pub fn encode_mono_pcm_to_mp3(
    samples: &[i16],
    sample_rate: u32,
    output_path: &Path,
) -> io::Result<()> {
    let mut encoder = build_mono_encoder(sample_rate)?;
    let file = File::create(output_path)?;
    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    let mut mp3_buf: Vec<MaybeUninit<u8>> = Vec::new();

    for chunk in samples.chunks(CHUNK_SAMPLES) {
        let needed = mp3lame_encoder::max_required_buffer_size(chunk.len());
        if mp3_buf.len() < needed {
            mp3_buf.resize(needed, MaybeUninit::uninit());
        }
        let encoded_len = encoder
            .encode(MonoPcm(chunk), &mut mp3_buf[..needed])
            .map_err(|e| io::Error::other(format!("Erro ao codificar MP3: {:?}", e)))?;
        if encoded_len > 0 {
            // SAFETY: mp3lame_encoder guarantees the first `encoded_len` bytes are initialized.
            let slice = unsafe {
                std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, encoded_len)
            };
            writer.write_all(slice)?;
        }
    }

    let flush_needed = mp3lame_encoder::max_required_buffer_size(0).max(7200);
    if mp3_buf.len() < flush_needed {
        mp3_buf.resize(flush_needed, MaybeUninit::uninit());
    }
    let flushed_len = encoder
        .flush::<FlushNoGap>(&mut mp3_buf[..flush_needed])
        .map_err(|e| io::Error::other(format!("Erro ao finalizar MP3: {:?}", e)))?;
    if flushed_len > 0 {
        let slice =
            unsafe { std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, flushed_len) };
        writer.write_all(slice)?;
    }

    writer.flush()?;
    Ok(())
}

/// Streams a mono 16-bit PCM WAV file into a 64 kbps mono MP3 file with constant low RAM usage.
pub fn transcode_wav_to_mp3(wav_path: &Path, mp3_path: &Path) -> io::Result<()> {
    let in_file = File::open(wav_path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, in_file);

    let mut header = [0_u8; 44];
    reader.read_exact(&mut header)?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Cabeçalho WAV inválido para conversão MP3",
        ));
    }
    let sample_rate = u32::from_le_bytes([header[24], header[25], header[26], header[27]]).max(8_000);

    let mut encoder = build_mono_encoder(sample_rate)?;
    let out_file = File::create(mp3_path)?;
    let mut writer = BufWriter::with_capacity(64 * 1024, out_file);

    let mut raw_bytes = vec![0_u8; CHUNK_SAMPLES * 2];
    let mut pcm_chunk = Vec::with_capacity(CHUNK_SAMPLES);
    let mut mp3_buf: Vec<MaybeUninit<u8>> =
        vec![MaybeUninit::uninit(); mp3lame_encoder::max_required_buffer_size(CHUNK_SAMPLES)];

    loop {
        let n = read_full_or_eof(&mut reader, &mut raw_bytes)?;
        if n < 2 {
            break;
        }
        let sample_count = n / 2;
        pcm_chunk.clear();
        for pair in raw_bytes[..sample_count * 2].chunks_exact(2) {
            pcm_chunk.push(i16::from_le_bytes([pair[0], pair[1]]));
        }

        let needed = mp3lame_encoder::max_required_buffer_size(pcm_chunk.len());
        if mp3_buf.len() < needed {
            mp3_buf.resize(needed, MaybeUninit::uninit());
        }
        let encoded_len = encoder
            .encode(MonoPcm(&pcm_chunk), &mut mp3_buf[..needed])
            .map_err(|e| io::Error::other(format!("Erro ao codificar MP3: {:?}", e)))?;
        if encoded_len > 0 {
            let slice = unsafe {
                std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, encoded_len)
            };
            writer.write_all(slice)?;
        }
    }

    let flush_needed = mp3lame_encoder::max_required_buffer_size(0).max(7200);
    if mp3_buf.len() < flush_needed {
        mp3_buf.resize(flush_needed, MaybeUninit::uninit());
    }
    let flushed_len = encoder
        .flush::<FlushNoGap>(&mut mp3_buf[..flush_needed])
        .map_err(|e| io::Error::other(format!("Erro ao finalizar MP3: {:?}", e)))?;
    if flushed_len > 0 {
        let slice =
            unsafe { std::slice::from_raw_parts(mp3_buf.as_ptr() as *const u8, flushed_len) };
        writer.write_all(slice)?;
    }

    writer.flush()?;
    Ok(())
}

fn read_full_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = reader.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn build_mono_encoder(sample_rate: u32) -> io::Result<mp3lame_encoder::Encoder> {
    let mut builder = Builder::new()
        .ok_or_else(|| io::Error::other("Falha ao inicializar encoder MP3"))?;
    builder
        .set_num_channels(1)
        .map_err(|e| io::Error::other(format!("Erro canais MP3: {:?}", e)))?;
    builder
        .set_sample_rate(sample_rate.max(8_000))
        .map_err(|e| io::Error::other(format!("Erro sample rate MP3: {:?}", e)))?;
    builder
        .set_brate(Bitrate::Kbps64)
        .map_err(|e| io::Error::other(format!("Erro bitrate MP3: {:?}", e)))?;
    builder
        .set_quality(Quality::Good)
        .map_err(|e| io::Error::other(format!("Erro qualidade MP3: {:?}", e)))?;
    builder
        .build()
        .map_err(|e| io::Error::other(format!("Erro ao criar encoder MP3: {:?}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav_stream::StreamingWavWriter;
    use tempfile::tempdir;

    #[test]
    fn encodes_pcm_and_transcodes_wav_to_compact_mp3() {
        let dir = tempdir().unwrap();
        let sr = 48_000_u32;
        let samples: Vec<i16> = (0..sr as usize * 2)
            .map(|i| ((i as f32 * 0.04).sin() * 12_000.0) as i16)
            .collect();

        let mp3_direct = dir.path().join("direct.mp3");
        encode_mono_pcm_to_mp3(&samples, sr, &mp3_direct).unwrap();
        let direct_size = std::fs::metadata(&mp3_direct).unwrap().len();
        // 2s at 64 kbps ~= 16 KB (versus 192 KB WAV)
        assert!(direct_size > 8_000 && direct_size < 32_000, "got {}", direct_size);

        let wav_path = dir.path().join("src.wav");
        let mut wav = StreamingWavWriter::create(&wav_path, sr).unwrap();
        wav.write_samples(&samples).unwrap();
        wav.finalize().unwrap();

        let mp3_transcoded = dir.path().join("transcoded.mp3");
        transcode_wav_to_mp3(&wav_path, &mp3_transcoded).unwrap();
        let trans_size = std::fs::metadata(&mp3_transcoded).unwrap().len();
        assert!(trans_size > 8_000 && trans_size < 32_000, "got {}", trans_size);
    }
}
