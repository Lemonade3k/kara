use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

const KEY_FFT_SIZE: usize = 8192;
const KEY_HOP_SIZE: usize = 4096;

// Classic Krumhansl–Kessler major & minor tonal hierarchy profiles
const K_MAJ: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const K_MIN: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

#[derive(Debug, Clone, Copy, Default)]
pub struct DetectedKey {
    pub root: u8,         // 0 = C .. 11 = B
    pub is_minor: bool,
    pub confidence: f32,  // 0.0 .. 1.0 Pearson correlation
    pub stable_streak: u32,
}

/// Real-time chromagram musical key detector (for WASAPI Loopback or backing track analysis).
pub struct KeyDetector {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    hop: usize,
    window: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    fft_buf: Vec<Complex<f32>>,
    chroma: [f32; 12],
    frames: u32,
    last_id: i32,
    streak: u32,
    pub latest: Option<DetectedKey>,
}

impl KeyDetector {
    pub fn new(sample_rate: f32) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(KEY_FFT_SIZE);
        let window = (0..KEY_FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (KEY_FFT_SIZE - 1) as f32).cos()))
            .collect();
        Self {
            sample_rate: sample_rate.max(8_000.0),
            ring: vec![0.0; KEY_FFT_SIZE],
            write: 0,
            hop: 0,
            window,
            fft,
            fft_buf: vec![Complex::new(0.0, 0.0); KEY_FFT_SIZE],
            chroma: [0.0; 12],
            frames: 0,
            last_id: -1,
            streak: 0,
            latest: None,
        }
    }

    pub fn push_samples(&mut self, samples: &[f32]) {
        for &s in samples {
            self.ring[self.write] = if s.is_finite() { s } else { 0.0 };
            self.write += 1;
            if self.write >= KEY_FFT_SIZE {
                self.write = 0;
            }
            self.hop += 1;
            if self.hop >= KEY_HOP_SIZE {
                self.hop = 0;
                self.analyze();
            }
        }
    }

    fn analyze(&mut self) {
        for i in 0..KEY_FFT_SIZE {
            let idx = (self.write + i) % KEY_FFT_SIZE;
            self.fft_buf[i] = Complex::new(self.ring[idx] * self.window[i], 0.0);
        }
        self.fft.process(&mut self.fft_buf);

        let bw = self.sample_rate / KEY_FFT_SIZE as f32;
        let lo = (80.0 / bw).ceil() as usize;
        let hi = ((2_200.0 / bw).floor() as usize).min(KEY_FFT_SIZE / 2 - 1);

        let mut frame_chroma = [0.0_f32; 12];
        let mut peak = 0.0_f32;
        let norm = 2.0 / (KEY_FFT_SIZE as f32 * 0.5);

        for bin in lo..=hi {
            let mag = self.fft_buf[bin].norm() * norm;
            if mag > peak {
                peak = mag;
            }
            let freq = bin as f32 * bw;
            let midi = 69.0 + 12.0 * (freq / 440.0).log2();
            let pc = (midi.round() as i32).rem_euclid(12) as usize;
            frame_chroma[pc] += mag;
        }

        // Ignore silence (-65 dBFS)
        if peak < 0.0005 {
            return;
        }

        let sum: f32 = frame_chroma.iter().sum();
        if sum <= 1e-6 {
            return;
        }

        for i in 0..12 {
            let v = frame_chroma[i] / sum;
            self.chroma[i] = if self.frames == 0 {
                v
            } else {
                self.chroma[i] * 0.88 + v * 0.12
            };
        }
        self.frames += 1;
        if self.frames < 4 {
            return;
        }

        let mut best_corr = -2.0_f32;
        let mut best_root = 0u8;
        let mut best_minor = false;
        let mut rotated = [0.0_f32; 12];

        for root in 0..12 {
            for i in 0..12 {
                rotated[i] = self.chroma[(i + root) % 12];
            }
            let c_maj = pearson(&rotated, &K_MAJ);
            if c_maj > best_corr {
                best_corr = c_maj;
                best_root = root as u8;
                best_minor = false;
            }
            let c_min = pearson(&rotated, &K_MIN);
            if c_min > best_corr {
                best_corr = c_min;
                best_root = root as u8;
                best_minor = true;
            }
        }

        let id = (best_root as i32) * 2 + if best_minor { 1 } else { 0 };
        if id == self.last_id {
            self.streak = self.streak.saturating_add(1);
        } else {
            self.last_id = id;
            self.streak = 1;
        }

        self.latest = Some(DetectedKey {
            root: best_root,
            is_minor: best_minor,
            confidence: best_corr.clamp(0.0, 1.0),
            stable_streak: self.streak,
        });
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.write = 0;
        self.hop = 0;
        self.chroma.fill(0.0);
        self.frames = 0;
        self.last_id = -1;
        self.streak = 0;
        self.latest = None;
    }
}

fn pearson(x: &[f32; 12], y: &[f32; 12]) -> f32 {
    let mx: f32 = x.iter().sum::<f32>() / 12.0;
    let my: f32 = y.iter().sum::<f32>() / 12.0;
    let mut num = 0.0_f32;
    let mut dx2 = 0.0_f32;
    let mut dy2 = 0.0_f32;
    for i in 0..12 {
        let a = x[i] - mx;
        let b = y[i] - my;
        num += a * b;
        dx2 += a * a;
        dy2 += b * b;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom > 1e-12 {
        num / denom
    } else {
        0.0
    }
}
