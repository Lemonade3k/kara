use serde::{Deserialize, Serialize};

pub const DEFAULT_SAMPLE_RATE: f32 = 48_000.0;
pub const MAX_NOTCHES: usize = 12;
pub const SPECTRUM_BINS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HumFilterMode {
    Off,
    Hz50,
    Hz60,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutotuneScale {
    Major,
    Minor,
    PentatonicMajor,
    PentatonicMinor,
    Chromatic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineParams {
    // Levels
    pub mic_gain: f32,      // 0.0 .. 2.5 linear (default 1.0)
    pub master_gain: f32,   // 0.0 .. 1.5 linear (default 1.0)
    pub muted: bool,

    // Tone & filters
    pub hpf_hz: f32,        // 40 .. 200 Hz (default 85)
    pub lpf_hz: f32,        // 8000 .. 18000 Hz (default 15000)
    pub hum_filter: HumFilterMode,
    pub eq_low_db: f32,     // -12 .. +12 dB (200 Hz shelf)
    pub eq_mid_db: f32,     // -12 .. +12 dB (1.8 kHz bell)
    pub eq_high_db: f32,    // -12 .. +12 dB (6.5 kHz shelf)

    // Dynamics
    pub gate_enabled: bool,
    pub gate_threshold_db: f32, // -80 .. -25 dB (default -52)
    pub gate_floor_db: f32,     // -48 .. -6 dB (default -24)
    pub comp_amount: f32,       // 0.0 .. 1.0 (default 0.35)
    #[serde(default)]
    pub denoise_enabled: bool,  // Adaptive spectral denoiser (2.67 ms @ 48 kHz)
    #[serde(default = "default_denoise_strength")]
    pub denoise_strength: f32,  // 0.0 .. 1.0
    pub rnnoise_enabled: bool,  // Optional AI denoise (+10 ms algorithmic latency)

    // Anti-feedback (speakers)
    pub afs_enabled: bool,
    pub afs_sensitivity: f32,   // 0.0 .. 1.0 (default 0.55)
    pub ringout_mode: bool,     // Aggressive notch lock while calibrating room
    pub freq_shift_enabled: bool,
    pub freq_shift_hz: f32,     // -10 .. +10 Hz (default 4.0)

    // Echo (stereo ping-pong)
    pub echo_mix: f32,          // 0.0 .. 1.0
    pub echo_time_ms: f32,      // 60 .. 800 ms
    pub echo_feedback: f32,     // 0.0 .. 0.85
    pub echo_tone_hz: f32,      // 1200 .. 8000 Hz low-pass damping

    // Reverb (stereo Freeverb + pre-delay)
    pub reverb_mix: f32,        // 0.0 .. 1.0
    pub reverb_size: f32,       // 0.0 .. 1.0 (room size / decay)
    pub reverb_damp: f32,       // 0.0 .. 1.0 (high-frequency damping)
    pub reverb_predelay_ms: f32,// 0 .. 120 ms

    // Auto-tune (Phase 4)
    #[serde(default)]
    pub autotune_enabled: bool,
    #[serde(default)]
    pub autotune_root: u8,              // 0 = C .. 11 = B
    #[serde(default = "default_scale")]
    pub autotune_scale: AutotuneScale,
    #[serde(default = "default_at_amount")]
    pub autotune_amount: f32,           // 0.0 .. 1.0
    #[serde(default = "default_at_retune")]
    pub autotune_retune_ms: f32,        // 0.5 .. 150 ms
    #[serde(default = "default_at_humanize")]
    pub autotune_humanize: f32,         // 0.0 .. 1.0
    #[serde(default = "default_at_vibrato")]
    pub autotune_keep_vibrato: f32,     // 0.0 .. 1.0
    #[serde(default = "default_follow_key")]
    pub autotune_follow_key: bool,
}

fn default_denoise_strength() -> f32 { 0.65 }
fn default_scale() -> AutotuneScale { AutotuneScale::Major }
fn default_at_amount() -> f32 { 0.85 }
fn default_at_retune() -> f32 { 25.0 }
fn default_at_humanize() -> f32 { 0.3 }
fn default_at_vibrato() -> f32 { 0.7 }
fn default_follow_key() -> bool { true }

impl Default for EngineParams {
    fn default() -> Self {
        Self {
            mic_gain: 1.0,
            master_gain: 1.0,
            muted: false,
            hpf_hz: 85.0,
            lpf_hz: 15_000.0,
            hum_filter: HumFilterMode::Hz50,
            eq_low_db: 0.0,
            eq_mid_db: 1.0,
            eq_high_db: 1.5,
            gate_enabled: true,
            gate_threshold_db: -52.0,
            gate_floor_db: -24.0,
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
            echo_time_ms: 260.0,
            echo_feedback: 0.34,
            echo_tone_hz: 3600.0,
            reverb_mix: 0.32,
            reverb_size: 0.62,
            reverb_damp: 0.42,
            reverb_predelay_ms: 24.0,
            autotune_enabled: false,
            autotune_root: 0,
            autotune_scale: AutotuneScale::Major,
            autotune_amount: 0.85,
            autotune_retune_ms: 25.0,
            autotune_humanize: 0.3,
            autotune_keep_vibrato: 0.7,
            autotune_follow_key: true,
        }
    }
}

impl EngineParams {
    pub fn sanitize(&mut self) {
        self.mic_gain = self.mic_gain.clamp(0.0, 2.5);
        self.master_gain = self.master_gain.clamp(0.0, 1.5);
        self.hpf_hz = self.hpf_hz.clamp(40.0, 220.0);
        self.lpf_hz = self.lpf_hz.clamp(6_000.0, 20_000.0);
        self.eq_low_db = self.eq_low_db.clamp(-12.0, 12.0);
        self.eq_mid_db = self.eq_mid_db.clamp(-12.0, 12.0);
        self.eq_high_db = self.eq_high_db.clamp(-12.0, 12.0);
        self.gate_threshold_db = self.gate_threshold_db.clamp(-80.0, -25.0);
        self.gate_floor_db = self.gate_floor_db.clamp(-60.0, -6.0);
        self.comp_amount = self.comp_amount.clamp(0.0, 1.0);
        self.denoise_strength = self.denoise_strength.clamp(0.0, 1.0);
        self.afs_sensitivity = self.afs_sensitivity.clamp(0.0, 1.0);
        self.freq_shift_hz = self.freq_shift_hz.clamp(-10.0, 10.0);
        self.echo_mix = self.echo_mix.clamp(0.0, 1.0);
        self.echo_time_ms = self.echo_time_ms.clamp(60.0, 800.0);
        self.echo_feedback = self.echo_feedback.clamp(0.0, 0.85);
        self.echo_tone_hz = self.echo_tone_hz.clamp(1_000.0, 9_000.0);
        self.reverb_mix = self.reverb_mix.clamp(0.0, 1.0);
        self.reverb_size = self.reverb_size.clamp(0.05, 0.98);
        self.reverb_damp = self.reverb_damp.clamp(0.0, 0.95);
        self.reverb_predelay_ms = self.reverb_predelay_ms.clamp(0.0, 120.0);
        self.autotune_root = self.autotune_root % 12;
        self.autotune_amount = self.autotune_amount.clamp(0.0, 1.0);
        self.autotune_retune_ms = self.autotune_retune_ms.clamp(0.5, 180.0);
        self.autotune_humanize = self.autotune_humanize.clamp(0.0, 1.0);
        self.autotune_keep_vibrato = self.autotune_keep_vibrato.clamp(0.0, 1.0);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VocalPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub echo_mix: f32,
    pub echo_time_ms: f32,
    pub echo_feedback: f32,
    pub echo_tone_hz: f32,
    pub reverb_mix: f32,
    pub reverb_size: f32,
    pub reverb_damp: f32,
    pub reverb_predelay_ms: f32,
    pub eq_low_db: f32,
    pub eq_mid_db: f32,
    pub eq_high_db: f32,
    pub comp_amount: f32,
}

pub fn builtin_presets() -> Vec<VocalPreset> {
    vec![
        VocalPreset {
            id: "karaoke".into(),
            name: "Phòng karaoke".into(),
            description: "Cân bằng echo ấm và reverb vừa phải, dễ hát nhất".into(),
            echo_mix: 0.28,
            echo_time_ms: 260.0,
            echo_feedback: 0.34,
            echo_tone_hz: 3600.0,
            reverb_mix: 0.32,
            reverb_size: 0.62,
            reverb_damp: 0.42,
            reverb_predelay_ms: 24.0,
            eq_low_db: 0.0,
            eq_mid_db: 1.0,
            eq_high_db: 1.5,
            comp_amount: 0.35,
        },
        VocalPreset {
            id: "ballad".into(),
            name: "Nhẹ nhàng".into(),
            description: "Reverb mềm, ít echo, hợp nhạc trữ tình / ballad".into(),
            echo_mix: 0.16,
            echo_time_ms: 220.0,
            echo_feedback: 0.24,
            echo_tone_hz: 3200.0,
            reverb_mix: 0.44,
            reverb_size: 0.72,
            reverb_damp: 0.48,
            reverb_predelay_ms: 35.0,
            eq_low_db: 1.0,
            eq_mid_db: 0.5,
            eq_high_db: 2.0,
            comp_amount: 0.3,
        },
        VocalPreset {
            id: "stage".into(),
            name: "Sân khấu".into(),
            description: "Không gian rộng, vang sâu, giọng sáng và dày".into(),
            echo_mix: 0.34,
            echo_time_ms: 340.0,
            echo_feedback: 0.42,
            echo_tone_hz: 4000.0,
            reverb_mix: 0.48,
            reverb_size: 0.80,
            reverb_damp: 0.36,
            reverb_predelay_ms: 42.0,
            eq_low_db: -1.0,
            eq_mid_db: 1.5,
            eq_high_db: 2.5,
            comp_amount: 0.5,
        },
        VocalPreset {
            id: "hall".into(),
            name: "Hội trường".into(),
            description: "Đuôi vang dài kiểu live concert".into(),
            echo_mix: 0.20,
            echo_time_ms: 400.0,
            echo_feedback: 0.30,
            echo_tone_hz: 3000.0,
            reverb_mix: 0.62,
            reverb_size: 0.88,
            reverb_damp: 0.32,
            reverb_predelay_ms: 55.0,
            eq_low_db: -1.5,
            eq_mid_db: 0.0,
            eq_high_db: 1.5,
            comp_amount: 0.4,
        },
        VocalPreset {
            id: "dry".into(),
            name: "Khô / MC".into(),
            description: "Tắt echo & reverb, giữ giọng rõ và sạch".into(),
            echo_mix: 0.0,
            echo_time_ms: 260.0,
            echo_feedback: 0.0,
            echo_tone_hz: 3600.0,
            reverb_mix: 0.0,
            reverb_size: 0.5,
            reverb_damp: 0.5,
            reverb_predelay_ms: 15.0,
            eq_low_db: -1.0,
            eq_mid_db: 2.0,
            eq_high_db: 1.0,
            comp_amount: 0.45,
        },
    ]
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct NotchInfo {
    pub active: bool,
    pub freq_hz: f32,
    pub depth_db: f32,
    pub q: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub mic_in_db: f32,
    pub mic_in_peak_db: f32,
    pub voice_db: f32,
    pub out_db: f32,
    pub out_peak_db: f32,
    pub comp_gr_db: f32,
    pub gate_open: bool,
    pub howl_detected: bool,
    pub duck_db: f32,
    pub notches: Vec<NotchInfo>,
    pub spectrum: Vec<f32>, // SPECTRUM_BINS values in dBFS (-90 .. 0)
    pub algo_latency_ms: f32,
    pub measured_latency_ms: Option<f32>,
    pub probe_running: bool,
    pub sample_rate: u32,
    pub rnnoise_available: bool,
    pub pitch_voiced: bool,
    pub detected_midi: f32,
    pub target_midi: f32,
    pub key_detect_active: bool,
    pub detected_key_root: Option<u8>,
    pub detected_key_minor: bool,
    pub detected_key_confidence: f32,
    pub denoise_learning: bool,
    pub denoise_has_profile: bool,
    pub denoise_learn_progress: f32,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            mic_in_db: -90.0,
            mic_in_peak_db: -90.0,
            voice_db: -90.0,
            out_db: -90.0,
            out_peak_db: -90.0,
            comp_gr_db: 0.0,
            gate_open: true,
            howl_detected: false,
            duck_db: 0.0,
            notches: Vec::new(),
            spectrum: vec![-90.0; SPECTRUM_BINS],
            algo_latency_ms: 0.5,
            measured_latency_ms: None,
            probe_running: false,
            sample_rate: DEFAULT_SAMPLE_RATE as u32,
            rnnoise_available: cfg!(feature = "rnnoise"),
            pitch_voiced: false,
            detected_midi: 0.0,
            target_midi: 0.0,
            key_detect_active: false,
            detected_key_root: None,
            detected_key_minor: false,
            detected_key_confidence: 0.0,
            denoise_learning: false,
            denoise_has_profile: false,
            denoise_learn_progress: 0.0,
        }
    }
}

#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    20.0 * (x.abs() + 1e-9).log10()
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db * 0.05)
}
