/// Real-time clock-drift bridge between independent mic (e.g. 3.5 mm Realtek) and speaker (e.g. USB-C DAC) clocks.
/// Uses a bounded power-of-two ring buffer with linear/cubic interpolation and gentle PI drift compensation,
/// plus adaptive jitter reserve growth after real underruns.
pub struct ClockBridge {
    buf: Vec<f32>,
    mask: usize,
    read_pos: f64,
    write_pos: usize,
    target_fill: f64,
    max_fill: f64,
    base_ratio: f64,
    rate: f64,
    pub underruns: u64,
    pub overruns: u64,
    primed: bool,
    seen_audio: bool,
    extra_reserve_bumps: u32,
    reserve_step: f64,
}

impl ClockBridge {
    pub fn new(capacity_pow2: usize, target_frames: usize, reserve_step_frames: usize) -> Self {
        let cap = capacity_pow2.next_power_of_two().max(512);
        let max_fill = (cap as f64) * 0.75;
        let target = (target_frames as f64).clamp(64.0, max_fill);
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            read_pos: 0.0,
            write_pos: 0,
            target_fill: target,
            max_fill,
            base_ratio: 1.0,
            rate: 1.0,
            underruns: 0,
            overruns: 0,
            primed: false,
            seen_audio: false,
            extra_reserve_bumps: 0,
            reserve_step: reserve_step_frames.max(32) as f64,
        }
    }

    /// Set nominal sample-rate ratio `capture_sr / render_sr` (e.g. 44100/48000 for mismatched USB-C & 3.5mm devices).
    pub fn set_sample_rates(&mut self, capture_sr: u32, render_sr: u32) {
        if capture_sr > 0 && render_sr > 0 {
            let r = (capture_sr as f64 / render_sr as f64).clamp(0.25, 4.0);
            self.base_ratio = r;
            self.rate = r;
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        self.seen_audio = true;
        for &s in samples {
            self.buf[self.write_pos & self.mask] = s;
            self.write_pos = self.write_pos.wrapping_add(1);
        }
        let avail = self.available();
        if avail > self.max_fill {
            // Trim oldest samples cleanly on overrun to prevent latency buildup
            self.read_pos = self.write_pos as f64 - self.target_fill;
            self.overruns += 1;
        }
        if !self.primed && avail >= self.target_fill {
            self.read_pos = self.write_pos as f64 - self.target_fill;
            self.primed = true;
        }
    }

    pub fn pop_into(&mut self, out: &mut [f32]) {
        if !self.primed {
            out.fill(0.0);
            return;
        }

        let need = (out.len() as f64) * self.base_ratio + 4.0;
        let avail = self.available();
        if avail < need {
            out.fill(0.0);
            if self.seen_audio {
                self.underruns += 1;
                if self.extra_reserve_bumps < 2 {
                    self.target_fill = (self.target_fill + self.reserve_step).min(self.max_fill);
                    self.extra_reserve_bumps += 1;
                }
            }
            self.primed = false;
            return;
        }

        // Gentle proportional rate adjustment (±0.35% around base_ratio) with deadband to avoid wobble
        let err = avail - self.target_fill;
        let corr = if err.abs() < 48.0 {
            1.0
        } else {
            (1.0 + err * 0.000_012).clamp(0.9965, 1.0035)
        };
        let target_rate = self.base_ratio * corr;
        self.rate += (target_rate - self.rate) * 0.02;

        let mask = self.mask;
        for sample in out.iter_mut() {
            let base = self.read_pos.floor() as isize;
            let f = (self.read_pos - base as f64) as f32;
            let y0 = self.buf[((base - 1) as usize) & mask];
            let y1 = self.buf[(base as usize) & mask];
            let y2 = self.buf[((base + 1) as usize) & mask];
            let y3 = self.buf[((base + 2) as usize) & mask];
            *sample = hermite(y0, y1, y2, y3, f);
            self.read_pos += self.rate;
        }
    }

    #[inline]
    pub fn available(&self) -> f64 {
        (self.write_pos as f64) - self.read_pos
    }

    pub fn target_fill_frames(&self) -> f32 {
        self.target_fill as f32
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.read_pos = 0.0;
        self.write_pos = 0;
        self.rate = self.base_ratio;
        self.primed = false;
        self.seen_audio = false;
    }
}

#[inline]
fn hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}
