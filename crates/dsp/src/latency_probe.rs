use std::f32::consts::PI;

/// Measures real round-trip acoustic/driver latency by emitting 5 short Hann-windowed 2 kHz pulses
/// and timing their arrival back into the microphone. Reports the median result in milliseconds.
pub struct LatencyProbe {
    sample_rate: f32,
    active: bool,
    sample_idx: usize,
    noise_peak: f32,
    threshold: f32,
    pulse_fired: bool,
    results: [f32; 5],
    result_count: usize,
    pub last_latency_ms: Option<f32>,
}

impl LatencyProbe {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            active: false,
            sample_idx: 0,
            noise_peak: 0.0,
            threshold: 0.02,
            pulse_fired: false,
            results: [0.0; 5],
            result_count: 0,
            last_latency_ms: None,
        }
    }

    pub fn start(&mut self) {
        self.active = true;
        self.sample_idx = 0;
        self.noise_peak = 0.0;
        self.threshold = 0.02;
        self.pulse_fired = false;
        self.result_count = 0;
    }

    pub fn cancel(&mut self) {
        self.active = false;
    }

    pub fn is_running(&self) -> bool {
        self.active
    }

    /// Returns `Some(probe_output_sample)` when active, `None` when idle.
    #[inline]
    pub fn process(&mut self, mic_in: f32) -> Option<f32> {
        if !self.active {
            return None;
        }
        let sr = self.sample_rate;
        let calibrate_len = (sr * 0.15) as usize;
        let gap_len = (sr * 0.45) as usize;
        let burst_len = (sr * 0.003) as usize; // 3 ms Hann-windowed 2 kHz tone burst

        let n = self.sample_idx;
        self.sample_idx += 1;

        if n < calibrate_len {
            let a = mic_in.abs();
            if a > self.noise_peak {
                self.noise_peak = a;
            }
            return Some(0.0);
        }
        if n == calibrate_len {
            self.threshold = (self.noise_peak * 6.0).max(0.02);
        }

        let rel = n - calibrate_len;
        let trial = rel / gap_len;
        let pos = rel % gap_len;

        if trial >= 5 {
            self.active = false;
            if self.result_count >= 3 {
                let mut valid = self.results[..self.result_count].to_vec();
                valid.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                self.last_latency_ms = Some(valid[valid.len() / 2]);
            } else {
                self.last_latency_ms = None;
            }
            return Some(0.0);
        }

        if pos == 0 {
            self.pulse_fired = false;
        }
        if !self.pulse_fired && mic_in.abs() > self.threshold && self.result_count < 5 {
            self.pulse_fired = true;
            self.results[self.result_count] = (pos as f32) * 1000.0 / sr;
            self.result_count += 1;
        }

        if pos < burst_len {
            let t = pos as f32;
            let env = (PI * t / burst_len as f32).sin().powi(2);
            let tone = (2.0 * PI * 2000.0 * t / sr).sin();
            Some(0.45 * env * tone)
        } else {
            Some(0.0)
        }
    }
}
