//! Native Windows 10/11 WASAPI low-latency audio engine.
//! Optimized for built-in 3.5 mm Realtek codecs and USB-C audio adapters (no ASIO drivers required):
//! - Input: tries Exclusive event-driven OR Shared Raw (`AUDCLNT_STREAMOPTIONS_RAW`) + `IAudioClient3`
//! - Output: defaults to `IAudioClient3` Shared Low-Latency so YouTube/Chrome/Spotify continue playing
//!   through the same speakers simultaneously, with optional Exclusive mode for minimum latency.
//! - Uses MMCSS `"Pro Audio"` thread priority and a lock-free ClockBridge to handle independent mic/speaker clocks.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use kara_dsp::autotune::key_detect::KeyDetector;
use kara_dsp::clock_bridge::ClockBridge;
use kara_dsp::params::{AutotuneScale, EngineParams, TelemetrySnapshot};
use kara_dsp::VocalEngine;
use rtrb::RingBuffer;
use wasapi::{
    initialize_mta, AudioClient, AudioClientProperties, DeviceEnumerator, Direction, SampleType,
    StreamMode, StreamOption, TimingMode, WaveFormat,
};
use windows::core::w;
use windows::Win32::System::Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW};

use crate::{
    looks_like_bluetooth, AudioDeviceInfo, DeviceList, EngineStatus, InputMode, OutputMode,
    StreamConfig,
};

const TARGET_SAMPLE_RATE: usize = 48_000;
const RING_CAP_FRAMES: usize = 8192;

pub fn list_devices() -> Result<DeviceList, String> {
    let _ = initialize_mta();
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("WASAPI init failed: {e}"))?;

    let default_in_id = enumerator
        .get_default_device(Direction::Capture)
        .and_then(|d| d.get_id())
        .ok();
    let default_out_id = enumerator
        .get_default_device(Direction::Render)
        .and_then(|d| d.get_id())
        .ok();

    let mut inputs = Vec::new();
    if let Ok(col) = enumerator.get_device_collection(Direction::Capture) {
        if let Ok(count) = col.get_nbr_devices() {
            for i in 0..count {
                if let Ok(dev) = col.get_device_at_index(i) {
                    if let (Ok(id), Ok(name)) = (dev.get_id(), dev.get_friendlyname()) {
                        let is_default = default_in_id.as_deref() == Some(id.as_str());
                        let is_bluetooth_like = looks_like_bluetooth(&name);
                        inputs.push(AudioDeviceInfo {
                            id,
                            name,
                            is_default,
                            is_bluetooth_like,
                        });
                    }
                }
            }
        }
    }

    let mut outputs = Vec::new();
    if let Ok(col) = enumerator.get_device_collection(Direction::Render) {
        if let Ok(count) = col.get_nbr_devices() {
            for i in 0..count {
                if let Ok(dev) = col.get_device_at_index(i) {
                    if let (Ok(id), Ok(name)) = (dev.get_id(), dev.get_friendlyname()) {
                        let is_default = default_out_id.as_deref() == Some(id.as_str());
                        let is_bluetooth_like = looks_like_bluetooth(&name);
                        outputs.push(AudioDeviceInfo {
                            id,
                            name,
                            is_default,
                            is_bluetooth_like,
                        });
                    }
                }
            }
        }
    }

    Ok(DeviceList { inputs, outputs })
}

struct KeyState {
    active: bool,
    root: Option<u8>,
    is_minor: bool,
    confidence: f32,
}

impl Default for KeyState {
    fn default() -> Self {
        Self {
            active: false,
            root: None,
            is_minor: false,
            confidence: 0.0,
        }
    }
}

struct SharedControl {
    stop_flag: AtomicBool,
    key_stop_flag: AtomicBool,
    clear_notches_flag: AtomicBool,
    learn_noise_flag: AtomicBool,
    clear_noise_flag: AtomicBool,
    start_probe_flag: AtomicBool,
    raw_capture_ok: AtomicBool,
    params: Mutex<EngineParams>,
    telemetry: Mutex<TelemetrySnapshot>,
    key_state: Mutex<KeyState>,
    active_input_mode: Mutex<String>,
    active_output_mode: Mutex<String>,
    error: Mutex<Option<String>>,
    input_period_frames: AtomicU32,
    output_period_frames: AtomicU32,
    input_sample_rate: AtomicU32,
    sample_rate: AtomicU32,
    input_min_period_us: AtomicU32,
    output_min_period_us: AtomicU32,
    bridge_fill_us: AtomicU32,
    latency_hns_sum: AtomicU64,
    underruns: AtomicU64,
    overruns: AtomicU64,
}

