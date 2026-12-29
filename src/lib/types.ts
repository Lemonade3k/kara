export type HumFilterMode = "off" | "hz50" | "hz60";
export type AutotuneScale =
  | "major"
  | "minor"
  | "pentatonic_major"
  | "pentatonic_minor"
  | "chromatic";
export type InputMode = "shared_raw" | "exclusive";
export type OutputMode = "shared_low_latency";

export const NOTE_NAMES = [
  "C",
  "C#",
  "D",
  "D#",
  "E",
  "F",
  "F#",
  "G",
  "G#",
  "A",
  "A#",
  "B",
] as const;

export const SCALE_OPTIONS: { value: AutotuneScale; label: string }[] = [
  { value: "major", label: "Trưởng" },
  { value: "minor", label: "Thứ" },
  { value: "pentatonic_major", label: "Ngũ cung trưởng" },
  { value: "pentatonic_minor", label: "Ngũ cung thứ" },
  { value: "chromatic", label: "Mọi nốt (Robot)" },
];

export interface EngineParams {
  mic_gain: number;
  master_gain: number;
  muted: boolean;

  hpf_hz: number;
  lpf_hz: number;
  hum_filter: HumFilterMode;
  eq_low_db: number;
  eq_mid_db: number;
  eq_high_db: number;

  gate_enabled: boolean;
  gate_threshold_db: number;
  gate_floor_db: number;
  comp_amount: number;
  denoise_enabled: boolean;
  denoise_strength: number;
  rnnoise_enabled: boolean;

  afs_enabled: boolean;
  afs_sensitivity: number;
  ringout_mode: boolean;
  freq_shift_enabled: boolean;
  freq_shift_hz: number;

  echo_mix: number;
  echo_time_ms: number;
  echo_feedback: number;
  echo_tone_hz: number;

  reverb_mix: number;
  reverb_size: number;
  reverb_damp: number;
  reverb_predelay_ms: number;

  autotune_enabled: boolean;
  autotune_root: number;
  autotune_scale: AutotuneScale;
  autotune_amount: number;
  autotune_retune_ms: number;
  autotune_humanize: number;
  autotune_keep_vibrato: number;
  autotune_follow_key: boolean;
}

export interface VocalPreset {
  id: string;
  name: string;
  description: string;
  echo_mix: number;
  echo_time_ms: number;
  echo_feedback: number;
  echo_tone_hz: number;
  reverb_mix: number;
  reverb_size: number;
  reverb_damp: number;
  reverb_predelay_ms: number;
  eq_low_db: number;
  eq_mid_db: number;
  eq_high_db: number;
  comp_amount: number;
}

export interface NotchInfo {
  active: boolean;
  freq_hz: number;
  depth_db: number;
  q: number;
}

export interface TelemetrySnapshot {
  mic_in_db: number;
  mic_in_peak_db: number;
  voice_db: number;
  out_db: number;
  out_peak_db: number;
  comp_gr_db: number;
  gate_open: boolean;
  howl_detected: boolean;
  duck_db: number;
  notches: NotchInfo[];
  spectrum: number[];
  algo_latency_ms: number;
  measured_latency_ms: number | null;
  probe_running: boolean;
  sample_rate: number;
  rnnoise_available: boolean;
  pitch_voiced: boolean;
  detected_midi: number;
  target_midi: number;
  key_detect_active: boolean;
  detected_key_root: number | null;
  detected_key_minor: boolean;
  detected_key_confidence: number;
  denoise_learning: boolean;
  denoise_has_profile: boolean;
  denoise_learn_progress: number;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  is_default: boolean;
  is_bluetooth_like: boolean;
}

export interface DeviceList {
  inputs: AudioDeviceInfo[];
  outputs: AudioDeviceInfo[];
}

export interface StreamConfig {
  input_device_id: string | null;
  output_device_id: string | null;
  input_mode: InputMode;
  output_mode: OutputMode;
  buffer_frames: number;
}

export interface EngineStatus {
  running: boolean;
  active_input_mode: string;
  active_output_mode: string;
  input_period_frames: number;
  output_period_frames: number;
  input_sample_rate: number;
  output_sample_rate: number;
  sample_rate: number;
  input_min_period_ms: number;
  output_min_period_ms: number;
  bridge_fill_ms: number;
  driver_latency_ms: number;
  stream_latency_ms: number;
  raw_capture_ok: boolean;
  underruns: number;
  overruns: number;
  error: string | null;
  telemetry: TelemetrySnapshot;
}

