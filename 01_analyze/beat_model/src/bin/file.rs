// the whole shared path on one beat file: decode, resample, analyze. compares with an analysis.json when given one
// usage: cargo run --profile native --bin file -- <weights.safetensors> <beat file> [analysis.json] [wgpu|flex]
use beat_model::analysis::analyze;
use beat_model::decode::{analysis_input, decode};
use beat_model::{load, read_weights};
use burn::prelude::*;
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let device = match args.get(4).map(String::as_str) {
        Some("flex") => Device::flex(),
        _ => Device::wgpu(Default::default()),
    };
    let w = read_weights(&std::fs::read(&args[1]).map_err(|e| e.to_string())?)?;
    let fb = w.get("logmel.fb").ok_or("weights have no logmel.fb")?.1;
    let model = load(&w, &device)?;

    let t0 = Instant::now();
    let decoded = decode(std::fs::read(&args[2]).map_err(|e| e.to_string())?)?;
    let audio = analysis_input(&decoded)?;
    println!("decoded {} frames at {} hz, {} channels, resampled in {:.2?}", decoded.frames(), decoded.rate, decoded.channels, t0.elapsed());
    let a = pollster::block_on(analyze(&model, &fb, &audio, &device, &|_, _| {}))?;
    println!("analyzed {:.0}s of audio in {:.2?}: {} bpm, start {:.2}, {} beats, {} downbeats", a.duration, t0.elapsed(), a.bpm, a.start, a.beats.len(), a.downbeats.len());

    let Some(path) = args.get(3) else { return Ok(()) };
    let reference: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let list = |k: &str| reference[k].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect::<Vec<_>>()).unwrap_or_default();
    let (rb, rd) = (list("beats"), list("downbeats"));
    let worst = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f64, f64::max);
    println!("bpm {} vs {}, start {:.2} vs {:.2}", a.bpm, reference["bpm"], a.start, reference["start"].as_f64().unwrap_or(0.0));
    println!("beats {} vs {}, worst offset {:.1} ms", a.beats.len(), rb.len(), 1000.0 * worst(&a.beats, &rb));
    let offsets: Vec<f64> = a.beats.iter().zip(&rb).map(|(x, y)| x - y).collect();
    println!("mean offset {:.2} ms, {} beats off by more than 10 ms", 1000.0 * offsets.iter().sum::<f64>() / offsets.len().max(1) as f64, offsets.iter().filter(|o| o.abs() > 0.01).count());
    println!("downbeats {} vs {}, worst offset {:.1} ms", a.downbeats.len(), rd.len(), 1000.0 * worst(&a.downbeats, &rd));
    Ok(())
}
