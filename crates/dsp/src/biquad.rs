use std::f64::consts::PI;

use crate::params::HumFilterMode;

/// Normalized Direct-Form-II Transposed biquad filter coefficients in `f64`
/// to prevent catastrophic cancellation on narrow 50/60 Hz hum notches and high-Q AFS filters at 48 kHz.
#[derive(Debug, Clone, Copy)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoeffs {
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn normalize(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let inv = 1.0 / a0.max(1e-18);
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
        }
    }

    pub fn highpass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        let sr = sample_rate as f64;
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(10.0, sr * 0.45) / sr;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * (q as f64).max(0.1));
        Self::normalize(
            (1.0 + cosw) * 0.5,
            -(1.0 + cosw),
            (1.0 + cosw) * 0.5,
            1.0 + alpha,
            -2.0 * cosw,
            1.0 - alpha,
        )
    }

    pub fn lowpass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        let sr = sample_rate as f64;
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(20.0, sr * 0.48) / sr;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * (q as f64).max(0.1));
        Self::normalize(
            (1.0 - cosw) * 0.5,
            1.0 - cosw,
            (1.0 - cosw) * 0.5,
            1.0 + alpha,
            -2.0 * cosw,
            1.0 - alpha,
        )
    }

    pub fn peaking(sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let sr = sample_rate as f64;
        let a = 10.0_f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(20.0, sr * 0.48) / sr;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * (q as f64).max(0.1));
        Self::normalize(
            1.0 + alpha * a,
            -2.0 * cosw,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cosw,
            1.0 - alpha / a,
        )
    }

    pub fn notch(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        let sr = sample_rate as f64;
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(15.0, sr * 0.48) / sr;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * (q as f64).max(0.1));
        Self::normalize(1.0, -2.0 * cosw, 1.0, 1.0 + alpha, -2.0 * cosw, 1.0 - alpha)
    }

    pub fn low_shelf(sample_rate: f32, freq_hz: f32, slope: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let sr = sample_rate as f64;
        let a = 10.0_f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(20.0, sr * 0.45) / sr;
        let cosw = w0.cos();
        let sinw = w0.sin();
        let alpha = sinw * 0.5 * ((a + 1.0 / a) * (1.0 / (slope as f64).max(0.1) - 1.0) + 2.0).max(0.0).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        Self::normalize(
            a * ((a + 1.0) - (a - 1.0) * cosw + two_sqrt_a_alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cosw),
            a * ((a + 1.0) - (a - 1.0) * cosw - two_sqrt_a_alpha),
            (a + 1.0) + (a - 1.0) * cosw + two_sqrt_a_alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cosw),
            (a + 1.0) + (a - 1.0) * cosw - two_sqrt_a_alpha,
        )
    }

    pub fn high_shelf(sample_rate: f32, freq_hz: f32, slope: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let sr = sample_rate as f64;
        let a = 10.0_f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * (freq_hz as f64).clamp(20.0, sr * 0.48) / sr;
        let cosw = w0.cos();
        let sinw = w0.sin();
        let alpha = sinw * 0.5 * ((a + 1.0 / a) * (1.0 / (slope as f64).max(0.1) - 1.0) + 2.0).max(0.0).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        Self::normalize(
            a * ((a + 1.0) + (a - 1.0) * cosw + two_sqrt_a_alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cosw),
            a * ((a + 1.0) + (a - 1.0) * cosw - two_sqrt_a_alpha),
            (a + 1.0) - (a - 1.0) * cosw + two_sqrt_a_alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cosw),
            (a + 1.0) - (a - 1.0) * cosw - two_sqrt_a_alpha,
        )
    }
}

/// Real-time-safe biquad filter with click-free linear coefficient smoothing.
#[derive(Debug, Clone)]
pub struct Biquad {
    cur: BiquadCoeffs,
    target: BiquadCoeffs,
    z1: f64,
    z2: f64,
    smooth: f64,
}

impl Biquad {
    pub fn new(sample_rate: f32, smooth_ms: f32) -> Self {
        let smooth = if smooth_ms <= 0.0 {
            1.0
        } else {
            1.0 - (-1.0 / (sample_rate as f64 * smooth_ms as f64 * 0.001)).exp()
        };
        Self {
            cur: BiquadCoeffs::IDENTITY,
            target: BiquadCoeffs::IDENTITY,
            z1: 0.0,
            z2: 0.0,
            smooth,
        }
    }

    pub fn set_target(&mut self, coeffs: BiquadCoeffs) {
        self.target = coeffs;
    }

    pub fn set_immediate(&mut self, coeffs: BiquadCoeffs) {
        self.cur = coeffs;
        self.target = coeffs;
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let s = self.smooth;
        if s < 1.0 {
            self.cur.b0 += (self.target.b0 - self.cur.b0) * s;
            self.cur.b1 += (self.target.b1 - self.cur.b1) * s;
            self.cur.b2 += (self.target.b2 - self.cur.b2) * s;
            self.cur.a1 += (self.target.a1 - self.cur.a1) * s;
            self.cur.a2 += (self.target.a2 - self.cur.a2) * s;
        }
        let xd = x as f64;
        let y = self.cur.b0 * xd + self.z1;
        self.z1 = self.cur.b1 * xd - self.cur.a1 * y + self.z2;
        self.z2 = self.cur.b2 * xd - self.cur.a2 * y;
        if !y.is_finite() {
            self.reset();
            0.0
        } else {
            y as f32
        }
    }
}

/// Narrow cascaded AC-mains hum & charger buzz suppressor for noisy 3.5 mm laptop jacks.
/// Cuts fundamental + 9 harmonics (50..500 Hz or 60..600 Hz) using `f64` high-Q notches with 0 ms latency.
const HUM_HARMONICS: usize = 10;

pub struct HumFilter {
    sample_rate: f32,
    mode: HumFilterMode,
    stages: Vec<Biquad>,
}

impl HumFilter {
    pub fn new(sample_rate: f32) -> Self {
        let stages = (0..HUM_HARMONICS)
            .map(|_| Biquad::new(sample_rate, 6.0))
            .collect();
        Self {
            sample_rate,
            mode: HumFilterMode::Off,
            stages,
        }
    }

    pub fn set_mode(&mut self, mode: HumFilterMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        match mode {
            HumFilterMode::Off => {
                for st in &mut self.stages {
                    st.set_target(BiquadCoeffs::IDENTITY);
                }
            }
            HumFilterMode::Hz50 | HumFilterMode::Hz60 => {
                let base = if mode == HumFilterMode::Hz50 { 50.0 } else { 60.0 };
                for (i, st) in self.stages.iter_mut().enumerate() {
                    let h = (i + 1) as f32;
                    let freq = base * h;
                    // Slightly tighter Q at higher harmonics preserves vocal body/clarity
                    let q = (22.0 + h * 4.0).min(55.0);
                    st.set_target(BiquadCoeffs::notch(self.sample_rate, freq, q));
                }
            }
        }
    }

    #[inline]
    pub fn process(&mut self, mut x: f32) -> f32 {
        if self.mode == HumFilterMode::Off {
            return x;
        }
        for st in &mut self.stages {
            x = st.process(x);
        }
        x
    }

    pub fn reset(&mut self) {
        for st in &mut self.stages {
            st.reset();
        }
    }
}
