use crate::biquad::{Biquad, BiquadCoeffs};
use crate::dynamics::coeff_ms;

/// Stereo Ping-Pong Echo with smoothed delay time, high-pass mud cut, and warm low-pass feedback damping.
pub struct PingPongEcho {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_idx: usize,
    cur_delay_samples: f32,
    delay_smooth: f32,
    lp_l: Biquad,
    lp_r: Biquad,
    hp_l: Biquad,
    hp_r: Biquad,
    last_tone_hz: f32,
}

impl PingPongEcho {
    pub fn new(sample_rate: f32) -> Self {
        let max_samples = (sample_rate * 1.0) as usize + 4; // up to 1000 ms
        let mut lp_l = Biquad::new(sample_rate, 8.0);
        let mut lp_r = Biquad::new(sample_rate, 8.0);
        lp_l.set_immediate(BiquadCoeffs::lowpass(sample_rate, 3600.0, 0.707));
        lp_r.set_immediate(BiquadCoeffs::lowpass(sample_rate, 3600.0, 0.707));

        let mut hp_l = Biquad::new(sample_rate, 8.0);
        let mut hp_r = Biquad::new(sample_rate, 8.0);
        hp_l.set_immediate(BiquadCoeffs::highpass(sample_rate, 160.0, 0.707));
        hp_r.set_immediate(BiquadCoeffs::highpass(sample_rate, 160.0, 0.707));

        Self {
            sample_rate,
            buf_l: vec![0.0; max_samples],
            buf_r: vec![0.0; max_samples],
            write_idx: 0,
            cur_delay_samples: sample_rate * 0.26,
            delay_smooth: coeff_ms(sample_rate, 35.0),
            lp_l,
            lp_r,
            hp_l,
            hp_r,
            last_tone_hz: 3600.0,
        }
    }

    pub fn set_tone(&mut self, tone_hz: f32) {
        if (tone_hz - self.last_tone_hz).abs() > 15.0 {
            self.last_tone_hz = tone_hz;
            let c = BiquadCoeffs::lowpass(self.sample_rate, tone_hz, 0.707);
            self.lp_l.set_target(c);
            self.lp_r.set_target(c);
        }
    }

    #[inline]
    pub fn process_mono_to_stereo(
        &mut self,
        input: f32,
        delay_ms: f32,
        feedback: f32,
        tone_hz: f32,
    ) -> (f32, f32) {
        self.set_tone(tone_hz);
        let max_delay = (self.buf_l.len() - 4) as f32;
        let target_delay = (delay_ms * 0.001 * self.sample_rate).clamp(64.0, max_delay);
        self.cur_delay_samples += (target_delay - self.cur_delay_samples) * self.delay_smooth;

        let dl = read_linear(&self.buf_l, self.write_idx, self.cur_delay_samples);
        let dr = read_linear(&self.buf_r, self.write_idx, self.cur_delay_samples);

        let fb = feedback.clamp(0.0, 0.85);
        let fl = self.hp_l.process(self.lp_l.process(dl));
        let fr = self.hp_r.process(self.lp_r.process(dr));

        // Ping-pong cross-feedback: input enters left, bounces L -> R -> L
        let in_l = (input + fr * fb).clamp(-2.0, 2.0);
        let in_r = (fl * fb).clamp(-2.0, 2.0);

        self.buf_l[self.write_idx] = in_l;
        self.buf_r[self.write_idx] = in_r;
        self.write_idx += 1;
        if self.write_idx >= self.buf_l.len() {
            self.write_idx = 0;
        }

        (fl, fr)
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_idx = 0;
        self.lp_l.reset();
        self.lp_r.reset();
        self.hp_l.reset();
        self.hp_r.reset();
    }
}

#[inline]
fn read_linear(buf: &[f32], write_idx: usize, delay: f32) -> f32 {
    let len = buf.len();
    let d_int = delay.floor() as usize;
    let frac = delay - d_int as f32;
    let i0 = (write_idx + len - d_int) % len;
    let i1 = if i0 == 0 { len - 1 } else { i0 - 1 };
    buf[i0] * (1.0 - frac) + buf[i1] * frac
}