impl SharedControl {
    fn new(params: EngineParams) -> Self {
        Self {
            stop_flag: AtomicBool::new(false),
            key_stop_flag: AtomicBool::new(true),
            clear_notches_flag: AtomicBool::new(false),
            learn_noise_flag: AtomicBool::new(false),
            clear_noise_flag: AtomicBool::new(false),
            start_probe_flag: AtomicBool::new(false),
            raw_capture_ok: AtomicBool::new(false),
            params: Mutex::new(params),
            telemetry: Mutex::new(TelemetrySnapshot::default()),
            key_state: Mutex::new(KeyState::default()),
            active_input_mode: Mutex::new("stopped".into()),
            active_output_mode: Mutex::new("stopped".into()),
            error: Mutex::new(None),
            input_period_frames: AtomicU32::new(0),
            output_period_frames: AtomicU32::new(0),
            input_sample_rate: AtomicU32::new(TARGET_SAMPLE_RATE as u32),
            sample_rate: AtomicU32::new(TARGET_SAMPLE_RATE as u32),
            input_min_period_us: AtomicU32::new(0),
            output_min_period_us: AtomicU32::new(0),
            bridge_fill_us: AtomicU32::new(0),
            latency_hns_sum: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            overruns: AtomicU64::new(0),
        }
    }
}

pub struct AudioHost {
    shared: Arc<SharedControl>,
    capture_thread: Option<JoinHandle<()>>,
    render_thread: Option<JoinHandle<()>>,
    key_thread: Option<JoinHandle<()>>,
    running: bool,
}

impl AudioHost {
    pub fn new(params: EngineParams) -> Self {
        Self {
            shared: Arc::new(SharedControl::new(params)),
            capture_thread: None,
            render_thread: None,
            key_thread: None,
            running: false,
        }
    }

    pub fn start(&mut self, config: StreamConfig) -> Result<(), String> {
        self.stop();

        self.shared.stop_flag.store(false, Ordering::Release);
        self.shared.underruns.store(0, Ordering::Relaxed);
        self.shared.overruns.store(0, Ordering::Relaxed);
        self.shared.latency_hns_sum.store(0, Ordering::Relaxed);
        if let Ok(mut err) = self.shared.error.lock() {
            *err = None;
        }

        let (mut prod, mut cons) = RingBuffer::<f32>::new(RING_CAP_FRAMES);
        let shared_cap = Arc::clone(&self.shared);
        let shared_ren = Arc::clone(&self.shared);
        let cfg_cap = config.clone();
        let cfg_ren = config;

        let cap_handle = thread::Builder::new()
            .name("kara-wasapi-capture".into())
            .spawn(move || {
                if let Err(e) = run_capture(cfg_cap, shared_cap.clone(), &mut prod) {
                    if let Ok(mut err) = shared_cap.error.lock() {
                        *err = Some(format!("Mic error: {e}"));
                    }
                    shared_cap.stop_flag.store(true, Ordering::Release);
                }
            })
            .map_err(|e| format!("Failed to spawn capture thread: {e}"))?;

        let ren_handle = thread::Builder::new()
            .name("kara-wasapi-render".into())
            .spawn(move || {
                if let Err(e) = run_render(cfg_ren, shared_ren.clone(), &mut cons) {
                    if let Ok(mut err) = shared_ren.error.lock() {
                        *err = Some(format!("Speaker error: {e}"));
                    }
                    shared_ren.stop_flag.store(true, Ordering::Release);
                }
            })
            .map_err(|e| format!("Failed to spawn render thread: {e}"))?;

        self.capture_thread = Some(cap_handle);
        self.render_thread = Some(ren_handle);
        self.running = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.shared.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.capture_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.render_thread.take() {
            let _ = h.join();
        }
        self.running = false;
        if let Ok(mut m) = self.shared.active_input_mode.lock() {
            *m = "stopped".into();
        }
        if let Ok(mut m) = self.shared.active_output_mode.lock() {
            *m = "stopped".into();
        }
    }

