use crate::biquad::{Biquad, BiquadCoeffs};
use crate::dynamics::coeff_ms;

// Classic Freeverb tuning at 44.1 kHz (scaled dynamically for 48 kHz or any sample rate)
const COMB_TUNINGS_44100: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS_44100: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD_44100: usize = 23;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl Comb {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(8)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let output = self.buf[self.idx];
        self.filter_store = output * damp2 + self.filter_store * damp1;
        let v = input + self.filter_store * feedback;
        self.buf[self.idx] = if v.is_finite() { v } else { 0.0 };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(8)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let output = -input + buf_out;
        let v = input + buf_out * 0.5;
        self.buf[self.idx] = if v.is_finite() { v } else { 0.0 };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }
}

/// Stereo Freeverb-style algorithmic reverb with pre-delay and vocal high-pass cleanup.
/// Far lighter and cleaner than white-noise convolution IRs for live singing.
pub struct StereoReverb {
    sample_rate: f32,
    predelay_buf: Vec<f32>,
    predelay_idx: usize,
    cur_predelay: f32,
    predelay_smooth: f32,
    in_hp: Biquad,
    combs_l: Vec<Comb>,
    combs_r: Vec<Comb>,
    allpass_l: Vec<Allpass>,
    allpass_r: Vec<Allpass>,
}

impl StereoReverb {
    pub fn new(sample_rate: f32) -> Self {
        let scale = sample_rate / 44_100.0;
        let spread = (STEREO_SPREAD_44100 as f32 * scale).round() as usize;

        let combs_l = COMB_TUNINGS_44100
            .iter()
            .map(|&n| Comb::new((n as f32 * scale).round() as usize))
            .collect();
        let combs_r = COMB_TUNINGS_44100
            .iter()
            .map(|&n| Comb::new((n as f32 * scale).round() as usize + spread))
            .collect();

        let allpass_l = ALLPASS_TUNINGS_44100
            .iter()
            .map(|&n| Allpass::new((n as f32 * scale).round() as usize))
            .collect();
        let allpass_r = ALLPASS_TUNINGS_44100
            .iter()
            .map(|&n| Allpass::new((n as f32 * scale).round() as usize + spread))
            .collect();

        let max_predelay = (sample_rate * 0.15) as usize + 4; // up to 150 ms
        let mut in_hp = Biquad::new(sample_rate, 0.0);
        in_hp.set_immediate(BiquadCoeffs::highpass(sample_rate, 180.0, 0.707));

        Self {
            sample_rate,
            predelay_buf: vec![0.0; max_predelay],
            predelay_idx: 0,
            cur_predelay: sample_rate * 0.024,
            predelay_smooth: coeff_ms(sample_rate, 25.0),
            in_hp,
            combs_l,
            combs_r,
            allpass_l,
            allpass_r,
        }
    }

    #[inline]
    pub fn process_mono_to_stereo(
        &mut self,
        input: f32,
        room_size: f32,
        damp: f32,
        predelay_ms: f32,
    ) -> (f32, f32) {
        // High-pass the send so low-end mud doesn't fill the room tail
        let cleaned = self.in_hp.process(input);

        let max_pd = (self.predelay_buf.len() - 4) as f32;
        let target_pd = (predelay_ms * 0.001 * self.sample_rate).clamp(0.0, max_pd);
        self.cur_predelay += (target_pd - self.cur_predelay) * self.predelay_smooth;

        let delayed = read_predelay(&self.predelay_buf, self.predelay_idx, self.cur_predelay);
        self.predelay_buf[self.predelay_idx] = cleaned;
        self.predelay_idx += 1;
        if self.predelay_idx >= self.predelay_buf.len() {
            self.predelay_idx = 0;
        }

        // Fixed input scaling keeps combs out of saturation even on loud vocals
        let x = delayed * 0.045;
        let feedback = (0.28 + room_size.clamp(0.0, 1.0) * 0.68).min(0.96);
        let damp1 = damp.clamp(0.0, 0.95) * 0.65;
        let damp2 = 1.0 - damp1;

        let mut out_l = 0.0;
        let mut out_r = 0.0;
        for i in 0..self.combs_l.len() {
            out_l += self.combs_l[i].process(x, feedback, damp1, damp2);
            out_r += self.combs_r[i].process(x, feedback, damp1, damp2);
        }
        for i in 0..self.allpass_l.len() {
            out_l = self.allpass_l[i].process(out_l);
            out_r = self.allpass_r[i].process(out_r);
        }
        (out_l, out_r)
    }

    pub fn reset(&mut self) {
        self.predelay_buf.fill(0.0);
        self.predelay_idx = 0;
        self.in_hp.reset();
        for c in &mut self.combs_l {
            c.reset();
        }
        for c in &mut self.combs_r {
            c.reset();
        }
        for a in &mut self.allpass_l {
            a.reset();
        }
        for a in &mut self.allpass_r {
            a.reset();
        }
    }
}

#[inline]
fn read_predelay(buf: &[f32], write_idx: usize, delay: f32) -> f32 {
    if delay <= 0.5 {
        return buf[if write_idx == 0 { buf.len() - 1 } else { write_idx - 1 }];
    }
    let len = buf.len();
    let d_int = delay.floor() as usize;
    let frac = delay - d_int as f32;
    let i0 = (write_idx + len - d_int) % len;
    let i1 = if i0 == 0 { len - 1 } else { i0 - 1 };
    buf[i0] * (1.0 - frac) + buf[i1] * frac
}
