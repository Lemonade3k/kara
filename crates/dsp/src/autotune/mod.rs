pub mod key_detect;
pub mod pitch;
pub mod shifter;

use crate::params::{AutotuneScale, EngineParams};
use pitch::YinDetector;
use shifter::SpliceShifter;

/// Low-latency real-time vocal pitch correction (YIN + period-synchronous splice shifter).
/// Zero heap allocations occur inside `process_sample`.
pub struct AutoTuner {
    sample_rate: f32,
    detector: YinDetector,
    shifter: SpliceShifter,
    hop_count: usize,
    hop_size: usize,

    // Smoothed pitch controller state
    ratio_cur: f32,
    ratio_target: f32,
    last_snap_midi: Option<i32>,
    hold_frames: u32,
    vibrato_est: f32,
    prev_midi: f32,
    prev_delta: f32,

    // Live UI readouts
    pub detected_midi: f32,
    pub target_midi: f32,
    pub voiced: bool,
    pub active_latency_ms: f32,
}

impl AutoTuner {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        // Evaluate pitch every ~1.33 ms (64 samples @ 48 kHz) like StageTune for fast tracking
        let hop_size = (sr / 750.0).round().max(32.0) as usize;
        Self {
            sample_rate: sr,
            detector: YinDetector::new(sr),
            shifter: SpliceShifter::new(sr),
            hop_count: 0,
            hop_size,
            ratio_cur: 1.0,
            ratio_target: 1.0,
            last_snap_midi: None,
            hold_frames: 0,
            vibrato_est: 0.0,
            prev_midi: 0.0,
            prev_delta: 0.0,
            detected_midi: 0.0,
            target_midi: 0.0,
            voiced: false,
            active_latency_ms: 0.0,
        }
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32, params: &EngineParams) -> f32 {
        self.detector.push(x);

        if !params.autotune_enabled {
            self.ratio_cur = 1.0;
            self.ratio_target = 1.0;
            self.last_snap_midi = None;
            self.voiced = false;
            self.detected_midi = 0.0;
            self.target_midi = 0.0;
            self.active_latency_ms = 0.0;
            // Keep shifter ring buffer warm for click-free enable
            let _ = self.shifter.process(x, 1.0, self.sample_rate / 220.0, false);
            return x;
        }

        self.hop_count += 1;
        if self.hop_count >= self.hop_size {
            self.hop_count = 0;
            self.update_pitch(params);
        }

        // Smooth pitch ratio toward target according to retune_speed_ms
        let eff_speed_ms = params.autotune_retune_ms.max(0.5);
        // Humanize gently loosens correction on long sustained notes
        let hold_sec = (self.hold_frames * self.hop_size as u32) as f32 / self.sample_rate;
        let human_factor = if hold_sec > 0.25 {
            1.0 + params.autotune_humanize * 2.5 * ((hold_sec - 0.25).min(0.8) / 0.8)
        } else {
            1.0
        };
        let coeff = 1.0 - (-1.0 / (self.sample_rate * eff_speed_ms * human_factor * 0.001)).exp();
        self.ratio_cur += (self.ratio_target - self.ratio_cur) * coeff;

        let period = if self.voiced && self.detected_midi > 20.0 {
            let hz = 440.0 * 2.0_f32.powf((self.detected_midi - 69.0) / 12.0);
            (self.sample_rate / hz.clamp(65.0, 1100.0)).clamp(32.0, 900.0)
        } else {
            self.sample_rate / 220.0
        };

        let out = self.shifter.process(x, self.ratio_cur, period, true);
        self.active_latency_ms = self.shifter.latency_ms() + 3.5; // + ~half-period detector lookback
        out
    }

    fn update_pitch(&mut self, params: &EngineParams) {
        let Some((freq_hz, confidence)) = self.detector.detect() else {
            self.voiced = false;
            self.ratio_target = 1.0;
            self.last_snap_midi = None;
            self.hold_frames = 0;
            self.vibrato_est *= 0.85;
            return;
        };

        if confidence < 0.72 {
            self.voiced = false;
            self.ratio_target = 1.0;
            self.hold_frames = 0;
            return;
        }

        let midi = 69.0 + 12.0 * (freq_hz / 440.0).log2();
        self.voiced = true;
        self.detected_midi = midi;

        // Lightweight vibrato estimator (tracks rapid periodic pitch sign reversals)
        let delta = if self.prev_midi > 0.0 {
            midi - self.prev_midi
        } else {
            0.0
        };
        let reversal = delta * self.prev_delta < 0.0 && delta.abs() > 0.015 && delta.abs() < 0.35;
        self.vibrato_est = (self.vibrato_est * 0.92 + if reversal { 0.35 } else { 0.0 }).min(1.0);
        self.prev_midi = midi;
        self.prev_delta = delta;

        let snapped = quantize_to_scale(
            midi,
            params.autotune_root,
            params.autotune_scale,
            self.last_snap_midi,
        );

        if self.last_snap_midi == Some(snapped) {
            self.hold_frames = self.hold_frames.saturating_add(1);
        } else {
            self.hold_frames = 0;
            self.last_snap_midi = Some(snapped);
        }
        self.target_midi = snapped as f32;

        // Compute correction in semitones with optional vibrato preservation
        let mut amount = params.autotune_amount.clamp(0.0, 1.0);
        if params.autotune_keep_vibrato > 0.0 {
            let vib_reduce = 1.0 - self.vibrato_est * params.autotune_keep_vibrato * 0.65;
            amount *= vib_reduce.clamp(0.2, 1.0);
        }

        let semitones = (snapped as f32 - midi) * amount;
        // Clamp safety range to ±6 semitones so stray glitches never jump wildly
        let clamped_st = semitones.clamp(-6.0, 6.0);
        self.ratio_target = 2.0_f32.powf(clamped_st / 12.0);
    }

    pub fn reset(&mut self) {
        self.detector.reset();
        self.shifter.reset();
        self.hop_count = 0;
        self.ratio_cur = 1.0;
        self.ratio_target = 1.0;
        self.last_snap_midi = None;
        self.hold_frames = 0;
        self.vibrato_est = 0.0;
        self.prev_midi = 0.0;
        self.prev_delta = 0.0;
        self.detected_midi = 0.0;
        self.target_midi = 0.0;
        self.voiced = false;
        self.active_latency_ms = 0.0;
    }
}