    pub fn set_key_detect(
        &mut self,
        enabled: bool,
        output_device_id: Option<String>,
    ) -> Result<(), String> {
        self.shared.key_stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.key_thread.take() {
            let _ = h.join();
        }
        if let Ok(mut ks) = self.shared.key_state.lock() {
            ks.active = false;
            if !enabled {
                ks.root = None;
                ks.confidence = 0.0;
            }
        }
        if !enabled {
            return Ok(());
        }

        self.shared.key_stop_flag.store(false, Ordering::Release);
        let shared = Arc::clone(&self.shared);
        let handle = thread::Builder::new()
            .name("kara-wasapi-loopback-key".into())
            .spawn(move || {
                if let Err(e) = run_loopback_key_detect(output_device_id, shared.clone()) {
                    if let Ok(mut err) = shared.error.lock() {
                        *err = Some(format!("Loopback key error: {e}"));
                    }
                    if let Ok(mut ks) = shared.key_state.lock() {
                        ks.active = false;
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn loopback thread: {e}"))?;
        self.key_thread = Some(handle);
        Ok(())
    }

    pub fn set_params(&mut self, params: EngineParams) {
        if let Ok(mut p) = self.shared.params.lock() {
            *p = params;
        }
    }

    pub fn clear_notches(&self) {
        self.shared.clear_notches_flag.store(true, Ordering::Release);
    }

    pub fn learn_noise_profile(&self) {
        self.shared.learn_noise_flag.store(true, Ordering::Release);
    }

    pub fn clear_noise_profile(&self) {
        self.shared.clear_noise_flag.store(true, Ordering::Release);
    }

    pub fn start_latency_probe(&self) {
        self.shared.start_probe_flag.store(true, Ordering::Release);
    }

    pub fn status(&self) -> EngineStatus {
        let stopped_unexpectedly = self.running && self.shared.stop_flag.load(Ordering::Acquire);
        let active_input_mode = self
            .shared
            .active_input_mode
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let active_output_mode = self
            .shared
            .active_output_mode
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let error = self.shared.error.lock().ok().and_then(|e| e.clone());
        let mut telemetry = self
            .shared
            .telemetry
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default();
        if let Ok(ks) = self.shared.key_state.lock() {
            telemetry.key_detect_active = ks.active;
            telemetry.detected_key_root = ks.root;
            telemetry.detected_key_minor = ks.is_minor;
            telemetry.detected_key_confidence = ks.confidence;
        }

        let in_sr = self.shared.input_sample_rate.load(Ordering::Relaxed).max(1);
        let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(1);
        let in_p = self.shared.input_period_frames.load(Ordering::Relaxed);
        let out_p = self.shared.output_period_frames.load(Ordering::Relaxed);
        let hns = self.shared.latency_hns_sum.load(Ordering::Relaxed);
        let driver_ms = hns as f32 / 10_000.0;
        let bridge_ms = self.shared.bridge_fill_us.load(Ordering::Relaxed) as f32 / 1000.0;
        let in_min_ms = self.shared.input_min_period_us.load(Ordering::Relaxed) as f32 / 1000.0;
        let out_min_ms = self.shared.output_min_period_us.load(Ordering::Relaxed) as f32 / 1000.0;
        let period_ms = (in_p as f32 * 1000.0) / in_sr as f32 + (out_p as f32 * 1000.0) / sr as f32;
        let est_ms = driver_ms.max(period_ms) + bridge_ms;

        EngineStatus {
            running: self.running && !stopped_unexpectedly,
            active_input_mode,
            active_output_mode,
            input_period_frames: in_p,
            output_period_frames: out_p,
            input_sample_rate: in_sr,
            output_sample_rate: sr,
            sample_rate: sr,
            input_min_period_ms: in_min_ms,
            output_min_period_ms: out_min_ms,
            bridge_fill_ms: bridge_ms,
            driver_latency_ms: driver_ms,
            stream_latency_ms: est_ms,
            raw_capture_ok: self.shared.raw_capture_ok.load(Ordering::Relaxed),
            underruns: self.shared.underruns.load(Ordering::Relaxed),
            overruns: self.shared.overruns.load(Ordering::Relaxed),
            error,
            telemetry,
        }
    }
}

impl Drop for AudioHost {
    fn drop(&mut self) {
        self.stop();
        self.shared.key_stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.key_thread.take() {
            let _ = h.join();
        }
    }
}

fn run_loopback_key_detect(
    output_device_id: Option<String>,
    shared: Arc<SharedControl>,
) -> Result<(), String> {
    let _ = initialize_mta();
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("{e}"))?;
    let device = match output_device_id {
        Some(ref id) if !id.is_empty() => enumerator.get_device(id).map_err(|e| format!("{e}"))?,
        _ => enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| format!("{e}"))?,
    };

    let mut client = device.get_iaudioclient().map_err(|e| format!("{e}"))?;
    let mix = client.get_mixformat().map_err(|e| format!("{e}"))?;
    // PollingShared loopback never blocks when speaker output is idle
    client
        .initialize_client(
            &mix,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 500_000,
            },
            None,
        )
        .map_err(|e| format!("Loopback init failed: {e}"))?;

    let capture = client.get_audiocaptureclient().map_err(|e| format!("{e}"))?;
    let block_align = mix.get_blockalign() as usize;
    let channels = mix.get_nchannels() as usize;
    let sample_type = mix.get_subformat().unwrap_or(SampleType::Float);
    let bits = mix.get_bitspersample();
    let sr = mix.get_samplespersec() as f32;

    let mut detector = KeyDetector::new(sr);
    let mut raw_buf = vec![0u8; block_align * 4096];
    let mut mono_buf = vec![0.0_f32; 4096];

    if let Ok(mut ks) = shared.key_state.lock() {
        ks.active = true;
    }

    client.start_stream().map_err(|e| format!("{e}"))?;

    while !shared.key_stop_flag.load(Ordering::Acquire) {
        let mut got_any = false;
        loop {
            let next_frames = match capture.get_next_packet_size() {
                Ok(Some(n)) if n > 0 => n as usize,
                _ => break,
            };
            let need_bytes = next_frames * block_align;
            if need_bytes > raw_buf.len() {
                raw_buf.resize(need_bytes, 0);
            }
            if mono_buf.len() < next_frames {
                mono_buf.resize(next_frames, 0.0);
            }
            let (read_frames, _) = match capture.read_from_device(&mut raw_buf[..need_bytes]) {
                Ok(v) => v,
                Err(_) => break,
            };
            for f in 0..read_frames as usize {
                let off = f * block_align;
                mono_buf[f] = decode_mono_sample(
                    &raw_buf[off..off + block_align],
                    channels,
                    sample_type,
                    bits,
                );
            }
            if read_frames > 0 {
                got_any = true;
                detector.push_samples(&mono_buf[..read_frames as usize]);
            }
        }

        if let Some(k) = detector.latest {
            if let Ok(mut ks) = shared.key_state.lock() {
                ks.active = true;
                ks.root = Some(k.root);
                ks.is_minor = k.is_minor;
                ks.confidence = k.confidence;
            }
            if k.confidence >= 0.52 && k.stable_streak >= 3 {
                if let Ok(mut p) = shared.params.lock() {
                    if p.autotune_follow_key {
                        p.autotune_root = k.root;
                        p.autotune_scale = if k.is_minor {
                            AutotuneScale::Minor
                        } else {
                            AutotuneScale::Major
                        };
                    }
                }
            }
        }

        if !got_any {
            thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    let _ = client.stop_stream();
    if let Ok(mut ks) = shared.key_state.lock() {
        ks.active = false;
    }
    Ok(())
}

struct MmcssGuard(Option<windows::Win32::Foundation::HANDLE>);

impl MmcssGuard {
    fn enter_pro_audio() -> Self {
        let mut task_index = 0u32;
        let handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) }.ok();
        Self(handle)
    }
}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            unsafe {
                let _ = AvRevertMmThreadCharacteristics(h);
            }
        }
    }
}

