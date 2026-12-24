//! Optional zero-allocation wrapper around `nnnoiseless` (pure-Rust RNNoise port, BSD-3-Clause).
//! Adds exactly one 480-sample frame (10 ms at 48 kHz) of algorithmic latency when enabled.

#[cfg(feature = "rnnoise")]
mod inner {
    use nnnoiseless::{DenoiseState, FRAME_SIZE};

    pub struct RnnoiseProcessor {
        state: Box<DenoiseState<'static>>,
        in_buf: [f32; FRAME_SIZE],
        out_buf: [f32; FRAME_SIZE],
        out_ready: [f32; FRAME_SIZE],
        pos: usize,
        primed: bool,
    }

    impl RnnoiseProcessor {
        pub fn new() -> Self {
            Self {
                state: DenoiseState::new(),
                in_buf: [0.0; FRAME_SIZE],
                out_buf: [0.0; FRAME_SIZE],
                out_ready: [0.0; FRAME_SIZE],
                pos: 0,
                primed: false,
            }
        }

        #[inline]
        pub fn process_sample(&mut self, x: f32) -> f32 {
            // RNNoise operates on PCM16-scaled floats (-32768 .. +32768)
            self.in_buf[self.pos] = x * 32_768.0;
            let y = if self.primed {
                self.out_ready[self.pos] * (1.0 / 32_768.0)
            } else {
                0.0
            };
            self.pos += 1;
            if self.pos >= FRAME_SIZE {
                self.pos = 0;
                self.state.process_frame(&mut self.out_buf, &self.in_buf);
                self.out_ready.copy_from_slice(&self.out_buf);
                self.primed = true;
            }
            y
        }

        pub fn latency_samples(&self) -> usize {
            FRAME_SIZE
        }

        pub fn reset(&mut self) {
            self.in_buf.fill(0.0);
            self.out_buf.fill(0.0);
            self.out_ready.fill(0.0);
            self.pos = 0;
            self.primed = false;
        }
    }
}

#[cfg(not(feature = "rnnoise"))]
mod inner {
    pub struct RnnoiseProcessor;

    impl RnnoiseProcessor {
        pub fn new() -> Self {
            Self
        }

        #[inline]
        pub fn process_sample(&mut self, x: f32) -> f32 {
            x
        }

        pub fn latency_samples(&self) -> usize {
            0
        }

        pub fn reset(&mut self) {}
    }
}

pub use inner::RnnoiseProcessor;
