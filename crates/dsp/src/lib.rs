pub mod afs;
pub mod autotune;
pub mod biquad;
pub mod clock_bridge;
pub mod denoise;
pub mod dynamics;
pub mod echo;
pub mod freq_shift;
pub mod latency_probe;
pub mod params;
pub mod reverb;
pub mod rnnoise_wrap;

use afs::AntiFeedback;
use autotune::AutoTuner;
use biquad::{Biquad, BiquadCoeffs, HumFilter};
use denoise::SpectralDenoiser;
use dynamics::{coeff_ms, Compressor, Limiter, NoiseGate};
use echo::PingPongEcho;
use freq_shift::FrequencyShifter;
use latency_probe::LatencyProbe;
use params::{db_to_lin, lin_to_db, EngineParams, TelemetrySnapshot};
use reverb::StereoReverb;
use rnnoise_wrap::RnnoiseProcessor;

pub use params::{builtin_presets, AutotuneScale, HumFilterMode, NotchInfo, VocalPreset, DEFAULT_SAMPLE_RATE, MAX_NOTCHES, SPECTRUM_BINS};

/// Real-time-safe karaoke vocal processor.
/// Zero heap allocations occur inside `process_block`.
pub struct VocalEngine {
    sample_rate: f32,
    params: EngineParams,

    // Smoothed scalar gains
    mic_gain_cur: f32,
    master_gain_cur: f32,
    echo_mix_cur: f32,
    reverb_mix_cur: f32,
    duck_gain: f32,
    gain_smooth: f32,
    duck_release: f32,

    // Filter bank
    hpf: Biquad,
    lpf: Biquad,
    hum: HumFilter,
    eq_low: Biquad,
    eq_mid: Biquad,
    eq_high: Biquad,
    last_filter_sig: (f32, f32, f32, f32, f32),

    // Dynamics, denoising, pitch correction & anti-feedback
    denoiser: SpectralDenoiser,
    gate: NoiseGate,
    rnnoise: RnnoiseProcessor,
    was_rnnoise_on: bool,
    autotuner: AutoTuner,
    afs: AntiFeedback,
    freq_shift: FrequencyShifter,
    comp: Compressor,

    // Effects
    echo: PingPongEcho,
    reverb: StereoReverb,
    limiter: Limiter,

    // Probe
    probe: LatencyProbe,

    // Metering accumulators (reset after snapshot read)
    meter_mic_sq: f32,
    meter_mic_pk: f32,
    meter_voice_sq: f32,
    meter_out_sq: f32,
    meter_out_pk: f32,
    meter_samples: usize,
}

impl VocalEngine {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let params = EngineParams::default();

        let mut hpf = Biquad::new(sr, 6.0);
        hpf.set_immediate(BiquadCoeffs::highpass(sr, params.hpf_hz, 0.707));
        let mut lpf = Biquad::new(sr, 6.0);
        lpf.set_immediate(BiquadCoeffs::lowpass(sr, params.lpf_hz, 0.707));
        let mut hum = HumFilter::new(sr);
        hum.set_mode(params.hum_filter);

        let mut eq_low = Biquad::new(sr, 8.0);
        eq_low.set_immediate(BiquadCoeffs::low_shelf(sr, 200.0, 0.85, params.eq_low_db));
        let mut eq_mid = Biquad::new(sr, 8.0);
        eq_mid.set_immediate(BiquadCoeffs::peaking(sr, 1_800.0, 1.1, params.eq_mid_db));
        let mut eq_high = Biquad::new(sr, 8.0);
        eq_high.set_immediate(BiquadCoeffs::high_shelf(sr, 6_500.0, 0.85, params.eq_high_db));

