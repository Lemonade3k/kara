use std::f64::consts::TAU;

// Olli Niemitalo's classic 12-pole (4 + 4 second-order) Hilbert transformer coefficients.
// Produces a ~90 deg phase difference across ~20 Hz .. ~22 kHz at 44.1 / 48 kHz with zero framing latency.
const AP_A: [f64; 4] = [
    0.6923878 * 0.6923878,
    0.9360654322959 * 0.9360654322959,
    0.9882295226860 * 0.9882295226860,
    0.9987488452737 * 0.9987488452737,
];

const AP_B: [f64; 4] = [
    0.4021921162426 * 0.4021921162426,
    0.8561710882420 * 0.8561710882420,
    0.9722909545651 * 0.9722909545651,
    0.9952884791278 * 0.9952884791278,
];

#[derive(Default, Clone, Copy)]
struct Allpass2 {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Allpass2 {
    #[inline]
    fn process(&mut self, x: f64, a2: f64) -> f64 {
        // Stable 2nd-order allpass: H(z) = (a^2 + z^-2) / (1 + a^2 * z^-2), poles at z = ±j*a.
        let y = a2 * (x - self.y2) + self.x2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Zero-latency single-sideband frequency shifter (typically ±3..±5 Hz for karaoke howling suppression).
/// Shifts every frequency linearly by `shift_hz` so acoustic feedback loops cannot phase-lock at one frequency.
pub struct FrequencyShifter {
    sample_rate: f64,
    phase: f64,
    ap_a: [Allpass2; 4],
    ap_b: [Allpass2; 4],
    z1_b: f64,
}

impl FrequencyShifter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate as f64,
            phase: 0.0,
            ap_a: [Allpass2::default(); 4],
            ap_b: [Allpass2::default(); 4],
            z1_b: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, input: f32, enabled: bool, shift_hz: f32) -> f32 {
        if !enabled || shift_hz.abs() < 0.05 {
            return input;
        }
        let x = input as f64;
        let mut a = x;
        let mut b = x;
        for i in 0..4 {
            a = self.ap_a[i].process(a, AP_A[i]);
            b = self.ap_b[i].process(b, AP_B[i]);
        }
        // Delay branch B (AP_B = 0.402..0.995) by 1 sample to achieve 90° quadrature against branch A
        let q_sig = self.z1_b;
        self.z1_b = b;
        let i_sig = a;

        let (sin_p, cos_p) = self.phase.sin_cos();
        self.phase += TAU * (shift_hz as f64) / self.sample_rate;
        if self.phase >= TAU {
            self.phase -= TAU;
        } else if self.phase < 0.0 {
            self.phase += TAU;
        }

        // Upper sideband shifts all components by +shift_hz (or downward if negative)
        (i_sig * cos_p - q_sig * sin_p) as f32
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.z1_b = 0.0;
        for s in &mut self.ap_a {
            s.reset();
        }
        for s in &mut self.ap_b {
            s.reset();
        }
    }
}
