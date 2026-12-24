use std::env;
use std::process;

use kara_dsp::params::EngineParams;
use kara_dsp::VocalEngine;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: kara-render <input.wav> <output.wav> [--rnnoise] [--fshift]");
        process::exit(1);
    }

    let in_path = &args[1];
    let out_path = &args[2];
    let use_rnnoise = args.iter().any(|a| a == "--rnnoise");
    let use_fshift = args.iter().any(|a| a == "--fshift");

    let mut reader = hound::WavReader::open(in_path).expect("failed to open input WAV");
    let spec = reader.spec();
    let sr = spec.sample_rate as f32;
    let channels = spec.channels as usize;

    let samples_mono: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|s| s.unwrap_or(0.0))
            .collect::<Vec<_>>()
            .chunks(channels)
            .map(|ch| ch.iter().sum::<f32>() / ch.len() as f32)
            .collect(),
        hound::SampleFormat::Int => {
            let scale = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.unwrap_or(0) as f32 / scale)
                .collect::<Vec<_>>()
                .chunks(channels)
                .map(|ch| ch.iter().sum::<f32>() / ch.len() as f32)
                .collect()
        }
    };

    let mut engine = VocalEngine::new(sr);
    let mut params = EngineParams::default();
    params.rnnoise_enabled = use_rnnoise;
    params.freq_shift_enabled = use_fshift;
    engine.set_params(params);

    // Add 1.5 seconds of reverb/echo tail
    let tail_samples = (sr * 1.5) as usize;
    let mut padded = samples_mono;
    padded.resize(padded.len() + tail_samples, 0.0);

    let out_spec = hound::WavSpec {
        channels: 2,
        sample_rate: spec.sample_rate,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(out_path, out_spec).expect("failed to create output WAV");

    let mut ol = [0.0_f32; 256];
    let mut or = [0.0_f32; 256];
    for chunk in padded.chunks(256) {
        let len = chunk.len();
        engine.process_block(chunk, &mut ol[..len], &mut or[..len]);
        for i in 0..len {
            let l = (ol[i].clamp(-1.0, 1.0) * 8_388_607.0) as i32;
            let r = (or[i].clamp(-1.0, 1.0) * 8_388_607.0) as i32;
            writer.write_sample(l).unwrap();
            writer.write_sample(r).unwrap();
        }
    }
    writer.finalize().expect("failed to finalize WAV");

    let snap = engine.take_telemetry();
    println!(
        "Rendered {} -> {} ({} Hz, notches={}, algo_latency={:.2} ms)",
        in_path,
        out_path,
        spec.sample_rate,
        snap.notches.len(),
        snap.algo_latency_ms
    );
}
