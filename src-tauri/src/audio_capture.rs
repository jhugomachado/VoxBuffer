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
    sample_rate: Arc<AtomicU32>,
}

impl SharedDspAtomics {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            gain_centi_db: Arc::new(AtomicI32::new((settings.gain_db * 100.0).round() as i32)),
            soft_limiter: Arc::new(AtomicBool::new(settings.soft_limiter)),
            high_pass: Arc::new(AtomicBool::new(settings.high_pass_filter)),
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
    }

    pub fn set_sample_rate(&self, sample_rate: u32) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> DspConfig {
        DspConfig {
            gain_db: (self.gain_centi_db.load(Ordering::Relaxed) as f32) / 100.0,
            soft_limiter: self.soft_limiter.load(Ordering::Relaxed),
            high_pass_enabled: self.high_pass.load(Ordering::Relaxed),
            sample_rate: self.sample_rate.load(Ordering::Relaxed).max(8_000),
        }
    }
}

pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok());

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

pub struct AudioCaptureManager {
    cmd_tx: Sender<CaptureCmd>,
    pub dsp_atomics: SharedDspAtomics,
    pub status: AudioCaptureStatus,
}

impl AudioCaptureManager {
    pub fn start(
        app: AppHandle,
        engine: RecorderEngine,
        initial_settings: &AppSettings,
    ) -> Self {
        let dsp_atomics = SharedDspAtomics::from_settings(initial_settings);
        let status = AudioCaptureStatus::new();
        let (cmd_tx, cmd_rx): (Sender<CaptureCmd>, Receiver<CaptureCmd>) = bounded(16);

        let worker_dsp = dsp_atomics.clone();
        let worker_status = status.clone();
        let worker_engine = engine.clone();
        let initial_device = initial_settings.selected_device_id.clone();

        thread::Builder::new()
            .name("voxbuffer-audio-capture".into())
            .spawn(move || {
                run_capture_loop(
                    app,
                    worker_engine,
                    worker_dsp,
                    worker_status,
                    cmd_rx,
                    initial_device,
                );
            })
            .expect("failed to spawn audio capture supervisor thread");

        Self {
            cmd_tx,
            dsp_atomics,
            status,
        }
    }

    pub fn select_device(&self, device_id: Option<String>) {
        let _ = self.cmd_tx.send(CaptureCmd::SelectDevice(device_id));
    }
}

fn run_capture_loop(
    app: AppHandle,
    engine: RecorderEngine,
    dsp_atomics: SharedDspAtomics,
    status: AudioCaptureStatus,
    cmd_rx: Receiver<CaptureCmd>,
    mut desired_device: Option<String>,
) {
    let mut active_stream: Option<Stream> = None;

    let open_stream_for = |device_id: &Option<String>,
                           stream_slot: &mut Option<Stream>| {
        *stream_slot = None;
        match open_input_stream(device_id.as_deref(), &engine, &dsp_atomics) {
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

    Err("Nenhum microfone de entrada encontrado no sistema.".to_string())
}

fn open_input_stream(
    preferred_id: Option<&str>,
    engine: &RecorderEngine,
    dsp_atomics: &SharedDspAtomics,
) -> Result<(Stream, String, u32), String> {
    let device = find_input_device(preferred_id)?;
    let device_name = device
        .name()
        .unwrap_or_else(|_| "Microfone Padrão".to_string());
    let supported = device
        .default_input_config()
        .map_err(|e| format!("Falha ao obter configuração do microfone '{}': {}", device_name, e))?;

    let sample_format = supported.sample_format();
    let sample_rate = supported.sample_rate().0.max(8_000);
    let channels = supported.channels().max(1) as usize;
    let stream_config: StreamConfig = supported.into();

    dsp_atomics.set_sample_rate(sample_rate);
    let initial_cfg = dsp_atomics.snapshot();

    let audio_tx = engine.audio_sender();
    let err_flag = || {
        // Error callback must remain non-blocking.
    };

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
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                move |_| err_flag(),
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
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                move |_| err_flag(),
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
                    let _ = audio_tx.try_send(AudioChunkMsg {
                        samples: scratch.clone(),
                        meter,
                    });
                },
                move |_| err_flag(),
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
