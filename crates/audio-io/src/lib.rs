use kara_dsp::params::{EngineParams, TelemetrySnapshot};
use serde::{Deserialize, Serialize};

#[cfg(target_os = "windows")]
mod wasapi_win;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_bluetooth_like: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceList {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// IAudioClient3 Shared Low-Latency — keeps YouTube/Chrome/Spotify playing simultaneously without crackling.
    /// Exclusive Output was removed because it blocks browsers and introduces noise on 3.5mm/USB-C adapters.
    SharedLowLatency,
}

impl Default for OutputMode {
    fn default() -> Self {
        Self::SharedLowLatency
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Shared mode with AUDCLNT_STREAMOPTIONS_RAW to bypass Windows/Realtek slow APO effects.
    SharedRaw,
    /// WASAPI Exclusive event-driven stream — lowest mic latency (does not block speaker/YouTube output).
    Exclusive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamConfig {
    pub input_device_id: Option<String>,
    pub output_device_id: Option<String>,
    pub input_mode: InputMode,
    #[serde(default)]
    pub output_mode: OutputMode,
    pub buffer_frames: u32, // Requested period (e.g. 128, 256, 480)
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            input_device_id: None,
            output_device_id: None,
            input_mode: InputMode::SharedRaw,
            output_mode: OutputMode::SharedLowLatency,
            buffer_frames: 256,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStatus {
    pub running: bool,
    pub active_input_mode: String,
    pub active_output_mode: String,
    pub input_period_frames: u32,
    pub output_period_frames: u32,
    pub input_sample_rate: u32,
    pub output_sample_rate: u32,
    pub sample_rate: u32,
    pub input_min_period_ms: f32,
    pub output_min_period_ms: f32,
    pub bridge_fill_ms: f32,
    pub driver_latency_ms: f32,
    pub stream_latency_ms: f32,
    pub raw_capture_ok: bool,
    pub underruns: u64,
    pub overruns: u64,
    pub error: Option<String>,
    pub telemetry: TelemetrySnapshot,
}

impl Default for EngineStatus {
    fn default() -> Self {
        Self {
            running: false,
            active_input_mode: "stopped".into(),
            active_output_mode: "stopped".into(),
            input_period_frames: 0,
            output_period_frames: 0,
            input_sample_rate: 48_000,
            output_sample_rate: 48_000,
            sample_rate: 48_000,
            input_min_period_ms: 0.0,
            output_min_period_ms: 0.0,
            bridge_fill_ms: 0.0,
            driver_latency_ms: 0.0,
            stream_latency_ms: 0.0,
            raw_capture_ok: false,
            underruns: 0,
            overruns: 0,
            error: None,
            telemetry: TelemetrySnapshot::default(),
        }
    }
}

pub fn looks_like_bluetooth(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["bluetooth", "airpod", "buds", "hands-free", "handsfree", "wireless", "bt ", "tws"]
        .iter()
        .any(|kw| lower.contains(kw))
}

#[cfg(target_os = "windows")]
pub use wasapi_win::{list_devices, AudioHost};

#[cfg(not(target_os = "windows"))]
mod stub {
    use super::*;

    pub fn list_devices() -> Result<DeviceList, String> {
        Ok(DeviceList {
            inputs: vec![AudioDeviceInfo {
                id: "mock-in".into(),
                name: "Mock 3.5mm Microphone (Linux Dev Stub)".into(),
                is_default: true,
                is_bluetooth_like: false,
            }],
            outputs: vec![AudioDeviceInfo {
                id: "mock-out".into(),
                name: "Mock 3.5mm Speaker (Linux Dev Stub)".into(),
                is_default: true,
                is_bluetooth_like: false,
            }],
        })
    }

    pub struct AudioHost {
        params: EngineParams,
        running: bool,
        key_detecting: bool,
        has_profile: bool,
    }

    impl AudioHost {
        pub fn new(params: EngineParams) -> Self {
            Self {
                params,
                running: false,
                key_detecting: false,
                has_profile: false,
            }
        }

        pub fn start(&mut self, _config: StreamConfig) -> Result<(), String> {
            self.running = true;
            Ok(())
        }

        pub fn stop(&mut self) {
            self.running = false;
            self.key_detecting = false;
        }

        pub fn set_params(&mut self, params: EngineParams) {
            self.params = params;
        }

        pub fn clear_notches(&self) {}

        pub fn learn_noise_profile(&mut self) {
            self.has_profile = true;
        }

        pub fn clear_noise_profile(&mut self) {
            self.has_profile = false;
        }

        pub fn start_latency_probe(&self) {}

        pub fn set_key_detect(
            &mut self,
            enabled: bool,
            _output_device_id: Option<String>,
        ) -> Result<(), String> {
            self.key_detecting = enabled;
            Ok(())
        }

        pub fn status(&self) -> EngineStatus {
            let mut st = EngineStatus::default();
            st.running = self.running;
            st.active_input_mode = if self.running { "Linux Stub" } else { "stopped" }.into();
            st.active_output_mode = if self.running { "Linux Stub" } else { "stopped" }.into();
            st.raw_capture_ok = true;
            st.input_min_period_ms = 2.67;
            st.output_min_period_ms = 2.67;
            st.bridge_fill_ms = 5.33;
            st.driver_latency_ms = 5.33;
            st.stream_latency_ms = 10.66;
            st.telemetry.algo_latency_ms = (if self.params.denoise_enabled { 2.67_f32 } else { 0.0 }
                + if self.params.rnnoise_enabled { 10.0 } else { 0.0 }
                + if self.params.autotune_enabled { 5.2 } else { 0.0 })
            .max(0.25);
            st.telemetry.denoise_has_profile = self.has_profile;
            st.telemetry.key_detect_active = self.key_detecting;
            if self.key_detecting {
                st.telemetry.detected_key_root = Some(9);
                st.telemetry.detected_key_minor = true;
                st.telemetry.detected_key_confidence = 0.84;
            }
            st
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub use stub::{list_devices, AudioHost};
