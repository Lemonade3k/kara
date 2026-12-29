import { invoke } from "@tauri-apps/api/core";
import {
  DEFAULT_PARAMS,
  DEFAULT_STATUS,
  DeviceList,
  EngineParams,
  EngineStatus,
  FALLBACK_PRESETS,
  StreamConfig,
  VocalPreset,
} from "./types";

const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let mockRunning = false;
let mockKeyDetect = false;
let mockParams: EngineParams = { ...DEFAULT_PARAMS };
let mockNotches = [
  { active: true, freq_hz: 1240, depth_db: -10, q: 28 },
  { active: true, freq_hz: 3180, depth_db: -16, q: 28 },
];

export async function listAudioDevices(): Promise<DeviceList> {
  if (!isTauri()) {
    return {
      inputs: [
        {
          id: "mock-in-35",
          name: "Microphone (Realtek 3.5mm Audio)",
          is_default: true,
          is_bluetooth_like: false,
        },
        {
          id: "mock-in-usbc",
          name: "USB-C Audio Adapter Mic",
          is_default: false,
          is_bluetooth_like: false,
        },
      ],
      outputs: [
        {
          id: "mock-out-35",
          name: "Speakers (Realtek 3.5mm Audio)",
          is_default: true,
          is_bluetooth_like: false,
        },
        {
          id: "mock-out-usbc",
          name: "USB-C DAC Line Out",
          is_default: false,
          is_bluetooth_like: false,
        },
      ],
    };
  }
  return invoke<DeviceList>("list_audio_devices");
}

export async function getPresets(): Promise<VocalPreset[]> {
  if (!isTauri()) return FALLBACK_PRESETS;
  return invoke<VocalPreset[]>("get_presets");
}

export async function startEngine(config: StreamConfig): Promise<void> {
  if (!isTauri()) {
    mockRunning = true;
    return;
  }
  return invoke("start_engine", { config });
}

export async function stopEngine(): Promise<void> {
  if (!isTauri()) {
    mockRunning = false;
    return;
  }
  return invoke("stop_engine");
}

export async function updateParams(params: EngineParams): Promise<void> {
  if (!isTauri()) {
    mockParams = { ...params };
    return;
  }
  return invoke("update_params", { params });
}

export async function clearNotches(): Promise<void> {
  if (!isTauri()) {
    mockNotches = [];
    return;
  }
  return invoke("clear_notches");
}

let mockHasNoiseProfile = false;
export async function learnNoiseProfile(): Promise<void> {
  if (!isTauri()) {
    mockHasNoiseProfile = true;
    return;
  }
  return invoke("learn_noise_profile");
}

export async function clearNoiseProfile(): Promise<void> {
  if (!isTauri()) {
    mockHasNoiseProfile = false;
    return;
  }
  return invoke("clear_noise_profile");
}

export async function startLatencyProbe(): Promise<void> {
  if (!isTauri()) return;
  return invoke("start_latency_probe");
}

export async function setKeyDetect(
  enabled: boolean,
  outputDeviceId: string | null
): Promise<void> {
  if (!isTauri()) {
    mockKeyDetect = enabled;
    return;
  }
  return invoke("set_key_detect", { enabled, outputDeviceId });
}

export async function getStatus(): Promise<EngineStatus> {
  if (!isTauri()) {
    if (!mockRunning) {
      return {
        ...DEFAULT_STATUS,
        telemetry: {
          ...DEFAULT_STATUS.telemetry,
          algo_latency_ms: Math.max(
            0.25,
            (mockParams.denoise_enabled ? 2.67 : 0) +
              (mockParams.rnnoise_enabled ? 10.0 : 0) +
              (mockParams.autotune_enabled ? 5.2 : 0)
          ),
          notches: mockNotches,
          key_detect_active: mockKeyDetect,
          detected_key_root: mockKeyDetect ? 9 : null,
          detected_key_minor: mockKeyDetect,
          detected_key_confidence: mockKeyDetect ? 0.84 : 0,
          denoise_has_profile: mockHasNoiseProfile,
        },
      };
    }
    const t = Date.now() / 1000;
    const wave = (Math.sin(t * 2.6) * 0.5 + 0.5) * 28;
    const spectrum = Array.from({ length: 64 }, (_, i) => {
      const f = i / 63;
      const vocalBump = Math.exp(-Math.pow((f - 0.36) / 0.14, 2)) * (26 + wave * 0.5);
      const air = Math.exp(-Math.pow((f - 0.68) / 0.18, 2)) * 12;
      const noise = Math.sin(t * 7 + i * 1.4) * 3;
      return Math.max(-90, Math.min(-4, -68 + vocalBump + air + noise));
    });
    const detMidi = 69 + Math.sin(t * 1.7) * 0.25;
    return {
      running: true,
      active_input_mode: "IAudioClient3 Raw (256f)",
      active_output_mode: "IAudioClient3 (256f)",
      input_period_frames: 256,
      output_period_frames: 256,
      input_sample_rate: 48000,
      output_sample_rate: 48000,
      sample_rate: 48000,
      input_min_period_ms: 2.67,
      output_min_period_ms: 2.67,
      bridge_fill_ms: 5.33,
      driver_latency_ms: 5.33,
      stream_latency_ms: 10.66,
      raw_capture_ok: true,
      underruns: 0,
      overruns: 0,
      error: null,
      telemetry: {
        mic_in_db: -34 + wave * 0.45,
        mic_in_peak_db: -24 + wave * 0.45,
        voice_db: -28 + wave * 0.5,
        out_db: mockParams.muted ? -90 : -22 + wave * 0.48,
        out_peak_db: mockParams.muted ? -90 : -12 + wave * 0.4,
        comp_gr_db: -1.8 - wave * 0.08,
        gate_open: true,
        howl_detected: false,
        duck_db: 0,
        notches: mockNotches,
        spectrum,
        algo_latency_ms: Math.max(
          0.25,
          (mockParams.denoise_enabled ? 2.67 : 0) +
            (mockParams.rnnoise_enabled ? 10.0 : 0) +
            (mockParams.autotune_enabled ? 5.2 : 0)
        ),
        measured_latency_ms: 14.2,
        probe_running: false,
        sample_rate: 48000,
        rnnoise_available: true,
        pitch_voiced: mockParams.autotune_enabled,
        detected_midi: mockParams.autotune_enabled ? detMidi : 0,
        target_midi: mockParams.autotune_enabled ? 69 : 0,
        key_detect_active: mockKeyDetect,
        detected_key_root: mockKeyDetect ? 9 : null,
        detected_key_minor: mockKeyDetect,
        detected_key_confidence: mockKeyDetect ? 0.84 : 0,
        denoise_learning: false,
        denoise_has_profile: mockHasNoiseProfile,
        denoise_learn_progress: mockHasNoiseProfile ? 1 : 0,
      },
    };
  }
  return invoke<EngineStatus>("get_status");
}