export const DEFAULT_PARAMS: EngineParams = {
  mic_gain: 1.0,
  master_gain: 1.0,
  muted: false,
  hpf_hz: 85,
  lpf_hz: 15000,
  hum_filter: "hz50",
  eq_low_db: 0,
  eq_mid_db: 1,
  eq_high_db: 1.5,
  gate_enabled: true,
  gate_threshold_db: -52,
  gate_floor_db: -24,
  comp_amount: 0.35,
  denoise_enabled: true,
  denoise_strength: 0.65,
  rnnoise_enabled: false,
  afs_enabled: true,
  afs_sensitivity: 0.55,
  ringout_mode: false,
  freq_shift_enabled: false,
  freq_shift_hz: 4.0,
  echo_mix: 0.28,
  echo_time_ms: 260,
  echo_feedback: 0.34,
  echo_tone_hz: 3600,
  reverb_mix: 0.32,
  reverb_size: 0.62,
  reverb_damp: 0.42,
  reverb_predelay_ms: 24,
  autotune_enabled: false,
  autotune_root: 0,
  autotune_scale: "major",
  autotune_amount: 0.85,
  autotune_retune_ms: 25,
  autotune_humanize: 0.3,
  autotune_keep_vibrato: 0.7,
  autotune_follow_key: true,
};

export const FALLBACK_PRESETS: VocalPreset[] = [
  {
    id: "karaoke",
    name: "Phòng karaoke",
    description: "Cân bằng echo ấm và reverb vừa phải, dễ hát nhất",
    echo_mix: 0.28,
    echo_time_ms: 260,
    echo_feedback: 0.34,
    echo_tone_hz: 3600,
    reverb_mix: 0.32,
    reverb_size: 0.62,
    reverb_damp: 0.42,
    reverb_predelay_ms: 24,
    eq_low_db: 0,
    eq_mid_db: 1,
    eq_high_db: 1.5,
    comp_amount: 0.35,
  },
  {
    id: "ballad",
    name: "Nhẹ nhàng",
    description: "Reverb mềm, ít echo, hợp nhạc trữ tình / ballad",
    echo_mix: 0.16,
    echo_time_ms: 220,
    echo_feedback: 0.24,
    echo_tone_hz: 3200,
    reverb_mix: 0.44,
    reverb_size: 0.72,
    reverb_damp: 0.48,
    reverb_predelay_ms: 35,
    eq_low_db: 1,
    eq_mid_db: 0.5,
    eq_high_db: 2,
    comp_amount: 0.3,
  },
  {
    id: "stage",
    name: "Sân khấu",
    description: "Không gian rộng, vang sâu, giọng sáng và dày",
    echo_mix: 0.34,
    echo_time_ms: 340,
    echo_feedback: 0.42,
    echo_tone_hz: 4000,
    reverb_mix: 0.48,
    reverb_size: 0.8,
    reverb_damp: 0.36,
    reverb_predelay_ms: 42,
    eq_low_db: -1,
    eq_mid_db: 1.5,
    eq_high_db: 2.5,
    comp_amount: 0.5,
  },
  {
    id: "hall",
    name: "Hội trường",
    description: "Đuôi vang dài kiểu live concert",
    echo_mix: 0.2,
    echo_time_ms: 400,
    echo_feedback: 0.3,
    echo_tone_hz: 3000,
    reverb_mix: 0.62,
    reverb_size: 0.88,
    reverb_damp: 0.32,
    reverb_predelay_ms: 55,
    eq_low_db: -1.5,
    eq_mid_db: 0,
    eq_high_db: 1.5,
    comp_amount: 0.4,
  },
  {
    id: "dry",
    name: "Khô / MC",
    description: "Tắt echo & reverb, giữ giọng rõ và sạch",
    echo_mix: 0,
    echo_time_ms: 260,
    echo_feedback: 0,
    echo_tone_hz: 3600,
    reverb_mix: 0,
    reverb_size: 0.5,
    reverb_damp: 0.5,
    reverb_predelay_ms: 15,
    eq_low_db: -1,
    eq_mid_db: 2,
    eq_high_db: 1,
    comp_amount: 0.45,
  },
];

export const DEFAULT_STATUS: EngineStatus = {
  running: false,
  active_input_mode: "stopped",
  active_output_mode: "stopped",
  input_period_frames: 0,
  output_period_frames: 0,
  input_sample_rate: 48000,
  output_sample_rate: 48000,
  sample_rate: 48000,
  input_min_period_ms: 0,
  output_min_period_ms: 0,
  bridge_fill_ms: 0,
  driver_latency_ms: 0,
  stream_latency_ms: 0,
  raw_capture_ok: false,
  underruns: 0,
  overruns: 0,
  error: null,
  telemetry: {
    mic_in_db: -90,
    mic_in_peak_db: -90,
    voice_db: -90,
    out_db: -90,
    out_peak_db: -90,
    comp_gr_db: 0,
    gate_open: true,
    howl_detected: false,
    duck_db: 0,
    notches: [],
    spectrum: new Array(64).fill(-90),
    algo_latency_ms: 2.67,
    measured_latency_ms: null,
    probe_running: false,
    sample_rate: 48000,
    rnnoise_available: true,
    pitch_voiced: false,
    detected_midi: 0,
    target_midi: 0,
    key_detect_active: false,
    detected_key_root: null,
    detected_key_minor: false,
    detected_key_confidence: 0,
    denoise_learning: false,
    denoise_has_profile: false,
    denoise_learn_progress: 0,
  },
};
