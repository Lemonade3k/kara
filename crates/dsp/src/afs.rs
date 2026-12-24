use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::biquad::{Biquad, BiquadCoeffs};
use crate::params::{NotchInfo, MAX_NOTCHES, SPECTRUM_BINS};

const FFT_SIZE: usize = 4096;
const HOP_SIZE: usize = 512; // ~10.7 ms at 48 kHz; analyzer runs in parallel (0 latency on direct audio path)
const MAX_CANDIDATES: usize = 6;
const MIN_HOWL_HZ: f32 = 180.0;
const MAX_HOWL_HZ: f32 = 9_500.0;
const NOTCH_Q: f32 = 28.0;
const MAX_NOTCH_DEPTH_DB: f32 = -24.0;
const DEPLOY_STEP_DB: f32 = -8.0;

struct NotchSlot {
    active: bool,
    freq_hz: f32,
    depth_db: f32,
    q: f32,
    age: u64,
    filter: Biquad,
}

#[derive(Default, Clone, Copy)]
struct Candidate {
    freq_hz: f32,
    last_db: f32,
    start_db: f32,
    streak: u32,
    last_frame: u64,
}

/// Adaptive Feedback Suppression (AFS) with:
/// - Zero-latency direct path (12 pooled narrow IIR notches with click-free coefficient morphing)
/// - Parallel FFT analyzer using PNPR + relational harmonic gate (Waterschoot & Moonen 2011)
///   so rich sung notes are spared while narrow acoustic howls are caught rapidly
/// - Deepen-on-redeploy so persistent room modes deepen instead of consuming extra slots
/// - Ring-out calibration mode for fast room tuning before singing
pub struct AntiFeedback {
    sample_rate: f32,
    notches: Vec<NotchSlot>,
    deploy_counter: u64,
    ring_buf: Vec<f32>,
    ring_write: usize,
    hop_count: usize,
    window: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    fft_buf: Vec<Complex<f32>>,
    mag_db: Vec<f32>,
    candidates: [Candidate; MAX_CANDIDATES],
    frame_counter: u64,
    bin_ranges: [(usize, usize); SPECTRUM_BINS],
    pub spectrum_db: [f32; SPECTRUM_BINS],
    pub howl_active: bool,
    pub duck_request: bool,
    howl_hold_frames: u32,
}

