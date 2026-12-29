/// Low-latency period-synchronous splice pitch shifter (zero framing delay).
/// Reads a circular delay buffer at a variable rate (`ratio`). Whenever the read pointer drifts
/// beyond one pitch period from the minimum-latency anchor, it jumps by an exact integer pitch
/// period (crossfaded over one pitch period with a smooth Hann/linear ramp) so harmonics stay phase-coherent.
pub struct SpliceShifter {
    sample_rate: f32,
    buf: Vec<f32>,
    mask: usize,
    write: usize,
    read_delay: f32,
    fade_delay: f32,
    fade_pos: usize,
    fade_len: usize,
    fading: bool,
}

impl SpliceShifter {
    pub fn new(sample_rate: f32) -> Self {
        let cap = ((sample_rate * 0.12) as usize).next_power_of_two().max(4096);
        Self {
            sample_rate,
            buf: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            read_delay: 256.0,
            fade_delay: 256.0,
            fade_pos: 0,
            fade_len: 128,
            fading: false,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32, ratio: f32, period_samples: f32, active: bool) -> f32 {
        self.buf[self.write & self.mask] = x;
        let p = period_samples.clamp(32.0, 900.0);
        let min_delay = 16.0;
        let max_delay = (min_delay + p * 2.2).min((self.buf.len() - 64) as f32);

        if !active || (ratio - 1.0).abs() < 0.0005 {
            self.write = self.write.wrapping_add(1);
            // Gently relax read pointer back toward minimum delay when bypass/on-pitch
            self.read_delay += (min_delay - self.read_delay) * 0.005;
            self.fading = false;
            return x;
        }

        let rate_delta = 1.0 - ratio; // positive when pitching up (read catches up to write)
        self.read_delay += rate_delta;

        // Trigger phase-coherent period splice before hitting buffer boundary
        if !self.fading {
            if self.read_delay < min_delay {
                self.fade_delay = self.read_delay;
                self.read_delay += p;
                self.fade_len = (p * 0.85).round().clamp(32.0, 512.0) as usize;
                self.fade_pos = 0;
                self.fading = true;
            } else if self.read_delay > max_delay {
                self.fade_delay = self.read_delay;
                self.read_delay -= p;
                self.fade_len = (p * 0.85).round().clamp(32.0, 512.0) as usize;
                self.fade_pos = 0;
                self.fading = true;
            }
        } else {
            self.fade_delay += rate_delta;
        }

        let y_main = self.read_interp(self.read_delay);
        let out = if self.fading {
            let y_old = self.read_interp(self.fade_delay);
            let t = self.fade_pos as f32 / self.fade_len.max(1) as f32;
            // Raised-cosine equal-power-ish crossfade eliminates clicks
            let g = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
            self.fade_pos += 1;
            if self.fade_pos >= self.fade_len {
                self.fading = false;
            }
            y_old * (1.0 - g) + y_main * g
        } else {
            y_main
        };

        self.write = self.write.wrapping_add(1);
        out
    }

    #[inline]
    fn read_interp(&self, delay: f32) -> f32 {
        let d = delay.clamp(2.0, (self.buf.len() - 4) as f32);
        let pos = self.write as f32 - d;
        let i0 = pos.floor() as isize;
        let f = pos - i0 as f32;
        let m = self.mask;
        let s0 = self.buf[(i0 as usize) & m];
        let s1 = self.buf[((i0 + 1) as usize) & m];
        s0 * (1.0 - f) + s1 * f
    }

    pub fn latency_ms(&self) -> f32 {
        self.read_delay * 1000.0 / self.sample_rate
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
        self.read_delay = 256.0;
        self.fade_delay = 256.0;
        self.fade_pos = 0;
        self.fading = false;
    }
}