fn open_capture_client(
    client: &mut AudioClient,
    mode: InputMode,
    requested_frames: u32,
) -> Result<(WaveFormat, String, u32, i64, bool, u32), String> {
    // Request RAW capture first so Realtek/Windows APOs don't add latency or color the vocal
    let props = AudioClientProperties::new().set_option(StreamOption::Raw);
    let raw_ok = client.set_properties(props).is_ok();

    let desired_f32_mono = WaveFormat::new(32, 32, SampleType::Float, TARGET_SAMPLE_RATE, 1, None);
    let desired_f32_stereo = WaveFormat::new(32, 32, SampleType::Float, TARGET_SAMPLE_RATE, 2, None);

    if mode == InputMode::Exclusive {
        if let Ok(fmt) = client
            .is_supported_exclusive_with_quirks(&desired_f32_mono)
            .or_else(|_| client.is_supported_exclusive_with_quirks(&desired_f32_stereo))
            .or_else(|_| {
                let s16 = WaveFormat::new(16, 16, SampleType::Int, TARGET_SAMPLE_RATE, 2, None);
                client.is_supported_exclusive_with_quirks(&s16)
            })
        {
            let (def_hns, min_hns) = client.get_device_period().unwrap_or((100_000, 30_000));
            let sr = fmt.get_samplespersec() as i64;
            let target_hns = ((requested_frames as i64) * 10_000_000 / sr.max(1))
                .clamp(min_hns, def_hns.max(min_hns));
            if client
                .initialize_client(
                    &fmt,
                    Direction::Capture,
                    StreamMode::EventsExclusive { period_hns: target_hns },
                    None,
                )
                .is_ok()
            {
                let lat = client.get_stream_latency().unwrap_or(0);
                let buf_frames = client.get_buffer_size().unwrap_or(requested_frames);
                let min_us = (min_hns / 10).max(0) as u32;
                return Ok((fmt, "WASAPI Exclusive Raw".into(), buf_frames, lat, raw_ok, min_us));
            }
        }
    }

    // Shared Low-Latency via IAudioClient3 (Raw mode when supported by driver)
    let mix = client
        .get_mixformat()
        .map_err(|e| format!("get_mixformat failed: {e}"))?;
    let mix_sr = mix.get_samplespersec().max(1);
    if let Ok(periods) = client.get_shared_mode_engine_period(&mix) {
        let min_us = ((periods.min as u64) * 1_000_000 / mix_sr as u64) as u32;
        let period = align_period(requested_frames, periods.min, periods.max, periods.fundamental);
        if client
            .initialize_shared_audio_stream(&mix, TimingMode::Events, period)
            .is_ok()
        {
            let lat = client.get_stream_latency().unwrap_or(0);
            let tag = if raw_ok { "IAudioClient3 Raw" } else { "IAudioClient3" };
            return Ok((mix, format!("{tag} ({period}f)"), period, lat, raw_ok, min_us));
        }
    }

    // Fallback: standard event-driven shared mode with min_hns (not huge def_hns!)
    let (def_hns, min_hns) = client.get_device_period().unwrap_or((100_000, 100_000));
    let req_hns = ((requested_frames as i64) * 10_000_000 / mix_sr as i64)
        .clamp(min_hns, def_hns.max(min_hns));
    client
        .initialize_client(
            &mix,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: req_hns,
            },
            None,
        )
        .map_err(|e| format!("Capture initialize_client failed: {e}"))?;
    let lat = client.get_stream_latency().unwrap_or(0);
    let buf_frames = client.get_buffer_size().unwrap_or(480);
    let min_us = (min_hns / 10).max(0) as u32;
    let tag = if raw_ok { "Shared Raw" } else { "Shared" };
    Ok((mix, format!("WASAPI {tag} ({buf_frames}f)"), buf_frames, lat, raw_ok, min_us))
}

