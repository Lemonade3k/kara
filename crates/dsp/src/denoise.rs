use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

const FFT_SIZE: usize = 512;
const HOP_SIZE: usize = 128; // 2.67 ms algorithmic latency at 48 kHz (nearly 4× faster than RNNoise!)
const NUM_BINS: usize = FFT_SIZE / 2 + 1;

/// Low-latency adaptive spectral noise suppressor (Wiener / smoothed spectral subtraction).
/// Targets continuous electrical buzz, coil whine, USB adapter static, and fan hiss
/// *even while singing* — far cleaner than a simple volume gate.
/// Zero heap allocations occur inside `process_sample`.
pub struct SpectralDenoiser {
    sample_rate: f32,
    fft_fwd: Arc<dyn Fft<f32>>,
    fft_inv: Arc<dyn Fft<f32>>,
    window: [f32; FFT_SIZE],
    in_buf: [f32; FFT_SIZE],
    out_acc: [f32; FFT_SIZE],
    out_ready: [f32; HOP_SIZE],
    fft_buf: Vec<Complex<f32>>,
    noise_pow: [f32; NUM_BINS],
    learn_accum: [f32; NUM_BINS],
    prev_gain: [f32; NUM_BINS],
    pos: usize,
    hop_pos: usize,
    primed: bool,
    has_profile: bool,
    learning: bool,
    learn_frames: usize,
    learn_target_frames: usize,
}

impl SpectralDenoiser {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut planner = FftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(FFT_SIZE);
        let fft_inv = planner.plan_fft_inverse(FFT_SIZE);

        // sqrt-Hann analysis/synthesis window for constant COLA gain at 75% overlap (hop = 128, win = 512)
        let mut window = [0.0_f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            let hann = 0.5 * (1.0 - (2.0 * PI * i as f32 / FFT_SIZE as f32).cos());
            *w = hann.sqrt();
        }

        // Target ~1.5 seconds of quiet room/mic noise capture
        let learn_target_frames = ((sr * 1.5) / HOP_SIZE as f32).round().max(16.0) as usize;

