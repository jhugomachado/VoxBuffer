use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use crossbeam_channel::{bounded, Receiver, Sender};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use voxbuffer_core::engine::AudioChunkMsg;
use voxbuffer_core::{AppSettings, AudioProcessor, DspConfig, RecorderEngine};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Clone)]
pub struct SharedDspAtomics {
    gain_centi_db: Arc<AtomicI32>,
    soft_limiter: Arc<AtomicBool>,
    high_pass: Arc<AtomicBool>,
    voice_enhance: Arc<AtomicBool>,
    sample_rate: Arc<AtomicU32>,
}

impl SharedDspAtomics {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            gain_centi_db: Arc::new(AtomicI32::new((settings.gain_db * 100.0).round() as i32)),
            soft_limiter: Arc::new(AtomicBool::new(settings.soft_limiter)),
            high_pass: Arc::new(AtomicBool::new(settings.high_pass_filter)),
            voice_enhance: Arc::new(AtomicBool::new(settings.voice_enhance)),
            sample_rate: Arc::new(AtomicU32::new(48_000)),
        }
    }

    pub fn update_from_settings(&self, settings: &AppSettings) {
        self.gain_centi_db.store(
            (settings.gain_db.clamp(-12.0, 30.0) * 100.0).round() as i32,
            Ordering::Relaxed,
        );
        self.soft_limiter
            .store(settings.soft_limiter, Ordering::Relaxed);
        self.high_pass
            .store(settings.high_pass_filter, Ordering::Relaxed);
        self.voice_enhance
            .store(settings.voice_enhance, Ordering::Relaxed);
    }

    pub fn set_sample_rate(&self, sample_rate: u32) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> DspConfig {
        DspConfig {
            gain_db: (self.gain_centi_db.load(Ordering::Relaxed) as f32) / 100.0,
            soft_limiter: self.soft_limiter.load(Ordering::Relaxed),
            high_pass_enabled: self.high_pass.load(Ordering::Relaxed),
            voice_enhance: self.voice_enhance.load(Ordering::Relaxed),
            sample_rate: self.sample_rate.load(Ordering::Relaxed).max(8_000),
        }
    }
}

pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.name().ok());

    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };

    let mut result = Vec::new();
    for device in devices {
        let Ok(name) = device.name() else {
            continue;
        };
        let Ok(cfg) = device.default_input_config() else {
            continue;
        };
        let is_default = default_name
            .as_deref()
            .map(|dn| dn == name)
            .unwrap_or(false);
        result.push(AudioDeviceInfo {
            id: name.clone(),
            name,
            is_default,
            sample_rate: cfg.sample_rate().0,
            channels: cfg.channels(),
        });
    }

    result
}

enum CaptureCmd {
    SelectDevice(Option<String>),
    SetMonitoring {
        enabled: bool,
        reply: Sender<Result<bool, String>>,
    },
}

#[derive(Clone)]
pub struct AudioCaptureStatus {
    pub mic_error: Arc<Mutex<Option<String>>>,
    pub active_device_name: Arc<Mutex<Option<String>>>,
}

impl AudioCaptureStatus {
    pub fn new() -> Self {
        Self {
            mic_error: Arc::new(Mutex::new(None)),
            active_device_name: Arc::new(Mutex::new(None)),
        }
    }

    pub fn current(&self) -> (Option<String>, Option<String>) {
        (
            self.mic_error.lock().unwrap().clone(),
            self.active_device_name.lock().unwrap().clone(),
        )
    }
}

#[derive(Clone)]
pub struct AudioCaptureManager {
    cmd_tx: Sender<CaptureCmd>,
    pub dsp_atomics: SharedDspAtomics,
    pub status: AudioCaptureStatus,
    monitor_enabled: Arc<AtomicBool>,
}

impl AudioCaptureManager {
    pub fn start(
        app: AppHandle,
        engine: RecorderEngine,
        initial_settings: &AppSettings,
    ) -> Self {
        let dsp_atomics = SharedDspAtomics::from_settings(initial_settings);
        let status = AudioCaptureStatus::new();
        let monitor_enabled = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx): (Sender<CaptureCmd>, Receiver<CaptureCmd>) = bounded(16);