fn open_render_client(
    client: &mut AudioClient,
    _mode: OutputMode,
    requested_frames: u32,
) -> Result<(WaveFormat, String, u32, i64, u32), String> {
    // Always use Shared Low-Latency (IAudioClient3) so YouTube/Chrome/Spotify continue playing
    // alongside KaraStudio without Exclusive mode noise or blocking.
    let mix = client
        .get_mixformat()
        .map_err(|e| format!("get_mixformat failed: {e}"))?;
    let mix_sr = mix.get_samplespersec().max(1);

    if let Ok(periods) = client.get_shared_mode_engine_period(&mix) {
        let min_us = ((periods.min as u64) * 1_000_000 / mix_sr as u64) as u32;
        let period = align_period(requested_frames, periods.min, periods.max, periods.fundamental);
        if client
            .initialize_shared_audio_stream(&mix, TimingMode::Events, period)
            .is_ok()
        {
            if let Ok(ctrl) = client.get_audiosessioncontrol() {
                let _ = ctrl.set_ducking_preference(true);
            }
            let lat = client.get_stream_latency().unwrap_or(0);
            return Ok((mix, format!("IAudioClient3 ({period}f)"), period, lat, min_us));
        }
    }

    let (def_hns, min_hns) = client.get_device_period().unwrap_or((100_000, 100_000));
    let req_hns = ((requested_frames as i64) * 10_000_000 / mix_sr as i64)
        .clamp(min_hns, def_hns.max(min_hns));
    client
        .initialize_client(
            &mix,
            Direction::Render,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: req_hns,
            },
            None,
        )
        .map_err(|e| format!("Render initialize_client failed: {e}"))?;
    if let Ok(ctrl) = client.get_audiosessioncontrol() {
        let _ = ctrl.set_ducking_preference(true);
    }
    let lat = client.get_stream_latency().unwrap_or(0);
    let buf_frames = client.get_buffer_size().unwrap_or(480);
    let min_us = (min_hns / 10).max(0) as u32;
    Ok((mix, format!("WASAPI Shared ({buf_frames}f)"), buf_frames, lat, min_us))
}