        Self {
            sample_rate: sr,
            last_filter_sig: (
                params.hpf_hz,
                params.lpf_hz,
                params.eq_low_db,
                params.eq_mid_db,
                params.eq_high_db,
            ),
            mic_gain_cur: params.mic_gain,
            master_gain_cur: params.master_gain,
            echo_mix_cur: params.echo_mix,
            reverb_mix_cur: params.reverb_mix,
            duck_gain: 1.0,
            gain_smooth: coeff_ms(sr, 12.0),
            duck_release: coeff_ms(sr, 300.0),
            params,
            hpf,
            lpf,
            hum,
            eq_low,
            eq_mid,
            eq_high,
            denoiser: SpectralDenoiser::new(sr),
            gate: NoiseGate::new(sr),
            rnnoise: RnnoiseProcessor::new(),
            was_rnnoise_on: false,
            autotuner: AutoTuner::new(sr),
            afs: AntiFeedback::new(sr),
            freq_shift: FrequencyShifter::new(sr),
            comp: Compressor::new(sr),
            echo: PingPongEcho::new(sr),
            reverb: StereoReverb::new(sr),
            limiter: Limiter::new(sr, -0.5),
            probe: LatencyProbe::new(sr),
            meter_mic_sq: 0.0,
            meter_mic_pk: 0.0,
            meter_voice_sq: 0.0,
            meter_out_sq: 0.0,
            meter_out_pk: 0.0,
            meter_samples: 0,
        }
    }

    pub fn set_params(&mut self, mut next: EngineParams) {
        next.sanitize();
        let sig = (
            next.hpf_hz,
            next.lpf_hz,
            next.eq_low_db,
            next.eq_mid_db,
            next.eq_high_db,
        );
        if sig != self.last_filter_sig {
            self.last_filter_sig = sig;
            self.hpf.set_target(BiquadCoeffs::highpass(self.sample_rate, next.hpf_hz, 0.707));
            self.lpf.set_target(BiquadCoeffs::lowpass(self.sample_rate, next.lpf_hz, 0.707));
            self.eq_low.set_target(BiquadCoeffs::low_shelf(self.sample_rate, 200.0, 0.85, next.eq_low_db));
            self.eq_mid.set_target(BiquadCoeffs::peaking(self.sample_rate, 1_800.0, 1.1, next.eq_mid_db));
            self.eq_high.set_target(BiquadCoeffs::high_shelf(self.sample_rate, 6_500.0, 0.85, next.eq_high_db));
        }
        self.hum.set_mode(next.hum_filter);
        self.params = next;
    }

    pub fn params(&self) -> &EngineParams {
        &self.params
    }

    pub fn clear_notches(&mut self) {
        self.afs.clear_notches();
    }

    pub fn learn_noise_profile(&mut self) {
        self.denoiser.start_learning();
    }

    pub fn clear_noise_profile(&mut self) {
        self.denoiser.clear_profile();
    }

    pub fn start_latency_probe(&mut self) {
        self.probe.start();
    }

    pub fn cancel_latency_probe(&mut self) {
        self.probe.cancel();
    }

    /// Process a mono microphone block into stereo output buffers (zero heap allocation).
    pub fn process_block(&mut self, mic_in: &[f32], out_l: &mut [f32], out_r: &mut [f32]) {
        let frames = mic_in.len().min(out_l.len()).min(out_r.len());
        let p = &self.params;
        let master_target = if p.muted { 0.0 } else { p.master_gain };
        let use_rnnoise = cfg!(feature = "rnnoise") && p.rnnoise_enabled && (self.sample_rate - 48_000.0).abs() < 100.0;
        if use_rnnoise && !self.was_rnnoise_on {
            self.rnnoise.reset();
        }
        self.was_rnnoise_on = use_rnnoise;

        let gs = self.gain_smooth;
        for i in 0..frames {
            let raw = if mic_in[i].is_finite() { mic_in[i] } else { 0.0 };

            // Pre-fader mic meter
            self.meter_mic_sq += raw * raw;
            let raw_abs = raw.abs();
            if raw_abs > self.meter_mic_pk {
                self.meter_mic_pk = raw_abs;
            }

            // Latency probe overrides output while measuring round-trip delay
            if let Some(probe_sample) = self.probe.process(raw) {
                let s = if p.muted { 0.0 } else { probe_sample };
                out_l[i] = s;
                out_r[i] = s;
                self.meter_out_sq += s * s;
                if s.abs() > self.meter_out_pk {
                    self.meter_out_pk = s.abs();
                }
                self.meter_samples += 1;
                continue;
            }

            // Smooth scalar parameters
            self.mic_gain_cur += (p.mic_gain - self.mic_gain_cur) * gs;
            self.master_gain_cur += (master_target - self.master_gain_cur) * gs;
            self.echo_mix_cur += (p.echo_mix - self.echo_mix_cur) * gs;
            self.reverb_mix_cur += (p.reverb_mix - self.reverb_mix_cur) * gs;

            // 1. Cleanup filters (0 latency): HPF, LPF, 10-harmonic laptop 50/60 Hz AC hum notch
            let mut v = self.hum.process(self.lpf.process(self.hpf.process(raw)));

            // 2. Adaptive spectral denoiser (2.67 ms @ 48 kHz — removes electrical buzz/hiss even while singing)
            v = self.denoiser.process_sample(v, p.denoise_enabled, p.denoise_strength);

            // 3. Smooth expander / noise gate
            v = self.gate.process(v, p.gate_enabled, p.gate_threshold_db, p.gate_floor_db);

            // 4. Optional AI denoiser (RNNoise, +10 ms at 48 kHz)
            if use_rnnoise {
                v = self.rnnoise.process_sample(v);
            }

            // 5. Optional low-latency Auto-tune (YIN + period-synchronous splice shifter)
            v = self.autotuner.process_sample(v, p);

            // 6. Pre-saturation Adaptive Feedback Suppression (0-latency notch bank)
            v = self.afs.process_sample(v, p.afs_enabled, p.afs_sensitivity, p.ringout_mode);
            if self.afs.duck_request {
                self.duck_gain = self.duck_gain.min(db_to_lin(-9.0));
                self.afs.duck_request = false;
            }
            self.duck_gain += (1.0 - self.duck_gain) * self.duck_release;

            // 7. Optional Hilbert Frequency Shifter (±3..±5 Hz breaks speaker feedback phase buildup)
            v = self.freq_shift.process(v, p.freq_shift_enabled, p.freq_shift_hz);

            // 8. Mic gain + 3-band EQ + real feed-forward vocal compressor
            v *= self.mic_gain_cur;
            v = self.eq_high.process(self.eq_mid.process(self.eq_low.process(v)));
            v = self.comp.process(v, p.comp_amount);

            // Voice meter (post-DSP vocal bus)
            self.meter_voice_sq += v * v;

            // 9. Parallel Stereo Ping-Pong Echo & Stereo Freeverb + Pre-delay
            let (el, er) = self
                .echo
                .process_mono_to_stereo(v, p.echo_time_ms, p.echo_feedback, p.echo_tone_hz);
            let (rl, rr) = self
                .reverb
                .process_mono_to_stereo(v, p.reverb_size, p.reverb_damp, p.reverb_predelay_ms);

            let mix_scale = self.master_gain_cur * self.duck_gain;
            let raw_l = (v + el * self.echo_mix_cur + rl * self.reverb_mix_cur) * mix_scale;
            let raw_r = (v + er * self.echo_mix_cur + rr * self.reverb_mix_cur) * mix_scale;

            // 10. Stereo-linked zero-latency limiter protecting speakers & ears
            let (fl, fr) = self.limiter.process_stereo(raw_l, raw_r);
            out_l[i] = fl;
            out_r[i] = fr;

            let out_energy = 0.5 * (fl * fl + fr * fr);
            self.meter_out_sq += out_energy;
            let out_pk = fl.abs().max(fr.abs());
            if out_pk > self.meter_out_pk {
                self.meter_out_pk = out_pk;
            }
            self.meter_samples += 1;
        }
    }

    pub fn take_telemetry(&mut self) -> TelemetrySnapshot {
        let n = self.meter_samples.max(1) as f32;
        let mic_rms = (self.meter_mic_sq / n).sqrt();
        let voice_rms = (self.meter_voice_sq / n).sqrt();
        let out_rms = (self.meter_out_sq / n).sqrt();

        let denoise_lat = if self.params.denoise_enabled {
            self.denoiser.latency_ms()
        } else {
            0.0
        };
        let rnnoise_lat = if cfg!(feature = "rnnoise") && self.params.rnnoise_enabled {
            self.rnnoise.latency_samples() as f32 * 1000.0 / self.sample_rate
        } else {
            0.0
        };
        let at_lat = if self.params.autotune_enabled {
            self.autotuner.active_latency_ms
        } else {
            0.0
        };
        let algo_latency_ms = (denoise_lat + rnnoise_lat + at_lat).max(0.25);

        let snap = TelemetrySnapshot {
            mic_in_db: lin_to_db(mic_rms).max(-90.0),
            mic_in_peak_db: lin_to_db(self.meter_mic_pk).max(-90.0),
            voice_db: lin_to_db(voice_rms).max(-90.0),
            out_db: lin_to_db(out_rms).max(-90.0),
            out_peak_db: lin_to_db(self.meter_out_pk).max(-90.0),
            comp_gr_db: self.comp.last_gr_db,
            gate_open: self.gate.is_open,
            howl_detected: self.afs.howl_active,
            duck_db: lin_to_db(self.duck_gain).min(0.0),
            notches: self.afs.active_notches(),
            spectrum: self.afs.spectrum_db.to_vec(),
            algo_latency_ms,
            measured_latency_ms: self.probe.last_latency_ms,
            probe_running: self.probe.is_running(),
            sample_rate: self.sample_rate as u32,
            rnnoise_available: cfg!(feature = "rnnoise"),
            pitch_voiced: self.autotuner.voiced,
            detected_midi: self.autotuner.detected_midi,
            target_midi: self.autotuner.target_midi,
            key_detect_active: false,
            detected_key_root: None,
            detected_key_minor: false,
            detected_key_confidence: 0.0,
            denoise_learning: self.denoiser.is_learning(),
            denoise_has_profile: self.denoiser.has_profile(),
            denoise_learn_progress: self.denoiser.learn_progress(),
        };

        self.meter_mic_sq = 0.0;
        self.meter_mic_pk = 0.0;
        self.meter_voice_sq = 0.0;
        self.meter_out_sq = 0.0;
        self.meter_out_pk = 0.0;
        self.meter_samples = 0;
        snap
    }

    pub fn reset(&mut self) {
        self.hpf.reset();
        self.lpf.reset();
        self.hum.reset();
        self.eq_low.reset();
        self.eq_mid.reset();
        self.eq_high.reset();
        self.denoiser.reset();
        self.gate.reset();
        self.rnnoise.reset();
        self.autotuner.reset();
        self.afs.reset();
        self.freq_shift.reset();
        self.comp.reset();
        self.echo.reset();
        self.reverb.reset();
        self.limiter.reset();
        self.duck_gain = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn rms(xs: &[f32]) -> f32 {
        (xs.iter().map(|v| v * v).sum::<f32>() / xs.len().max(1) as f32).sqrt()
    }

    #[test]
    fn hum_filter_suppresses_50hz_strongly() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.hpf_hz = 40.0;
        p.hum_filter = HumFilterMode::Hz50;
        p.gate_enabled = false;
        p.afs_enabled = false;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        engine.set_params(p);

        let n = 24_000;
        let input: Vec<f32> = (0..n).map(|i| 0.3 * (TAU * 50.0 * i as f32 / SR).sin()).collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&input, &mut ol, &mut or);

        let in_rms = rms(&input[n / 2..]);
        let out_rms = rms(&ol[n / 2..]);
        let atten_db = lin_to_db(out_rms / in_rms);
        assert!(atten_db < -18.0, "expected strong 50 Hz rejection, got {atten_db:.2} dB");
    }

    #[test]
    fn limiter_prevents_output_clipping() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.mic_gain = 2.5;
        p.master_gain = 1.5;
        p.gate_enabled = false;
        p.afs_enabled = false;
        engine.set_params(p);

        let n = 4_800;
        let input: Vec<f32> = (0..n).map(|i| 1.2 * (TAU * 440.0 * i as f32 / SR).sin()).collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&input, &mut ol, &mut or);

        let max_abs = ol
            .iter()
            .chain(or.iter())
            .fold(0.0_f32, |m, v| m.max(v.abs()));
        assert!(max_abs <= 0.96, "expected limiter ceiling <= 0.96, got {max_abs}");
        assert!(ol.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn echo_and_reverb_create_decaying_tail() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.gate_enabled = false;
        p.afs_enabled = false;
        p.echo_mix = 0.5;
        p.echo_time_ms = 200.0;
        p.echo_feedback = 0.45;
        p.reverb_mix = 0.4;
        p.reverb_size = 0.7;
        engine.set_params(p);

        let n = 48_000; // 1 second
        let mut input = vec![0.0; n];
        for i in 0..2_400 {
            input[i] = 0.4 * (TAU * 440.0 * i as f32 / SR).sin();
        }
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&input, &mut ol, &mut or);

        let tail_l = rms(&ol[10_000..30_000]);
        let tail_r = rms(&or[10_000..30_000]);
        assert!(tail_l > 0.01 && tail_r > 0.01, "expected audible stereo tail, got L={tail_l} R={tail_r}");
    }

    #[test]
    fn afs_suppresses_growing_howl_and_spares_harmonic_tone() {
        // 1) Pure growing howl at 2400 Hz should deploy a notch near 2400 Hz and attenuate it
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.gate_enabled = false;
        p.denoise_enabled = false;
        p.hum_filter = HumFilterMode::Off;
        p.afs_enabled = true;
        p.afs_sensitivity = 0.7;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        engine.set_params(p.clone());

        let n = 24_000; // 500 ms
        let howl_in: Vec<f32> = (0..n)
            .map(|i| {
                let amp = (0.04 + 0.35 * (i as f32 / n as f32)).min(0.4);
                amp * (TAU * 2_400.0 * i as f32 / SR).sin()
            })
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&howl_in, &mut ol, &mut or);
        let snap = engine.take_telemetry();
        assert!(
            snap.notches.iter().any(|nt| (nt.freq_hz - 2_400.0).abs() < 60.0),
            "expected AFS notch near 2400 Hz, got {:?}",
            snap.notches
        );

        // 2) Harmonic-rich vocal-like tone (f0=300 Hz + strong 2f/3f/4f) should deploy zero notches
        let mut engine2 = VocalEngine::new(SR);
        engine2.set_params(p);
        let vocal_in: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                0.22 * (TAU * 300.0 * t).sin()
                    + 0.16 * (TAU * 600.0 * t).sin()
                    + 0.11 * (TAU * 900.0 * t).sin()
                    + 0.07 * (TAU * 1_200.0 * t).sin()
            })
            .collect();
        engine2.process_block(&vocal_in, &mut ol, &mut or);
        let snap2 = engine2.take_telemetry();
        assert!(
            snap2.notches.is_empty(),
            "harmonic vocal tone should not trigger false notches, got {:?}",
            snap2.notches
        );
    }

    #[test]
    fn frequency_shifter_moves_peak_frequency() {
        let mut shifter = FrequencyShifter::new(SR);
        let n = 48_000;
        let out: Vec<f32> = (0..n)
            .map(|i| {
                let s = (TAU * 1000.0 * i as f32 / SR).sin();
                shifter.process(s, true, 5.0)
            })
            .collect();

        // Check zero-crossings / energy integrity over second half
        let e_out = rms(&out[n / 2..]);
        assert!(e_out > 0.6 && e_out < 0.8, "expected unity-ish RMS ~0.707, got {e_out}");

        // Compare correlation against 1005 Hz vs 1000 Hz
        let corr_1005: f32 = out[n / 2..]
            .iter()
            .enumerate()
            .map(|(i, &y)| y * (TAU * 1005.0 * (i + n / 2) as f32 / SR).sin())
            .sum::<f32>()
            .abs();
        let corr_1000: f32 = out[n / 2..]
            .iter()
            .enumerate()
            .map(|(i, &y)| y * (TAU * 1000.0 * (i + n / 2) as f32 / SR).sin())
            .sum::<f32>()
            .abs();
        assert!(
            corr_1005 > corr_1000 * 5.0,
            "expected shifted energy at 1005 Hz > 1000 Hz (got {corr_1005} vs {corr_1000})"
        );
    }

    #[test]
    fn latency_probe_detects_simulated_roundtrip() {
        let mut engine = VocalEngine::new(SR);
        engine.start_latency_probe();

        let delay_samples = (SR * 0.018) as usize; // 18 ms simulated loopback
        let mut loopback = vec![0.0; delay_samples];
        let mut l_idx = 0;

        let total = (SR * 2.6) as usize;
        let mut ol = [0.0_f32; 256];
        let mut or = [0.0_f32; 256];
        let mut mic = [0.0_f32; 256];

        for chunk_start in (0..total).step_by(256) {
            let len = 256.min(total - chunk_start);
            for i in 0..len {
                mic[i] = loopback[(l_idx + i) % delay_samples];
            }
            engine.process_block(&mic[..len], &mut ol[..len], &mut or[..len]);
            for i in 0..len {
                loopback[l_idx] = ol[i] * 0.8;
                l_idx = (l_idx + 1) % delay_samples;
            }
        }
        let snap = engine.take_telemetry();
        let ms = snap.measured_latency_ms.expect("probe should report latency");
        assert!((ms - 18.0).abs() < 2.0, "expected ~18 ms, got {ms:.2} ms");
    }

    #[test]
    fn clock_bridge_handles_drift_without_glitches() {
        let mut bridge = clock_bridge::ClockBridge::new(4096, 512, 128);
        let mut out = [0.0_f32; 256];
        let mut phase = 0.0_f32;
        let mut inp = [0.0_f32; 256];

        for _ in 0..200 {
            for s in &mut inp {
                *s = (TAU * 440.0 * phase / SR).sin();
                phase += 1.0;
            }
            bridge.push(&inp);
            bridge.pop_into(&mut out);
        }
        assert_eq!(bridge.underruns, 0);
        assert_eq!(bridge.overruns, 0);
        assert!(rms(&out) > 0.6);
    }

    #[cfg(feature = "rnnoise")]
    #[test]
    fn rnnoise_reduces_broadband_white_noise() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.gate_enabled = false;
        p.denoise_enabled = false;
        p.hum_filter = HumFilterMode::Off;
        p.afs_enabled = false;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        p.rnnoise_enabled = true;
        engine.set_params(p);

        // Simple deterministic LCG white noise at -24 dBFS
        let n = 48_000;
        let mut state: u32 = 0x1234_5678;
        let noise: Vec<f32> = (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let u = ((state >> 8) as f32 / (1 << 24) as f32) * 2.0 - 1.0;
                u * 0.06
            })
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&noise, &mut ol, &mut or);

        let in_rms = rms(&noise[n / 2..]);
        let out_rms = rms(&ol[n / 2..]);
        let atten_db = lin_to_db(out_rms / in_rms);
        assert!(atten_db < -12.0, "expected RNNoise attenuation < -12 dB, got {atten_db:.2} dB");
    }

    #[test]
    fn yin_detector_is_accurate_across_vocal_range() {
        let test_freqs = [110.0_f32, 220.0, 329.63, 440.0, 659.25];
        for &target in &test_freqs {
            let mut det = autotune::pitch::YinDetector::new(SR);
            for i in 0..4_800 {
                let s = 0.3 * (TAU * target * i as f32 / SR).sin()
                    + 0.1 * (TAU * target * 2.0 * i as f32 / SR).sin();
                det.push(s);
            }
            let (est, conf) = det.detect().expect("should detect voiced tone");
            let cents_err = 1200.0 * (est / target).log2().abs();
            assert!(
                cents_err < 5.0 && conf > 0.85,
                "target {target} Hz -> got {est:.2} Hz ({cents_err:.2} cents, conf={conf:.2})"
            );
        }
    }

    #[test]
    fn autotune_corrects_flat_note_to_scale_target() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.gate_enabled = false;
        p.afs_enabled = false;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        p.autotune_enabled = true;
        p.autotune_root = 0; // C major (contains A4 = 440 Hz)
        p.autotune_scale = AutotuneScale::Major;
        p.autotune_amount = 1.0;
        p.autotune_retune_ms = 2.0; // hard-tune fast lock
        p.autotune_humanize = 0.0;
        p.autotune_keep_vibrato = 0.0;
        engine.set_params(p);

        // Sing flat A4: 429 Hz (~ -44 cents)
        let n = 24_000;
        let inp: Vec<f32> = (0..n).map(|i| 0.3 * (TAU * 429.0 * i as f32 / SR).sin()).collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&inp, &mut ol, &mut or);

        // Measure pitch of corrected output tail using YIN
        let mut check = autotune::pitch::YinDetector::new(SR);
        for &s in &ol[n - 4_800..] {
            check.push(s);
        }
        let (out_hz, _) = check.detect().expect("corrected output should remain voiced");
        let cents_off_a4 = 1200.0 * (out_hz / 440.0).log2().abs();
        assert!(
            cents_off_a4 < 12.0,
            "expected corrected output near 440 Hz, got {out_hz:.2} Hz ({cents_off_a4:.2} cents off)"
        );
        assert!(ol.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn key_detector_identifies_c_major_and_a_minor() {
        // C major chord: C4, E4, G4 + G3 bass
        let mut kd_maj = autotune::key_detect::KeyDetector::new(SR);
        let c_maj_freqs = [196.0_f32, 261.63, 329.63, 392.0, 523.25];
        let n = 48_000;
        let sig_maj: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                c_maj_freqs.iter().map(|&f| 0.1 * (TAU * f * t).sin()).sum()
            })
            .collect();
        kd_maj.push_samples(&sig_maj);
        let k_maj = kd_maj.latest.expect("should detect key for C major");
        assert_eq!(k_maj.root, 0, "expected root C (0), got {:?}", k_maj);
        assert!(!k_maj.is_minor, "expected major, got {:?}", k_maj);

        // A minor chord: A3, C4, E4, A4
        let mut kd_min = autotune::key_detect::KeyDetector::new(SR);
        let a_min_freqs = [220.0_f32, 261.63, 329.63, 440.0];
        let sig_min: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                a_min_freqs.iter().map(|&f| 0.12 * (TAU * f * t).sin()).sum()
            })
            .collect();
        kd_min.push_samples(&sig_min);
        let k_min = kd_min.latest.expect("should detect key for A minor");
        assert_eq!(k_min.root, 9, "expected root A (9), got {:?}", k_min);
        assert!(k_min.is_minor, "expected minor, got {:?}", k_min);
    }

    #[test]
    fn hum_filter_suppresses_electrical_buzz_harmonics() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.hpf_hz = 40.0;
        p.hum_filter = HumFilterMode::Hz50;
        p.denoise_enabled = false;
        p.gate_enabled = false;
        p.afs_enabled = false;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        engine.set_params(p);

        // Typical laptop charger buzz: 50 Hz + odd & even harmonics up to 450 Hz
        let n = 48_000;
        let buzz: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                (1..=9)
                    .map(|h| (0.12 / h as f32) * (TAU * 50.0 * h as f32 * t).sin())
                    .sum()
            })
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        engine.process_block(&buzz, &mut ol, &mut or);

        let atten_db = lin_to_db(rms(&ol[n / 2..]) / rms(&buzz[n / 2..]));
        assert!(
            atten_db < -18.0,
            "expected 10-harmonic electrical buzz suppression < -18 dB, got {atten_db:.2} dB"
        );
    }

    #[test]
    fn spectral_denoiser_learns_and_suppresses_constant_noise() {
        let mut engine = VocalEngine::new(SR);
        let mut p = EngineParams::default();
        p.hpf_hz = 40.0;
        p.hum_filter = HumFilterMode::Off;
        p.denoise_enabled = true;
        p.denoise_strength = 0.9;
        p.gate_enabled = false;
        p.afs_enabled = false;
        p.echo_mix = 0.0;
        p.reverb_mix = 0.0;
        p.comp_amount = 0.0;
        engine.set_params(p);

        // Deterministic white hiss + 1800 Hz USB coil whine
        let mut state: u32 = 0xCAFE_BABE;
        let make_noise = |len: usize, st: &mut u32| -> Vec<f32> {
            (0..len)
                .map(|i| {
                    *st = st.wrapping_mul(1664525).wrapping_add(1013904223);
                    let u = ((*st >> 8) as f32 / (1 << 24) as f32) * 2.0 - 1.0;
                    u * 0.04 + 0.025 * (TAU * 1_800.0 * i as f32 / SR).sin()
                })
                .collect()
        };

        // 1) Learn noise profile over ~1.6 seconds
        engine.learn_noise_profile();
        let learn_sig = make_noise(80_000, &mut state);
        let mut ol = vec![0.0; learn_sig.len()];
        let mut or = vec![0.0; learn_sig.len()];
        engine.process_block(&learn_sig, &mut ol, &mut or);
        let snap = engine.take_telemetry();
        assert!(snap.denoise_has_profile, "noise profile should finish learning");

        // 2) Test suppression on fresh noise
        let test_noise = make_noise(24_000, &mut state);
        let mut tl = vec![0.0; test_noise.len()];
        let mut tr = vec![0.0; test_noise.len()];
        engine.process_block(&test_noise, &mut tl, &mut tr);

        let atten_db = lin_to_db(rms(&tl[12_000..]) / rms(&test_noise[12_000..]));
        assert!(
            atten_db < -12.0,
            "expected spectral denoiser attenuation < -12 dB, got {atten_db:.2} dB"
        );
    }
}