        let worker_dsp = dsp_atomics.clone();
        let worker_status = status.clone();
        let worker_engine = engine.clone();
        let worker_monitor = monitor_enabled.clone();
        let initial_device = initial_settings.selected_device_id.clone();

        thread::Builder::new()
            .name("voxbuffer-audio-capture".into())
            .spawn(move || {
                run_capture_loop(
                    app,
                    worker_engine,
                    worker_dsp,
                    worker_status,
                    worker_monitor,
                    cmd_rx,
                    initial_device,
                );
            })
            .expect("failed to spawn audio capture supervisor thread");

        Self {
            cmd_tx,
            dsp_atomics,
            status,
            monitor_enabled,
        }
    }

    pub fn select_device(&self, device_id: Option<String>) {
        let _ = self.cmd_tx.send(CaptureCmd::SelectDevice(device_id));
    }

    pub fn set_monitoring(&self, enabled: bool) -> Result<bool, String> {
        let (tx, rx) = bounded(1);
        self.cmd_tx
            .send(CaptureCmd::SetMonitoring { enabled, reply: tx })
            .map_err(|_| "Serviço de áudio indisponível.".to_string())?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "Tempo esgotado ao abrir saída de áudio.".to_string())?
    }

    pub fn is_monitoring(&self) -> bool {
        self.monitor_enabled.load(Ordering::Relaxed)
    }
}

fn run_capture_loop(
    app: AppHandle,
    engine: RecorderEngine,
    dsp_atomics: SharedDspAtomics,
    status: AudioCaptureStatus,
    monitor_enabled: Arc<AtomicBool>,
    cmd_rx: Receiver<CaptureCmd>,
    mut desired_device: Option<String>,
) {
    let mut active_stream: Option<Stream> = None;
    #[allow(unused_assignments, unused_variables)]
    let mut monitor_stream: Option<Stream> = None;
    let (monitor_tx, monitor_rx): (Sender<Vec<i16>>, Receiver<Vec<i16>>) = bounded(32);

    let open_stream_for = |device_id: &Option<String>, stream_slot: &mut Option<Stream>| {
        *stream_slot = None;
        match open_input_stream(
            device_id.as_deref(),
            &engine,
            &dsp_atomics,
            &monitor_enabled,
            &monitor_tx,
        ) {
            Ok((stream, dev_name, sr)) => {
                *stream_slot = Some(stream);
                *status.mic_error.lock().unwrap() = None;
                *status.active_device_name.lock().unwrap() = Some(dev_name);
                engine.reconfigure_sample_rate(sr);
            }
            Err(err) => {
                *status.mic_error.lock().unwrap() = Some(err);
                *status.active_device_name.lock().unwrap() = None;
            }
        }
    };

    open_stream_for(&desired_device, &mut active_stream);

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(CaptureCmd::SelectDevice(new_dev)) => {
                desired_device = new_dev;
                open_stream_for(&desired_device, &mut active_stream);
                if monitor_enabled.load(Ordering::Relaxed) {
                    monitor_stream = open_monitor_output_stream(
                        monitor_rx.clone(),
                        dsp_atomics.clone(),
                    )
                    .ok();
                }
            }
            Ok(CaptureCmd::SetMonitoring { enabled, reply }) => {
                monitor_stream = None;
                while monitor_rx.try_recv().is_ok() {}
                if enabled {
                    monitor_enabled.store(true, Ordering::Relaxed);
                    match open_monitor_output_stream(monitor_rx.clone(), dsp_atomics.clone()) {
                        Ok(stream) => {
                            monitor_stream = Some(stream);
                            let _ = reply.send(Ok(true));
                        }
                        Err(err) => {
                            monitor_enabled.store(false, Ordering::Relaxed);
                            monitor_stream = None;
                            let _ = reply.send(Err(err));
                        }
                    }
                } else {
                    monitor_enabled.store(false, Ordering::Relaxed);
                    let _ = reply.send(Ok(false));
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                let (err, dev) = status.current();
                let payload = engine.telemetry(err, dev);
                let _ = app.emit("voxbuffer://telemetry", &payload);
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                break;
            }
        }
    }
}