fn align_period(requested: u32, min: u32, max: u32, fundamental: u32) -> u32 {
    let f = fundamental.max(1);
    let req = requested.clamp(min, max.max(min));
    let k = (req / f).max(1);
    (k * f).clamp(min, max.max(min))
}

fn run_capture(
    cfg: StreamConfig,
    shared: Arc<SharedControl>,
    prod: &mut rtrb::Producer<f32>,
) -> Result<(), String> {
    let _ = initialize_mta();
    let _mmcss = MmcssGuard::enter_pro_audio();

    let enumerator = DeviceEnumerator::new().map_err(|e| format!("{e}"))?;
    let device = match cfg.input_device_id {
        Some(ref id) if !id.is_empty() => enumerator.get_device(id).map_err(|e| format!("{e}"))?,
        _ => enumerator
            .get_default_device(Direction::Capture)
            .map_err(|e| format!("{e}"))?,
    };

    let mut client = device.get_iaudioclient().map_err(|e| format!("{e}"))?;
    let (fmt, mode_label, period_frames, lat_hns, raw_ok, min_us) =
        open_capture_client(&mut client, cfg.input_mode, cfg.buffer_frames)?;
    let event = client.set_get_eventhandle().map_err(|e| format!("{e}"))?;
    let capture = client.get_audiocaptureclient().map_err(|e| format!("{e}"))?;

    if let Ok(mut m) = shared.active_input_mode.lock() {
        *m = mode_label;
    }
    shared.raw_capture_ok.store(raw_ok, Ordering::Relaxed);
    shared.input_sample_rate.store(fmt.get_samplespersec(), Ordering::Relaxed);
    shared.input_period_frames.store(period_frames, Ordering::Relaxed);
    shared.input_min_period_us.store(min_us, Ordering::Relaxed);
    shared.latency_hns_sum.fetch_add(lat_hns.max(0) as u64, Ordering::Relaxed);

    let block_align = fmt.get_blockalign() as usize;
    let channels = fmt.get_nchannels() as usize;
    let sample_type = fmt.get_subformat().unwrap_or(SampleType::Float);
    let bits = fmt.get_bitspersample();
    let mut raw_buf = vec![0u8; block_align * period_frames.max(2048) as usize * 2];

    client.start_stream().map_err(|e| format!("{e}"))?;

    while !shared.stop_flag.load(Ordering::Acquire) {
        if event.wait_for_event(50).is_err() {
            continue;
        }
        loop {
            let next_frames = match capture.get_next_packet_size() {
                Ok(Some(n)) if n > 0 => n as usize,
                _ => break,
            };
            let need_bytes = next_frames * block_align;
            if need_bytes > raw_buf.len() {
                raw_buf.resize(need_bytes, 0);
            }
            let (read_frames, _) = match capture.read_from_device(&mut raw_buf[..need_bytes]) {
                Ok(v) => v,
                Err(_) => break,
            };
            for f in 0..read_frames as usize {
                let frame_off = f * block_align;
                let mono = decode_mono_sample(&raw_buf[frame_off..frame_off + block_align], channels, sample_type, bits);
                let safe = if mono.is_finite() { mono } else { 0.0 };
                if prod.push(safe).is_err() {
                    shared.overruns.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    let _ = client.stop_stream();
    Ok(())
}

fn run_render(
    cfg: StreamConfig,
    shared: Arc<SharedControl>,
    cons: &mut rtrb::Consumer<f32>,
) -> Result<(), String> {
    let _ = initialize_mta();
    let _mmcss = MmcssGuard::enter_pro_audio();

    let enumerator = DeviceEnumerator::new().map_err(|e| format!("{e}"))?;
    let device = match cfg.output_device_id {
        Some(ref id) if !id.is_empty() => enumerator.get_device(id).map_err(|e| format!("{e}"))?,
        _ => enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| format!("{e}"))?,
    };

    let mut client = device.get_iaudioclient().map_err(|e| format!("{e}"))?;
    let (fmt, mode_label, period_frames, lat_hns, min_us) =
        open_render_client(&mut client, cfg.output_mode, cfg.buffer_frames)?;
    let event = client.set_get_eventhandle().map_err(|e| format!("{e}"))?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e}"))?;

    let sr = fmt.get_samplespersec();
    shared.sample_rate.store(sr, Ordering::Relaxed);
    shared.output_period_frames.store(period_frames, Ordering::Relaxed);
    shared.output_min_period_us.store(min_us, Ordering::Relaxed);
    shared.latency_hns_sum.fetch_add(lat_hns.max(0) as u64, Ordering::Relaxed);
    if let Ok(mut m) = shared.active_output_mode.lock() {
        *m = mode_label;
    }

    let block_align = fmt.get_blockalign() as usize;
    let channels = fmt.get_nchannels() as usize;
    let sample_type = fmt.get_subformat().unwrap_or(SampleType::Float);
    let bits = fmt.get_bitspersample();
    let buf_capacity = client.get_buffer_size().unwrap_or(period_frames.max(480)) as usize;

    let mut engine = VocalEngine::new(sr as f32);
    if let Ok(p) = shared.params.lock() {
        engine.set_params(p.clone());
    }

    // Tighter ClockBridge target fill (~4..10 ms) prevents unnecessary buffer bloat on USB-C & 3.5mm
    let target_fill = (period_frames.max(128) as usize).clamp(192, 480);
    let mut bridge = ClockBridge::new(8192, target_fill, 96);
    let mut last_in_sr = 0u32;

    // Cap shared-mode render queue depth to ~2 periods to avoid stuffing oversized Windows buffers
    let desired_pad = (period_frames.max(128) as usize * 2).min(buf_capacity);

    let mut drain_buf = vec![0.0_f32; 2048];
    let mut mic_buf = vec![0.0_f32; buf_capacity.max(2048)];
    let mut out_l = vec![0.0_f32; buf_capacity.max(2048)];
    let mut out_r = vec![0.0_f32; buf_capacity.max(2048)];
    let mut raw_out = vec![0u8; block_align * buf_capacity.max(2048)];

    let mut telemetry_accum = 0usize;
    let telemetry_interval = (sr as usize / 30).max(512); // ~30 fps meter/spectrum push

    client.start_stream().map_err(|e| format!("{e}"))?;

    while !shared.stop_flag.load(Ordering::Acquire) {
        if event.wait_for_event(50).is_err() {
            continue;
        }
        let padding = client.get_current_padding().unwrap_or(0) as usize;
        let avail = buf_capacity.saturating_sub(padding);
        let max_write = desired_pad.saturating_sub(padding);
        let frames = avail.min(max_write).min(mic_buf.len());
        if frames == 0 {
            continue;
        }

        // Sync capture sample-rate ratio dynamically (handles e.g. 44.1 kHz USB-C mic + 48 kHz 3.5mm speaker)
        let in_sr = shared.input_sample_rate.load(Ordering::Relaxed);
        if in_sr != last_in_sr && in_sr > 0 {
            bridge.set_sample_rates(in_sr, sr);
            last_in_sr = in_sr;
        }

        // Drain lock-free ring buffer from capture thread into clock-drift bridge
        let mut drained = 0usize;
        while drained < drain_buf.len() {
            match cons.pop() {
                Ok(s) => {
                    drain_buf[drained] = s;
                    drained += 1;
                }
                Err(_) => break,
            }
        }
        if drained > 0 {
            bridge.push(&drain_buf[..drained]);
        }
        bridge.pop_into(&mut mic_buf[..frames]);

        // Pull latest UI parameters without blocking audio callback
        if let Ok(p) = shared.params.try_lock() {
            engine.set_params(p.clone());
        }
        if shared.clear_notches_flag.swap(false, Ordering::AcqRel) {
            engine.clear_notches();
        }
        if shared.learn_noise_flag.swap(false, Ordering::AcqRel) {
            engine.learn_noise_profile();
        }
        if shared.clear_noise_flag.swap(false, Ordering::AcqRel) {
            engine.clear_noise_profile();
        }
        if shared.start_probe_flag.swap(false, Ordering::AcqRel) {
            engine.start_latency_probe();
        }

        engine.process_block(&mic_buf[..frames], &mut out_l[..frames], &mut out_r[..frames]);

        let out_bytes = frames * block_align;
        for f in 0..frames {
            let off = f * block_align;
            encode_stereo_sample(
                &mut raw_out[off..off + block_align],
                out_l[f],
                out_r[f],
                channels,
                sample_type,
                bits,
            );
        }
        let _ = render.write_to_device(&raw_out[..out_bytes], None);

        shared.underruns.store(bridge.underruns, Ordering::Relaxed);
        shared.overruns.store(bridge.overruns, Ordering::Relaxed);
        let fill_us = (bridge.target_fill_frames() * 1_000_000.0 / in_sr.max(1) as f32) as u32;
        shared.bridge_fill_us.store(fill_us, Ordering::Relaxed);

        telemetry_accum += frames;
        if telemetry_accum >= telemetry_interval {
            telemetry_accum = 0;
            let snap = engine.take_telemetry();
            if let Ok(mut t) = shared.telemetry.try_lock() {
                *t = snap;
            }
        }
    }

    let _ = client.stop_stream();
    Ok(())
}

#[inline]
fn decode_mono_sample(frame: &[u8], channels: usize, sample_type: SampleType, bits: u16) -> f32 {
    if channels == 0 {
        return 0.0;
    }
    let ch_read = channels.min(2);
    let mut sum = 0.0_f32;
    for ch in 0..ch_read {
        let s = match (sample_type, bits) {
            (SampleType::Float, 32) => {
                let off = ch * 4;
                if off + 4 <= frame.len() {
                    f32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
                } else {
                    0.0
                }
            }
            (SampleType::Int, 16) => {
                let off = ch * 2;
                if off + 2 <= frame.len() {
                    i16::from_le_bytes([frame[off], frame[off + 1]]) as f32 / 32_768.0
                } else {
                    0.0
                }
            }
            (SampleType::Int, 24) => {
                let off = ch * 3;
                if off + 3 <= frame.len() {
                    let v = ((frame[off] as i32)
                        | ((frame[off + 1] as i32) << 8)
                        | ((frame[off + 2] as i32) << 16))
                        << 8
                        >> 8;
                    v as f32 / 8_388_608.0
                } else {
                    0.0
                }
            }
            (SampleType::Int, 32) => {
                let off = ch * 4;
                if off + 4 <= frame.len() {
                    i32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
                        as f32
                        / 2_147_483_648.0
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        sum += s;
    }
    sum / ch_read as f32
}

#[inline]
fn encode_stereo_sample(
    frame: &mut [u8],
    l: f32,
    r: f32,
    channels: usize,
    sample_type: SampleType,
    bits: u16,
) {
    for ch in 0..channels {
        let v = if ch == 0 {
            l
        } else if ch == 1 {
            r
        } else {
            0.0
        }
        .clamp(-1.0, 1.0);

        match (sample_type, bits) {
            (SampleType::Float, 32) => {
                let off = ch * 4;
                if off + 4 <= frame.len() {
                    frame[off..off + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            (SampleType::Int, 16) => {
                let off = ch * 2;
                if off + 2 <= frame.len() {
                    let q = (v * 32_767.0) as i16;
                    frame[off..off + 2].copy_from_slice(&q.to_le_bytes());
                }
            }
            (SampleType::Int, 24) => {
                let off = ch * 3;
                if off + 3 <= frame.len() {
                    let q = (v * 8_388_607.0) as i32;
                    let b = q.to_le_bytes();
                    frame[off..off + 3].copy_from_slice(&b[..3]);
                }
            }
            (SampleType::Int, 32) => {
                let off = ch * 4;
                if off + 4 <= frame.len() {
                    let q = (v * 2_147_483_647.0) as i32;
                    frame[off..off + 4].copy_from_slice(&q.to_le_bytes());
                }
            }
            _ => {}
        }
    }
}