pub fn scale_mask(scale: AutotuneScale) -> [bool; 12] {
    match scale {
        AutotuneScale::Major => [true, false, true, false, true, true, false, true, false, true, false, true],
        AutotuneScale::Minor => [true, false, true, true, false, true, false, true, true, false, true, false],
        AutotuneScale::PentatonicMajor => [true, false, true, false, true, false, false, true, false, true, false, false],
        AutotuneScale::PentatonicMinor => [true, false, false, true, false, true, false, true, false, false, true, false],
        AutotuneScale::Chromatic => [true; 12],
    }
}

fn quantize_to_scale(midi: f32, root: u8, scale: AutotuneScale, last: Option<i32>) -> i32 {
    let mask = scale_mask(scale);
    let r = (root % 12) as i32;
    let base = midi.floor() as i32;
    let mut best_note = midi.round() as i32;
    let mut best_dist = f32::MAX;

    for cand in (base - 3)..=(base + 3) {
        let pc = ((cand - r).rem_euclid(12)) as usize;
        if mask[pc] {
            let d = (cand as f32 - midi).abs();
            if d < best_dist {
                best_dist = d;
                best_note = cand;
            }
        }
    }

    // 22-cent hysteresis prevents jittering back and forth near the midpoint between two notes
    if let Some(prev) = last {
        let pc = ((prev - r).rem_euclid(12)) as usize;
        if mask[pc] && (prev as f32 - midi).abs() <= best_dist + 0.22 {
            return prev;
        }
    }
    best_note
}