impl AntiFeedback {
    pub fn new(sample_rate: f32) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);

        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();

        let notches = (0..MAX_NOTCHES)
            .map(|_| NotchSlot {
                active: false,
                freq_hz: 1000.0,
                depth_db: 0.0,
                q: NOTCH_Q,
                age: 0,
                filter: Biquad::new(sample_rate, 6.0),
            })
            .collect();

        let half = FFT_SIZE / 2;
        let bw = sample_rate / FFT_SIZE as f32;
        let min_f = 60.0_f32;
        let max_f = 16_000.0_f32.min(sample_rate * 0.45);
        let mut bin_ranges = [(1usize, 2usize); SPECTRUM_BINS];
        for (i, slot) in bin_ranges.iter_mut().enumerate() {
            let f0 = min_f * (max_f / min_f).powf(i as f32 / SPECTRUM_BINS as f32);
            let f1 = min_f * (max_f / min_f).powf((i + 1) as f32 / SPECTRUM_BINS as f32);
            let b0 = ((f0 / bw).floor() as usize).clamp(1, half - 2);
            let b1 = ((f1 / bw).ceil() as usize).clamp(b0 + 1, half - 1);
            *slot = (b0, b1);
        }

        Self {
            sample_rate,
            notches,
            deploy_counter: 0,
            ring_buf: vec![0.0; FFT_SIZE],
            ring_write: 0,
            hop_count: 0,
            window,
            fft,
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            mag_db: vec![-120.0; half],
            candidates: [Candidate::default(); MAX_CANDIDATES],
            frame_counter: 0,
            bin_ranges,
            spectrum_db: [-90.0; SPECTRUM_BINS],
            howl_active: false,
            duck_request: false,
            howl_hold_frames: 0,
        }
    }

    #[inline]
    pub fn process_sample(&mut self, mut x: f32, enabled: bool, sensitivity: f32, ringout: bool) -> f32 {
        // Direct audio path: pure IIR notches (0-sample latency)
        if enabled {
            for slot in &mut self.notches {
                if slot.active {
                    x = slot.filter.process(x);
                }
            }
        }

        // Feed analyzer with POST-notch, PRE-limiter signal so insufficient notches deepen themselves
        self.ring_buf[self.ring_write] = x;
        self.ring_write += 1;
        if self.ring_write >= FFT_SIZE {
            self.ring_write = 0;
        }
        self.hop_count += 1;
        if self.hop_count >= HOP_SIZE {
            self.hop_count = 0;
            self.analyze(enabled, sensitivity, ringout);
        }
        x
    }

    fn analyze(&mut self, enabled: bool, sensitivity: f32, ringout: bool) {
        self.frame_counter += 1;
        // Copy windowed signal in chronological order (zero allocation)
        for i in 0..FFT_SIZE {
            let idx = (self.ring_write + i) % FFT_SIZE;
            self.fft_buf[i] = Complex::new(self.ring_buf[idx] * self.window[i], 0.0);
        }
        self.fft.process(&mut self.fft_buf);

        let norm = 2.0 / (FFT_SIZE as f32 * 0.5); // Hann coherent gain compensation
        let half = FFT_SIZE / 2;
        for i in 0..half {
            let m = self.fft_buf[i].norm() * norm;
            self.mag_db[i] = (20.0 * (m + 1e-6).log10()).max(-100.0);
        }

        // Update 64 log-spaced spectrum bins for UI
        for (i, &(b0, b1)) in self.bin_ranges.iter().enumerate() {
            let mut pk = -100.0_f32;
            for b in b0..b1 {
                if self.mag_db[b] > pk {
                    pk = self.mag_db[b];
                }
            }
            let cur = self.spectrum_db[i];
            self.spectrum_db[i] = if pk > cur { pk } else { cur * 0.80 + pk * 0.20 };
        }

        if self.howl_hold_frames > 0 {
            self.howl_hold_frames -= 1;
            self.howl_active = true;
        } else {
            self.howl_active = false;
        }
        self.duck_request = false;

        if !enabled {
            return;
        }

        let sens = sensitivity.clamp(0.0, 1.0);
        let bw = self.sample_rate / FFT_SIZE as f32;
        let lo = (MIN_HOWL_HZ / bw).floor() as usize;
        let hi = ((MAX_HOWL_HZ / bw).ceil() as usize).min(half - 16);

        // Thresholds scale smoothly with sensitivity (and become more eager in ring-out mode)
        let min_level_db = if ringout {
            -46.0 + (1.0 - sens) * 10.0
        } else {
            -38.0 + (1.0 - sens) * 14.0
        };
        let min_pnpr_db = if ringout {
            16.0 + (1.0 - sens) * 6.0
        } else {
            19.0 + (1.0 - sens) * 9.0
        };
        let needed_streak: u32 = if ringout { 2 } else { 3 };
        let min_growth_db: f32 = if ringout { 0.0 } else { 2.5 };

        // Scan top 2 strongest local peaks per hop
        let mut best_bins = [(0usize, -120.0_f32); 2];
        for b in lo..hi {
            let v = self.mag_db[b];
            if v < min_level_db {
                continue;
            }
            if v >= self.mag_db[b - 1] && v >= self.mag_db[b + 1] {
                if v > best_bins[0].1 {
                    best_bins[1] = best_bins[0];
                    best_bins[0] = (b, v);
                } else if (b as isize - best_bins[0].0 as isize).abs() > 8 && v > best_bins[1].1 {
                    best_bins[1] = (b, v);
                }
            }
        }

        for &(bin, pk_db) in &best_bins {
            if bin == 0 {
                continue;
            }
            // PNPR: peak vs local spectral neighborhood (skip immediate peak lobe ±3 bins)
            let mut sum_db = 0.0;
            let mut cnt = 0.0;
            for k in (bin.saturating_sub(14))..=(bin + 14).min(half - 1) {
                if (k as isize - bin as isize).abs() > 3 {
                    sum_db += self.mag_db[k];
                    cnt += 1.0;
                }
            }
            if cnt < 4.0 {
                continue;
            }
            let pnpr = pk_db - (sum_db / cnt);
            if pnpr < min_pnpr_db {
                continue;
            }

            // Parabolic peak interpolation for exact notch center frequency
            let a = self.mag_db[bin - 1];
            let c = self.mag_db[bin + 1];
            let denom = a - 2.0 * pk_db + c;
            let delta = if denom.abs() > 1e-6 {
                (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let freq_hz = (bin as f32 + delta) * bw;

            // PHPR / Relational Harmonic Gate (Waterschoot & Moonen 2011):
            // Skip harmonic-rich vocal notes / instruments (unless ring-out mode is explicitly active).
            if !ringout && self.looks_harmonic(freq_hz, pk_db, bw) {
                continue;
            }

            // Update candidate tracker
            let frame = self.frame_counter;
            let mut matched = None;
            let mut oldest_idx = 0;
            let mut oldest_frame = u64::MAX;
            for (i, cand) in self.candidates.iter().enumerate() {
                if cand.frame_age(frame) <= 2 && (cand.freq_hz - freq_hz).abs() <= bw * 2.0 {
                    matched = Some(i);
                    break;
                }
                if cand.last_frame < oldest_frame {
                    oldest_frame = cand.last_frame;
                    oldest_idx = i;
                }
            }

            let idx = matched.unwrap_or(oldest_idx);
            let cand = &mut self.candidates[idx];
            if matched.is_some() {
                cand.freq_hz = cand.freq_hz * 0.5 + freq_hz * 0.5;
                cand.last_db = pk_db;
                cand.streak += 1;
                cand.last_frame = frame;
            } else {
                *cand = Candidate {
                    freq_hz,
                    last_db: pk_db,
                    start_db: pk_db,
                    streak: 1,
                    last_frame: frame,
                };
            }

            let growth = cand.last_db - cand.start_db;
            let strong_sustained = cand.streak >= needed_streak + 3 && pnpr >= min_pnpr_db + 4.0;
            if cand.streak >= needed_streak && (growth >= min_growth_db || strong_sustained || ringout) {
                let target_f = cand.freq_hz;
                // Reset tracker so the next hop measures post-notch signal freshly
                cand.streak = 0;
                cand.start_db = pk_db;
                self.deploy_or_deepen(target_f, ringout);
                self.howl_active = true;
                self.howl_hold_frames = 30; // ~320 ms indicator
                if !ringout && growth >= 4.0 {
                    self.duck_request = true;
                }
            }
        }
    }

    fn looks_harmonic(&self, freq_hz: f32, pk_db: f32, bw: f32) -> bool {
        let half = self.mag_db.len();
        let peak_around = |f: f32| -> f32 {
            let b = (f / bw).round() as isize;
            if b < 2 || b >= (half - 2) as isize {
                return -120.0;
            }
            let b = b as usize;
            self.mag_db[b - 1].max(self.mag_db[b]).max(self.mag_db[b + 1])
        };

        // A sung fundamental has strong 2f and 3f; an overtone has a strong fundamental f/2 or f/3.
        let h2 = peak_around(freq_hz * 2.0);
        let h3 = peak_around(freq_hz * 3.0);
        let sub2 = peak_around(freq_hz * 0.5);
        let sub3 = peak_around(freq_hz / 3.0);

        let upper_harmonics = (pk_db - h2) < 15.0 && (pk_db - h3) < 20.0;
        let is_overtone = (pk_db - sub2) < 12.0 || (pk_db - sub3) < 14.0;
        upper_harmonics || is_overtone
    }

    fn deploy_or_deepen(&mut self, freq_hz: f32, ringout: bool) {
        self.deploy_counter += 1;
        let age = self.deploy_counter;
        let q = if ringout { 24.0 } else { NOTCH_Q };

        // Deepen existing nearby notch instead of wasting a new slot
        for slot in &mut self.notches {
            if slot.active && ((slot.freq_hz - freq_hz).abs() / slot.freq_hz.max(1.0)) < 0.025 {
                let new_depth = (slot.depth_db + DEPLOY_STEP_DB).max(MAX_NOTCH_DEPTH_DB);
                slot.depth_db = new_depth;
                slot.freq_hz = slot.freq_hz * 0.6 + freq_hz * 0.4;
                slot.q = q;
                slot.age = age;
                slot.filter
                    .set_target(BiquadCoeffs::peaking(self.sample_rate, slot.freq_hz, q, new_depth));
                return;
            }
        }

        // Find an unused slot, or replace the oldest notch
        let target_idx = self
            .notches
            .iter()
            .position(|s| !s.active)
            .unwrap_or_else(|| {
                self.notches
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, s)| s.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });

        let slot = &mut self.notches[target_idx];
        slot.active = true;
        slot.freq_hz = freq_hz;
        slot.depth_db = -10.0;
        slot.q = q;
        slot.age = age;
        slot.filter
            .set_target(BiquadCoeffs::peaking(self.sample_rate, freq_hz, q, -10.0));
    }

    pub fn clear_notches(&mut self) {
        for slot in &mut self.notches {
            slot.active = false;
            slot.depth_db = 0.0;
            slot.filter.set_target(BiquadCoeffs::IDENTITY);
        }
        self.candidates = [Candidate::default(); MAX_CANDIDATES];
        self.howl_active = false;
        self.howl_hold_frames = 0;
    }

    pub fn active_notches(&self) -> Vec<NotchInfo> {
        self.notches
            .iter()
            .filter(|s| s.active)
            .map(|s| NotchInfo {
                active: true,
                freq_hz: s.freq_hz,
                depth_db: s.depth_db,
                q: s.q,
            })
            .collect()
    }

    pub fn reset(&mut self) {
        self.ring_buf.fill(0.0);
        self.ring_write = 0;
        self.hop_count = 0;
        for slot in &mut self.notches {
            slot.filter.reset();
        }
        self.candidates = [Candidate::default(); MAX_CANDIDATES];
        self.spectrum_db.fill(-90.0);
        self.howl_active = false;
        self.duck_request = false;
        self.howl_hold_frames = 0;
    }
}

impl Candidate {
    #[inline]
    fn frame_age(&self, now: u64) -> u64 {
        now.saturating_sub(self.last_frame)
    }
}
