use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

const MIN_VOICE_HZ: f32 = 70.0;
const MAX_VOICE_HZ: f32 = 1_050.0;
const YIN_THRESHOLD: f64 = 0.16;

/// Fast FFT-accelerated YIN pitch detector (de Cheveigné & Kawahara 2002).
/// Anchored on the newest samples in a circular buffer for minimum pitch-tracking latency.
/// Zero heap allocation inside `push` and `detect`.
pub struct YinDetector {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    win_size: usize,
    fft_size: usize,
    min_lag: usize,
    max_lag: usize,
    fft_fwd: Arc<dyn Fft<f64>>,
    fft_inv: Arc<dyn Fft<f64>>,
    buf_a: Vec<Complex<f64>>,
    buf_b: Vec<Complex<f64>>,
    diff: Vec<f64>,
    cmnd: Vec<f64>,
}

impl YinDetector {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        // Window of ~21.3 ms at 48 kHz (1024 samples) captures >= 1.5 cycles down to 70 Hz
        let win_size = (sr * 0.022).round().max(256.0) as usize;
        let max_lag = ((sr / MIN_VOICE_HZ).ceil() as usize).min(win_size - 8);
        let min_lag = ((sr / MAX_VOICE_HZ).floor() as usize).max(8);
        let fft_size = (win_size * 2).next_power_of_two();

        let mut planner = FftPlanner::<f64>::new();
        let fft_fwd = planner.plan_fft_forward(fft_size);
        let fft_inv = planner.plan_fft_inverse(fft_size);

        Self {
            sample_rate: sr,
            ring: vec![0.0; win_size],
            write: 0,
            win_size,
            fft_size,
            min_lag,
            max_lag,
            fft_fwd,
            fft_inv,
            buf_a: vec![Complex::new(0.0, 0.0); fft_size],
            buf_b: vec![Complex::new(0.0, 0.0); fft_size],
            diff: vec![0.0; max_lag + 2],
            cmnd: vec![1.0; max_lag + 2],
        }
    }

    #[inline]
    pub fn push(&mut self, sample: f32) {
        self.ring[self.write] = sample;
        self.write += 1;
        if self.write >= self.win_size {
            self.write = 0;
        }
    }

    /// Returns `Some((freq_hz, confidence))` when a clear monophonic vocal pitch is present.
    pub fn detect(&mut self) -> Option<(f32, f32)> {
        let w = self.win_size;
        let n = self.fft_size;

        // Compute RMS energy gate first so silence skips FFT work completely
        let mut energy = 0.0_f64;
        for i in 0..w {
            let v = self.ring[(self.write + i) % w] as f64;
            energy += v * v;
            self.buf_a[i] = Complex::new(v, 0.0);
        }
        let rms = (energy / w as f64).sqrt();
        if rms < 0.008 {
            return None;
        }
        for i in w..n {
            self.buf_a[i] = Complex::new(0.0, 0.0);
        }

        // Autocorrelation via FFT: r(tau) = IFFT(|FFT(x)|^2)
        // More accurately for YIN's anchored half-window:
        // d(tau) = sum_{j=0}^{W-1-tau} (x[j] - x[j+tau])^2
        self.fft_fwd.process(&mut self.buf_a);
        let inv_n = 1.0 / n as f64;
        for i in 0..n {
            let p = self.buf_a[i].norm_sqr();
            self.buf_b[i] = Complex::new(p, 0.0);
        }
        self.fft_inv.process(&mut self.buf_b);

        // Build cumulative squared energies for exact YIN difference normalization
        let mut prefix = 0.0_f64;
        let max_l = self.max_lag;
        let half_w = w;

        // Approximate energy terms using sliding window sums for O(max_lag) exact difference
        // For speed and zero allocations, compute prefix energy directly over the ring in buf_a.re
        self.buf_a[0].re = 0.0;
        for j in 0..half_w {
            let v = self.ring[(self.write + j) % half_w] as f64;
            prefix += v * v;
            self.buf_a[j + 1].re = prefix;
        }

        let total_e = self.buf_a[half_w].re;
        self.diff[0] = 0.0;
        self.cmnd[0] = 1.0;

        let mut running_sum = 0.0_f64;
        for tau in 1..=max_l {
            let e_left = self.buf_a[half_w - tau].re;
            let e_right = total_e - self.buf_a[tau].re;
            let ac = self.buf_b[tau].re * inv_n;
            let d = (e_left + e_right - 2.0 * ac).max(0.0);
            self.diff[tau] = d;
            running_sum += d;
            self.cmnd[tau] = if running_sum > 1e-12 {
                d * (tau as f64) / running_sum
            } else {
                1.0
            };
        }

        // Absolute threshold search for the FIRST dip below YIN_THRESHOLD
        let mut best_tau = 0usize;
        for tau in self.min_lag..=max_l {
            if self.cmnd[tau] < YIN_THRESHOLD {
                let mut t = tau;
                while t + 1 <= max_l && self.cmnd[t + 1] < self.cmnd[t] {
                    t += 1;
                }
                best_tau = t;
                break;
            }
        }

        // Fallback to global minimum if no dip crossed strict threshold
        if best_tau == 0 {
            let mut min_val = 1.0_f64;
            for tau in self.min_lag..=max_l {
                if self.cmnd[tau] < min_val {
                    min_val = self.cmnd[tau];
                    best_tau = tau;
                }
            }
            if min_val > 0.35 || best_tau == 0 {
                return None;
            }
        }

        // Parabolic interpolation around best_tau for sub-cent precision
        let refined_tau = if best_tau > 1 && best_tau < max_l {
            let s0 = self.cmnd[best_tau - 1];
            let s1 = self.cmnd[best_tau];
            let s2 = self.cmnd[best_tau + 1];
            let denom = 2.0 * (2.0 * s1 - s2 - s0);
            if denom.abs() > 1e-12 {
                best_tau as f64 + ((s2 - s0) / denom).clamp(-0.5, 0.5)
            } else {
                best_tau as f64
            }
        } else {
            best_tau as f64
        };

        let freq = self.sample_rate as f64 / refined_tau.max(1.0);
        if freq < MIN_VOICE_HZ as f64 || freq > MAX_VOICE_HZ as f64 {
            return None;
        }
        let confidence = (1.0 - self.cmnd[best_tau]).clamp(0.0, 1.0) as f32;
        Some((freq as f32, confidence))
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.write = 0;
        self.diff.fill(0.0);
        self.cmnd.fill(1.0);
    }
}
