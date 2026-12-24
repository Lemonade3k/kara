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
    /// IAudioClient3 shared low-latency stream — allows YouTube/Chrome/Spotify to play simultaneously.
    SharedLowLatency,
    /// WASAPI Exclusive event-driven stream — lowest possible latency, locks the speaker device.
    Exclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Shared mode with AUDCLNT_STREAMOPTIONS_RAW to bypass Windows/Realtek slow APO effects.
    SharedRaw,
    /// WASAPI Exclusive event-driven stream — lowest mic latency.
    Exclusive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamConfig {
    pub input_device_id: Option<String>,
    pub output_device_id: Option<String>,
    pub input_mode: InputMode,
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
    pub sample_rate: u32,
    pub stream_latency_ms: f32,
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
            sample_rate: 48_000,
            stream_latency_ms: 0.0,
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
    }

    impl AudioHost {
        pub fn new(params: EngineParams) -> Self {
            Self {
                params,
                running: false,
            }
        }

        pub fn start(&mut self, _config: StreamConfig) -> Result<(), String> {
            self.running = true;
            Ok(())
        }

        pub fn stop(&mut self) {
            self.running = false;
        }

        pub fn set_params(&mut self, params: EngineParams) {
            self.params = params;
        }

        pub fn clear_notches(&self) {}

        pub fn start_latency_probe(&self) {}

        pub fn status(&self) -> EngineStatus {
            let mut st = EngineStatus::default();
            st.running = self.running;
            st.active_input_mode = if self.running { "Linux Stub" } else { "stopped" }.into();
            st.active_output_mode = if self.running { "Linux Stub" } else { "stopped" }.into();
            st.telemetry.algo_latency_ms = if self.params.rnnoise_enabled { 10.0 } else { 0.25 };
            st
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub use stub::{list_devices, AudioHost};