fn open_monitor_output_stream(
    rx: Receiver<Vec<i16>>,
    dsp_atomics: SharedDspAtomics,
) -> Result<Stream, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "Nenhum dispositivo de saída de áudio encontrado.".to_string())?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("Falha ao configurar saída de áudio: {}", e))?;

    let sample_format = supported.sample_format();
    let out_sr = supported.sample_rate().0.max(8_000);
    let out_channels = supported.channels().max(1) as usize;
    let stream_config: StreamConfig = supported.into();

    let mut queue: VecDeque<f32> = VecDeque::with_capacity(8192);
    let max_queue_len = (out_sr as usize / 10).max(2048); // ~100 ms max latency cap

    let pull_samples = move |out_frames: usize, dst: &mut Vec<f32>| {
        dst.clear();
        dst.reserve(out_frames);

        let in_sr = dsp_atomics.snapshot().sample_rate.max(8_000);
        while let Ok(chunk) = rx.try_recv() {
            if in_sr == out_sr {
                for s in chunk {
                    queue.push_back((s as f32) / 32768.0);
                }
            } else {
                // Lightweight linear resampling when mic SR != speaker SR
                let ratio = (in_sr as f64) / (out_sr as f64);
                let out_len = ((chunk.len() as f64) / ratio).round() as usize;
                for i in 0..out_len {
                    let src_pos = (i as f64) * ratio;
                    let idx0 = (src_pos.floor() as usize).min(chunk.len().saturating_sub(1));
                    let idx1 = (idx0 + 1).min(chunk.len().saturating_sub(1));
                    let frac = (src_pos - (idx0 as f64)) as f32;
                    let s0 = (chunk[idx0] as f32) / 32768.0;
                    let s1 = (chunk[idx1] as f32) / 32768.0;
                    queue.push_back(s0 + (s1 - s0) * frac);
                }
            }
        }

        // Prevent latency buildup
        if queue.len() > max_queue_len {
            let excess = queue.len() - (max_queue_len / 2);
            queue.drain(..excess);
        }

        for _ in 0..out_frames {
            dst.push(queue.pop_front().unwrap_or(0.0));
        }
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            let mut pull = pull_samples;
            let mut mono_buf = Vec::with_capacity(1024);
            device.build_output_stream(
                &stream_config,
                move |data: &mut [f32], _| {
                    let frames = data.len() / out_channels;
                    pull(frames, &mut mono_buf);
                    for (frame_idx, frame) in data.chunks_exact_mut(out_channels).enumerate() {
                        let s = mono_buf.get(frame_idx).copied().unwrap_or(0.0);
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                },
                |_| {},
                None,
            )
        }
        SampleFormat::I16 => {
            let mut pull = pull_samples;
            let mut mono_buf = Vec::with_capacity(1024);
            device.build_output_stream(
                &stream_config,
                move |data: &mut [i16], _| {
                    let frames = data.len() / out_channels;
                    pull(frames, &mut mono_buf);
                    for (frame_idx, frame) in data.chunks_exact_mut(out_channels).enumerate() {
                        let s = (mono_buf.get(frame_idx).copied().unwrap_or(0.0).clamp(-1.0, 1.0)
                            * 32767.0) as i16;
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                },
                |_| {},
                None,
            )
        }
        SampleFormat::U16 => {
            let mut pull = pull_samples;
            let mut mono_buf = Vec::with_capacity(1024);
            device.build_output_stream(
                &stream_config,
                move |data: &mut [u16], _| {
                    let frames = data.len() / out_channels;
                    pull(frames, &mut mono_buf);
                    for (frame_idx, frame) in data.chunks_exact_mut(out_channels).enumerate() {
                        let f = mono_buf.get(frame_idx).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                        let s = ((f * 32767.0) + 32768.0) as u16;
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                },
                |_| {},
                None,
            )
        }
        other => {
            return Err(format!("Formato de saída não suportado: {:?}", other));
        }
    }
    .map_err(|e| format!("Falha ao abrir saída de áudio: {}", e))?;

    stream
        .play()
        .map_err(|e| format!("Falha ao iniciar retorno de áudio: {}", e))?;

    Ok(stream)
}

fn find_input_device(preferred_id: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();

    if let Some(target) = preferred_id {
        if let Ok(devices) = host.input_devices() {
            for dev in devices {
                if let Ok(name) = dev.name() {
                    if name == target {
                        return Ok(dev);
                    }
                }
            }
        }
    }

    if let Some(default_dev) = host.default_input_device() {
        return Ok(default_dev);
    }

    if let Ok(mut devices) = host.input_devices() {
        if let Some(first) = devices.next() {
            return Ok(first);
        }
    }

    Err("Nenhum microfone encontrado no computador.".to_string())
}

fn open_input_stream(
    preferred_id: Option<&str>,
    engine: &RecorderEngine,
    dsp_atomics: &SharedDspAtomics,
    monitor_enabled: &Arc<AtomicBool>,
    monitor_tx: &Sender<Vec<i16>>,
) -> Result<(Stream, String, u32), String> {
    let device = find_input_device(preferred_id)?;
    let device_name = device
        .name()
        .unwrap_or_else(|_| "Microfone Padrão".to_string());
    let supported = device.default_input_config().map_err(|e| {
        format!(
            "Falha ao obter configuração do microfone '{}': {}",
            device_name, e
        )
    })?;

    let sample_format = supported.sample_format();
    let sample_rate = supported.sample_rate().0.max(8_000);
    let channels = supported.channels().max(1) as usize;
    let stream_config: StreamConfig = supported.into();

    dsp_atomics.set_sample_rate(sample_rate);
    let initial_cfg = dsp_atomics.snapshot();

    let audio_tx = engine.audio_sender();
    let mon_flag = monitor_enabled.clone();
    let mon_tx = monitor_tx.clone();

    let stream = match sample_format {
        SampleFormat::F32 => {
            let mut proc = AudioProcessor::new(initial_cfg);
            let mut scratch = Vec::with_capacity(2048);
            let atomics = dsp_atomics.clone();
            device.build_input_stream(
                &stream_config,
                move |data: &[f32], _| {
                    let cfg = atomics.snapshot();
                    if cfg != proc.config() {
                        proc.update_config(cfg);
                    }
                    let meter = proc.process_interleaved_f32(data, channels, &mut scratch);
                    if mon_flag.load(Ordering::Relaxed) {
                        let _ = mon_tx.try_send(scratch.clone());
                    }
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                |_| {},
                None,
            )
        }
        SampleFormat::I16 => {
            let mut proc = AudioProcessor::new(initial_cfg);
            let mut scratch = Vec::with_capacity(2048);
            let atomics = dsp_atomics.clone();
            device.build_input_stream(
                &stream_config,
                move |data: &[i16], _| {
                    let cfg = atomics.snapshot();
                    if cfg != proc.config() {
                        proc.update_config(cfg);
                    }
                    let meter = proc.process_interleaved_i16(data, channels, &mut scratch);
                    if mon_flag.load(Ordering::Relaxed) {
                        let _ = mon_tx.try_send(scratch.clone());
                    }
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                |_| {},
                None,
            )
        }
        SampleFormat::U16 => {
            let mut proc = AudioProcessor::new(initial_cfg);
            let mut scratch = Vec::with_capacity(2048);
            let atomics = dsp_atomics.clone();
            device.build_input_stream(
                &stream_config,
                move |data: &[u16], _| {
                    let cfg = atomics.snapshot();
                    if cfg != proc.config() {
                        proc.update_config(cfg);
                    }
                    let meter = proc.process_interleaved_u16(data, channels, &mut scratch);
                    if mon_flag.load(Ordering::Relaxed) {
                        let _ = mon_tx.try_send(scratch.clone());
                    }
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                |_| {},
                None,
            )
        }
        other => {
            return Err(format!(
                "Formato de amostra não suportado pelo microfone: {:?}",
                other
            ));
        }
    }
    .map_err(|e| format!("Não foi possível abrir o microfone '{}': {}", device_name, e))?;

    stream
        .play()
        .map_err(|e| format!("Falha ao iniciar captura em '{}': {}", device_name, e))?;

    Ok((stream, device_name, sample_rate))
}
