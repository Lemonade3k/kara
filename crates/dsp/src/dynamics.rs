use crate::params::{db_to_lin, lin_to_db};

/// Smooth per-sample noise gate / downward expander with hysteresis and hold time.
pub struct NoiseGate {
    sample_rate: f32,
    env: f32,
    gain: f32,
    hold_remaining: usize,
    hold_samples: usize,
    env_attack: f32,
    env_release: f32,
    gain_attack: f32,
    gain_release: f32,
    pub is_open: bool,
}

impl NoiseGate {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            env: 0.0,
            gain: 1.0,
            hold_remaining: 0,
            hold_samples: (sample_rate * 0.09) as usize, // 90 ms hold keeps breathy tails intact
            env_attack: coeff_ms(sample_rate, 1.5),
            env_release: coeff_ms(sample_rate, 30.0),
            gain_attack: coeff_ms(sample_rate, 4.0),
            gain_release: coeff_ms(sample_rate, 110.0),
            is_open: true,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32, enabled: bool, threshold_db: f32, floor_db: f32) -> f32 {
        if !enabled {
            self.is_open = true;
            self.gain += (1.0 - self.gain) * self.gain_attack;
            return x * self.gain;
        }
        let abs = x.abs();
        let ec = if abs > self.env {
            self.env_attack
        } else {
            self.env_release
        };
        self.env += (abs - self.env) * ec;

        let open_thr = db_to_lin(threshold_db);
        let close_thr = db_to_lin(threshold_db - 4.0); // 4 dB hysteresis

        if self.env >= open_thr {
            self.is_open = true;
            self.hold_remaining = self.hold_samples;
        } else if self.env < close_thr {
            if self.hold_remaining > 0 {
                self.hold_remaining -= 1;
            } else {
                self.is_open = false;
            }
        }

        let target = if self.is_open {
            1.0
        } else {
            db_to_lin(floor_db)
        };
        let gc = if target > self.gain {
            self.gain_attack
        } else {
            self.gain_release
        };
        self.gain += (target - self.gain) * gc;
        x * self.gain
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain = 1.0;
        self.hold_remaining = 0;
        self.is_open = true;
        let _ = self.sample_rate;
    }
}

/// Real feed-forward soft-knee vocal compressor with automatic makeup gain.
pub struct Compressor {
    env_db: f32,
    attack: f32,
    release: f32,
    pub last_gr_db: f32,
}

impl Compressor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            env_db: -90.0,
            attack: coeff_ms(sample_rate, 6.0),
            release: coeff_ms(sample_rate, 90.0),
            last_gr_db: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32, amount: f32) -> f32 {
        if amount <= 0.001 {
            self.last_gr_db = 0.0;
            return x;
        }
        // Map single "amount" (0..1) to natural singing compression settings
        let threshold_db = -10.0 - 18.0 * amount; // -10 .. -28 dB
        let ratio = 1.0 + 4.5 * amount;           // 1:1 .. 5.5:1
        let knee_db = 6.0;
        let makeup_db = 4.5 * amount;

        let level_db = lin_to_db(x);
        let c = if level_db > self.env_db {
            self.attack
        } else {
            self.release
        };
        self.env_db += (level_db - self.env_db) * c;

        let over = self.env_db - threshold_db;
        let gr_db = if over <= -knee_db * 0.5 {
            0.0
        } else if over >= knee_db * 0.5 {
            over * (1.0 / ratio - 1.0)
        } else {
            let t = over + knee_db * 0.5;
            (1.0 / ratio - 1.0) * (t * t) / (2.0 * knee_db)
        };

        self.last_gr_db = gr_db; // negative or 0
        x * db_to_lin(gr_db + makeup_db)
    }

    pub fn reset(&mut self) {
        self.env_db = -90.0;
        self.last_gr_db = 0.0;
    }
}

/// Stereo-linked zero-latency soft-knee brickwall limiter protecting speakers & ears.
pub struct Limiter {
    gain: f32,
    release: f32,
    ceiling: f32,
}

impl Limiter {
    pub fn new(sample_rate: f32, ceiling_db: f32) -> Self {
        Self {
            gain: 1.0,
            release: coeff_ms(sample_rate, 65.0),
            ceiling: db_to_lin(ceiling_db),
        }
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        let desired = if peak > self.ceiling {
            self.ceiling / (peak + 1e-12)
        } else {
            1.0
        };
        if desired < self.gain {
            // Instant attack to catch howling spikes & mic pops
            self.gain = desired;
        } else {
            self.gain += (desired - self.gain) * self.release;
        }
        let ol = soft_clip(l * self.gain, self.ceiling);
        let or = soft_clip(r * self.gain, self.ceiling);
        (ol, or)
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
    }
}

#[inline]
fn soft_clip(x: f32, ceiling: f32) -> f32 {
    let knee = ceiling * 0.85;
    let ax = x.abs();
    if ax <= knee {
        x
    } else {
        let head = ceiling - knee;
        let y = knee + head * ((ax - knee) / head.max(1e-6)).tanh();
        y.copysign(x)
    }
}

#[inline]
pub fn coeff_ms(sample_rate: f32, ms: f32) -> f32 {
    if ms <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (sample_rate * ms * 0.001)).exp()
    }
}