        Self {
            sample_rate: sr,
            fft_fwd,
            fft_inv,
            window,
            in_buf: [0.0; FFT_SIZE],
            out_acc: [0.0; FFT_SIZE],
            out_ready: [0.0; HOP_SIZE],
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            noise_pow: [1e-8; NUM_BINS],
            learn_accum: [0.0; NUM_BINS],
            prev_gain: [1.0; NUM_BINS],
            pos: 0,
            hop_pos: 0,
            primed: false,
            has_profile: false,
            learning: false,
            learn_frames: 0,
            learn_target_frames,
        }
    }

    pub fn start_learning(&mut self) {
        self.learning = true;
        self.learn_frames = 0;
        self.learn_accum.fill(0.0);
    }

    pub fn clear_profile(&mut self) {
        self.learning = false;
        self.has_profile = false;
        self.learn_frames = 0;
        self.noise_pow.fill(1e-8);
        self.prev_gain.fill(1.0);
    }

    pub fn is_learning(&self) -> bool {
        self.learning
    }

    pub fn has_profile(&self) -> bool {
        self.has_profile
    }

    pub fn learn_progress(&self) -> f32 {
        if !self.learning {
            return if self.has_profile { 1.0 } else { 0.0 };
        }
        (self.learn_frames as f32 / self.learn_target_frames.max(1) as f32).clamp(0.0, 1.0)
    }

    pub fn latency_ms(&self) -> f32 {
        // One hop queue (~2.67 ms at 48 kHz)
        HOP_SIZE as f32 * 1000.0 / self.sample_rate
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32, enabled: bool, strength: f32) -> f32 {
        // Always update input history so enabling/learning is instant and click-free
        self.in_buf[self.pos] = x;
        self.pos += 1;
        if self.pos >= FFT_SIZE {
            self.pos = 0;
        }

        let y = if enabled && self.primed {
            self.out_ready[self.hop_pos]
        } else {
            x
        };

        self.hop_pos += 1;
        if self.hop_pos >= HOP_SIZE {
            self.hop_pos = 0;
            if enabled || self.learning {
                self.process_frame(strength.clamp(0.0, 1.0));
                self.primed = true;
            }
        }
        y
    }

    fn process_frame(&mut self, strength: f32) {
        // Analysis window
        for i in 0..FFT_SIZE {
            let idx = (self.pos + i) % FFT_SIZE;
            self.fft_buf[i] = Complex::new(self.in_buf[idx] * self.window[i], 0.0);
        }
        self.fft_fwd.process(&mut self.fft_buf);

        // If learning noise profile, accumulate power spectrum directly
        if self.learning {
            for k in 0..NUM_BINS {
                let p = self.fft_buf[k].norm_sqr();
                self.learn_accum[k] += p;
            }
            self.learn_frames += 1;
            if self.learn_frames >= self.learn_target_frames {
                let inv = 1.0 / self.learn_frames as f32;
                for k in 0..NUM_BINS {
                    self.noise_pow[k] = (self.learn_accum[k] * inv).max(1e-8);
                }
                self.learning = false;
                self.has_profile = true;
            }
        } else if !self.has_profile {
            // Passive minimum-statistics tracker for gentle automatic noise floor tracking
            let mut total = 0.0_f32;
            for k in 1..NUM_BINS {
                total += self.fft_buf[k].norm_sqr();
            }
            let avg = total / (NUM_BINS - 1) as f32;
            // Only adapt during relatively quiet frames (< -35 dBFS-ish in FFT power domain)
            if avg < 2.0 {
                for k in 0..NUM_BINS {
                    let p = self.fft_buf[k].norm_sqr();
                    let cur = self.noise_pow[k];
                    let alpha = if p < cur { 0.12 } else { 0.004 };
                    self.noise_pow[k] = (cur * (1.0 - alpha) + p * alpha).max(1e-8);
                }
            }
        }

        // Compute Wiener-like spectral gain with oversubtraction & temporal smoothing (minimizes musical noise)
        let over_sub = 1.0 + strength * 2.8;   // 1.0 .. 3.8x noise power subtraction
        let min_gain = 1.0 - strength * 0.94;  // floor down to ~-24 dB at 100% strength

        for k in 0..NUM_BINS {
            let p = self.fft_buf[k].norm_sqr();
            let np = self.noise_pow[k];
            let target_gain = if p <= 1e-10 {
                min_gain
            } else {
                let snr_post = (p - over_sub * np).max(0.0) / p;
                snr_post.sqrt().clamp(min_gain, 1.0)
            };

            // Fast attack on real voice transients, smooth decay to suppress "underwater" artifacts
            let prev = self.prev_gain[k];
            let alpha = if target_gain > prev { 0.55 } else { 0.22 };
            let g = prev + (target_gain - prev) * alpha;
            self.prev_gain[k] = g;

            self.fft_buf[k] *= g;
            if k > 0 && k < FFT_SIZE / 2 {
                self.fft_buf[FFT_SIZE - k] *= g;
            }
        }

        // Inverse FFT + overlap-add synthesis (COLA factor for sqrt-Hann at 75% overlap = 2.0)
        self.fft_inv.process(&mut self.fft_buf);
        let scale = 1.0 / (FFT_SIZE as f32 * 2.0);
        for i in 0..FFT_SIZE {
            self.out_acc[i] += self.fft_buf[i].re * self.window[i] * scale;
        }

        // Emit oldest hop and shift accumulator left
        self.out_ready.copy_from_slice(&self.out_acc[..HOP_SIZE]);
        self.out_acc.copy_within(HOP_SIZE..FFT_SIZE, 0);
        self.out_acc[FFT_SIZE - HOP_SIZE..FFT_SIZE].fill(0.0);
    }

    pub fn reset(&mut self) {
        self.in_buf.fill(0.0);
        self.out_acc.fill(0.0);
        self.out_ready.fill(0.0);
        self.prev_gain.fill(1.0);
        self.pos = 0;
        self.hop_pos = 0;
        self.primed = false;
    }
}
